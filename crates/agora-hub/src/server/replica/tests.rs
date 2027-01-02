use super::*;
use crate::replica::tests::{enrol, grant, hub_with_standby, mark, step_down, Scratch};
use crate::replica::TableDigest;
use agora_protocol::v1::event::Body;
use sha2::{Digest, Sha256};
use std::path::Path;
use tokio::io::DuplexStream;

fn support() -> Support {
    Support {
        generations: vec![1],
        capabilities: vec![
            agora_protocol::handshake::HUB_REPLICA_V1.to_string(),
            agora_protocol::handshake::HUB_REPLICA_HEAD_V1.to_string(),
            agora_protocol::handshake::HUB_REPLICA_MEMBERS_V1.to_string(),
        ],
        required: vec![],
    }
}

fn quick() -> ReplicaTiming {
    ReplicaTiming {
        silence: Duration::from_secs(3),
        stall: Duration::from_secs(30),
        feed: Duration::from_millis(200),
        recheck: Duration::from_millis(100),
    }
}

/// A standby's end of the conversation: everything it received is kept, so the test can look for what must never be in it.
struct Standby {
    conn: Conn<DuplexStream>,
    serving: tokio::task::JoinHandle<Result<(), ServeError>>,
    seen: Vec<u8>,
}

async fn connect(hub: &Arc<Hub>, timing: ReplicaTiming) -> Standby {
    connect_as(hub, "laptop", "s-1", timing).await
}

/// A standby as the ones before ADR-0086 Amendment D: it offers no `hub.replica.head.v1`.
async fn connect_as(
    hub: &Arc<Hub>,
    node: &'static str,
    serial: &'static str,
    timing: ReplicaTiming,
) -> Standby {
    connect_offering(hub, node, serial, timing, false).await
}

/// A standby that offers `hub.replica.head.v1` when `head` (and the welcome agrees on it then).
async fn connect_offering(
    hub: &Arc<Hub>,
    node: &'static str,
    serial: &'static str,
    timing: ReplicaTiming,
    head: bool,
) -> Standby {
    connect_stating(hub, node, serial, timing, head, &[]).await
}

/// [`connect_offering`], its `Hello` also stating `more` (which this hub agrees on or not).
async fn connect_stating(
    hub: &Arc<Hub>,
    node: &'static str,
    serial: &'static str,
    timing: ReplicaTiming,
    head: bool,
    more: &[&str],
) -> Standby {
    connect_from(hub, (node, serial), timing, head, more, None).await
}

/// [`connect_stating`], from the address `from`.
async fn connect_from(
    hub: &Arc<Hub>,
    (node, serial): (&'static str, &'static str),
    timing: ReplicaTiming,
    head: bool,
    more: &[&str],
    from: Option<IpAddr>,
) -> Standby {
    let (client, server) = tokio::io::duplex(4 << 20);
    let hub = Arc::clone(hub);
    let serving = tokio::spawn(async move {
        let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
        let first = conn.recv().await.unwrap().unwrap();
        serve_replica(conn, first, &hub, &support(), node, serial, from, timing).await
    });
    let mut conn = agora_protocol::ws::connect(client, "ws://localhost/")
        .await
        .unwrap();
    let mut capabilities = vec![agora_protocol::handshake::HUB_REPLICA_V1.to_string()];
    if head {
        capabilities.push(agora_protocol::handshake::HUB_REPLICA_HEAD_V1.to_string());
    }
    capabilities.extend(more.iter().map(|c| c.to_string()));
    let hello = v1::Hello {
        role: v1::Role::Standby as i32,
        protocol_generations: vec![1],
        capabilities,
        ..Default::default()
    };
    conn.send(&frame(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    let f = tokio::time::timeout(Duration::from_secs(15), conn.recv())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(f.kind, kinds::WELCOME);
    let welcome = v1::Welcome::decode(f.payload.as_slice()).unwrap();
    assert!(welcome
        .capabilities
        .contains(&agora_protocol::handshake::HUB_REPLICA_V1.to_string()));
    assert_eq!(
        welcome
            .capabilities
            .contains(&agora_protocol::handshake::HUB_REPLICA_HEAD_V1.to_string()),
        head
    );
    Standby {
        conn,
        serving,
        seen: Vec::new(),
    }
}

impl Standby {
    async fn ask(&mut self, hello: v1::ReplicaHello) {
        self.conn
            .send(&frame(
                STREAM_EVENTS,
                kinds::REPLICA_HELLO,
                hello.encode_to_vec(),
            ))
            .await
            .unwrap();
    }

    async fn ack(&mut self, ack: v1::ReplicaAck) {
        self.conn
            .send(&frame(
                STREAM_EVENTS,
                kinds::REPLICA_ACK,
                ack.encode_to_vec(),
            ))
            .await
            .unwrap();
    }

    /// The next frame from the hub, or `None` once it closed the connection (within `within`).
    async fn next_within(&mut self, within: Duration) -> Option<Frame> {
        let f = tokio::time::timeout(within, self.conn.recv())
            .await
            .expect("the hub said nothing in time")
            .ok()
            .flatten()?;
        self.seen.extend_from_slice(&f.payload);
        Some(f)
    }

    /// The next frame, waited for long enough for a loaded machine (mac/agent-40 saw 3 s run out under a full suite).
    async fn next(&mut self) -> Option<Frame> {
        self.next_within(Duration::from_secs(15)).await
    }

    /// Frames until one of `kind` (others are kept in `seen` and returned).
    async fn until(&mut self, kind: u8) -> (Frame, Vec<Frame>) {
        let mut before = Vec::new();
        loop {
            let f = self.next().await.expect("open");
            if f.kind == kind {
                return (f, before);
            }
            before.push(f);
        }
    }

    /// The snapshot after a `ReplicaWelcome` with `snapshot`: the whole file, checked against its size and SHA-256, written to `dir`.
    async fn snapshot(&mut self, dir: &Path) -> PathBuf {
        let mut file = Vec::new();
        loop {
            let f = self.next().await.expect("a chunk");
            assert_eq!(
                (f.stream_id, f.kind),
                (STREAM_EVENTS, kinds::REPLICA_SNAPSHOT_CHUNK)
            );
            let c = v1::ReplicaSnapshotChunk::decode(f.payload.as_slice()).unwrap();
            assert_eq!(c.offset, file.len() as u64);
            file.extend_from_slice(&c.bytes);
            if c.last {
                assert_eq!(c.size, file.len() as u64);
                assert_eq!(c.sha256, Sha256::digest(&file).to_vec());
                break;
            }
        }
        let path = dir.join("standby.db");
        std::fs::write(&path, &file).unwrap();
        path
    }

    /// Leaves as a standby that went away does: the conversation ends by its own path and joins its producer (an aborted task would
    /// leave the producer running on).
    async fn end(self) {
        drop(self.conn);
        let _ = tokio::time::timeout(Duration::from_secs(10), self.serving).await;
    }

    fn holds(&self, needle: &[u8]) -> bool {
        self.seen.windows(needle.len()).any(|w| w == needle)
    }
}

fn welcome_of(f: &Frame) -> v1::ReplicaWelcome {
    assert_eq!(
        (f.stream_id, f.kind),
        (STREAM_EVENTS, kinds::REPLICA_WELCOME)
    );
    v1::ReplicaWelcome::decode(f.payload.as_slice()).unwrap()
}

fn cold() -> v1::ReplicaHello {
    v1::ReplicaHello {
        schema_version: crate::store::REPLICA_SCHEMA,
        ..Default::default()
    }
}

fn max_of(db: &Path, sql: &str) -> u64 {
    let conn = crate::store::open_reader(db).unwrap();
    let v: Option<i64> = conn.query_row(sql, [], |r| r.get(0)).unwrap();
    v.map_or(0, |v| u64::try_from(v).unwrap())
}

fn audit_rows(hub: &Hub) -> Vec<(String, String, String)> {
    crate::audit::Audit::new(hub.store())
        .list(0, None, 100)
        .unwrap()
        .into_iter()
        .map(|r| (r.action, r.node, r.outcome))
        .collect()
}

fn online(node: &str) -> Body {
    Body::NodeOnline(v1::NodeOnline {
        node_id: node.into(),
        hostname: node.into(),
        ..Default::default()
    })
}

/// t-3558: a standby that agreed is told where the hub sees the group's other machines, whole again when that changes: never its own
/// address, one nobody could ask, or a machine whose grant ended. One that did not agree is told nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_standby_is_told_where_the_other_machines_are() {
    let dir = Scratch::new("members");
    let (hub, owner) = hub_with_standby(&dir.0);
    for (node, serial) in [("vps", "s-2"), ("beside", "s-3")] {
        enrol(hub.store(), node, serial, 1);
        grant(&hub, &owner, node, true, 10);
    }
    let hub = Arc::new(hub);
    let agrees = [agora_protocol::handshake::HUB_REPLICA_MEMBERS_V1];
    let at = |ip: &str| Some(ip.parse::<IpAddr>().unwrap());
    let said = |f: Frame| {
        let m = v1::ReplicaMembers::decode(f.payload.as_slice()).unwrap();
        let of = |m: v1::ReplicaMember| (m.node_id, m.addresses.join(" "));
        m.members.into_iter().map(of).collect::<Vec<_>>()
    };
    let one = |node: &str, ip: &str| vec![(node.to_string(), ip.to_string())];

    let laptop = ("laptop", "s-1");
    let mut s = connect_from(&hub, laptop, quick(), true, &agrees, at("192.0.2.7")).await;
    s.ask(cold()).await;
    // The hub's own machine comes over loopback: no address for another machine.
    let beside = ("beside", "s-3");
    let mut b = connect_from(&hub, beside, quick(), true, &agrees, at("127.0.0.1")).await;
    b.ask(cold()).await;
    // In the hub's first minute nothing is told, though it knows one: the others may still be on their way back.
    let quiet = tokio::time::Instant::now() + quick().recheck * 8;
    while let Ok(f) = tokio::time::timeout_at(quiet, b.next()).await {
        assert_ne!(f.expect("open").kind, kinds::REPLICA_MEMBERS);
    }
    hub.replication().members_due_now();
    let (f, _) = b.until(kinds::REPLICA_MEMBERS).await;
    assert_eq!(said(f), one("laptop", "192.0.2.7"));
    // An IPv4 address of a dual-stack listener is that address.
    let vps = ("vps", "s-2");
    let from = at("::ffff:203.0.113.9");
    let mut v = connect_from(&hub, vps, quick(), true, &[], from).await;
    v.ask(cold()).await;
    let (f, before) = s.until(kinds::REPLICA_MEMBERS).await;
    assert_eq!(said(f), one("vps", "203.0.113.9"));
    assert!(before.iter().any(|f| f.kind == kinds::REPLICA_WELCOME));
    // It moved.
    v.end().await;
    let mut v = connect_from(&hub, vps, quick(), true, &[], at("203.0.113.10")).await;
    v.ask(cold()).await;
    let (f, _) = s.until(kinds::REPLICA_MEMBERS).await;
    assert_eq!(said(f), one("vps", "203.0.113.10"));
    // Its grant ended.
    grant(&hub, &owner, "vps", false, 20);
    let (f, _) = s.until(kinds::REPLICA_MEMBERS).await;
    assert!(said(f).is_empty());
    let (_, before) = v.until(kinds::REPLICA_REFUSED).await;
    assert!(before.iter().all(|f| f.kind != kinds::REPLICA_MEMBERS));
    for s in [s, b, v] {
        s.end().await;
    }
}

/// A cold standby gets a snapshot, then each new event, then a table that changed (whole, its digest what the standby computes over
/// the rows it got), then new audit rows and links by their tail; nothing from the hub's folder or its unexported tables ever crosses.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cold_standby_gets_a_snapshot_then_the_stream_the_tables_and_the_tails() {
    let dir = Scratch::new("cold");
    let (hub, _) = hub_with_standby(&dir.0);
    let markers = mark(&hub, &dir.0);
    let hub = Arc::new(hub);
    let mut s = connect(&hub, quick()).await;
    s.ask(cold()).await;
    let w = welcome_of(&s.next().await.unwrap());
    assert!(w.snapshot);
    assert_eq!(
        (w.group_id.as_str(), w.epoch),
        (hub.group_id().unwrap().as_str(), hub.hub_epoch())
    );
    let copy = s.snapshot(&dir.0).await;
    crate::store::verify(&copy).unwrap();
    let pos = max_of(&copy, "SELECT MAX(pos) FROM events");
    assert_eq!(pos, w.last_pos);
    let held = v1::ReplicaAck {
        pos,
        feed_seq: 0,
        audit_id: max_of(&copy, "SELECT MAX(id) FROM audit"),
        chain_seq: max_of(&copy, "SELECT MAX(seq) FROM audit_chain"),
    };
    s.ack(held).await;
    // Attached, the hub records its state as its own event (t-947 4d-4), which comes and is acknowledged as a standby would.
    let pos = keep_acking(&mut s, held, Duration::from_millis(1500))
        .await
        .pos;

    // A new event: it comes next, at the next position, with its producer, number and time as stored.
    hub.emit_for_test(online("build"), 77).unwrap();
    let (f, _) = s.until(kinds::REPLICA_EVENTS).await;
    let events = v1::ReplicaEvents::decode(f.payload.as_slice()).unwrap();
    assert_eq!(events.events.len(), 1);
    let e = &events.events[0];
    assert_eq!(e.pos, pos + 1);
    assert_eq!(e.event.as_ref().unwrap().at_ms, 77);

    // A changed table: whole, with a digest the standby can check.
    hub.store()
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO settings (key, value) VALUES ('test.replica', X'01')",
            [],
        )
        .unwrap();
    let table = loop {
        let (f, _) = s.until(kinds::REPLICA_TABLE).await;
        let t = v1::ReplicaTable::decode(f.payload.as_slice()).unwrap();
        if t.name == "settings" {
            break t;
        }
    };
    assert!(!table.append && table.last && table.feed_seq >= 1);
    let mut d = TableDigest::new("settings", &table.columns);
    for r in &table.rows {
        d.row(&r.cells);
    }
    assert_eq!(d.finish(), table.digest);
    assert!(s.holds(b"test.replica"));

    // New audit rows and their links: by their tail.
    let audit = crate::audit::Audit::new(hub.store());
    let id = audit
        .record(500, "owner", "x.replicated", "laptop", "sent")
        .unwrap();
    audit.finish(id, "ok").unwrap();
    let mut names = Vec::new();
    while names.len() < 2 {
        let (f, _) = s.until(kinds::REPLICA_TABLE).await;
        let t = v1::ReplicaTable::decode(f.payload.as_slice()).unwrap();
        if t.append {
            assert!(t.digest.is_empty());
            names.push(t.name);
        }
    }
    assert_eq!(names, vec!["audit".to_string(), "audit_chain".to_string()]);
    assert!(s.holds(b"x.replicated"));

    for needle in &markers.absent {
        assert!(
            !s.holds(needle),
            "{} crossed",
            String::from_utf8_lossy(needle)
        );
    }
    for needle in &markers.present {
        assert!(
            s.holds(needle),
            "{} did not cross",
            String::from_utf8_lossy(needle)
        );
    }
    s.end().await;
}

