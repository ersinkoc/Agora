use super::*;
use crate::hub::Hub;
use crate::replica::tests::{grant, hub_with_standby, mark, Scratch};
use crate::server::{serve_replica, ReplicaTiming};
use crate::standby_copy::Copy;
use crate::store::ReplicaRefusal;
use agora_protocol::handshake::Support;
use agora_protocol::v1::{event::Body, replica_cell::Value};
use std::path::Path;
use std::sync::Arc;
use tokio::io::DuplexStream;

fn plain_rename() -> Box<crate::standby_copy::Replace> {
    Box::new(|from: &Path, to: &Path| std::fs::rename(from, to))
}

fn quick() -> ReplicaTiming {
    ReplicaTiming {
        silence: Duration::from_secs(3),
        stall: Duration::from_secs(30),
        feed: Duration::from_millis(150),
        recheck: Duration::from_millis(100),
    }
}

fn standby_timing() -> Timing {
    Timing {
        silence: Duration::from_secs(3),
        ping_every: Duration::from_secs(5),
    }
}

/// The hub's side on one end of an in-memory connection, a hub before ADR-0086 Amendment D (no `hub.replica.head.v1`); the standby's
/// end is returned.
async fn hub_end(
    hub: &Arc<Hub>,
    timing: ReplicaTiming,
) -> (Conn<DuplexStream>, tokio::task::JoinHandle<()>) {
    hub_end_offering(hub, timing, false).await
}

/// As [`hub_end`], a hub that offers `hub.replica.head.v1` when `head`.
async fn hub_end_offering(
    hub: &Arc<Hub>,
    timing: ReplicaTiming,
    head: bool,
) -> (Conn<DuplexStream>, tokio::task::JoinHandle<()>) {
    let (client, server) = tokio::io::duplex(4 << 20);
    let hub = Arc::clone(hub);
    let serving = tokio::spawn(async move {
        let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
        let first = conn.recv().await.unwrap().unwrap();
        let mut capabilities = vec![agora_protocol::handshake::HUB_REPLICA_V1.to_string()];
        if head {
            capabilities.push(agora_protocol::handshake::HUB_REPLICA_HEAD_V1.to_string());
        }
        let support = Support {
            generations: vec![1],
            capabilities,
            required: vec![],
        };
        let _ = serve_replica(conn, first, &hub, &support, "laptop", "s-1", None, timing).await;
    });
    let conn = agora_protocol::ws::connect(client, "ws://localhost/")
        .await
        .unwrap();
    (conn, serving)
}

/// A standby following the hub on its own task until the conversation ends; the copy comes back with why it ended. `acked` is the
/// position of its last acknowledgement: the copy's file is opened only once it is past a snapshot's install (which replaces the file).
fn start(
    mut conn: Conn<DuplexStream>,
    mut copy: Copy,
) -> (
    tokio::task::JoinHandle<(Copy, Ended)>,
    Arc<std::sync::atomic::AtomicU64>,
) {
    let acked = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let noted = Arc::clone(&acked);
    let task = tokio::spawn(async move {
        let mut note =
            move |a: &v1::ReplicaAck| noted.store(a.pos, std::sync::atomic::Ordering::SeqCst);
        let ended = match follow(&mut conn, &mut copy, standby_timing(), &mut note).await {
            Ok(e) => e,
            Err(FollowError::Transport(_)) => Ended::Closed,
            Err(FollowError::Store(e)) => panic!("{e:?}"),
        };
        (copy, ended)
    });
    (task, acked)
}

fn acked_past(acked: &std::sync::atomic::AtomicU64, pos: i64) -> bool {
    i64::try_from(acked.load(std::sync::atomic::Ordering::SeqCst)).unwrap_or(i64::MAX) >= pos
}

fn max(db: &Path, sql: &str) -> i64 {
    let conn = crate::store::open_reader(db).unwrap();
    conn.query_row(sql, [], |r| r.get::<_, Option<i64>>(0))
        .unwrap()
        .unwrap_or(0)
}

/// Waits (at most 10 s) until `ok` holds.
async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let at = std::time::Instant::now();
    while !ok() {
        assert!(
            at.elapsed() < Duration::from_secs(10),
            "{what} did not happen"
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

fn online(node: &str) -> Body {
    Body::NodeOnline(v1::NodeOnline {
        node_id: node.into(),
        hostname: node.into(),
        ..Default::default()
    })
}

fn outcome(db: &Path, id: i64) -> Option<String> {
    let conn = crate::store::open_reader(db).unwrap();
    conn.query_row("SELECT outcome FROM audit WHERE id = ?1", [id], |r| {
        r.get(0)
    })
    .ok()
}

/// A cold standby takes the snapshot, then every event, table and audit row as they come: in the end the copy holds the hub's log at
/// its positions, every fed table with the hub's digest, the audit trail and a chain that verifies as the hub's does, an outcome set
/// both after and before its row was shipped. A withdrawal ends it with the signed withdrawal.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cold_copy_follows_the_hub_and_holds_what_it_holds() {
    let dir = Scratch::new("follow");
    let hub_dir = dir.0.join("hub");
    let copy_dir = dir.0.join("standby");
    std::fs::create_dir_all(&hub_dir).unwrap();
    std::fs::create_dir_all(&copy_dir).unwrap();
    let (hub, owner) = hub_with_standby(&hub_dir);
    mark(&hub, &hub_dir);
    let hub = Arc::new(hub);
    let audit = crate::audit::Audit::new(hub.store());
    let early = audit
        .record(100, "owner", "x.early", "laptop", "sent")
        .unwrap();
    audit.finish(early, "ok").unwrap();
    let (conn, serving) = hub_end(&hub, quick()).await;
    let copy = Copy::open(&copy_dir, plain_rename()).unwrap();
    let (following, acked) = start(conn, copy);
    let hub_db = hub_dir.join("hub.db");
    let copy_db = copy_dir.join(crate::standby_copy::COPY_FILE);
    let snapshot_end = max(&hub_db, "SELECT MAX(pos) FROM events");
    until("the snapshot installed", || {
        acked_past(&acked, snapshot_end)
    })
    .await;

    for i in 0..20 {
        hub.emit_for_test(online(&format!("m{i}")), 1000 + i)
            .unwrap();
    }
    crate::store::EventStore::set_setting(hub.store(), "follow.k", b"v").unwrap();
    let late = audit
        .record(200, "owner", "x.late", "laptop", "sent")
        .unwrap();
    until("the late row as sent", || {
        outcome(&copy_db, late).as_deref() == Some("sent")
    })
    .await;
    audit.finish(late, "node.timeout").unwrap();
    until("the late row's outcome", || {
        outcome(&copy_db, late).as_deref() == Some("node.timeout")
    })
    .await;
    until("every event", || {
        max(&copy_db, "SELECT MAX(pos) FROM events") == max(&hub_db, "SELECT MAX(pos) FROM events")
    })
    .await;
    until("the feed", || {
        let h = crate::store::open_reader(&hub_db).unwrap();
        let c = crate::store::open_reader(&copy_db).unwrap();
        crate::replica::fed_tables().all(|t| {
            crate::replica::table_digest(&h, t).unwrap()
                == crate::replica::table_digest(&c, t).unwrap()
        })
    })
    .await;
    assert_eq!(outcome(&copy_db, early).as_deref(), Some("ok"));
    // The hub adds an event of its own after the waits above may have read its last position: the copy's following
    // (`StandbyFollowingChanged`, recorded without waiting after the attach; seen on Windows CI, the hub at 22 and the copy at 21, run
    // 48737557492). The copy is fed it too, a round later: its log, its audit chain and its last audit row are the hub's once it has
    // taken what the hub has, all read in one look.
    let rows = |conn: &rusqlite::Connection| -> Vec<(i64, String, i64)> {
        conn.prepare("SELECT pos, producer, seq FROM events ORDER BY pos")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    until(
        "the log, the audit chain and the last audit row at the hub's",
        || {
            let h = crate::store::open_reader(&hub_db).unwrap();
            let c = crate::store::open_reader(&copy_db).unwrap();
            let hub_chain = crate::audit_chain::verify(&h).unwrap();
            let copy_chain = crate::audit_chain::verify(&c).unwrap();
            rows(&h) == rows(&c)
                && (copy_chain.links, copy_chain.late) == (hub_chain.links, hub_chain.late)
                && max(&copy_db, "SELECT MAX(id) FROM audit")
                    == max(&hub_db, "SELECT MAX(id) FROM audit")
        },
    )
    .await;
    grant(&hub, &owner, "laptop", false, 99);
    let (copy, ended) = following.await.unwrap();
    drop(copy);
    match ended {
        Ended::Refused {
            code,
            withdrawal: Some(w),
        } => {
            assert_eq!(code, "hub.standby_not_allowed");
            assert!(!w.allowed && w.serial == 2);
        }
        other => panic!("{other:?}"),
    }
    serving.abort();
}

/// A copy opened again says what it holds and is continued, with no snapshot: the hub sends only what came since.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_opened_again_is_continued() {
    let dir = Scratch::new("again");
    let hub_dir = dir.0.join("hub");
    let copy_dir = dir.0.join("standby");
    std::fs::create_dir_all(&hub_dir).unwrap();
    std::fs::create_dir_all(&copy_dir).unwrap();
    let (hub, _) = hub_with_standby(&hub_dir);
    let hub = Arc::new(hub);
    let hub_db = hub_dir.join("hub.db");
    let copy_db = copy_dir.join(crate::standby_copy::COPY_FILE);
    let (conn, serving) = hub_end(&hub, quick()).await;
    let (following, acked) = start(conn, Copy::open(&copy_dir, plain_rename()).unwrap());
    let end = max(&hub_db, "SELECT MAX(pos) FROM events");
    until("caught up", || acked_past(&acked, end)).await;
    serving.abort();
    let (copy, _) = following.await.unwrap();
    drop(copy);
    for i in 0..5 {
        hub.emit_for_test(online(&format!("n{i}")), 2000 + i)
            .unwrap();
    }
    let copy = Copy::open(&copy_dir, plain_rename()).unwrap();
    let hello = copy.hello().unwrap();
    assert_eq!(hello.group_id, hub.group_id().unwrap());
    assert_eq!(hello.epoch, hub.hub_epoch());
    assert!(hello.after_pos > 0);
    let (mut conn, serving) = hub_end(&hub, quick()).await;
    // Watch the welcome: no snapshot this time.
    let hello_frame = v1::Hello {
        role: v1::Role::Standby as i32,
        protocol_generations: vec![1],
        capabilities: vec![agora_protocol::handshake::HUB_REPLICA_V1.to_string()],
        ..Default::default()
    };
    conn.send(&frame(
        STREAM_CONTROL,
        kinds::HELLO,
        hello_frame.encode_to_vec(),
    ))
    .await
    .unwrap();
    conn.recv().await.unwrap().unwrap();
    conn.send(&frame(
        STREAM_EVENTS,
        kinds::REPLICA_HELLO,
        hello.encode_to_vec(),
    ))
    .await
    .unwrap();
    let w = conn.recv().await.unwrap().unwrap();
    assert_eq!(w.kind, kinds::REPLICA_WELCOME);
    assert!(
        !v1::ReplicaWelcome::decode(w.payload.as_slice())
            .unwrap()
            .snapshot
    );
    drop(conn);
    serving.abort();
    let (conn, serving) = hub_end(&hub, quick()).await;
    let (following, acked) = start(conn, copy);
    let end = max(&hub_db, "SELECT MAX(pos) FROM events");
    until("the five new events", || acked_past(&acked, end)).await;
    // The hub records the copy's following on its own (`StandbyFollowingChanged`, the conversation that ended and this one, written
    // without waiting): such an event may land after `end` was read and reach the copy, which then holds more than `end`.
    assert!(max(&copy_db, "SELECT MAX(pos) FROM events") >= end);
    serving.abort();
    let _ = following.await;
}

fn head_of(copy_dir: &Path) -> u64 {
    let line = std::fs::read_to_string(copy_dir.join(crate::standby_copy::HEAD_FILE)).unwrap();
    line.split_whitespace().next().unwrap().parse().unwrap()
}

fn marked(copy_dir: &Path) -> bool {
    copy_dir
        .join(crate::standby_copy::HEAD_STREAM_FILE)
        .is_file()
}

/// t-3558: what the hub says of the other machines is kept beside the copy, only as names and addresses a round could ask, and goes with it.
#[test]
fn the_other_machines_are_kept_beside_the_copy_and_go_with_it() {
    let dir = Scratch::new("kept-members");
    let copy = Copy::open(&dir.0, plain_rename()).unwrap();
    let member = |node: &str, addresses: &[&str]| v1::ReplicaMember {
        node_id: node.into(),
        addresses: addresses.iter().map(|a| a.to_string()).collect(),
    };
    let kept = || {
        let of = |(node, ip): (String, std::net::IpAddr)| format!("{node} {ip}");
        let all = crate::standby_copy::members(&dir.0).into_iter();
        all.map(of).collect::<Vec<_>>()
    };
    assert!(kept().is_empty());
    copy.keep_members(&v1::ReplicaMembers {
        members: vec![
            member("vps", &["203.0.113.9", "2001:db8::9"]),
            member("two words", &["203.0.113.10"]),
            member("", &["203.0.113.11"]),
            member(
                "none",
                &[
                    "host.example",
                    "127.0.0.1",
                    "0.0.0.0",
                    "224.0.0.1",
                    "255.255.255.255",
                    "fe80::1",
                ],
            ),
        ],
    });
    assert_eq!(kept(), ["vps 203.0.113.9", "vps 2001:db8::9"]);
    copy.keep_members(&v1::ReplicaMembers {
        members: (0..40)
            .map(|i| member(&format!("m{i}"), &["203.0.113.9"; 20]))
            .collect(),
    });
    assert_eq!(kept().len(), crate::standby_copy::MEMBERS * 8);
    drop(copy);
    crate::standby_copy::delete_copy_only(&dir.0);
    assert!(kept().is_empty());
}

/// ADR-0086 Amendment D on the standby's side: against a hub that agrees on the head, the copy marks its head as streamed, keeps each
/// events frame's head, and opened again proves its last event with the hub's own hash, so the hub continues it; against an older hub
/// the mark goes and the head is the welcome's (the interim).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_keeps_the_streamed_head_and_proves_its_last_event() {
    let dir = Scratch::new("head");
    let hub_dir = dir.0.join("hub");
    let copy_dir = dir.0.join("standby");
    std::fs::create_dir_all(&hub_dir).unwrap();
    std::fs::create_dir_all(&copy_dir).unwrap();
    let (hub, _) = hub_with_standby(&hub_dir);
    let hub = Arc::new(hub);
    let hub_db = hub_dir.join("hub.db");
    let copy_db = copy_dir.join(crate::standby_copy::COPY_FILE);

    let (conn, serving) = hub_end_offering(&hub, quick(), true).await;
    let (following, acked) = start(conn, Copy::open(&copy_dir, plain_rename()).unwrap());
    let end = max(&hub_db, "SELECT MAX(pos) FROM events");
    until("caught up", || acked_past(&acked, end)).await;
    assert!(marked(&copy_dir), "the head is on the stream");
    for i in 0..3 {
        hub.emit_for_test(online(&format!("n{i}")), 3000 + i)
            .unwrap();
    }
    let end = max(&hub_db, "SELECT MAX(pos) FROM events");
    until("the new events", || acked_past(&acked, end)).await;
    // The head came with the events (the welcome's was older), kept once the frame was committed.
    until("the streamed head", || {
        head_of(&copy_dir) >= u64::try_from(end).unwrap()
    })
    .await;
    serving.abort();
    let (copy, _) = following.await.unwrap();
    drop(copy);

    // Opened again: the copy's proof of its last event is the hub's own hash at that position (the byte compare across the sides).
    let mut copy = Copy::open(&copy_dir, plain_rename()).unwrap();
    copy.set_head_on_stream(true);
    let hello = copy.hello().unwrap();
    // The ack came after the commit, so the copy holds `end`; the hub may have added an event of its own since `end` was read.
    assert_eq!(
        hello.after_pos,
        u64::try_from(max(&copy_db, "SELECT MAX(pos) FROM events")).unwrap()
    );
    assert!(hello.after_pos >= u64::try_from(end).unwrap());
    let reader = crate::store::open_reader(&hub_db).unwrap();
    let own = crate::replica::last_event_hash(
        crate::replica::event_at(&reader, hello.after_pos).unwrap(),
    );
    assert!(!own.is_empty());
    assert_eq!(hello.last_event_hash, own);
    // Not said when the head is not agreed on.
    copy.set_head_on_stream(false);
    assert!(copy.hello().unwrap().last_event_hash.is_empty());

    // Against an older hub: continued, the mark goes, the head is the welcome's.
    hub.emit_for_test(online("old"), 4000).unwrap();
    let (conn, serving) = hub_end(&hub, quick()).await;
    let (following, acked) = start(conn, copy);
    let end = max(&hub_db, "SELECT MAX(pos) FROM events");
    until("the event after", || acked_past(&acked, end)).await;
    assert!(!marked(&copy_dir), "an older hub: the interim");
    assert!(head_of(&copy_dir) >= u64::try_from(end).unwrap());
    assert!(max(&copy_db, "SELECT MAX(pos) FROM events") >= end);
    serving.abort();
    let (copy, _) = following.await.unwrap();
    drop(copy);

    // And a hub that agrees again continues the copy: its proof holds, no snapshot.
    let mut copy = Copy::open(&copy_dir, plain_rename()).unwrap();
    copy.set_head_on_stream(true);
    let (mut conn, serving) = hub_end_offering(&hub, quick(), true).await;
    let hello_frame = v1::Hello {
        role: v1::Role::Standby as i32,
        protocol_generations: vec![1],
        capabilities: vec![
            agora_protocol::handshake::HUB_REPLICA_V1.to_string(),
            agora_protocol::handshake::HUB_REPLICA_HEAD_V1.to_string(),
        ],
        ..Default::default()
    };
    conn.send(&frame(
        STREAM_CONTROL,
        kinds::HELLO,
        hello_frame.encode_to_vec(),
    ))
    .await
    .unwrap();
    conn.recv().await.unwrap().unwrap();
    let hello = copy.hello().unwrap();
    assert!(!hello.last_event_hash.is_empty());
    conn.send(&frame(
        STREAM_EVENTS,
        kinds::REPLICA_HELLO,
        hello.encode_to_vec(),
    ))
    .await
    .unwrap();
    let w = conn.recv().await.unwrap().unwrap();
    assert_eq!(w.kind, kinds::REPLICA_WELCOME);
    assert!(
        !v1::ReplicaWelcome::decode(w.payload.as_slice())
            .unwrap()
            .snapshot
    );
    drop(conn);
    serving.abort();
}