/// A standby that holds a copy of this group, under this epoch, continues from its position with no snapshot; one ahead of the log, of
/// another group or of an older epoch gets a snapshot; one of another schema is refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_continues_only_when_it_can() {
    let dir = Scratch::new("continue");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let group = hub.group_id().unwrap();
    let epoch = hub.hub_epoch();
    let at = max_of(&dir.0.join("hub.db"), "SELECT MAX(pos) FROM events");
    for n in ["a", "b", "c"] {
        hub.emit_for_test(online(n), 5).unwrap();
    }
    let mut s = connect(&hub, quick()).await;
    s.ask(v1::ReplicaHello {
        group_id: group.clone(),
        epoch,
        after_pos: at,
        ..cold()
    })
    .await;
    let w = welcome_of(&s.next().await.unwrap());
    assert!(!w.snapshot);
    assert_eq!(w.last_pos, at + 3);
    let mut got = Vec::new();
    while got.len() < 3 {
        let (f, _) = s.until(kinds::REPLICA_EVENTS).await;
        got.extend(
            v1::ReplicaEvents::decode(f.payload.as_slice())
                .unwrap()
                .events
                .into_iter()
                .map(|e| e.pos),
        );
    }
    assert_eq!(got, vec![at + 1, at + 2, at + 3]);
    s.end().await;

    for hello in [
        v1::ReplicaHello {
            group_id: group.clone(),
            epoch,
            after_pos: at + 99,
            ..cold()
        },
        v1::ReplicaHello {
            group_id: "f".repeat(32),
            epoch,
            after_pos: at,
            ..cold()
        },
        v1::ReplicaHello {
            group_id: group.clone(),
            epoch: epoch + 1,
            after_pos: at,
            ..cold()
        },
        v1::ReplicaHello {
            group_id: group.clone(),
            epoch,
            after_pos: at,
            audit_after_id: 1 << 40,
            ..cold()
        },
        v1::ReplicaHello {
            group_id: group.clone(),
            epoch,
            after_pos: at,
            chain_after_seq: 1 << 40,
            ..cold()
        },
    ] {
        let mut s = connect(&hub, quick()).await;
        s.ask(hello).await;
        assert!(welcome_of(&s.next().await.unwrap()).snapshot);
        s.end().await;
    }

    let mut s = connect(&hub, quick()).await;
    s.ask(v1::ReplicaHello {
        schema_version: 25,
        ..cold()
    })
    .await;
    let f = s.next().await.unwrap();
    assert_eq!(f.kind, kinds::REPLICA_REFUSED);
    let r = v1::ReplicaRefused::decode(f.payload.as_slice()).unwrap();
    assert_eq!(r.error.unwrap().code, "hub.standby_schema");
    assert!(s.next().await.is_none(), "the connection ends");
}

/// The events frames' heads, until one holds `pos`.
async fn heads_until(s: &mut Standby, pos: u64) -> Vec<(u64, u64)> {
    let mut got = Vec::new();
    loop {
        let (f, _) = s.until(kinds::REPLICA_EVENTS).await;
        let e = v1::ReplicaEvents::decode(f.payload.as_slice()).unwrap();
        let last = e.events.last().map_or(0, |e| e.pos);
        got.push((last, e.head_pos));
        if last >= pos {
            return got;
        }
    }
}

/// ADR-0086 Amendment D (f2401, F2403): with the head agreed on, the hub continues a copy only when the copy's last event is its own
/// event at that position, and each events frame carries the hub's head (at least the frame's last position). A standby that does not
/// offer it is continued as before and gets no head.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_proves_its_last_event_and_the_events_carry_the_head() {
    let dir = Scratch::new("head");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let group = hub.group_id().unwrap();
    let epoch = hub.hub_epoch();
    for n in ["a", "b", "c"] {
        hub.emit_for_test(online(n), 5).unwrap();
    }
    let db = dir.0.join("hub.db");
    let at = max_of(&db, "SELECT MAX(pos) FROM events") - 1;
    let hash_at = |pos: u64| {
        let reader = crate::store::open_reader(&db).unwrap();
        rep::last_event_hash(rep::event_at(&reader, pos).unwrap())
    };
    let hello = |last_event_hash: Vec<u8>| v1::ReplicaHello {
        group_id: group.clone(),
        epoch,
        after_pos: at,
        last_event_hash,
        ..cold()
    };

    // The copy's last event is the hub's own: continued, and the head comes with the events, the next write's too.
    let mut s = connect_offering(&hub, "laptop", "s-1", quick(), true).await;
    s.ask(hello(hash_at(at))).await;
    let w = welcome_of(&s.next().await.unwrap());
    assert!(!w.snapshot);
    assert_eq!(heads_until(&mut s, at + 1).await, vec![(at + 1, at + 1)]);
    hub.emit_for_test(online("d"), 5).unwrap();
    let heads = heads_until(&mut s, at + 2).await;
    assert!(
        heads
            .iter()
            .all(|(last, head)| head >= last && *head >= at + 2),
        "{heads:?}"
    );
    s.end().await;

    // Another event at that position (a restored hub's own, f2401), or no proof at all: a snapshot, never a continuation.
    for proof in [hash_at(at - 1), Vec::new(), vec![0; 32]] {
        let mut s = connect_offering(&hub, "laptop", "s-1", quick(), true).await;
        s.ask(hello(proof)).await;
        assert!(welcome_of(&s.next().await.unwrap()).snapshot);
        s.end().await;
    }

    // A standby before the amendment: no proof checked (it sends none), continued as before, no head in its frames.
    let mut s = connect_offering(&hub, "laptop", "s-1", quick(), false).await;
    s.ask(hello(Vec::new())).await;
    assert!(!welcome_of(&s.next().await.unwrap()).snapshot);
    let heads = heads_until(&mut s, at + 2).await;
    assert!(heads.iter().all(|(_, head)| *head == 0), "{heads:?}");
    s.end().await;
}