fn event(pos: u64, producer: &str, seq: u64) -> v1::PositionedEvent {
    v1::PositionedEvent {
        pos,
        event: Some(v1::Event {
            producer_id: producer.into(),
            seq,
            at_ms: 1,
            body: Some(online(producer)),
        }),
    }
}

/// A copy that exists in `dir` (an empty file, as a copy the hub snapshotted and then emptied would be): `Copy::open` makes no file of
/// its own, so these tests, which write the copy's state by hand without a snapshot, start from one.
fn copy_in(dir: &Path) -> Copy {
    std::fs::create_dir_all(dir).unwrap();
    drop(crate::store::SqliteStore::open(&dir.join(crate::standby_copy::COPY_FILE)).unwrap());
    Copy::open(dir, plain_rename()).unwrap()
}

/// Every message the copy must not take is refused and leaves it as it was: a gap, a repeat, a producer's number held at another
/// position; a table outside the export's list, a tail of a table that is not one, a whole table of one that is, columns that are not
/// this build's, another schema, a digest that does not match, a part of another table in the middle of one; a snapshot chunk out of
/// order, a SHA-256 that does not match.
#[test]
fn what_the_copy_must_not_take_is_refused() {
    let dir = Scratch::new("refuse");
    let mut copy = copy_in(&dir.0.join("c"));
    let events = |e: Vec<v1::PositionedEvent>| v1::ReplicaEvents {
        events: e,
        head_pos: 0,
    };
    assert_eq!(
        copy.events(&events(vec![event(1, "n1", 1), event(2, "n1", 2)]))
            .unwrap(),
        Ok(())
    );
    assert_eq!(
        copy.events(&events(vec![event(4, "n1", 4)])).unwrap(),
        Err(Problem::Events(ReplicaRefusal::NotNext {
            expected: 3,
            got: 4
        }))
    );
    assert_eq!(
        copy.events(&events(vec![event(2, "n1", 2)])).unwrap(),
        Err(Problem::Events(ReplicaRefusal::NotNext {
            expected: 3,
            got: 2
        }))
    );
    assert_eq!(
        copy.events(&events(vec![event(3, "n1", 1)])).unwrap(),
        Err(Problem::Events(ReplicaRefusal::Duplicate {
            producer: "n1".into(),
            seq: 1,
            held_at: 1
        }))
    );
    // One bad event refuses the whole frame.
    assert!(copy
        .events(&events(vec![event(3, "n2", 1), event(5, "n2", 2)]))
        .unwrap()
        .is_err());
    assert_eq!(copy.marks().unwrap().pos, 2);

    let schema = crate::store::REPLICA_SCHEMA;
    let cols = |c: &[&str]| c.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    let settings = cols(&["key", "value"]);
    let table =
        |name: &str, columns: Vec<String>, append: bool, digest: Vec<u8>| v1::ReplicaTable {
            schema_version: schema,
            feed_seq: 1,
            name: name.into(),
            digest,
            columns,
            rows: vec![],
            append,
            last: true,
            round_last: true,
        };
    let bad = |copy: &mut Copy, t| copy.table(t).unwrap().unwrap_err();
    assert_eq!(
        bad(
            &mut copy,
            table(
                "enrollment_codes",
                cols(&["code_hash", "expires_ms"]),
                false,
                vec![]
            )
        )
        .word(),
        "table_name"
    );
    assert_eq!(
        bad(&mut copy, table("events", cols(&["pos"]), false, vec![])).word(),
        "table_name"
    );
    assert_eq!(
        bad(&mut copy, table("settings", settings.clone(), true, vec![])).word(),
        "table_name"
    );
    let audit_cols = {
        let conn = copy.store_ref().unwrap().lock().unwrap();
        crate::replica::columns(&conn, "audit").unwrap()
    };
    assert_eq!(
        bad(&mut copy, table("audit", audit_cols, false, vec![])).word(),
        "table_name"
    );
    assert_eq!(
        bad(
            &mut copy,
            table("settings", cols(&["value", "key"]), false, vec![])
        )
        .word(),
        "columns"
    );
    assert_eq!(
        bad(
            &mut copy,
            v1::ReplicaTable {
                schema_version: schema + 1,
                ..table("settings", settings.clone(), false, vec![])
            }
        ),
        Problem::Schema {
            hub: schema + 1,
            ours: schema
        }
    );
    let row = |k: &str| v1::ReplicaRow {
        cells: vec![
            v1::ReplicaCell {
                value: Some(Value::Text(k.into())),
            },
            v1::ReplicaCell {
                value: Some(Value::Blob(vec![1])),
            },
        ],
    };
    let one = v1::ReplicaTable {
        rows: vec![row("a")],
        ..table("settings", settings.clone(), false, vec![9; 32])
    };
    assert_eq!(bad(&mut copy, one), Problem::Digest("settings".into()));
    let first = v1::ReplicaTable {
        rows: vec![row("a")],
        last: false,
        ..table("settings", settings.clone(), false, vec![])
    };
    assert_eq!(copy.table(first).unwrap(), Ok(false));
    let other = table("users", cols(&["x"]), false, vec![]);
    let other_cols = {
        let conn = copy.store_ref().unwrap().lock().unwrap();
        crate::replica::columns(&conn, "users").unwrap()
    };
    assert_eq!(
        bad(
            &mut copy,
            v1::ReplicaTable {
                columns: other_cols,
                ..other
            }
        ),
        Problem::Order("users".into())
    );

    // A snapshot chunk out of order, and one whose SHA-256 does not match.
    let w = v1::ReplicaWelcome {
        group_id: "0".repeat(32),
        snapshot: true,
        ..Default::default()
    };
    copy.welcome(&w).unwrap().unwrap();
    let chunk = |offset: u64, last: bool, sha256: Vec<u8>| v1::ReplicaSnapshotChunk {
        offset,
        bytes: b"abc".to_vec(),
        size: 6,
        last,
        sha256,
    };
    assert_eq!(
        copy.snapshot_chunk(&chunk(3, false, vec![]))
            .unwrap()
            .unwrap_err()
            .word(),
        "snapshot"
    );
    copy.welcome(&w).unwrap().unwrap();
    assert_eq!(
        copy.snapshot_chunk(&chunk(0, false, vec![])).unwrap(),
        Ok(false)
    );
    assert_eq!(
        copy.snapshot_chunk(&chunk(3, true, vec![0; 32]))
            .unwrap()
            .unwrap_err()
            .word(),
        "snapshot"
    );
    assert!(!dir
        .0
        .join("c")
        .join(crate::standby_copy::INCOMING_FILE)
        .exists());
    assert_eq!(copy.marks().unwrap().pos, 2, "the copy is as it was");
}

/// An outcome link whose row holds another outcome than `sent` and not the link's is refused (the copy diverged from the hub).
#[test]
fn an_outcome_link_its_row_does_not_take_is_refused() {
    let dir = Scratch::new("outcome");
    let mut copy = copy_in(&dir.0.join("c"));
    {
        let conn = copy.store_ref().unwrap().lock().unwrap();
        conn.execute(
            "INSERT INTO audit (id, at_ms, who, action, node, outcome) VALUES (1, 1, 'owner', 'x', 'n', 'node.offline')",
            [],
        )
        .unwrap();
    }
    let cols = {
        let conn = copy.store_ref().unwrap().lock().unwrap();
        crate::replica::columns(&conn, "audit_chain").unwrap()
    };
    let cell = |c: &str| -> v1::ReplicaCell {
        let v = match c {
            "seq" => Value::Integer(1),
            "audit_id" => Value::Integer(1),
            "kind" => Value::Text("outcome".into()),
            "late" => Value::Integer(0),
            "outcome" => Value::Text("ok".into()),
            "signer_verified" => Value::Integer(0),
            _ => Value::Blob(vec![0; 32]),
        };
        v1::ReplicaCell { value: Some(v) }
    };
    let t = v1::ReplicaTable {
        schema_version: crate::store::REPLICA_SCHEMA,
        feed_seq: 1,
        name: "audit_chain".into(),
        digest: vec![],
        rows: vec![v1::ReplicaRow {
            cells: cols.iter().map(|c| cell(c)).collect(),
        }],
        columns: cols,
        append: true,
        last: true,
        round_last: true,
    };
    assert_eq!(copy.table(t).unwrap(), Err(Problem::Outcome(1)));
    let links: i64 = copy
        .store_ref()
        .unwrap()
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM audit_chain", [], |r| r.get(0))
        .unwrap();
    assert_eq!(links, 0, "nothing of the frame was kept");
}