/// A grant that stops being in force mid-stream ends it within the recheck, not at the next feed round: withdrawn (with the signed
/// withdrawal), its signer removed, the machine revoked; each refusal is audited. A machine with no grant is refused at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_stream_ends_soon_after_the_grant_stops_being_in_force() {
    for case in [
        "withdrawn",
        "signer removed",
        "machine revoked",
        "never allowed",
    ] {
        let dir = Scratch::new("refused");
        let (hub, owner) = hub_with_standby(&dir.0);
        if case == "never allowed" {
            grant(&hub, &owner, "laptop", false, 15);
        }
        let hub = Arc::new(hub);
        let timing = ReplicaTiming {
            feed: Duration::from_secs(30),
            ..quick()
        };
        let mut s = connect(&hub, timing).await;
        s.ask(cold()).await;
        let first = s.next().await.unwrap();
        if case != "never allowed" {
            assert!(welcome_of(&first).snapshot, "{case}");
            s.snapshot(&dir.0).await;
            let at = std::time::Instant::now();
            match case {
                "withdrawn" => grant(&hub, &owner, "laptop", false, 20),
                "signer removed" => {
                    hub.store()
                        .lock()
                        .unwrap()
                        .execute(
                            "UPDATE user_devices SET revoked_ms = 50 WHERE device_id = 'browser-1'",
                            [],
                        )
                        .unwrap();
                }
                _ => {
                    hub.store()
                        .lock()
                        .unwrap()
                        .execute(
                            "UPDATE devices SET revoked_ms = 50 WHERE serial = 's-1'",
                            [],
                        )
                        .unwrap();
                }
            }
            let (f, _) = s.until(kinds::REPLICA_REFUSED).await;
            assert!(
                at.elapsed() < Duration::from_secs(2),
                "{case}: {:?}",
                at.elapsed()
            );
            let r = v1::ReplicaRefused::decode(f.payload.as_slice()).unwrap();
            let want = if case == "machine revoked" {
                "auth.device_revoked"
            } else {
                "hub.standby_not_allowed"
            };
            assert_eq!(r.error.unwrap().code, want, "{case}");
            assert_eq!(r.withdrawal.is_some(), case == "withdrawn", "{case}");
            if let Some(w) = r.withdrawal {
                assert!(!w.allowed && w.serial == 2);
            }
        } else {
            assert_eq!(first.kind, kinds::REPLICA_REFUSED);
            let r = v1::ReplicaRefused::decode(first.payload.as_slice()).unwrap();
            assert!(r.withdrawal.is_some_and(|w| !w.allowed));
        }
        assert!(s.next().await.is_none(), "{case}: the connection ends");
        let rows = audit_rows(&hub);
        assert!(
            rows.iter().any(|(a, n, o)| {
                let want = if case == "machine revoked" {
                    "auth.device_revoked"
                } else {
                    "hub.standby_not_allowed"
                };
                *a == format!("standby.refused[code={want}]") && n == "laptop" && o == want
            }),
            "{case}: {rows:?}"
        );
    }
}

/// A standby that acknowledges nothing while data waits for it is detached after the stall deadline, and audited; one that
/// acknowledges what it got stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_standby_that_stalls_is_detached_and_one_that_acknowledges_stays() {
    let dir = Scratch::new("stall");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let timing = ReplicaTiming {
        stall: Duration::from_millis(600),
        feed: Duration::from_secs(30),
        ..quick()
    };
    // Acknowledges: still served after more than twice the deadline.
    let mut s = connect(&hub, timing).await;
    s.ask(cold()).await;
    welcome_of(&s.next().await.unwrap());
    let copy = s.snapshot(&dir.0).await;
    let ack = v1::ReplicaAck {
        pos: max_of(&copy, "SELECT MAX(pos) FROM events"),
        feed_seq: 0,
        audit_id: max_of(&copy, "SELECT MAX(id) FROM audit"),
        chain_seq: max_of(&copy, "SELECT MAX(seq) FROM audit_chain"),
    };
    s.ack(ack).await;
    // It goes on acknowledging what it is sent (the hub's own record of its state among it).
    keep_acking(&mut s, ack, Duration::from_millis(1500)).await;
    s.conn
        .send(&frame(STREAM_CONTROL, kinds::PING, b"p".to_vec()))
        .await
        .unwrap();
    let (pong, _) = s.until(kinds::PONG).await;
    assert_eq!(pong.payload, b"p");
    assert!(!s.serving.is_finished());
    s.end().await;
    std::fs::remove_file(copy).unwrap();

    // Says nothing after the snapshot: detached.
    let mut s = connect(&hub, timing).await;
    s.ask(cold()).await;
    welcome_of(&s.next().await.unwrap());
    s.snapshot(&dir.0).await;
    let at = std::time::Instant::now();
    loop {
        if s.next_within(Duration::from_secs(3)).await.is_none() {
            break;
        }
    }
    assert!(
        at.elapsed() >= Duration::from_millis(500),
        "{:?}",
        at.elapsed()
    );
    assert!(s.serving.await.unwrap().is_ok());
    assert!(audit_rows(&hub)
        .iter()
        .any(|(a, n, _)| a == "standby.detached" && n == "laptop"));
}

/// Acknowledges for `within` what a standby commits, as one would: an events frame by its last position, a round's last frame by its
/// round (the rest of `held` kept). Returns what it acknowledged last (t-947 4d-4: the hub's own record of the standby's state is an event
/// that follows its attach).
async fn keep_acking(
    s: &mut Standby,
    mut held: v1::ReplicaAck,
    within: Duration,
) -> v1::ReplicaAck {
    let end = std::time::Instant::now() + within;
    loop {
        let left = end.saturating_duration_since(std::time::Instant::now());
        let Ok(Ok(Some(f))) = tokio::time::timeout(left, s.conn.recv()).await else {
            return held;
        };
        match (f.stream_id, f.kind) {
            (STREAM_EVENTS, kinds::REPLICA_EVENTS) => {
                let e = v1::ReplicaEvents::decode(f.payload.as_slice()).unwrap();
                held.pos = e.events.last().map_or(held.pos, |e| e.pos);
                s.ack(held).await;
            }
            (STREAM_EVENTS, kinds::REPLICA_TABLE) => {
                let t = v1::ReplicaTable::decode(f.payload.as_slice()).unwrap();
                if t.round_last {
                    held.feed_seq = t.feed_seq;
                    s.ack(held).await;
                }
            }
            _ => {}
        }
    }
}

/// Keep the test peer acknowledging until the requested flush is held, within the original five-second positive bound.
async fn keep_acking_flush(
    s: &mut Standby,
    replication: &Replication,
    generation: u64,
    mut held: v1::ReplicaAck,
) -> v1::ReplicaAck {
    let within = Duration::from_secs(5);
    tokio::time::timeout(within, async {
        let waiting = replication.wait(held.pos, generation, within);
        tokio::pin!(waiting);
        loop {
            tokio::select! {
                outcome = &mut waiting => {
                    assert_eq!(outcome, Waited::Replicated, "the requested flush was not held");
                    return held;
                }
                received = s.conn.recv() => {
                    let frame = received.expect("read standby frame").expect("standby stayed connected");
                    match (frame.stream_id, frame.kind) {
                        (STREAM_EVENTS, kinds::REPLICA_EVENTS) => {
                            let events = v1::ReplicaEvents::decode(frame.payload.as_slice()).unwrap();
                            held.pos = events.events.last().map_or(held.pos, |event| event.pos);
                            s.ack(held).await;
                        }
                        (STREAM_EVENTS, kinds::REPLICA_TABLE) => {
                            let table = v1::ReplicaTable::decode(frame.payload.as_slice()).unwrap();
                            if table.round_last {
                                held.feed_seq = table.feed_seq;
                                s.ack(held).await;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    })
    .await
    .expect("the test peer acknowledged the requested flush within five seconds")
}

/// An acknowledgement of everything the hub could have sent but events past `pos` (t-947 4d tests).
fn holding(pos: u64) -> v1::ReplicaAck {
    v1::ReplicaAck {
        pos,
        feed_seq: u64::MAX,
        audit_id: u64::MAX,
        chain_seq: u64::MAX,
    }
}

async fn eventually(what: &str, mut ok: impl FnMut() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(std::time::Instant::now() < end, "{what} did not happen");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// ADR-0086 step 4 (t-947 4d-1): a standby is attached once it acknowledged everything sent to it, and leaves the hub's replication
/// state when its conversation ends. A flush is held once a standby acknowledged its round: at once when nothing new was in it, only
/// after the standby's acknowledgement when an event was. Nothing waits without a standby.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_replication_state_follows_what_the_attached_standby_holds() {
    let dir = Scratch::new("held");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let r = hub.replication();
    assert_eq!(
        r.wait(0, 0, Duration::from_millis(100)).await,
        Waited::NoStandby
    );
    let mut s = connect(&hub, quick()).await;
    s.ask(cold()).await;
    welcome_of(&s.next().await.unwrap());
    let copy = s.snapshot(&dir.0).await;
    let pos0 = max_of(&copy, "SELECT MAX(pos) FROM events");
    assert!(!r.attached(), "not before it holds what was sent");
    s.ack(holding(pos0)).await;
    eventually("the standby attached", || r.attached()).await;
    assert_eq!(r.held_pos(), Some(pos0));
    // The hub records the standby's state as its own event at the conversation's next tick (t-947 4d-4). Waited for and acknowledged as
    // a standby would, so the rounds below hold only what the test adds (a loaded machine let that event into them).
    eventually("the standby's state recorded", || {
        hub.view().0.standby_following.get("laptop").map(|s| s.0)
            == Some(v1::StandbyFollowing::UpToDate as i32)
    })
    .await;
    let (f, _) = s.until(kinds::REPLICA_EVENTS).await;
    let events = v1::ReplicaEvents::decode(f.payload.as_slice()).unwrap();
    let pos0 = events.events.last().map_or(0, |e| e.pos);
    assert!(pos0 > max_of(&copy, "SELECT MAX(pos) FROM events"));
    s.ack(holding(pos0)).await;
    eventually("the state's event held", || r.held_pos() == Some(pos0)).await;
    // A flush with nothing new in its round: held as soon as the round is out.
    let g = r.flush();
    assert_eq!(
        r.wait(pos0, g, Duration::from_secs(5)).await,
        Waited::Replicated
    );
    // An event, then a flush: held only once the standby acknowledges it.
    hub.emit_for_test(online("build"), 77).unwrap();
    let p1 = pos0 + 1;
    let g = r.flush();
    assert_eq!(
        r.wait(p1, g, Duration::from_millis(500)).await,
        Waited::TimedOut
    );
    let (f, _) = s.until(kinds::REPLICA_EVENTS).await;
    let events = v1::ReplicaEvents::decode(f.payload.as_slice()).unwrap();
    assert_eq!(events.events.last().map(|e| e.pos), Some(p1));
    s.ack(holding(p1)).await;
    assert_eq!(
        r.wait(p1, g, Duration::from_secs(5)).await,
        Waited::Replicated
    );
    assert_eq!(r.held_pos(), Some(p1));
    s.end().await;
    eventually("the standby gone from the state", || !r.attached()).await;
    assert_eq!(
        r.wait(p1, g, Duration::from_millis(100)).await,
        Waited::NoStandby
    );
    std::fs::remove_file(copy).unwrap();
}

/// A feed round marks its last frame (`round_last`), whether a table or a tail ends it, and a flush is held only once the standby
/// acknowledged that round: an acknowledgement of the round before (its first table applied, the rest on the way) does not do (agent-113's
/// review of t-947 4d-1). A round with nothing in it is held on the position alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_flush_is_held_only_once_its_whole_round_is_acknowledged() {
    let dir = Scratch::new("round-last");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let r = hub.replication();
    let timing = ReplicaTiming {
        feed: Duration::from_secs(60),
        ..quick()
    };
    let mut s = connect(&hub, timing).await;
    s.ask(cold()).await;
    welcome_of(&s.next().await.unwrap());
    let copy = s.snapshot(&dir.0).await;
    let pos = max_of(&copy, "SELECT MAX(pos) FROM events");
    let mut held = v1::ReplicaAck {
        pos,
        feed_seq: 0,
        audit_id: u64::MAX,
        chain_seq: u64::MAX,
    };
    s.ack(held).await;
    eventually("the standby attached", || r.attached()).await;
    held = keep_acking(&mut s, held, Duration::from_millis(1500)).await;
    let generation = r.flush();
    held = keep_acking_flush(&mut s, r, generation, held).await;

    async fn round(s: &mut Standby, held: &mut v1::ReplicaAck) -> (Vec<v1::ReplicaTable>, u64) {
        let mut frames = Vec::new();
        loop {
            let (frame, before) = s.until(kinds::REPLICA_TABLE).await;
            // These events precede this round's table frame. Confirm their position, but keep the previously confirmed feed_seq:
            // the new round must still fail the caller's negative check until its final table frame is acknowledged explicitly.
            for event_frame in before {
                if event_frame.stream_id == STREAM_EVENTS
                    && event_frame.kind == kinds::REPLICA_EVENTS
                {
                    let events = v1::ReplicaEvents::decode(event_frame.payload.as_slice()).unwrap();
                    held.pos = events.events.last().map_or(held.pos, |event| event.pos);
                    s.ack(*held).await;
                }
            }
            let table = v1::ReplicaTable::decode(frame.payload.as_slice()).unwrap();
            let done = table.round_last;
            frames.push(table);
            if done {
                let sequence = frames[0].feed_seq;
                assert!(frames.iter().all(|table| table.feed_seq == sequence));
                return (frames, sequence);
            }
        }
    }
    let change = |sql: &str| hub.store().lock().unwrap().execute(sql, []).unwrap();
    change("INSERT INTO settings (key, value) VALUES ('round.a', X'01')");
    change(
        "INSERT INTO users (id, name, role, created_ms) VALUES ('u-round', 'round', 'member', 1)",
    );
    let generation = r.flush();
    let (frames, sequence) = round(&mut s, &mut held).await;
    assert!(frames.len() >= 2, "{}", frames.len());
    assert!(frames[..frames.len() - 1]
        .iter()
        .all(|table| !table.round_last));
    let names: Vec<_> = frames.iter().map(|table| table.name.as_str()).collect();
    assert!(
        names.contains(&"settings") && names.contains(&"users"),
        "{names:?}"
    );
    s.ack(v1::ReplicaAck {
        feed_seq: sequence - 1,
        ..held
    })
    .await;
    assert_eq!(
        r.wait(held.pos, generation, Duration::from_millis(500))
            .await,
        Waited::TimedOut,
        "the round before does not hold it"
    );
    held.feed_seq = sequence;
    s.ack(held).await;
    held = keep_acking_flush(&mut s, r, generation, held).await;

    // A real hub event can arrive between rounds while a following-state announcement runs in the background. Make that case
    // deterministic here: the event is received before the audit round, and its position must not be discarded by the test peer.
    let before_event = held.pos;
    hub.emit_for_test(online("late-round-event"), 79).unwrap();
    change("INSERT INTO settings (key, value) VALUES ('round.b', X'02')");
    let audit = crate::audit::Audit::new(hub.store());
    let id = audit
        .record(600, "owner", "NodeForget", "n3", "sent")
        .unwrap();
    audit.finish(id, "ok").unwrap();
    let generation = r.flush();
    let (frames, sequence) = round(&mut s, &mut held).await;
    assert!(
        held.pos > before_event,
        "the event between rounds was acknowledged"
    );
    let last = frames.last().unwrap();
    assert!(last.append && last.name == "audit_chain", "{}", last.name);
    assert!(frames[..frames.len() - 1]
        .iter()
        .all(|table| !table.round_last));
    s.ack(v1::ReplicaAck {
        feed_seq: sequence - 1,
        ..held
    })
    .await;
    assert_eq!(
        r.wait(held.pos, generation, Duration::from_millis(500))
            .await,
        Waited::TimedOut
    );
    held.feed_seq = sequence;
    s.ack(held).await;
    keep_acking_flush(&mut s, r, generation, held).await;
    s.end().await;
    std::fs::remove_file(copy).unwrap();
}

/// A standby detached for a stall leaves the replication state, and a wait for it ends rather than running to its deadline.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stalled_standby_leaves_the_replication_state() {
    let dir = Scratch::new("held-stall");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let r = hub.replication();
    let timing = ReplicaTiming {
        stall: Duration::from_millis(600),
        ..quick()
    };
    let mut s = connect(&hub, timing).await;
    s.ask(cold()).await;
    welcome_of(&s.next().await.unwrap());
    let copy = s.snapshot(&dir.0).await;
    let pos0 = max_of(&copy, "SELECT MAX(pos) FROM events");
    s.ack(holding(pos0)).await;
    eventually("the standby attached", || r.attached()).await;
    // An event it never acknowledges: detached after the stall, and the wait for it ends then.
    hub.emit_for_test(online("build"), 78).unwrap();
    let g = r.flush();
    let at = std::time::Instant::now();
    let waited = r.wait(pos0 + 1, g, Duration::from_secs(10)).await;
    assert_eq!(waited, Waited::NoStandby, "{:?}", at.elapsed());
    assert!(at.elapsed() < Duration::from_secs(5), "{:?}", at.elapsed());
    assert!(!r.attached());
    while s.next_within(Duration::from_secs(3)).await.is_some() {}
    std::fs::remove_file(copy).unwrap();
}

fn ok_answer(id: &str) -> v1::CommandResponse {
    v1::CommandResponse {
        request_id: id.into(),
        result: Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::Empty(v1::Empty {})),
        })),
    }
}

fn not_replicated(hub: &Hub, action: &str) -> usize {
    let want = format!("standby.not_replicated[action={action}]");
    audit_rows(hub)
        .iter()
        .filter(|(a, _, _)| *a == want)
        .count()
}

/// ADR-0086 section 2 (t-947 4d-3): a security change's `Ok` goes at once without a standby, and a refusal always does; with one
/// attached it goes once the standby holds the change's position and the flush asked after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_security_answer_goes_once_the_standby_holds_the_change() {
    let dir = Scratch::new("after-standby");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    assert!(matches!(
        after_standby(&hub, "NodeForget", ok_answer("a")),
        Answer::Now(_)
    ));
    hub.replication()
        .hold_for_test("laptop", Some(Held { pos: 0, flushed: 0 }));
    let refused = crate::server::settings::error_response(
        "b",
        &Error::new(ErrorCode::AuthForbidden).with("action", "node.forget"),
    );
    assert!(matches!(
        after_standby(&hub, "NodeForget", refused),
        Answer::Now(_)
    ));
    let Answer::Later(mut rx) = after_standby(&hub, "NodeForget", ok_answer("c")) else {
        panic!("a standby is attached")
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(rx.try_recv().is_err(), "not before the standby holds it");
    hub.replication().hold_for_test(
        "laptop",
        Some(Held {
            pos: u64::MAX >> 1,
            flushed: u64::MAX,
        }),
    );
    let r = tokio::time::timeout(Duration::from_secs(2), rx)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.request_id, "c");
    assert_eq!(not_replicated(&hub, "NodeForget"), 0);
}

/// A standby that never holds the change: the answer goes after the 2 s anyway, and the audit says so once an hour per action, not
/// once per command. A client gone while it waits leaves nothing behind: the wait ends at its deadline without a panic.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_security_answer_goes_after_two_seconds_without_the_standby_audited_once() {
    let dir = Scratch::new("after-timeout");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    hub.replication()
        .hold_for_test("laptop", Some(Held { pos: 0, flushed: 0 }));
    let at = std::time::Instant::now();
    let (Answer::Later(a), Answer::Later(b)) = (
        after_standby(&hub, "DeviceRevoke", ok_answer("a")),
        after_standby(&hub, "DeviceRevoke", ok_answer("b")),
    ) else {
        panic!("a standby is attached")
    };
    let (a, b) = tokio::join!(a, b);
    assert_eq!(
        (a.unwrap().request_id, b.unwrap().request_id),
        ("a".to_string(), "b".to_string())
    );
    let took = at.elapsed();
    assert!(
        took >= Duration::from_millis(1900) && took < Duration::from_secs(4),
        "{took:?}"
    );
    eventually("the audit row", || {
        not_replicated(&hub, "DeviceRevoke") == 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        not_replicated(&hub, "DeviceRevoke"),
        1,
        "once, for two commands"
    );
    // The client went away while it waited.
    let Answer::Later(c) = after_standby(&hub, "ApprovalResolve", ok_answer("c")) else {
        panic!("a standby is attached")
    };
    drop(c);
    eventually("the wait running to its end", || {
        not_replicated(&hub, "ApprovalResolve") == 1
    })
    .await;
}

fn person(role: crate::users::Role, projects: Option<&[&str]>) -> crate::users::Access {
    crate::users::Access {
        role,
        user: "p".into(),
        projects: projects.map(|p| p.iter().map(|s| s.to_string()).collect()),
        session: String::new(),
        session_key: None,
    }
}

fn flush(id: &str, action: v1::StandbyFlushAction, target_node: &str) -> v1::CommandRequest {
    v1::CommandRequest {
        request_id: id.into(),
        target_node: target_node.into(),
        command: Some(v1::command_request::Command::StandbyFlush(
            v1::StandbyFlush {
                action: action as i32,
            },
        )),
        ..Default::default()
    }
}

fn flush_outcome(r: &v1::CommandResponse) -> Result<v1::StandbyFlushOutcome, String> {
    match &r.result {
        Some(v1::command_response::Result::Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::StandbyFlushResult(f)),
        })) => Ok(f.outcome()),
        Some(v1::command_response::Result::Err(e)) => Err(e.code.clone()),
        other => panic!("{other:?}"),
    }
}

async fn flushed(answer: Option<Answer>) -> v1::CommandResponse {
    match answer.expect("a flush") {
        Answer::Now(r) => *r,
        Answer::Later(rx) => tokio::time::timeout(Duration::from_secs(4), rx)
            .await
            .unwrap()
            .unwrap(),
    }
}