/// Makes `hub` (any hub, a copy of a real one too) serve machine `laptop` as a standby: an owner device, the machine enrolled, allowed.
fn allow_laptop(hub: &Hub) {
    let owner = crate::replica::tests::owner_device(hub.store(), "browser-measure");
    crate::replica::tests::enrol(hub.store(), "laptop", "s-1", 1);
    grant(hub, &owner, "laptop", true, crate::server::now_ms());
}

/// End to end, from an event stored on the hub to the standby having committed it (its acknowledgement), at blackview's peak rate
/// (30 a second for 10 s) and as fast as the hub stores them (5000 at once: the apply rate). Run by hand:
/// `cargo test --release -p agora-hub --lib standby_client::tests::standby_lag -- --ignored --nocapture`. With `AGORA_STANDBY_HEAD=1`
/// the hub offers `hub.replica.head.v1`, so the copy also writes its head durably after each events frame (t-3157: before vs after).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn standby_lag() {
    let dir = Scratch::new("standby-lag");
    let hub_dir = dir.0.join("hub");
    let copy_dir = dir.0.join("standby");
    std::fs::create_dir_all(&hub_dir).unwrap();
    std::fs::create_dir_all(&copy_dir).unwrap();
    let (hub, _) = hub_with_standby(&hub_dir);
    let hub = Arc::new(hub);
    let timing = ReplicaTiming {
        feed: Duration::from_secs(3600),
        ..ReplicaTiming::default()
    };
    let head = std::env::var("AGORA_STANDBY_HEAD").is_ok_and(|v| v == "1");
    let (mut conn, serving) = hub_end_offering(&hub, timing, head).await;
    let acks: Arc<std::sync::Mutex<Vec<(u64, std::time::Instant)>>> = Arc::default();
    let following = {
        let acks = Arc::clone(&acks);
        let mut copy = Copy::open(&copy_dir, plain_rename()).unwrap();
        tokio::spawn(async move {
            let mut note = move |a: &v1::ReplicaAck| {
                acks.lock()
                    .unwrap()
                    .push((a.pos, std::time::Instant::now()))
            };
            let _ = follow(&mut conn, &mut copy, standby_timing(), &mut note).await;
        })
    };
    let hub_db = hub_dir.join("hub.db");
    let copy_db = copy_dir.join(crate::standby_copy::COPY_FILE);
    until("caught up", || {
        copy_db.exists()
            && max(&copy_db, "SELECT MAX(pos) FROM events")
                == max(&hub_db, "SELECT MAX(pos) FROM events")
    })
    .await;
    for (label, count, every) in [
        ("30/s for 10 s", 300u64, Duration::from_millis(33)),
        ("5000 at once", 5000, Duration::ZERO),
    ] {
        let base = u64::try_from(max(&hub_db, "SELECT MAX(pos) FROM events")).unwrap();
        acks.lock().unwrap().clear();
        let sent: Arc<std::sync::Mutex<Vec<std::time::Instant>>> = Arc::default();
        let emitter = {
            let (hub, sent) = (Arc::clone(&hub), Arc::clone(&sent));
            std::thread::spawn(move || {
                for i in 0..count {
                    sent.lock().unwrap().push(std::time::Instant::now());
                    hub.emit_for_test(online(&format!("m{}", i % 100)), i)
                        .unwrap();
                    if !every.is_zero() {
                        std::thread::sleep(every);
                    }
                }
            })
        };
        let start = std::time::Instant::now();
        while !acks
            .lock()
            .unwrap()
            .last()
            .is_some_and(|(p, _)| *p >= base + count)
        {
            assert!(start.elapsed() < Duration::from_secs(120), "all committed");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let total = start.elapsed().as_secs_f64();
        emitter.join().unwrap();
        // Hub events are stored one by one in order, so the i-th sent is at position base + 1 + i.
        let acks = acks.lock().unwrap().clone();
        let sent = sent.lock().unwrap().clone();
        let mut lags: Vec<f64> = sent
            .iter()
            .enumerate()
            .map(|(i, at)| {
                let pos = base + 1 + i as u64;
                let done = acks
                    .iter()
                    .find(|(p, _)| *p >= pos)
                    .map(|(_, t)| *t)
                    .unwrap();
                done.duration_since(*at).as_secs_f64() * 1e3
            })
            .collect();
        lags.sort_by(f64::total_cmp);
        let q = |f: f64| lags[((lags.len() - 1) as f64 * f) as usize];
        println!(
            "STANDBY_LAG head {}, {label}: {count} events committed on the standby in {total:.2} s ({:.0}/s), lag median {:.1} ms, p99 {:.1} ms, max {:.1} ms",
            if head { "on" } else { "off" },
            count as f64 / total,
            q(0.5),
            q(0.99),
            q(1.0)
        );
    }
    serving.abort();
    let _ = following.await;
}

/// t-3157: what the head costs per events frame on this disk. The copy commits frames of 1 and of 50 events (`Copy::events`) without
/// the head, with it kept after each (`Copy::stream_head`: a file written and synced, `F_FULLFSYNC` on macOS, then renamed), and with
/// the rename made durable as `agora standby` makes it on Unix (`agora_platform::rename_replace_durable`: the folder synced too);
/// frames a second and the p50/p95/p99 time of one frame. Run by hand, under a scratch `TMPDIR` on the disk to measure:
/// `cargo test --release -p agora-hub --lib standby_client::tests::head_cost_per_frame -- --ignored --nocapture`.
#[test]
#[ignore]
fn head_cost_per_frame() {
    let dir = Scratch::new("head-cost");
    for size in [1u64, 50] {
        for (mode, head, durable) in [
            ("off", false, false),
            ("on", true, false),
            ("on, folder synced", true, true),
        ] {
            let copy_dir = dir.0.join(format!("c-{size}-{head}-{durable}"));
            std::fs::create_dir_all(&copy_dir).unwrap();
            drop(
                crate::store::SqliteStore::open(&copy_dir.join(crate::standby_copy::COPY_FILE))
                    .unwrap(),
            );
            // The folder's own sync after the rename, as on Unix; where a folder cannot be opened as a file, the rename alone.
            let replace: Box<crate::standby_copy::Replace> = if durable {
                Box::new(|from: &Path, to: &Path| {
                    std::fs::rename(from, to)?;
                    match to.parent().map(std::fs::File::open) {
                        Some(Ok(folder)) => folder.sync_all(),
                        _ => Ok(()),
                    }
                })
            } else {
                plain_rename()
            };
            let mut copy = Copy::open(&copy_dir, replace).unwrap();
            copy.set_head_on_stream(head);
            let frames = if size == 1 { 2000u64 } else { 400 };
            let mut times = Vec::with_capacity(usize::try_from(frames).unwrap());
            let start = std::time::Instant::now();
            for f in 0..frames {
                let events = (1..=size)
                    .map(|i| {
                        let pos = f * size + i;
                        event(pos, "n1", pos)
                    })
                    .collect();
                let frame = v1::ReplicaEvents {
                    events,
                    head_pos: (f + 1) * size,
                };
                let at = std::time::Instant::now();
                assert_eq!(copy.events(&frame).unwrap(), Ok(()));
                copy.stream_head(frame.head_pos).unwrap();
                times.push(at.elapsed().as_secs_f64() * 1e3);
            }
            let total = start.elapsed().as_secs_f64();
            times.sort_by(f64::total_cmp);
            let q = |p: f64| times[((times.len() - 1) as f64 * p) as usize];
            println!(
                "HEAD_COST {size} event(s) a frame, head {mode}: {frames} frames in {total:.2} s ({:.0} frames/s, {:.0} events/s), frame p50 {:.3} ms, p95 {:.3} ms, p99 {:.3} ms",
                frames as f64 / total,
                (frames * size) as f64 / total,
                q(0.5),
                q(0.95),
                q(0.99)
            );
        }
    }
}

/// A cold standby of a hub of a real size: the snapshot sent, checked and installed, and the copy's size against the hub's. Run by hand
/// on a copy (read only by SQLite's online backup, in a private folder): `AGORA_MEASURE_DB=<copy> cargo test --release -p agora-hub
/// --lib standby_client::tests::standby_of_a_real_hub -- --ignored --nocapture`. The copy given is changed (opened as a hub).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn standby_of_a_real_hub() {
    let src =
        std::path::PathBuf::from(std::env::var("AGORA_MEASURE_DB").expect("AGORA_MEASURE_DB"));
    let copy_dir = src.parent().unwrap().join("standby");
    let _ = std::fs::remove_dir_all(&copy_dir);
    std::fs::create_dir_all(&copy_dir).unwrap();
    let t = std::time::Instant::now();
    let hub = Arc::new(Hub::open(crate::store::SqliteStore::open(&src).unwrap()).unwrap());
    println!(
        "STANDBY_REAL hub opened in {:.2} s",
        t.elapsed().as_secs_f64()
    );
    allow_laptop(&hub);
    let (mut conn, serving) = hub_end(
        &hub,
        ReplicaTiming {
            feed: Duration::from_secs(3600),
            ..ReplicaTiming::default()
        },
    )
    .await;
    let copy_db = copy_dir.join(crate::standby_copy::COPY_FILE);
    let start = std::time::Instant::now();
    let following = {
        let mut copy = Copy::open(&copy_dir, plain_rename()).unwrap();
        tokio::spawn(async move {
            let _ = follow(&mut conn, &mut copy, standby_timing(), &mut |_| {}).await;
        })
    };
    let hub_max = max(&src, "SELECT MAX(pos) FROM events");
    let at = std::time::Instant::now();
    while !(copy_db.exists() && max(&copy_db, "SELECT MAX(pos) FROM events") >= hub_max) {
        assert!(at.elapsed() < Duration::from_secs(600));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let took = start.elapsed().as_secs_f64();
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let wal = |p: &Path| size(&std::path::PathBuf::from(format!("{}-wal", p.display())));
    println!(
        "STANDBY_REAL cold standby: snapshot made, sent, checked and installed in {took:.2} s; standby.db {:.1} MB (+{:.1} MB WAL), hub.db {:.1} MB (+{:.1} MB WAL)",
        size(&copy_db) as f64 / 1e6,
        wal(&copy_db) as f64 / 1e6,
        size(&src) as f64 / 1e6,
        wal(&src) as f64 / 1e6
    );
    serving.abort();
    let _ = following.await;
    let _ = std::fs::remove_dir_all(&copy_dir);
}

fn settings_table(
    copy: &Copy,
    rows: Vec<v1::ReplicaRow>,
    digest: Vec<u8>,
    last: bool,
) -> v1::ReplicaTable {
    let columns = {
        let conn = copy.store_ref().unwrap().lock().unwrap();
        crate::replica::columns(&conn, "settings").unwrap()
    };
    v1::ReplicaTable {
        schema_version: crate::store::REPLICA_SCHEMA,
        feed_seq: 1,
        name: "settings".into(),
        digest,
        columns,
        rows,
        append: false,
        last,
        round_last: last,
    }
}

fn setting(k: &str, v: &[u8]) -> v1::ReplicaRow {
    v1::ReplicaRow {
        cells: vec![
            v1::ReplicaCell {
                value: Some(Value::Text(k.into())),
            },
            v1::ReplicaCell {
                value: Some(Value::Blob(v.to_vec())),
            },
        ],
    }
}

/// A hub of another group, or of an older epoch than the copy's or this machine's node's, or one that names no group, does not feed
/// the copy; the copy is kept as it is (agent-113's review).
#[test]
fn only_a_hub_of_the_copys_group_and_epoch_feeds_it() {
    let dir = Scratch::new("group");
    let mut copy = copy_in(&dir.0.join("c"));
    let g = "a".repeat(32);
    let welcome = |group: &str, epoch: u64| v1::ReplicaWelcome {
        group_id: group.into(),
        epoch,
        ..Default::default()
    };
    assert_eq!(
        copy.welcome(&welcome("", 1)).unwrap(),
        Err(Problem::Group(String::new()))
    );
    // This machine's node follows group g at epoch 2: a cold copy takes no other.
    copy.expect(g.clone(), 2);
    assert_eq!(
        copy.welcome(&welcome(&"b".repeat(32), 2)).unwrap(),
        Err(Problem::Group("b".repeat(32)))
    );
    assert_eq!(
        copy.welcome(&welcome(&g, 1)).unwrap(),
        Err(Problem::Epoch { copy: 2, hub: 1 })
    );
    // A copy that holds nothing is bound to no group yet: only a snapshot (agent-113's review).
    assert_eq!(
        copy.welcome(&welcome(&g, 3)).unwrap(),
        Err(Problem::NeedsSnapshot)
    );
    let head = dir.0.join("c").join(crate::standby_copy::HEAD_FILE);
    assert!(!head.exists(), "a refused welcome records no head");
    let snapshot = v1::ReplicaWelcome {
        snapshot: true,
        ..welcome(&g, 3)
    };
    assert_eq!(copy.welcome(&snapshot).unwrap(), Ok(()));
    // The copy now holds group g (as its settings say) at epoch 3 (as a snapshot installed leaves it): nothing older, nothing of
    // another group.
    std::fs::write(
        dir.0.join("c").join(crate::standby_copy::POSITION_FILE),
        b"3 0\n",
    )
    .unwrap();
    copy.store_ref()
        .unwrap()
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)",
            rusqlite::params![crate::hub_record::GROUP_KEY, g.as_bytes()],
        )
        .unwrap();
    let mut copy = Copy::open(&dir.0.join("c"), plain_rename()).unwrap();
    assert_eq!(
        copy.welcome(&welcome(&g, 2)).unwrap(),
        Err(Problem::Epoch { copy: 3, hub: 2 })
    );
    assert_eq!(
        copy.welcome(&welcome(&"c".repeat(32), 9)).unwrap(),
        Err(Problem::Group("c".repeat(32)))
    );
    assert!(
        !Problem::Group(String::new()).diverged() && !Problem::Epoch { copy: 1, hub: 0 }.diverged()
    );
    assert!(Problem::Digest("x".into()).diverged());
    assert_eq!(copy.welcome(&welcome(&g, 3)).unwrap(), Ok(()));
    // An accepted welcome records the hub's head and when (`agora hub takeover --from-standby` reads it); deleting the copy removes it.
    let head_now = v1::ReplicaWelcome {
        last_pos: 77,
        ..welcome(&g, 4)
    };
    // A copy fenced off before (agent-113's review): a welcome at a newer epoch keeps the mark; one at the copy's own group and epoch
    // clears it.
    let fenced = dir.0.join("c").join(crate::standby_copy::FENCED_FILE);
    std::fs::write(&fenced, "hub.superseded 1\n").unwrap();
    assert_eq!(copy.welcome(&welcome(&g, 4)).unwrap(), Ok(()));
    assert!(fenced.exists(), "a newer epoch keeps the mark");
    // The copy follows epoch 4 now: a welcome at it is at the copy's own group and epoch.
    assert_eq!(copy.welcome(&head_now).unwrap(), Ok(()));
    assert!(!fenced.exists(), "the copy's own group and epoch clear it");
    let text = std::fs::read_to_string(&head).unwrap();
    let words: Vec<&str> = text.split_whitespace().collect();
    assert_eq!(words.len(), 2, "{text:?}");
    assert_eq!(words[0], "77");
    assert!(words[1].parse::<u64>().unwrap() > 0, "{text:?}");
    drop(copy);
    crate::standby_copy::delete_copy_only(&dir.0.join("c"));
    assert!(!head.exists(), "the head goes with the copy");
}

/// A table whose rows do not give the digest sent is never kept: the transaction rolls back and the table holds what it held.
#[test]
fn a_table_with_a_wrong_digest_leaves_the_copy_unchanged() {
    let dir = Scratch::new("digest-rollback");
    let mut copy = copy_in(&dir.0.join("c"));
    copy.store_ref()
        .unwrap()
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO settings (key, value) VALUES ('keep', X'01')",
            [],
        )
        .unwrap();
    let t = settings_table(&copy, vec![setting("bad", b"x")], vec![7; 32], true);
    assert_eq!(
        copy.table(t).unwrap(),
        Err(Problem::Digest("settings".into()))
    );
    let keys: Vec<String> = copy
        .store_ref()
        .unwrap()
        .lock()
        .unwrap()
        .prepare("SELECT key FROM settings")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(keys, vec!["keep".to_string()]);
}