/// ADR-0086 Amendment C: the hub CLI's flush is the owner of the whole hub's, for one of the six writers by enum only, aimed at no
/// machine; it says whether a standby holds the write, none is attached, or none held it in time (audited once an hour per action).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_cli_writers_flush_says_whether_a_standby_holds_the_write() {
    use crate::server::commands::standby_flush;
    use crate::users::Role;
    use v1::{StandbyFlushAction as A, StandbyFlushOutcome as O};
    let dir = Scratch::new("cli-flush");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let owner = person(Role::Owner, None);
    // Not a flush: not this handler's.
    let other = v1::CommandRequest {
        command: Some(v1::command_request::Command::StandbyGrantDraft(
            v1::StandbyGrantDraft::default(),
        )),
        ..Default::default()
    };
    assert!(standby_flush(&hub, &owner, &other).is_none());
    // Refused: a member, a viewer, a scoped owner; a machine named; an action that is not one of the six.
    for who in [
        person(Role::Member, None),
        person(Role::Viewer, None),
        person(Role::Owner, Some(&["laptop/p"])),
    ] {
        for target in ["", "laptop"] {
            let r = flushed(standby_flush(&hub, &who, &flush("x", A::UserAdd, target))).await;
            assert_eq!(
                flush_outcome(&r),
                Err("auth.forbidden".into()),
                "{who:?} {target}"
            );
        }
    }
    let r = flushed(standby_flush(
        &hub,
        &owner,
        &flush("x", A::UserAdd, "laptop"),
    ))
    .await;
    assert_eq!(flush_outcome(&r), Err("protocol.invalid_message".into()));
    let mut unknown = flush("x", A::Unspecified, "");
    for action in [0, 7, -1] {
        if let Some(v1::command_request::Command::StandbyFlush(f)) = &mut unknown.command {
            f.action = action;
        }
        let r = flushed(standby_flush(&hub, &owner, &unknown)).await;
        assert_eq!(
            flush_outcome(&r),
            Err("protocol.invalid_message".into()),
            "{action}"
        );
    }
    // No standby attached: nothing to wait for, answered at once.
    let r = flushed(standby_flush(&hub, &owner, &flush("a", A::UserAdd, ""))).await;
    assert_eq!(
        (r.request_id.as_str(), flush_outcome(&r)),
        ("a", Ok(O::NoStandby))
    );
    // One that holds it.
    hub.replication()
        .hold_for_test("laptop", Some(Held { pos: 0, flushed: 0 }));
    let Some(Answer::Later(mut rx)) = standby_flush(&hub, &owner, &flush("b", A::UserRole, ""))
    else {
        panic!("a standby is attached")
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(rx.try_recv().is_err(), "not before the standby holds it");
    hub.replication().hold_for_test(
        "laptop",
        Some(Held {
            pos: u64::MAX >> 1,
            flushed: u64::MAX,
        }),
    );
    let r = flushed(Some(Answer::Later(rx))).await;
    assert_eq!(
        (r.request_id.as_str(), flush_outcome(&r)),
        ("b", Ok(O::Replicated))
    );
    // One that never does: after the 2 s, audited once for two flushes of the same action.
    hub.replication()
        .hold_for_test("laptop", Some(Held { pos: 0, flushed: 0 }));
    let at = std::time::Instant::now();
    let (c, d) = tokio::join!(
        flushed(standby_flush(
            &hub,
            &owner,
            &flush("c", A::DeviceForget, "")
        )),
        flushed(standby_flush(
            &hub,
            &owner,
            &flush("d", A::DeviceForget, "")
        )),
    );
    assert_eq!(flush_outcome(&c), Ok(O::NotReplicated));
    assert_eq!(flush_outcome(&d), Ok(O::NotReplicated));
    assert!(
        at.elapsed() >= Duration::from_millis(1900),
        "{:?}",
        at.elapsed()
    );
    eventually("the audit row", || {
        not_replicated(&hub, "cli.device_forget") == 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        not_replicated(&hub, "cli.device_forget"),
        1,
        "once, for two flushes"
    );
    assert_eq!(not_replicated(&hub, "cli.user_role"), 0);
    assert_eq!(not_replicated(&hub, "cli.user_add"), 0);
}

/// Every action names its own audit row, and none is text from the client.
#[test]
fn each_flush_action_has_its_own_audit_name() {
    use crate::server::commands::flush_action;
    use v1::StandbyFlushAction as A;
    let names: Vec<_> = [
        A::UserAdd,
        A::UserRole,
        A::UserRemove,
        A::UserGrant,
        A::UserRevoke,
        A::DeviceForget,
    ]
    .into_iter()
    .map(|a| flush_action(a as i32).expect("a writer"))
    .collect();
    assert_eq!(
        names,
        [
            "cli.user_add",
            "cli.user_role",
            "cli.user_remove",
            "cli.user_grant",
            "cli.user_revoke",
            "cli.device_forget"
        ]
    );
    assert_eq!(flush_action(A::Unspecified as i32), None);
    assert_eq!(flush_action(99), None);
}

/// With a real standby conversation: the answer to a change that stored an event waits for the standby's acknowledgement of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_security_answer_waits_for_the_live_standbys_acknowledgement() {
    let dir = Scratch::new("after-live");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let mut s = connect(&hub, quick()).await;
    s.ask(cold()).await;
    welcome_of(&s.next().await.unwrap());
    let copy = s.snapshot(&dir.0).await;
    let pos0 = max_of(&copy, "SELECT MAX(pos) FROM events");
    s.ack(holding(pos0)).await;
    eventually("the standby attached", || hub.replication().attached()).await;
    hub.emit_for_test(online("build"), 90).unwrap();
    let Answer::Later(mut rx) = after_standby(&hub, "StandbyGrantSet", ok_answer("g")) else {
        panic!("a standby is attached")
    };
    let (f, _) = s.until(kinds::REPLICA_EVENTS).await;
    let events = v1::ReplicaEvents::decode(f.payload.as_slice()).unwrap();
    let p1 = events.events.last().unwrap().pos;
    assert!(
        rx.try_recv().is_err(),
        "not before the standby acknowledged"
    );
    s.ack(holding(p1)).await;
    let r = tokio::time::timeout(Duration::from_secs(3), rx)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.request_id, "g");
    s.end().await;
    std::fs::remove_file(copy).unwrap();
}

/// What waiting for a standby adds to a security change's answer (an approval decision's, too), with a real standby following over an
/// in-memory connection and committing each frame. Printed; run by hand:
/// `cargo test --release -p agora-hub --lib completion_wait_cost -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn completion_wait_cost() {
    let dir = Scratch::new("completion-cost");
    let hub_dir = dir.0.join("hub");
    let copy_dir = dir.0.join("standby");
    std::fs::create_dir_all(&hub_dir).unwrap();
    std::fs::create_dir_all(&copy_dir).unwrap();
    let (hub, _) = hub_with_standby(&hub_dir);
    let hub = Arc::new(hub);
    let (client, server) = tokio::io::duplex(4 << 20);
    let serving = {
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let first = conn.recv().await.unwrap().unwrap();
            let _ = serve_replica(
                conn,
                first,
                &hub,
                &support(),
                "laptop",
                "s-1",
                None,
                ReplicaTiming::default(),
            )
            .await;
        })
    };
    let mut conn = agora_protocol::ws::connect(client, "ws://localhost/")
        .await
        .unwrap();
    let mut copy = crate::standby_copy::Copy::open(
        &copy_dir,
        Box::new(|from: &Path, to: &Path| std::fs::rename(from, to)),
    )
    .unwrap();
    let following = tokio::spawn(async move {
        let timing = crate::standby_client::Timing {
            silence: Duration::from_secs(3),
            ping_every: Duration::from_secs(5),
        };
        let _ = crate::standby_client::follow(&mut conn, &mut copy, timing, &mut |_| {}).await;
    });
    eventually("the standby attached", || hub.replication().attached()).await;
    let mut took = Vec::new();
    for i in 0..500u64 {
        // A change committed (an event, as a revocation's or a decision's), then its answer.
        hub.emit_for_test(online("build"), 1000 + i).unwrap();
        let at = std::time::Instant::now();
        match after_standby(&hub, "ApprovalResolve", ok_answer("x")) {
            Answer::Later(rx) => {
                rx.await.unwrap();
            }
            Answer::Now(_) => panic!("detached"),
        }
        took.push(at.elapsed().as_secs_f64() * 1e3);
    }
    took.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let at = |q: f64| took[((took.len() as f64 - 1.0) * q).round() as usize];
    println!(
        "COMPLETION_WAIT {} answers: median {:.1} ms, p99 {:.1} ms, slowest {:.1} ms; {} not replicated",
        took.len(),
        at(0.5),
        at(0.99),
        took[took.len() - 1],
        not_replicated(&hub, "ApprovalResolve")
    );
    following.abort();
    serving.abort();
}

/// t-947 4d-4: a standby conversation's state as the window is told it: up to date from its attach, behind after 10 s without an
/// acknowledgement, up to date again, then detached or not connected at its end; never before its attach, never unchanged, at most one per
/// machine and state in 10 s and one a second in all (a flapping standby).
#[test]
fn a_standbys_state_is_recorded_on_a_change_only_and_within_the_bound() {
    use v1::StandbyFollowing as S;
    let r = Replication::default();
    let t0 = std::time::Instant::now();
    let at = |s: u64| t0 + Duration::from_millis(s);
    let mut f = Following::default();
    // Before the attach: nothing, not even at the end.
    assert_eq!(f.look(&r, "laptop", false, None, at(0)), None);
    assert_eq!(Following::default().end(true), None);
    // Attached: up to date, once.
    assert_eq!(f.look(&r, "laptop", true, None, at(0)), Some(S::UpToDate));
    assert_eq!(
        f.look(&r, "laptop", true, Some(Duration::from_secs(3)), at(3_000)),
        None
    );
    // Ten seconds without an acknowledgement: behind.
    assert_eq!(
        f.look(
            &r,
            "laptop",
            true,
            Some(Duration::from_secs(10)),
            at(10_500)
        ),
        Some(S::Behind)
    );
    // Caught up within 10 s of the last "up to date": held back, tried again at the next look past it.
    assert_eq!(f.look(&r, "laptop", true, None, at(10_900)), None);
    assert_eq!(
        f.look(&r, "laptop", true, None, at(11_600)),
        Some(S::UpToDate)
    );
    // Flapping every 2 s: behind again only 10 s after the last "behind".
    assert_eq!(
        f.look(
            &r,
            "laptop",
            true,
            Some(Duration::from_secs(10)),
            at(13_600)
        ),
        None
    );
    assert_eq!(
        f.look(
            &r,
            "laptop",
            true,
            Some(Duration::from_secs(12)),
            at(20_600)
        ),
        Some(S::Behind)
    );
    // One a second in all: another machine's change in the same second waits.
    let mut g = Following::default();
    assert_eq!(g.look(&r, "desktop", true, None, at(20_900)), None);
    assert_eq!(
        g.look(&r, "desktop", true, None, at(21_700)),
        Some(S::UpToDate)
    );
    // The end goes past the bound (agent-113's review): another machine recorded within the second, and still the end is recorded.
    let mut h = Following::default();
    assert_eq!(
        h.look(&r, "third", true, None, at(23_000)),
        Some(S::UpToDate)
    );
    assert_eq!(
        f.end(true),
        Some(S::Detached),
        "within a second of another's record"
    );
    assert_eq!(g.end(false), Some(S::NotConnected));
    assert_eq!(f.end(true), None, "once");
}

/// t-947 4d-4: a hub that starts serving records every standby machine last recorded as following "not connected", once (no conversation
/// survives a stop); one that stepped down records nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_starting_hub_settles_what_its_log_says_of_the_standbys() {
    let dir = Scratch::new("settle");
    let (hub, owner) = hub_with_standby(&dir.0);
    let following = |node: &str, state: v1::StandbyFollowing| {
        Body::StandbyFollowingChanged(v1::StandbyFollowingChanged {
            node_id: node.into(),
            state: state as i32,
        })
    };
    hub.emit_for_test(following("laptop", v1::StandbyFollowing::UpToDate), 10)
        .unwrap();
    hub.emit_for_test(following("desktop", v1::StandbyFollowing::Behind), 11)
        .unwrap();
    hub.emit_for_test(following("old", v1::StandbyFollowing::Detached), 12)
        .unwrap();
    assert_eq!(hub.settle_standby_following(20).unwrap(), 2);
    let view = hub.view().0;
    for node in ["laptop", "desktop"] {
        assert_eq!(
            view.standby_following.get(node),
            Some(&(v1::StandbyFollowing::NotConnected as i32, 20)),
            "{node}"
        );
    }
    assert_eq!(
        view.standby_following.get("old").map(|s| s.0),
        Some(v1::StandbyFollowing::Detached as i32)
    );
    assert_eq!(hub.settle_standby_following(30).unwrap(), 0, "once");
    // A hub that stepped down writes nothing new.
    hub.emit_for_test(following("laptop", v1::StandbyFollowing::UpToDate), 40)
        .unwrap();
    step_down(&hub, &owner);
    assert_eq!(hub.settle_standby_following(50).unwrap(), 0);
}