/// A producer's numbering moves with its streamed events in the copy (one upsert per producer and batch), and a feed round never
/// lowers it: two rounds, the second with a lower number, leave the copy not diverged and the numbering at the highest (the drill: a copy
/// taken over with a numbering behind its events took a machine's resent numbers as new and failed on them).
#[test]
fn a_producers_numbering_follows_its_events_and_no_feed_round_lowers_it() {
    let dir = Scratch::new("producers");
    let mut copy = copy_in(&dir.0.join("c"));
    let last = |copy: &Copy, p: &str| -> Option<i64> {
        copy.store_ref()
            .unwrap()
            .lock()
            .unwrap()
            .query_row(
                "SELECT last_seq FROM producers WHERE producer = ?1",
                [p],
                |r| r.get(0),
            )
            .ok()
    };
    let events = |e: Vec<v1::PositionedEvent>| v1::ReplicaEvents {
        events: e,
        head_pos: 0,
    };
    assert_eq!(
        copy.events(&events(vec![
            event(1, "n1", 1),
            event(2, "n1", 2),
            event(3, "n2", 1),
            event(4, "n1", 3)
        ]))
        .unwrap(),
        Ok(())
    );
    assert_eq!((last(&copy, "n1"), last(&copy, "n2")), (Some(3), Some(1)));
    // The hub's producers table as it read it a round ago, and its digest (from a store holding just those rows).
    let round = |copy: &Copy, rows: &[(&str, i64)]| -> v1::ReplicaTable {
        let hub = Scratch::new(&format!(
            "producers-hub-{}",
            rows.len() + rows[0].1 as usize
        ));
        let store = crate::store::SqliteStore::open(&hub.0.join("hub.db")).unwrap();
        let conn = store.lock().unwrap();
        for (p, s) in rows {
            conn.execute(
                "INSERT INTO producers (producer, last_seq) VALUES (?1, ?2)",
                rusqlite::params![p, s],
            )
            .unwrap();
        }
        let f = crate::replica::read_table(&conn, "producers").unwrap();
        let columns = {
            let c = copy.store_ref().unwrap().lock().unwrap();
            crate::replica::columns(&c, "producers").unwrap()
        };
        assert_eq!(f.columns, columns);
        v1::ReplicaTable {
            schema_version: crate::store::REPLICA_SCHEMA,
            feed_seq: 1,
            name: "producers".into(),
            digest: f.digest,
            columns: f.columns,
            rows: f.rows,
            append: false,
            last: true,
            round_last: true,
        }
    };
    let t = round(&copy, &[("n1", 2), ("n2", 1)]);
    assert_eq!(copy.table(t).unwrap(), Ok(true), "not diverged");
    assert_eq!((last(&copy, "n1"), last(&copy, "n2")), (Some(3), Some(1)));
    let t = round(&copy, &[("n1", 1)]);
    assert_eq!(copy.table(t).unwrap(), Ok(true), "not diverged");
    assert_eq!(
        (last(&copy, "n1"), last(&copy, "n2")),
        (Some(3), Some(1)),
        "a lower round lowers nothing and drops nothing"
    );
    // F2400: a higher round raises the number only as far as the copy's own events (the hub read the table after the stream's last
    // look; the rest is on its way); the events raise it as they arrive.
    let t = round(&copy, &[("n1", 9), ("n2", 1)]);
    assert_eq!(copy.table(t).unwrap(), Ok(true));
    assert_eq!(
        last(&copy, "n1"),
        Some(3),
        "a higher one raises it only as far as the copy's events"
    );
    // Take over before the events for the next round are copied. The new hub asks for the first missing sequence.
    {
        use crate::session::{Ingest, NodeSession};
        let imported = dir.0.join("takeover.db");
        crate::store::copy_for_import(
            &dir.0.join("c").join(crate::standby_copy::COPY_FILE),
            &imported,
        )
        .unwrap();
        let active = crate::store::SqliteStore::open(&imported).unwrap();
        let support = Support {
            generations: vec![1],
            capabilities: Vec::new(),
            required: Vec::new(),
        };
        let mut resumed = NodeSession::new(&active, "n1", &support);
        resumed
            .hello(
                &v1::Hello {
                    role: v1::Role::Node as i32,
                    protocol_generations: vec![1],
                    ..Default::default()
                },
                0,
            )
            .unwrap();
        assert_eq!(resumed.resume(&v1::Resume::default()).unwrap().from_seq, 4);
        let payload = |pos, seq| event(pos, "n1", seq).event.unwrap().encode_to_vec();
        assert_eq!(
            resumed.event(&payload(4, 3)).unwrap(),
            Ingest::Duplicate { acked: 3 }
        );
        assert_eq!(
            resumed.event(&payload(5, 4)).unwrap(),
            Ingest::Applied { acked: 4, pos: 5 }
        );
    }
    assert_eq!(
        copy.events(&events((4..=9).map(|s| event(s + 1, "n1", s)).collect()))
            .unwrap(),
        Ok(())
    );
    assert_eq!(last(&copy, "n1"), Some(9), "the events raise it");
    // A producer the hub dropped, with no events in the copy, stays dropped (agent-113's review).
    copy.store_ref()
        .unwrap()
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO producers (producer, last_seq) VALUES ('gone', 5)",
            [],
        )
        .unwrap();
    let t = round(&copy, &[("n1", 9), ("n2", 1)]);
    assert_eq!(copy.table(t).unwrap(), Ok(true));
    assert_eq!(
        last(&copy, "gone"),
        None,
        "a dropped producer without events stays dropped"
    );
    assert_eq!((last(&copy, "n1"), last(&copy, "n2")), (Some(9), Some(1)));
}

/// Who started an agent is in the settings the feed carries, so a hub that opens on the copy still knows it (ADR-0088 Amendment A
/// point 7).
#[test]
fn a_hub_on_the_copy_knows_who_started_an_agent() {
    let dir = Scratch::new("starter-copy");
    let mut copy = copy_in(&dir.0.join("c"));
    let first =
        crate::hub::Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
    crate::users::Users::new(first.store())
        .add("eda", crate::users::Role::Member, 1)
        .unwrap();
    first.note_starter("n", "agent-1", &first.starter("eda").unwrap());
    let f = crate::replica::read_table(&first.store().lock().unwrap(), "settings").unwrap();
    let mut t = settings_table(&copy, f.rows, f.digest, true);
    t.columns = f.columns;
    assert_eq!(copy.table(t).unwrap(), Ok(true));
    drop(copy);
    let file = dir.0.join("c").join(crate::standby_copy::COPY_FILE);
    let second = crate::hub::Hub::open(crate::store::SqliteStore::open(&file).unwrap()).unwrap();
    assert_eq!(second.started_by("n", "agent-1").as_deref(), Some("eda"));
}

/// A round counts as applied (the acknowledgement's `feed_seq`) only once its last frame (`round_last`) is committed: not after its
/// first table while the others are on their way; at once for a round of one table; and after its tail when a tail ends it (agent-113's
/// review of t-947 4d-1: a security change must not complete with its row still on the way).
#[test]
fn a_round_counts_as_applied_only_once_its_last_frame_is_committed() {
    let dir = Scratch::new("round-last");
    let mut copy = copy_in(&dir.0.join("c"));
    let hub = Scratch::new("round-last-hub");
    let store = crate::store::SqliteStore::open(&hub.0.join("hub.db")).unwrap();
    crate::store::EventStore::set_setting(&store, "k", b"v").unwrap();
    store
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO producers (producer, last_seq) VALUES ('n1', 0)",
            [],
        )
        .unwrap();
    let whole = |name: &str, feed_seq: u64, round_last: bool| {
        let f = crate::replica::read_table(&store.lock().unwrap(), name).unwrap();
        v1::ReplicaTable {
            schema_version: crate::store::REPLICA_SCHEMA,
            feed_seq,
            name: name.into(),
            digest: f.digest,
            columns: f.columns,
            rows: f.rows,
            append: false,
            last: true,
            round_last,
        }
    };
    let applied = |copy: &Copy| copy.marks().unwrap().feed_seq;
    // Two tables in round 5: not applied after the first.
    assert_eq!(copy.table(whole("settings", 5, false)).unwrap(), Ok(true));
    assert_eq!(
        applied(&copy),
        0,
        "the round's last frame is still on its way"
    );
    assert_eq!(copy.table(whole("producers", 5, true)).unwrap(), Ok(true));
    assert_eq!(applied(&copy), 5);
    // A round of one table.
    assert_eq!(copy.table(whole("settings", 6, true)).unwrap(), Ok(true));
    assert_eq!(applied(&copy), 6);
    // A round ended by the audit trail's tails: applied only once the last of them is committed.
    let audit = crate::audit::Audit::new(&store);
    let id = audit
        .record(500, "owner", "NodeForget", "n3", "sent")
        .unwrap();
    audit.finish(id, "ok").unwrap();
    let tails = crate::replica::tails(&store.lock().unwrap(), 0, 0, 2000).unwrap();
    let tail = |t: crate::replica::FedTable, round_last: bool| v1::ReplicaTable {
        schema_version: crate::store::REPLICA_SCHEMA,
        feed_seq: 7,
        name: t.name,
        digest: Vec::new(),
        columns: t.columns,
        rows: t.rows,
        append: true,
        last: true,
        round_last,
    };
    assert_eq!(copy.table(whole("settings", 7, false)).unwrap(), Ok(true));
    assert_eq!(copy.table(tail(tails.audit, false)).unwrap(), Ok(true));
    assert_eq!(applied(&copy), 6, "the round's tail is still on its way");
    assert_eq!(copy.table(tail(tails.chain, true)).unwrap(), Ok(true));
    assert_eq!(applied(&copy), 7);

    // A standby that stops between a round's tails (agent-113's review): it committed the audit tail, not the chain tail. Opened again,
    // it says the audit rows it holds (from its own tables, `marks`, not the position file) and the round before; the hub's tails after
    // that are the links alone, which it applies without a repeated row, and then the round counts.
    let id = audit
        .record(700, "owner", "DeviceRevoke", "n4", "sent")
        .unwrap();
    audit.finish(id, "ok").unwrap();
    let held = copy.marks().unwrap();
    let tails =
        crate::replica::tails(&store.lock().unwrap(), held.audit_id, held.chain_seq, 2000).unwrap();
    let tail8 = |t: crate::replica::FedTable, round_last: bool| v1::ReplicaTable {
        feed_seq: 8,
        ..tail(t, round_last)
    };
    assert!(!tails.audit.rows.is_empty() && !tails.chain.rows.is_empty());
    assert_eq!(copy.table(tail8(tails.audit, false)).unwrap(), Ok(true));
    drop(copy);
    let mut copy = Copy::open(&dir.0.join("c"), plain_rename()).unwrap();
    let hello = copy.hello().unwrap();
    assert_eq!(hello.feed_seq, 7, "the round is not counted");
    assert!(
        hello.audit_after_id > held.audit_id,
        "the audit rows it committed are said"
    );
    assert_eq!(
        hello.chain_after_seq, held.chain_seq,
        "the links it did not commit are not"
    );
    let again = crate::replica::tails(
        &store.lock().unwrap(),
        hello.audit_after_id,
        hello.chain_after_seq,
        2000,
    )
    .unwrap();
    assert!(again.audit.rows.is_empty(), "no audit row comes twice");
    assert_eq!(copy.table(tail8(again.audit, false)).unwrap(), Ok(true));
    assert_eq!(copy.table(tail8(again.chain, true)).unwrap(), Ok(true));
    assert_eq!(applied(&copy), 8);
    let m = copy.marks().unwrap();
    let hub_max = |sql: &str| -> u64 {
        store
            .lock()
            .unwrap()
            .query_row(sql, [], |r| r.get::<_, i64>(0))
            .map(|v| v as u64)
            .unwrap()
    };
    assert_eq!(
        (m.audit_id, m.chain_seq),
        (
            hub_max("SELECT MAX(id) FROM audit"),
            hub_max("SELECT MAX(seq) FROM audit_chain")
        )
    );
}

/// What a hub can make the copy hold is bounded: a table's parts past the limit, a snapshot larger than allowed or than the free space
/// leaves room for, one that grows past its size or changes it; each refused, and nothing of it kept (agent-113's review).
#[test]
fn a_hub_cannot_make_the_copy_hold_without_bound() {
    let dir = Scratch::new("bounds");
    let mut copy = copy_in(&dir.0.join("c"));
    copy.set_limits(crate::standby_copy::Limits {
        pending_bytes: 1000,
        snapshot_bytes: 100,
        free_space: Some(Box::new(|_: &Path| Ok(50))),
    });
    let big = (0..20)
        .map(|i| setting(&format!("k{i}"), &[0; 64]))
        .collect::<Vec<_>>();
    assert_eq!(
        copy.table(settings_table(&copy, big, vec![], false))
            .unwrap(),
        Err(Problem::TooBig("settings".into()))
    );
    let snap = |c: &mut Copy| {
        c.welcome(&v1::ReplicaWelcome {
            group_id: "a".repeat(32),
            snapshot: true,
            ..Default::default()
        })
        .unwrap()
        .unwrap()
    };
    let incoming = dir.0.join("c").join(crate::standby_copy::INCOMING_FILE);
    let chunk = |offset: u64, bytes: &[u8], size: u64| v1::ReplicaSnapshotChunk {
        offset,
        bytes: bytes.to_vec(),
        size,
        last: false,
        sha256: vec![],
    };
    snap(&mut copy);
    assert_eq!(
        copy.snapshot_chunk(&chunk(0, b"x", 101)).unwrap(),
        Err(Problem::TooBig("snapshot".into()))
    );
    assert!(!incoming.exists());
    snap(&mut copy);
    // 60 bytes fit the limit, but not the 50 free less the margin.
    assert!(matches!(
        copy.snapshot_chunk(&chunk(0, b"x", 60)).unwrap(),
        Err(Problem::Space {
            needed: 60,
            free: 50
        })
    ));
    copy.set_limits(crate::standby_copy::Limits {
        pending_bytes: 1000,
        snapshot_bytes: 100,
        free_space: None,
    });
    snap(&mut copy);
    assert_eq!(
        copy.snapshot_chunk(&chunk(0, b"abc", 4)).unwrap(),
        Ok(false)
    );
    assert_eq!(
        copy.snapshot_chunk(&chunk(3, b"de", 4))
            .unwrap()
            .unwrap_err()
            .word(),
        "snapshot",
        "past its size"
    );
    snap(&mut copy);
    assert_eq!(copy.snapshot_chunk(&chunk(0, b"ab", 4)).unwrap(), Ok(false));
    assert_eq!(
        copy.snapshot_chunk(&chunk(2, b"cd", 9))
            .unwrap()
            .unwrap_err()
            .word(),
        "snapshot",
        "its size changed"
    );
    assert!(!incoming.exists());
}

/// The floor a withdrawal must reach is raised by every grant of this machine the copy applies, and is never lowered: not by a snapshot
/// of the same group without those grants, not by opening the copy again (agent-113's review: a hub could otherwise send such a
/// snapshot, then an old signed withdrawal, and have the copy deleted).
#[test]
fn the_grant_floor_survives_a_snapshot_without_the_grants() {
    use crate::standby_copy::grant_floor;
    let dir = Scratch::new("floor");
    let c = dir.0.join("c");
    let mut copy = copy_in(&c);
    copy.watch_grants("laptop").unwrap();
    let g = "a".repeat(32);
    let grant_event = |pos: u64, node: &str, serial: u64| v1::PositionedEvent {
        pos,
        event: Some(v1::Event {
            producer_id: "hub".into(),
            seq: pos,
            at_ms: pos,
            body: Some(Body::StandbyGrantChanged(v1::StandbyGrantChanged {
                grant: Some(v1::StandbyGrant {
                    group_id: g.clone(),
                    node_id: node.into(),
                    allowed: true,
                    serial,
                    ..Default::default()
                }),
            })),
        }),
    };
    let events = v1::ReplicaEvents {
        events: vec![grant_event(1, "laptop", 5), grant_event(2, "build", 9)],
        head_pos: 0,
    };
    assert_eq!(copy.events(&events).unwrap(), Ok(()));
    assert_eq!(grant_floor(&c, &g), 5, "this machine's grants only");
    assert_eq!(grant_floor(&c, "other"), 0);
    // A snapshot of the same group with no grant at all.
    let made = dir.0.join("made");
    std::fs::create_dir_all(&made).unwrap();
    let file = {
        let store = crate::store::SqliteStore::open(&made.join("hub.db")).unwrap();
        crate::store::EventStore::set_setting(&store, crate::hub_record::GROUP_KEY, g.as_bytes())
            .unwrap();
        let out = made.join("snapshot.db");
        store.backup_to(&out).unwrap();
        std::fs::read(&out).unwrap()
    };
    copy.welcome(&v1::ReplicaWelcome {
        group_id: g.clone(),
        epoch: 1,
        snapshot: true,
        ..Default::default()
    })
    .unwrap()
    .unwrap();
    let chunk = v1::ReplicaSnapshotChunk {
        offset: 0,
        bytes: file.clone(),
        size: file.len() as u64,
        last: true,
        sha256: <sha2::Sha256 as sha2::Digest>::digest(&file).to_vec(),
    };
    assert_eq!(copy.snapshot_chunk(&chunk).unwrap(), Ok(true));
    assert_eq!(copy.marks().unwrap().pos, 0, "the snapshot holds no event");
    assert_eq!(grant_floor(&c, &g), 5, "not lowered by the snapshot");
    drop(copy);
    let mut copy = Copy::open(&c, plain_rename()).unwrap();
    copy.watch_grants("laptop").unwrap();
    assert_eq!(
        grant_floor(&c, &g),
        5,
        "not lowered by opening the copy again"
    );
    // Deleting the copy (a withdrawal taken) leaves it too.
    drop(copy);
    crate::standby_copy::delete(&c);
    assert_eq!(grant_floor(&c, &g), 5, "not lowered by the deletion");
}

#[test]
fn a_snapshot_raises_the_grant_floor_for_watched_grants() {
    use crate::standby_copy::grant_floor;
    let dir = Scratch::new("floor-snapshot-raise");
    let g = "a".repeat(32);
    let made = dir.0.join("made");
    std::fs::create_dir_all(&made).unwrap();
    let file = {
        let store = crate::store::SqliteStore::open(&made.join("hub.db")).unwrap();
        crate::store::EventStore::set_setting(&store, crate::hub_record::GROUP_KEY, g.as_bytes())
            .unwrap();
        let ev = v1::Event {
            producer_id: "hub".into(),
            seq: 1,
            at_ms: 1,
            body: Some(Body::StandbyGrantChanged(v1::StandbyGrantChanged {
                grant: Some(v1::StandbyGrant {
                    group_id: g.clone(),
                    node_id: "laptop".into(),
                    allowed: true,
                    serial: 5,
                    ..Default::default()
                }),
            })),
        };
        crate::store::EventStore::append(&store, "hub", 1, 1, &ev.encode_to_vec()).unwrap();
        let out = made.join("snapshot.db");
        store.backup_to(&out).unwrap();
        std::fs::read(&out).unwrap()
    };
    let c = dir.0.join("cold");
    std::fs::create_dir_all(&c).unwrap();
    let mut copy = Copy::open(&c, plain_rename()).unwrap();
    copy.watch_grants("laptop").unwrap();
    assert_eq!(grant_floor(&c, &g), 0);
    copy.welcome(&v1::ReplicaWelcome {
        group_id: g.clone(),
        epoch: 1,
        snapshot: true,
        ..Default::default()
    })
    .unwrap()
    .unwrap();
    let chunk = v1::ReplicaSnapshotChunk {
        offset: 0,
        bytes: file.clone(),
        size: file.len() as u64,
        last: true,
        sha256: <sha2::Sha256 as sha2::Digest>::digest(&file).to_vec(),
    };
    assert_eq!(copy.snapshot_chunk(&chunk).unwrap(), Ok(true));
    assert_eq!(grant_floor(&c, &g), 5);
}