/// t-947 4d-4: a live standby conversation records the hub's own `StandbyFollowingChanged`: up to date once it acknowledged everything,
/// not connected when it ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_standby_conversation_records_how_it_follows() {
    let dir = Scratch::new("following");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let state = |hub: &Hub| hub.view().0.standby_following.get("laptop").map(|s| s.0);
    let mut s = connect(&hub, quick()).await;
    s.ask(cold()).await;
    welcome_of(&s.next().await.unwrap());
    let copy = s.snapshot(&dir.0).await;
    assert_eq!(state(&hub), None, "nothing before the attach");
    s.ack(holding(max_of(&copy, "SELECT MAX(pos) FROM events")))
        .await;
    eventually("up to date recorded", || {
        state(&hub) == Some(v1::StandbyFollowing::UpToDate as i32)
    })
    .await;
    // Past the bound of one record a second, then the end.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    s.end().await;
    eventually("not connected recorded", || {
        state(&hub) == Some(v1::StandbyFollowing::NotConnected as i32)
    })
    .await;
    std::fs::remove_file(copy).unwrap();
}

/// What a feed round costs on an unchanged database, before and after the `data_version` look (agent-113's review of t-947 4d-1):
/// every fed table's digest, against one pragma. Printed; run by hand:
/// `cargo test --release -p agora-hub --lib feed_round_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn feed_round_cost() {
    let dir = Scratch::new("feed-cost");
    let (hub, _) = hub_with_standby(&dir.0);
    let db = hub.store().path().unwrap();
    let reader = crate::store::open_reader(&db).unwrap();
    let rounds = 200;
    let t = std::time::Instant::now();
    for _ in 0..rounds {
        for name in crate::replica::fed_tables() {
            std::hint::black_box(crate::replica::table_digest(&reader, name).unwrap());
        }
    }
    let digests = t.elapsed().as_secs_f64() * 1e6 / f64::from(rounds);
    let t = std::time::Instant::now();
    for _ in 0..rounds {
        std::hint::black_box(crate::replica::data_version(&reader).unwrap());
    }
    let look = t.elapsed().as_secs_f64() * 1e6 / f64::from(rounds);
    println!(
        "FEED_ROUND unchanged database: every fed table digested {digests:.1} µs a round (before); one data_version look {look:.2} µs (after)"
    );
}

/// A replication frame on a node's link or a window's connection ends it (`protocol.invalid_message`): it belongs to a standby's own
/// connection only.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replication_frame_elsewhere_ends_the_connection() {
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    for kind in [
        kinds::REPLICA_HELLO,
        kinds::REPLICA_EVENTS,
        kinds::REPLICA_ACK,
    ] {
        // A node's link (each its own machine).
        let node_id: &'static str = match kind {
            kinds::REPLICA_HELLO => "n10",
            kinds::REPLICA_EVENTS => "n13",
            _ => "n16",
        };
        let (client, server) = tokio::io::duplex(1 << 16);
        let serving = Arc::clone(&hub);
        let link = tokio::spawn(async move {
            let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            serve_node(
                conn,
                node_id,
                &serving,
                &Support {
                    capabilities: vec![],
                    ..support()
                },
            )
            .await
        });
        let mut node = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let hello = v1::Hello {
            role: v1::Role::Node as i32,
            protocol_generations: vec![1],
            ..Default::default()
        };
        node.send(&frame(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
            .await
            .unwrap();
        node.recv().await.unwrap().unwrap();
        node.send(&frame(STREAM_CONTROL, kinds::RESUME, Vec::new()))
            .await
            .unwrap();
        node.recv().await.unwrap().unwrap();
        node.send(&frame(STREAM_EVENTS, kind, Vec::new()))
            .await
            .unwrap();
        // Gone at once, so the hub's close does not wait for an answer (its `close_with` waits up to 5 s for one).
        drop(node);
        let ended = tokio::time::timeout(Duration::from_secs(3), link)
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(&ended, Err(ServeError::Protocol(e)) if e.code == ErrorCode::ProtocolInvalidMessage),
            "node link, kind {kind}: {ended:?}"
        );

        // A window.
        let (client, server) = tokio::io::duplex(1 << 20);
        let serving = Arc::clone(&hub);
        let window = tokio::spawn(async move {
            let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let first = conn.recv().await.unwrap().unwrap();
            serve_client(conn, &serving, first).await
        });
        let mut c = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        c.send(&frame(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        ))
        .await
        .unwrap();
        assert_eq!(c.recv().await.unwrap().unwrap().kind, kinds::WELCOME);
        c.send(&frame(STREAM_EVENTS, kind, Vec::new()))
            .await
            .unwrap();
        // Read on (the snapshot, then the hub's close, which reading answers) until the hub ends the connection.
        while let Ok(Ok(Some(_))) = tokio::time::timeout(Duration::from_secs(3), c.recv()).await {}
        let ended = tokio::time::timeout(Duration::from_secs(3), window)
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(&ended, Err(ServeError::Protocol(e)) if e.code == ErrorCode::ProtocolInvalidMessage),
            "window, kind {kind}: {ended:?}"
        );
    }
}

fn refused_code(f: &Frame) -> (String, Option<v1::StandbyGrant>) {
    assert_eq!(f.kind, kinds::REPLICA_REFUSED);
    let r = v1::ReplicaRefused::decode(f.payload.as_slice()).unwrap();
    (r.error.unwrap().code, r.withdrawal)
}

/// A hub that steps down while a standby is connected stops serving it within the recheck (agent-113's review), and refuses the next.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hub_that_steps_down_stops_serving_its_standby() {
    let dir = Scratch::new("superseded");
    let (hub, owner) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let timing = ReplicaTiming {
        feed: Duration::from_secs(30),
        ..quick()
    };
    let mut s = connect(&hub, timing).await;
    s.ask(cold()).await;
    assert!(welcome_of(&s.next().await.unwrap()).snapshot);
    s.snapshot(&dir.0).await;
    let at = Instant::now();
    step_down(&hub, &owner);
    let (f, _) = s.until(kinds::REPLICA_REFUSED).await;
    assert!(at.elapsed() < Duration::from_secs(2), "{:?}", at.elapsed());
    assert_eq!(refused_code(&f).0, "hub.superseded");
    assert!(s.next().await.is_none());
}

/// One conversation per machine and at most four in all (agent-113's review): a second for the same machine, or a fifth machine, is
/// refused (`rate.limited` with the limit) before any thread or reader is made; a place is given back when its conversation ends. A
/// machine refused again and again is audited once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn standbys_are_one_per_machine_and_four_in_all() {
    let dir = Scratch::new("slots");
    let (hub, owner) = hub_with_standby(&dir.0);
    let names: [(&'static str, &'static str); 4] = [
        ("m1", "s-m1"),
        ("m2", "s-m2"),
        ("m3", "s-m3"),
        ("m4", "s-m4"),
    ];
    for (i, (node, serial)) in names.iter().enumerate() {
        enrol(hub.store(), node, serial, 1);
        grant(&hub, &owner, node, true, 20 + i as u64);
    }
    let hub = Arc::new(hub);
    let timing = ReplicaTiming {
        feed: Duration::from_secs(30),
        ..quick()
    };
    let mut first = connect(&hub, timing).await;
    first.ask(cold()).await;
    welcome_of(&first.next().await.unwrap());
    for _ in 0..2 {
        let mut again = connect(&hub, timing).await;
        again.ask(cold()).await;
        let f = again.next().await.unwrap();
        assert_eq!(refused_code(&f).0, "rate.limited");
        assert!(again.next().await.is_none());
    }
    let mut held = Vec::new();
    for (node, serial) in &names[..3] {
        let mut s = connect_as(&hub, node, serial, timing).await;
        s.ask(cold()).await;
        welcome_of(&s.next().await.unwrap());
        held.push(s);
    }
    let (node, serial) = names[3];
    let mut fifth = connect_as(&hub, node, serial, timing).await;
    fifth.ask(cold()).await;
    let f = fifth.next().await.unwrap();
    assert_eq!(refused_code(&f).0, "rate.limited");
    let r = v1::ReplicaRefused::decode(f.payload.as_slice()).unwrap();
    assert_eq!(
        r.error.unwrap().params["limit"].value,
        Some(v1::param_value::Value::Int(4))
    );
    assert!(fifth.next().await.is_none());
    // One leaves: the fifth machine is served.
    held.pop().unwrap().end().await;
    let mut fifth = connect_as(&hub, node, serial, timing).await;
    fifth.ask(cold()).await;
    assert!(welcome_of(&fifth.next().await.unwrap()).snapshot);
    let rows = audit_rows(&hub);
    let refused: Vec<_> = rows
        .iter()
        .filter(|(a, n, _)| a == "standby.refused[code=rate.limited]" && n == "laptop")
        .collect();
    assert_eq!(refused.len(), 1, "audited once: {rows:?}");
    fifth.end().await;
    first.end().await;
    for s in held {
        s.end().await;
    }
}

/// t-3355: a standby that leaves while its producer waits for the hub's one snapshot turn gives its place back at once: its producer
/// stops waiting and makes no snapshot nobody reads. (The place stayed taken until the producer's turn came and its snapshot was made,
/// so the machine's next conversation was refused `rate.limited`; in a full suite the turn was also held by other tests' hubs.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_standby_gone_while_waiting_for_the_snapshot_turn_gives_its_place_back() {
    let dir = Scratch::new("turn");
    let (hub, owner) = hub_with_standby(&dir.0);
    enrol(hub.store(), "m1", "s-m1", 1);
    grant(&hub, &owner, "m1", true, 20);
    let hub = Arc::new(hub);
    let timing = ReplicaTiming {
        feed: Duration::from_secs(30),
        ..quick()
    };
    // Another standby's snapshot is being made: the turn is taken (by a thread, as a producer holds it).
    let (taken_tx, taken) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let holder = std::thread::spawn({
        let hub = Arc::clone(&hub);
        move || {
            let _turn = hub
                .replication()
                .snapshot_turn
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            taken_tx.send(()).unwrap();
            let _ = released.recv();
        }
    });
    taken.recv().unwrap();
    let mut s = connect_as(&hub, "m1", "s-m1", timing).await;
    s.ask(cold()).await;
    assert!(welcome_of(&s.next().await.unwrap()).snapshot);
    let left = Instant::now();
    s.end().await;
    assert!(
        left.elapsed() < Duration::from_secs(5),
        "the conversation ended only after {:?}",
        left.elapsed()
    );
    let mut again = connect_as(&hub, "m1", "s-m1", timing).await;
    again.ask(cold()).await;
    assert!(welcome_of(&again.next().await.unwrap()).snapshot);
    release.send(()).unwrap();
    holder.join().unwrap();
    again.snapshot(&dir.0).await;
    again.end().await;
}