/// F517899: a standby goes on copying while the floor cannot be read, takes no withdrawal meanwhile, and raises the floor to what it
/// saw then once it can be read.
#[cfg(unix)]
#[test]
fn a_standby_goes_on_while_the_floor_cannot_be_read() {
    use crate::standby_copy::grant_floor;
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new("floor-owed");
    let c = dir.0.join("c");
    let mut copy = copy_in(&c);
    copy.watch_grants("laptop").unwrap();
    let g = "a".repeat(32);
    let grant = |pos: u64, serial: u64| v1::ReplicaEvents {
        events: vec![v1::PositionedEvent {
            pos,
            event: Some(v1::Event {
                producer_id: "hub".into(),
                seq: pos,
                at_ms: pos,
                body: Some(Body::StandbyGrantChanged(v1::StandbyGrantChanged {
                    grant: Some(v1::StandbyGrant {
                        group_id: g.clone(),
                        node_id: "laptop".into(),
                        allowed: true,
                        serial,
                        ..Default::default()
                    }),
                })),
            }),
        }],
        head_pos: 0,
    };
    assert_eq!(copy.events(&grant(1, 5)).unwrap(), Ok(()));
    let file = c.join(crate::standby_copy::SERIAL_FILE);
    let mode = |m| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    let applied = copy.events(&grant(2, 7));
    let meanwhile = grant_floor(&c, &g);
    mode(0o600);
    assert!(matches!(applied, Ok(Ok(()))));
    assert_eq!(meanwhile, u64::MAX);
    assert_eq!(copy.events(&v1::ReplicaEvents::default()).unwrap(), Ok(()));
    assert_eq!(grant_floor(&c, &g), 7);
}

/// F517899: a floor that cannot be read is not 0: an older grant does not lower it, and an older withdrawal is below it.
#[cfg(unix)]
#[test]
fn a_grant_floor_that_cannot_be_read_is_not_none() {
    use crate::standby_copy::{grant_floor, raise_grant_floor};
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new("floor-sealed");
    let g = "a".repeat(32);
    raise_grant_floor(&dir.0, &g, 5, &*plain_rename()).unwrap();
    let file = std::fs::read_dir(&dir.0)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mode = |m| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    let floor = grant_floor(&dir.0, &g);
    let raised = raise_grant_floor(&dir.0, &g, 3, &*plain_rename());
    mode(0o600);
    assert_eq!(grant_floor(&dir.0, &g), 5, "lowered");
    assert!(floor > 3, "{floor}");
    assert!(raised.is_err());
}

/// The hub's side of a conversation with a cold copy, driven by hand: the welcome, a snapshot's welcome, then for `ROUNDS` steps of
/// `STEP` either one non-final snapshot chunk a step (`busy`) or nothing, answering the standby's pings. Returns the longest time
/// between two frames that came from the standby (its replication hello counts as the first). The standby runs with `timing`.
async fn longest_quiet_from_standby(busy: bool, timing: Timing) -> Duration {
    const STEP: Duration = Duration::from_millis(20);
    const ROUNDS: u32 = 100;
    let dir = Scratch::new("heard-while-busy");
    let copy = copy_in(&dir.0.join("standby"));
    let (client, server) = tokio::io::duplex(4 << 20);
    let hub = tokio::spawn(async move {
        let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
        let _hello = conn.recv().await.unwrap().unwrap();
        conn.send(&frame(
            STREAM_CONTROL,
            kinds::WELCOME,
            v1::Welcome::default().encode_to_vec(),
        ))
        .await
        .unwrap();
        let replica_hello = conn.recv().await.unwrap().unwrap();
        assert_eq!(replica_hello.kind, kinds::REPLICA_HELLO);
        let welcome = v1::ReplicaWelcome {
            group_id: "0123456789abcdef0123456789abcdef".into(),
            epoch: 1,
            snapshot: true,
            ..Default::default()
        };
        conn.send(&frame(
            STREAM_EVENTS,
            kinds::REPLICA_WELCOME,
            welcome.encode_to_vec(),
        ))
        .await
        .unwrap();
        let mut last = tokio::time::Instant::now();
        let mut longest = Duration::ZERO;
        for i in 0..u64::from(ROUNDS) {
            if busy {
                let chunk = v1::ReplicaSnapshotChunk {
                    offset: i,
                    bytes: vec![0],
                    size: 1000,
                    last: false,
                    ..Default::default()
                };
                conn.send(&frame(
                    STREAM_EVENTS,
                    kinds::REPLICA_SNAPSHOT_CHUNK,
                    chunk.encode_to_vec(),
                ))
                .await
                .unwrap();
            }
            let until = tokio::time::Instant::now() + STEP;
            while let Ok(got) = tokio::time::timeout_at(until, conn.recv()).await {
                let Ok(Some(f)) = got else {
                    return longest.max(last.elapsed());
                };
                longest = longest.max(last.elapsed());
                last = tokio::time::Instant::now();
                if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PING) {
                    conn.send(&frame(STREAM_CONTROL, kinds::PONG, f.payload))
                        .await
                        .unwrap();
                }
            }
        }
        longest.max(last.elapsed())
    });
    let mut conn = agora_protocol::ws::connect(client, "ws://localhost/")
        .await
        .unwrap();
    let mut copy = copy;
    let standby = tokio::spawn(async move {
        let _ = follow(&mut conn, &mut copy, timing, &mut |_| {}).await;
    });
    let longest = hub.await.unwrap();
    standby.abort();
    drop(dir);
    longest
}

/// t-6179 F2620 (ADR-0086 Amendment E): the hub's lease counts a member only while its replication connection sent a frame within the
/// lease window (`LEASE_WINDOW_MS`, twice the standby's 30 s ping). A standby that receives a slow snapshot (here two seconds of chunks,
/// at a tenth of the real timing: a ping every 300 ms against a 600 ms window) is connected and alive, so it must still be heard
/// within every window, as it is when the hub is idle (its ping). On tokio's paused clock (t-6507): the times are the standby's and the
/// hand-driven hub's own, never a loaded machine's, which went past the window on blackview with the standby's ping on time.
#[tokio::test(start_paused = true)]
async fn a_standby_taking_a_long_snapshot_is_still_heard_within_the_lease_window() {
    let real = Timing::default();
    assert_eq!(
        Duration::from_millis(agora_core::auto_takeover::LEASE_WINDOW_MS),
        real.ping_every * 2,
        "the scale below keeps the real ratio of the lease window to the ping"
    );
    let timing = Timing {
        silence: Duration::from_millis(250),
        ping_every: Duration::from_millis(300),
    };
    let window = timing.ping_every * 2;
    let idle = longest_quiet_from_standby(false, timing).await;
    assert!(
        idle < window,
        "control: an idle hub hears the standby's ping within the lease window ({idle:?})"
    );
    let busy = longest_quiet_from_standby(true, timing).await;
    assert!(busy < window, "a standby busy with a snapshot went quiet for {busy:?}, past the lease window of {window:?}");
}

/// t-6793 (agent-224's condition): a standby states `hub.auto_takeover.v1` only in a program built with `--features test-seams`, and
/// there only when the drill asks; every other build, the release's included, never has it in its `Hello`, whatever it is asked.
#[test]
fn a_standby_states_automatic_takeover_only_in_a_drill_build_that_is_asked() {
    use agora_protocol::handshake::{
        HUB_AUTO_TAKEOVER_V1, HUB_REPLICA_HEAD_V1, HUB_REPLICA_MEMBERS_V1, HUB_REPLICA_V1,
    };
    let base = [HUB_REPLICA_V1, HUB_REPLICA_HEAD_V1, HUB_REPLICA_MEMBERS_V1].map(str::to_string);
    assert_eq!(hello_capabilities(None), base, "not asked");
    for other in ["0", "", "yes", "true"] {
        assert_eq!(hello_capabilities(Some(other)), base, "{other:?}");
    }
    let asked = hello_capabilities(Some("1"));
    if cfg!(feature = "test-seams") {
        assert_eq!(asked.last().map(String::as_str), Some(HUB_AUTO_TAKEOVER_V1));
        assert_eq!(asked[..3], base[..]);
    } else {
        assert_eq!(asked, base, "a default build never states it");
    }
}