/// The position of the newest `StandbyGrantChanged` in the hub's log (a withdrawal's own event).
fn grant_change_pos(db: &Path) -> u64 {
    let conn = crate::store::open_reader(db).unwrap();
    let mut st = conn
        .prepare("SELECT pos, payload FROM events ORDER BY pos DESC")
        .unwrap();
    let mut rows = st.query([]).unwrap();
    while let Some(r) = rows.next().unwrap() {
        let payload: Vec<u8> = r.get(1).unwrap();
        if matches!(
            v1::Event::decode(payload.as_slice()).map(|e| e.body),
            Ok(Some(Body::StandbyGrantChanged(_)))
        ) {
            return u64::try_from(r.get::<_, i64>(0).unwrap()).unwrap();
        }
    }
    panic!("no grant change");
}

/// After a cutoff little is handed over (agent-113's review): with events stored a millisecond apart and the standby reading slowly,
/// nothing stored after the withdrawal reaches the standby but at most one frame (checked in the moment between the withdrawal's commit
/// and the hub's view taking it); frames handed over before the cutoff may still be on their way.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn little_leaves_after_a_cutoff() {
    let dir = Scratch::new("cutoff");
    let (hub, owner) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let timing = ReplicaTiming {
        feed: Duration::from_secs(30),
        ..quick()
    };
    let mut s = connect(&hub, timing).await;
    s.ask(cold()).await;
    welcome_of(&s.next().await.unwrap());
    s.snapshot(&dir.0).await;
    struct Emitter {
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }
    impl Drop for Emitter {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(thread) = self.thread.take() {
                let joined = thread.join();
                // During unwinding the test's original assertion remains the reported failure.
                if !std::thread::panicking() {
                    joined.expect("the cutoff emitter completed");
                }
            }
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    let emitter = Emitter {
        stop: Arc::clone(&stop),
        thread: Some({
            let (hub, stop) = (Arc::clone(&hub), Arc::clone(&stop));
            std::thread::spawn(move || {
                let mut i = 0u64;
                while !stop.load(Ordering::SeqCst) {
                    hub.emit_for_test(online(&format!("e{}", i % 50)), i)
                        .unwrap();
                    i += 1;
                    // Writes still outpace the 20 ms reader on a single CPU.
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
        }),
    };
    for _ in 0..5 {
        let (_, _) = s.until(kinds::REPLICA_EVENTS).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    grant(&hub, &owner, "laptop", false, 99);
    let cutoff = grant_change_pos(&dir.0.join("hub.db"));
    let mut after = 0;
    loop {
        let f = s.next().await.expect("open until the refusal");
        if f.kind == kinds::REPLICA_REFUSED {
            break;
        }
        let events = v1::ReplicaEvents::decode(f.payload.as_slice()).unwrap();
        if events.events.iter().any(|e| e.pos > cutoff) {
            after += 1;
        }
    }
    drop(emitter);
    assert!(
        after <= 1,
        "{after} frames with events stored after the withdrawal"
    );
}

/// At connect, a certificate the hub refuses is said to be revoked only when its row reads revoked, without error (agent-113's review).
/// An active one, one no row has, one of the CA before a takeover, or a failed read is not.
#[test]
fn a_refused_certificate_is_called_revoked_only_when_known() {
    let dir = Scratch::new("known-revoked");
    let (hub, _) = hub_with_standby(&dir.0);
    let id = |serial: &str, previous: bool| crate::tls::NodeIdentity {
        node_id: "laptop".into(),
        serial_hex: serial.into(),
        not_after_secs: 0,
        key_hash: [0; 32],
        from_previous_ca: previous,
    };
    let known = |serial: &str, previous: bool| {
        super::super::accept::known_revoked(&hub, &id(serial, previous))
    };
    assert!(!known("s-1", false), "active");
    assert!(
        !known("s-unknown", false),
        "no row for its serial: unknown, not revoked (a takeover from an older copy)"
    );
    assert!(
        !known("s-unknown", true),
        "the CA before a takeover: its window, not a revocation"
    );
    hub.store()
        .lock()
        .unwrap()
        .execute("UPDATE devices SET revoked_ms = 7 WHERE serial = 's-1'", [])
        .unwrap();
    assert!(known("s-1", false), "revoked");
    hub.store()
        .lock()
        .unwrap()
        .execute_batch("ALTER TABLE devices RENAME TO devices_away")
        .unwrap();
    assert!(!known("s-1", false), "a failed read says nothing");
}

/// The grant check itself, measured (it runs before every batch and at least every second): on the reader, never the hub's
/// connection; idle, and while a writer keeps writing on the hub's connection. Run by hand:
/// `cargo test --release -p agora-hub --lib server::replica::tests::check_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn check_cost() {
    let dir = Scratch::new("check-cost");
    let (hub, _) = hub_with_standby(&dir.0);
    for i in 0..50 {
        enrol(hub.store(), &format!("m{i}"), &format!("s-m{i}"), 1);
    }
    let hub = Arc::new(hub);
    let reader = crate::store::open_reader(&dir.0.join("hub.db")).unwrap();
    let measure = |label: &str| {
        let mut best = f64::MAX;
        let mut worst = Duration::ZERO;
        for _ in 0..8 {
            let t = Instant::now();
            for _ in 0..2000 {
                let one = Instant::now();
                let kept = hub.standby_kept("laptop");
                assert_eq!(
                    crate::replica::served(&reader, kept.as_ref(), "laptop", "s-1", now_ms())
                        .unwrap(),
                    crate::replica::Served::Yes
                );
                worst = worst.max(one.elapsed());
            }
            best = best.min(t.elapsed().as_secs_f64() / 2000.0 * 1e6);
        }
        println!(
            "REPLICA_CHECK_COST {label}: best of 8 x 2000 {best:.1} us per check, slowest one {:.2} ms (reader; the hub's connection not taken)",
            worst.as_secs_f64() * 1e3
        );
    };
    measure("idle hub");
    let stop = Arc::new(AtomicBool::new(false));
    let writer = {
        let (hub, stop) = (Arc::clone(&hub), Arc::clone(&stop));
        std::thread::spawn(move || {
            let mut n = 0u64;
            while !stop.load(Ordering::SeqCst) {
                crate::store::EventStore::set_setting(
                    hub.store(),
                    "measure.busy",
                    &n.to_be_bytes(),
                )
                .unwrap();
                n += 1;
            }
            n
        })
    };
    measure("busy hub (a writer on the hub's connection without pause)");
    stop.store(true, Ordering::SeqCst);
    let writes = writer.join().unwrap();
    println!("REPLICA_CHECK_COST the writer made {writes} writes meanwhile");
}

/// The stream's lag: from an event stored on the hub to the standby holding it, at blackview's peak rate (30 events a second for 10 s)
/// and as fast as the hub stores them (2000 at once). Run by hand:
/// `cargo test --release -p agora-hub --lib server::replica::tests::stream_lag -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn stream_lag() {
    let dir = Scratch::new("lag");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let timing = ReplicaTiming {
        feed: Duration::from_secs(3600),
        ..ReplicaTiming::default()
    };
    let mut s = connect(&hub, timing).await;
    s.ask(cold()).await;
    welcome_of(&s.next().await.unwrap());
    let copy = s.snapshot(&dir.0).await;
    let mut acked = v1::ReplicaAck {
        pos: max_of(&copy, "SELECT MAX(pos) FROM events"),
        feed_seq: 0,
        audit_id: max_of(&copy, "SELECT MAX(id) FROM audit"),
        chain_seq: max_of(&copy, "SELECT MAX(seq) FROM audit_chain"),
    };
    s.ack(acked).await;
    for (label, count, every) in [
        ("30/s for 10 s", 300u64, Duration::from_millis(33)),
        ("2000 at once", 2000, Duration::ZERO),
    ] {
        let sent: Arc<std::sync::Mutex<Vec<Instant>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let emitter = {
            let (hub, sent) = (Arc::clone(&hub), Arc::clone(&sent));
            std::thread::spawn(move || {
                for i in 0..count {
                    sent.lock().unwrap().push(Instant::now());
                    hub.emit_for_test(online(&format!("m{i}")), i).unwrap();
                    if !every.is_zero() {
                        std::thread::sleep(every);
                    }
                }
            })
        };
        let start = Instant::now();
        let mut lags = Vec::new();
        while (lags.len() as u64) < count {
            let (f, _) = s.until(kinds::REPLICA_EVENTS).await;
            let got = Instant::now();
            let events = v1::ReplicaEvents::decode(f.payload.as_slice()).unwrap();
            for e in &events.events {
                let i = usize::try_from(e.event.as_ref().unwrap().at_ms).unwrap();
                let at = sent.lock().unwrap()[i];
                lags.push(got.duration_since(at).as_secs_f64() * 1e3);
                acked.pos = e.pos;
            }
            s.ack(acked).await;
        }
        let total = start.elapsed().as_secs_f64();
        emitter.join().unwrap();
        lags.sort_by(f64::total_cmp);
        let at = |q: f64| lags[((lags.len() - 1) as f64 * q) as usize];
        println!(
            "REPLICA_LAG {label}: {} events in {total:.2} s, lag median {:.1} ms, p99 {:.1} ms, max {:.1} ms",
            lags.len(),
            at(0.5),
            at(0.99),
            at(1.0)
        );
    }
    s.end().await;
}

/// t-3446 (t-2319 E1): a fed table with a row no frame can carry (a shared board record past the frame limit) never wedges the standby
/// in conversations that end at the same table each round: the hub audits it, ends the conversation, and answers the machine's next start
/// with a snapshot, whose chunks carry the row. Another snapshot for the same reason waits [`RESNAPSHOT_GAP`].
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_row_no_frame_carries_sends_the_standby_a_snapshot() {
    let dir = Scratch::new("oversize");
    let (hub, _) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let continued = v1::ReplicaHello {
        group_id: hub.group_id().unwrap(),
        epoch: hub.hub_epoch(),
        after_pos: max_of(&dir.0.join("hub.db"), "SELECT MAX(pos) FROM events"),
        ..cold()
    };
    let big = vec![b'x'; DEFAULT_MAX_PAYLOAD + 1024];
    let set = |value: &[u8]| {
        hub.store()
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO settings (key, value) VALUES ('board.big', ?1) \
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [value],
            )
            .unwrap();
    };
    set(&big);
    let action = "standby.table_too_large[table=settings]";
    let mut s = connect(&hub, quick()).await;
    s.ask(continued.clone()).await;
    assert!(!welcome_of(&s.next().await.unwrap()).snapshot);
    // The conversation ends at the table it cannot send, having sent none of it.
    while let Some(f) = s.next().await {
        if f.kind == kinds::REPLICA_TABLE {
            let t = v1::ReplicaTable::decode(f.payload.as_slice()).unwrap();
            assert_ne!(t.name, "settings");
        }
    }
    s.end().await;
    let audited = |hub: &Hub| {
        audit_rows(hub)
            .into_iter()
            .filter(|(a, n, _)| a == action && n == "laptop")
            .count()
    };
    assert_eq!(audited(&hub), 1);

    // The next start: a snapshot, holding the row; then the conversation goes on.
    let mut s = connect(&hub, quick()).await;
    s.ask(continued.clone()).await;
    assert!(welcome_of(&s.next().await.unwrap()).snapshot);
    let copy = s.snapshot(&dir.0).await;
    let held: Vec<u8> = crate::store::open_reader(&copy)
        .unwrap()
        .query_row(
            "SELECT value FROM settings WHERE key = 'board.big'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(held.len(), big.len());
    let ack = v1::ReplicaAck {
        pos: max_of(&copy, "SELECT MAX(pos) FROM events"),
        feed_seq: 0,
        audit_id: max_of(&copy, "SELECT MAX(id) FROM audit"),
        chain_seq: max_of(&copy, "SELECT MAX(seq) FROM audit_chain"),
    };
    s.ack(ack).await;
    keep_acking(&mut s, ack, Duration::from_millis(800)).await;
    assert!(!s.serving.is_finished(), "the conversation goes on");

    // The row changes again while it is still too large: the conversation ends again, but the next snapshot waits.
    let mut bigger = big.clone();
    bigger.push(b'y');
    set(&bigger);
    while s.next().await.is_some() {}
    s.end().await;
    assert_eq!(audited(&hub), 1, "audited at most once an hour");
    let mut s = connect(&hub, quick()).await;
    s.ask(continued.clone()).await;
    assert!(!welcome_of(&s.next().await.unwrap()).snapshot);
    s.end().await;

    // A row that fits again is fed as any other.
    set(b"small");
    let mut s = connect(&hub, quick()).await;
    s.ask(continued).await;
    assert!(!welcome_of(&s.next().await.unwrap()).snapshot);
    loop {
        let (f, _) = s.until(kinds::REPLICA_TABLE).await;
        if v1::ReplicaTable::decode(f.payload.as_slice()).unwrap().name == "settings" {
            break;
        }
    }
    assert!(s.holds(b"board.big"));
    s.end().await;
}

/// ADR-0086 Amendment E (t-3558 S1): the frames of a standby's conversation reach the lease the hub only watches. With two machines
/// allowed, the hub alone is no majority of three; once one standby acknowledges, the hub and it are; and with its frames older than the
/// 60 s window it would lapse again. Nothing of it changes what the hub serves.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_watched_lease_counts_the_machines_whose_standby_sends_frames() {
    use crate::lease_watch::{look, Observer};
    let dir = Scratch::new("lease-watch");
    let (hub, owner) = hub_with_standby(&dir.0);
    enrol(hub.store(), "desk", "s-2", 1);
    grant(&hub, &owner, "desk", true, 20);
    let hub = Arc::new(hub);
    let base = std::time::Instant::now();
    let mut observer = Observer::new(now_ms());
    assert!(look(&hub, &mut observer, base, now_ms()));
    let seen = observer.observed().clone();
    assert!(seen.applies && !seen.would_serve);
    assert_eq!((seen.machines, seen.heard, seen.lapses), (3, 1, 1));

    let mut s = connect(&hub, quick()).await;
    s.ask(cold()).await;
    welcome_of(&s.next().await.unwrap());
    let copy = s.snapshot(&dir.0).await;
    s.ack(holding(max_of(&copy, "SELECT MAX(pos) FROM events")))
        .await;
    eventually("the standby heard", || {
        hub.replication().last_heard().contains_key("laptop")
    })
    .await;
    assert!(look(&hub, &mut observer, base, now_ms()));
    let seen = observer.observed().clone();
    assert!(seen.would_serve);
    assert_eq!((seen.machines, seen.heard, seen.lapses), (3, 2, 1));
    assert!(seen.last_regain_ms > 0);

    // 61 s on, with no frame since: the same frames, an older look. The hub alone would lapse again.
    let heard: std::collections::HashMap<String, u64> = hub
        .replication()
        .last_heard()
        .into_iter()
        .map(|(n, at)| {
            (
                n,
                u64::try_from(at.duration_since(base).as_millis()).unwrap(),
            )
        })
        .collect();
    let later = u64::try_from(base.elapsed().as_millis()).unwrap() + 61_000;
    let members = vec!["desk".to_string(), "laptop".to_string()];
    assert!(observer.look(&members, None, &heard, later, now_ms() + 61_000));
    assert!(!observer.observed().would_serve);
    assert_eq!(observer.observed().lapses, 2);
    // Only watched (no takeover part in force): the hub serves all along.
    assert!(!observer.observed().enforced);
    assert!(!hub.lease_lapsed());
    s.end().await;
    std::fs::remove_file(copy).unwrap();
}

/// ADR-0086 Amendment E (t-3558 S4, n1): a hub whose enforced lease lapsed still serves a standby's replication, which is how it hears
/// its members again and regains the lease.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hub_whose_lease_lapsed_still_serves_its_standbys() {
    let dir = Scratch::new("lease-lapsed");
    let (hub, _owner) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    hub.lease_gate().set(true, false);
    assert!(hub.lease_lapsed());
    let mut s = connect(&hub, quick()).await;
    s.ask(cold()).await;
    assert!(welcome_of(&s.next().await.unwrap()).snapshot);
    let copy = s.snapshot(&dir.0).await;
    s.ack(holding(max_of(&copy, "SELECT MAX(pos) FROM events")))
        .await;
    eventually("the standby heard", || {
        hub.replication().last_heard().contains_key("laptop")
    })
    .await;
    s.end().await;
    std::fs::remove_file(copy).unwrap();
}

/// ADR-0086 Amendment E (t-3558 S3): the hub remembers what each standby stated in its last replication `Hello`, and reads a takeover
/// list against it, the standby grants in force and its own machine; nothing is read for a record without a part.
#[tokio::test]
async fn the_hub_reads_a_takeover_list_against_what_each_standby_stated() {
    use agora_protocol::handshake::HUB_AUTO_TAKEOVER_V1;
    let dir = Scratch::new("takeover-facts");
    let (hub, owner) = hub_with_standby(&dir.0);
    enrol(hub.store(), "desk", "s-2", 1);
    grant(&hub, &owner, "desk", true, 20);
    enrol(hub.store(), "phone", "s-3", 1);
    let hub = Arc::new(hub);
    let member = |node: &str, candidate: bool| v1::TakeoverMember {
        node_id: node.into(),
        candidate,
    };
    let record = v1::HubRecord {
        takeover_hub_node_id: "hub-machine".into(),
        takeover_members: vec![
            member("laptop", true),
            member("desk", false),
            member("phone", false),
        ],
        auto_takeover_until_ms: now_ms() + 86_400_000,
        ..Default::default()
    };
    let facts = |hub: &Arc<Hub>| crate::server::settings::takeover_facts(hub, &record, now_ms());
    // Nothing connected since this hub started: nobody stated it. No machine of its own here: it takes no part.
    let f = facts(&hub);
    assert_eq!(f.hub_node, None);
    let got = |f: &crate::hub_record::TakeoverFacts, n: &str| f.members[n];
    assert!(got(&f, "laptop").grant_in_force && !got(&f, "laptop").stated);
    assert!(got(&f, "desk").grant_in_force && !got(&f, "desk").stated);
    assert!(!got(&f, "phone").grant_in_force, "no standby grant");
    // A machine whose system this hub never heard counts as Windows: only a voter.
    assert!(got(&f, "laptop").windows);

    // The laptop's standby states it, the desk's does not (an older build): only the laptop's counts.
    let s = connect_stating(
        &hub,
        "laptop",
        "s-1",
        quick(),
        false,
        &[HUB_AUTO_TAKEOVER_V1],
    )
    .await;
    let d = connect_as(&hub, "desk", "s-2", quick()).await;
    let f = facts(&hub);
    assert!(got(&f, "laptop").stated);
    assert!(!got(&f, "desk").stated);
    // Kept after the connection ends, until its next Hello says otherwise.
    s.end().await;
    d.end().await;
    assert!(hub.replication().stated_auto_takeover("laptop"));
    let again = connect_as(&hub, "laptop", "s-1", quick()).await;
    assert!(!hub.replication().stated_auto_takeover("laptop"));
    again.end().await;

    let plain = v1::HubRecord::default();
    assert_eq!(
        crate::server::settings::takeover_facts(&hub, &plain, now_ms()),
        crate::hub_record::TakeoverFacts::default()
    );
}

#[tokio::test]
async fn f2802_non_advancing_replica_ack_does_not_reset_stall_timer() {
    let dir = Scratch::new("f2802-stall");
    let (hub, _owner) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    hub.emit_for_test(online("n1"), 5).unwrap();
    let timing = ReplicaTiming {
        silence: Duration::from_secs(2),
        stall: Duration::from_millis(250),
        feed: Duration::from_millis(50),
        recheck: Duration::from_millis(50),
    };
    let mut s = connect(&hub, timing).await;
    let _welcome = s.ask(cold()).await;
    // A non-advancing ack every 80 ms is quicker than the 250 ms stall: if each one reset the timer the serve would never end. Keep sending
    // them for up to 10 s (a loaded machine runs the stall check late, not never) and ask only that it ends; no millisecond margin.
    let start = tokio::time::Instant::now();
    while !s.serving.is_finished() && start.elapsed() < Duration::from_secs(10) {
        let _ = s
            .conn
            .send(&frame(
                STREAM_EVENTS,
                kinds::REPLICA_ACK,
                v1::ReplicaAck::default().encode_to_vec(),
            ))
            .await;
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    assert!(s.serving.is_finished());
}

#[tokio::test]
async fn f2803_blocked_pong_send_times_out_within_silence() {
    let dir = Scratch::new("f2803-pong");
    let (hub, _owner) = hub_with_standby(&dir.0);
    let hub = Arc::new(hub);
    let timing = ReplicaTiming {
        silence: Duration::from_millis(200),
        stall: Duration::from_secs(10),
        feed: Duration::from_secs(10),
        recheck: Duration::from_millis(50),
    };
    let (client, server) = tokio::io::duplex(2048);
    let hub_srv = Arc::clone(&hub);
    let serving = tokio::spawn(async move {
        let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
        let first = conn.recv().await.unwrap().unwrap();
        serve_replica(
            conn,
            first,
            &hub_srv,
            &support(),
            "laptop",
            "s-1",
            None,
            timing,
        )
        .await
    });
    let mut conn = agora_protocol::ws::connect(client, "ws://localhost/")
        .await
        .unwrap();
    conn.send(&frame(
        STREAM_CONTROL,
        kinds::HELLO,
        v1::Hello {
            role: v1::Role::Standby as i32,
            protocol_generations: vec![1],
            capabilities: vec![agora_protocol::handshake::HUB_REPLICA_V1.to_string()],
            ..Default::default()
        }
        .encode_to_vec(),
    ))
    .await
    .unwrap();
    let _w = conn.recv().await.unwrap().unwrap();
    conn.send(&frame(
        STREAM_EVENTS,
        kinds::REPLICA_HELLO,
        cold().encode_to_vec(),
    ))
    .await
    .unwrap();
    let _rw = conn.recv().await.unwrap().unwrap();
    for _ in 0..4 {
        let _ = tokio::time::timeout(
            Duration::from_millis(80),
            conn.send(&frame(STREAM_CONTROL, kinds::PING, vec![b'P'; 1024])),
        )
        .await;
    }
    let res = tokio::time::timeout(Duration::from_secs(2), serving)
        .await
        .expect("serve_replica hung on PONG send")
        .unwrap();
    assert!(matches!(res, Err(ServeError::Silent)));
}
