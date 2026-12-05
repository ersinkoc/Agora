use super::*;
use crate::hub::Hub;
use crate::store::SqliteStore;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

/// A scratch folder under the test TMPDIR, removed on drop.
pub(crate) struct Scratch(pub PathBuf);

impl Scratch {
    pub(crate) fn new(name: &str) -> Self {
        let mut n = [0u8; 6];
        getrandom::getrandom(&mut n).unwrap();
        let tag: String = n.iter().map(|b| format!("{b:02x}")).collect();
        let dir = std::env::temp_dir().join(format!("agora-replica-{name}-{tag}"));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct Owner {
    pub id: String,
    key: EcdsaKeyPair,
}

pub(crate) fn owner_device(store: &SqliteStore, id: &str) -> Owner {
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let key =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
    store
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO user_devices (device_id, user_id, name, public_key, created_ms, last_used_ms) VALUES (?1, 'owner', 'd', ?2, 1, 1)",
            rusqlite::params![id, key.public_key().as_ref().to_vec()],
        )
        .unwrap();
    Owner { id: id.into(), key }
}

pub(crate) fn enrol(store: &SqliteStore, node: &str, serial: &str, at: u64) {
    store
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO devices (serial, node_id, enrolled_ms) VALUES (?1, ?2, ?3)",
            rusqlite::params![serial, node, i64::try_from(at).unwrap()],
        )
        .unwrap();
}

impl Owner {
    pub(crate) fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.key
            .sign(&ring::rand::SystemRandom::new(), message)
            .unwrap()
            .as_ref()
            .to_vec()
    }
}

/// The hub publishes its record (epoch 1), then steps down for the owner's takeover record (epoch 2), as a machine's proof makes it.
pub(crate) fn step_down(hub: &Hub, owner: &Owner) {
    let group = hub.group_id().unwrap();
    let record = |name: &str, epoch: u64| {
        let pem = crate::ca::Ca::generate(name)
            .unwrap()
            .cert_pem()
            .to_string();
        agora_protocol::v1::HubRecord {
            group_id: group.clone(),
            epoch,
            serial: 1,
            hub_name: name.into(),
            addresses: vec![format!("{name}.local:7443")],
            ca_fingerprint: crate::hub_record::ca_fingerprint(&pem).unwrap(),
            ca_cert_pem: pem,
            issued_at_ms: 1,
            ..Default::default()
        }
    };
    let signed = |mut r: agora_protocol::v1::HubRecord| {
        r.signer_device_id = owner.id.clone();
        r.signature = owner.sign(&agora_protocol::hub_record::signed_message(&r));
        r
    };
    let first = signed(record("blackview", 1));
    hub.publish_hub_record(first.clone(), 1).unwrap();
    let mut takeover = record("mac", 2);
    takeover.previous_record_hash = crate::hub_record::record_hash(&first);
    assert_eq!(hub.step_down(&signed(takeover), "laptop", 5), Ok(true));
}

/// The owner's grant (or withdrawal) for `node`, drafted by the hub, signed by `owner` and taken at `at`.
pub(crate) fn grant(hub: &Hub, owner: &Owner, node: &str, allowed: bool, at: u64) {
    let mut g = hub.standby_draft(node, allowed, at).unwrap();
    g.signer_device_id = owner.id.clone();
    g.signature = owner
        .key
        .sign(
            &ring::rand::SystemRandom::new(),
            &agora_protocol::standby_grant::signed_message(&g),
        )
        .unwrap()
        .as_ref()
        .to_vec();
    hub.standby_set(&g, "owner", "a1b2c3", at).unwrap();
}

/// A hub on a file with machine `laptop` (certificate `s-1`) allowed to keep a standby copy by the owner's `browser-1`.
pub(crate) fn hub_with_standby(dir: &Path) -> (Hub, Owner) {
    let hub = Hub::open(SqliteStore::open(&dir.join("hub.db")).unwrap()).unwrap();
    let owner = owner_device(hub.store(), "browser-1");
    enrol(hub.store(), "laptop", "s-1", 1);
    grant(&hub, &owner, "laptop", true, 10);
    (hub, owner)
}

const NOW: u64 = 1_000_000;

#[test]
fn only_exported_tables_but_the_log_are_replicable_and_the_tails_are_not_fed_whole() {
    assert!(
        !replicable("events") && !replicable("enrollment_codes") && !replicable("signin_codes")
    );
    assert!(!replicable("sqlite_sequence") && !replicable("x\"; DROP TABLE audit; --"));
    assert!(replicable("audit") && replicable("audit_chain") && replicable("users"));
    let fed: Vec<&str> = fed_tables().collect();
    assert!(fed.iter().all(|t| replicable(t)));
    assert!(!fed.contains(&"audit") && !fed.contains(&"audit_chain") && !fed.contains(&"events"));
    assert_eq!(fed.len(), EXPORTED_TABLES.len() - 3);
    let conn = Connection::open_in_memory().unwrap();
    assert!(read_table(&conn, "enrollment_codes").is_err());
}

/// The digest is the documented bytes: the domain, the name, the columns, then each cell by its type.
#[test]
fn the_digest_is_its_documented_bytes() {
    let cols = vec!["a".to_string(), "b".to_string()];
    let mut d = TableDigest::new("t", &cols);
    let cell = |v| ReplicaCell { value: Some(v) };
    d.row(&[cell(Value::Integer(-2)), cell(Value::Text("é".into()))]);
    d.row(&[cell(Value::Null(true)), cell(Value::Blob(vec![1, 2]))]);
    d.row(&[cell(Value::Real(0.5)), ReplicaCell { value: None }]);
    let mut want = Vec::new();
    want.extend_from_slice(b"agora-replica-table-v1\0");
    let f = |w: &mut Vec<u8>, b: &[u8]| {
        w.extend_from_slice(&(b.len() as u64).to_be_bytes());
        w.extend_from_slice(b);
    };
    f(&mut want, b"t");
    want.extend_from_slice(&2u64.to_be_bytes());
    f(&mut want, b"a");
    f(&mut want, b"b");
    want.push(1);
    want.extend_from_slice(&(-2i64).to_be_bytes());
    want.push(3);
    f(&mut want, "é".as_bytes());
    want.push(0);
    want.push(4);
    f(&mut want, &[1, 2]);
    want.push(2);
    want.extend_from_slice(&0.5f64.to_bits().to_be_bytes());
    want.push(0);
    assert_eq!(d.finish(), Sha256::digest(&want).to_vec());
}

/// A table without a primary key goes in `rowid` order; a standby that inserts the rows in the order sent gets the same digest though
/// its rowids differ (the hub's have gaps after deletes), and a refeed after more deletes matches again (agent-113's review).
#[test]
fn a_table_without_a_key_matches_on_the_standby_after_deletes() {
    let hub = Connection::open_in_memory().unwrap();
    hub.execute_batch("CREATE TABLE loose (name TEXT, n INTEGER); INSERT INTO loose VALUES ('c', 3), ('a', 1), ('b', 2), ('a', 1);")
        .unwrap();
    assert_eq!(order_by(&hub, "loose").unwrap(), "rowid");
    let keyed = Connection::open_in_memory().unwrap();
    keyed
        .execute_batch("CREATE TABLE k (x TEXT, y INTEGER, z TEXT, PRIMARY KEY (z, x))")
        .unwrap();
    assert_eq!(order_by(&keyed, "k").unwrap(), "\"z\", \"x\"");
    let read = |conn: &Connection| -> (Vec<ReplicaRow>, Vec<u8>) {
        let cols = columns(conn, "loose").unwrap();
        let mut st = conn.prepare("SELECT * FROM loose ORDER BY rowid").unwrap();
        let rows: Vec<ReplicaRow> = st
            .query_map([], |r| {
                Ok(ReplicaRow {
                    cells: (0..cols.len())
                        .map(|i| cell_of(r.get_ref(i).unwrap()))
                        .collect(),
                })
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let mut d = TableDigest::new("loose", &cols);
        for r in &rows {
            d.row(&r.cells);
        }
        (rows, d.finish())
    };
    let standby = Connection::open_in_memory().unwrap();
    standby
        .execute_batch("CREATE TABLE loose (name TEXT, n INTEGER);")
        .unwrap();
    let apply = |rows: &[ReplicaRow]| {
        standby.execute("DELETE FROM loose", []).unwrap();
        for r in rows {
            let text = |c: &ReplicaCell| match &c.value {
                Some(Value::Text(t)) => t.clone(),
                _ => panic!(),
            };
            let int = |c: &ReplicaCell| match &c.value {
                Some(Value::Integer(i)) => *i,
                _ => panic!(),
            };
            standby
                .execute(
                    "INSERT INTO loose VALUES (?1, ?2)",
                    rusqlite::params![text(&r.cells[0]), int(&r.cells[1])],
                )
                .unwrap();
        }
    };
    for delete in [
        "DELETE FROM loose WHERE rowid = 2",
        "DELETE FROM loose WHERE name = 'c'",
        "INSERT INTO loose VALUES ('d', 4)",
    ] {
        hub.execute_batch(delete).unwrap();
        let (rows, digest) = read(&hub);
        apply(&rows);
        assert_eq!(read(&standby).1, digest, "after {delete}");
    }
}

/// The tails agree: a link never goes before its row, and a page of rows cuts the links at the first one whose row is not in it.
#[test]
fn the_tails_never_send_a_link_before_its_row() {
    let dir = Scratch::new("tails");
    let (hub, _) = hub_with_standby(&dir.0);
    let audit = crate::audit::Audit::new(hub.store());
    for i in 0..5u64 {
        let id = audit
            .record(100 + i, "owner", "x", "laptop", "sent")
            .unwrap();
        audit.finish(id, "ok").unwrap();
    }
    let reader = crate::store::open_reader(&dir.0.join("hub.db")).unwrap();
    let all = tails(&reader, 0, 0, 1000).unwrap();
    let rows = all.audit.rows.len() as u64;
    assert_eq!(all.audit_last, rows);
    assert!(
        all.chain_last >= rows,
        "a row link each, plus outcome links"
    );
    // Two rows only: the links stop before the first link of row 3.
    let two = tails(&reader, 0, 0, 2).unwrap();
    assert_eq!(two.audit_last, 2);
    let col = two
        .chain
        .columns
        .iter()
        .position(|c| c == "audit_id")
        .unwrap();
    for r in &two.chain.rows {
        let Some(Value::Integer(a)) = r.cells[col].value else {
            panic!()
        };
        assert!(a <= 2, "a link of row {a} went before its row");
    }
    // Resumed from where they ended, nothing is sent twice and nothing is skipped.
    let rest = tails(&reader, two.audit_last, two.chain_last, 1000).unwrap();
    assert_eq!(
        two.audit.rows.len() + rest.audit.rows.len(),
        all.audit.rows.len()
    );
    assert_eq!(
        two.chain.rows.len() + rest.chain.rows.len(),
        all.chain.rows.len()
    );
    assert_eq!(
        (rest.audit_last, rest.chain_last),
        (all.audit_last, all.chain_last)
    );
}

/// The check on the reader says what `Hub::standby_in_force` says, in every case it decides, and hands the signed withdrawal over.
#[test]
fn the_check_on_the_reader_agrees_with_the_hub() {
    let dir = Scratch::new("served");
    let (hub, owner) = hub_with_standby(&dir.0);
    let reader = crate::store::open_reader(&dir.0.join("hub.db")).unwrap();
    let on_reader = |node: &str, serial: &str| {
        served(&reader, hub.standby_kept(node).as_ref(), node, serial, NOW).unwrap()
    };
    assert!(hub.standby_in_force("laptop", NOW));
    assert_eq!(on_reader("laptop", "s-1"), Served::Yes);
    // Another machine, or a certificate that is not this machine's.
    // A certificate no row has for this machine is unknown, not revoked (after a takeover from an older copy the new hub may not know a
    // machine nobody revoked): a grant refusal, and the copy is kept.
    assert_eq!(on_reader("build", "s-1"), Served::No { withdrawal: None });
    assert_eq!(on_reader("laptop", "s-9"), Served::No { withdrawal: None });
    // The signer removed: no longer in force, and no signed withdrawal to show.
    hub.store()
        .lock()
        .unwrap()
        .execute(
            "UPDATE user_devices SET revoked_ms = 50 WHERE device_id = 'browser-1'",
            [],
        )
        .unwrap();
    assert!(!hub.standby_in_force("laptop", NOW));
    assert_eq!(on_reader("laptop", "s-1"), Served::No { withdrawal: None });
    hub.store()
        .lock()
        .unwrap()
        .execute(
            "UPDATE user_devices SET revoked_ms = 0 WHERE device_id = 'browser-1'",
            [],
        )
        .unwrap();
    assert_eq!(on_reader("laptop", "s-1"), Served::Yes);
    // Withdrawn: refused with the signed withdrawal.
    grant(&hub, &owner, "laptop", false, 20);
    assert!(!hub.standby_in_force("laptop", NOW));
    match on_reader("laptop", "s-1") {
        Served::No {
            withdrawal: Some(w),
        } => assert!(!w.allowed && w.serial == 2 && w.signature.len() == 64),
        other => panic!("{other:?}"),
    }
    // Allowed again, then the machine revoked: refused.
    grant(&hub, &owner, "laptop", true, 30);
    assert_eq!(on_reader("laptop", "s-1"), Served::Yes);
    hub.store()
        .lock()
        .unwrap()
        .execute(
            "UPDATE devices SET revoked_ms = 40 WHERE serial = 's-1'",
            [],
        )
        .unwrap();
    assert!(!hub.standby_in_force("laptop", NOW));
    assert_eq!(on_reader("laptop", "s-1"), Served::Revoked);
    // A read that fails is an error, never a revocation (agent-113's review: a standby deletes its copy on a revocation).
    hub.store()
        .lock()
        .unwrap()
        .execute_batch("ALTER TABLE devices RENAME TO devices_away")
        .unwrap();
    assert!(served(
        &reader,
        hub.standby_kept("laptop").as_ref(),
        "laptop",
        "s-1",
        NOW
    )
    .is_err());
}

/// Marks a hub with what must never leave it and what the copy carries on purpose: files of its folder that look like keys and tokens,
/// and rows of the tables an export leaves out (`absent`), and rows of the exported tables that hold hashes or settings (`present`:
/// the session and metrics token hashes are SHA-256 of random tokens, settings is documented in T109).
pub(crate) struct Markers {
    pub absent: Vec<&'static [u8]>,
    pub present: Vec<&'static [u8]>,
}

pub(crate) fn mark(hub: &Hub, dir: &Path) -> Markers {
    for (file, marker) in [
        (
            "ca.key",
            "-----BEGIN PRIVATE KEY-----\nMARKER-CA-KEY\n-----END PRIVATE KEY-----\n",
        ),
        ("token", "MARKER-TOKEN-0123456789"),
        (
            "server-key.pem",
            "-----BEGIN EC PRIVATE KEY-----\nMARKER-SERVER-KEY\n-----END EC PRIVATE KEY-----\n",
        ),
    ] {
        std::fs::write(dir.join(file), marker).unwrap();
    }
    hub.store()
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO enrollment_codes (code_hash, expires_ms) VALUES (CAST('MARKER-ENROLL-CODE' AS BLOB), 9999999999999);
             INSERT INTO signin_codes (code_hash, expires_ms) VALUES (CAST('MARKER-SIGNIN-CODE' AS BLOB), 9999999999999);
             INSERT INTO settings (key, value) VALUES ('marker.setting', CAST('MARKER-SETTING' AS BLOB));
             INSERT INTO sessions (token_hash, created_ms, expires_ms) VALUES (CAST('MARKER-SESSION-HASH' AS BLOB), 1, 9999999999999);
             INSERT INTO metrics_tokens (name, token_hash, created_ms, expires_ms, last_used_ms, revoked_ms)
                 VALUES ('marker', CAST('MARKER-METRICS-HASH' AS BLOB), 1, 9999999999999, 0, 0);",
        )
        .unwrap();
    Markers {
        absent: vec![
            b"MARKER-CA-KEY",
            b"MARKER-TOKEN",
            b"MARKER-SERVER-KEY",
            b"PRIVATE KEY",
            b"MARKER-ENROLL-CODE",
            b"MARKER-SIGNIN-CODE",
        ],
        present: vec![
            b"MARKER-SETTING",
            b"MARKER-SESSION-HASH",
            b"MARKER-METRICS-HASH",
        ],
    }
}

fn holds(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}

/// The snapshot is the export's allow-list made from a reader: no row of a table that is not exported, none of the hub folder's
/// files, nothing that looks like a key, and the exported hashes and settings as documented; its digests are its tables'; it is
/// deleted when dropped; the hub's database file is owner-only and its folder private, and the reader still opens it (WAL's `-shm`
/// included). Left-over snapshots go only at the hub's start (`clear_snapshots`), never when another is made.
#[test]
fn the_snapshot_carries_the_export_only_and_goes_away() {
    let dir = Scratch::new("snapshot");
    let (hub, _) = hub_with_standby(&dir.0);
    let db = dir.0.join("hub.db");
    let markers = mark(&hub, &dir.0);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(0o700)).unwrap();
        for f in ["hub.db", "hub.db-wal", "hub.db-shm"] {
            if dir.0.join(f).exists() {
                std::fs::set_permissions(dir.0.join(f), std::fs::Permissions::from_mode(0o600))
                    .unwrap();
            }
        }
    }
    let snap_dir = snapshot_dir(&db).unwrap();
    std::fs::write(snap_dir.join("left-over.db"), b"x").unwrap();
    let snap = make_snapshot(&db, &snapshot_dir(&db).unwrap()).unwrap();
    assert!(
        snap_dir.join("left-over.db").exists(),
        "making one never removes another's"
    );
    clear_snapshots(&db).unwrap();
    assert!(
        !snap_dir.join("left-over.db").exists(),
        "the hub's start clears what was left"
    );
    drop(snap);
    let snap = make_snapshot(&db, &snap_dir).unwrap();
    assert!(snap.path.starts_with(&dir.0));
    let bytes = std::fs::read(&snap.path).unwrap();
    assert_eq!(bytes.len() as u64, snap.size);
    assert_eq!(Sha256::digest(&bytes).to_vec(), snap.sha256);
    for needle in &markers.absent {
        assert!(
            !holds(&bytes, needle),
            "{} in the snapshot",
            String::from_utf8_lossy(needle)
        );
    }
    for needle in &markers.present {
        assert!(
            holds(&bytes, needle),
            "{} not in the snapshot",
            String::from_utf8_lossy(needle)
        );
    }
    let conn = crate::store::open_reader(&snap.path).unwrap();
    for t in ["enrollment_codes", "signin_codes"] {
        let n: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{t}");
    }
    assert_eq!(snap.last_pos, last_pos(&conn).unwrap());
    assert!(snap.last_pos > 0, "the grant is an event");
    for t in fed_tables() {
        assert_eq!(snap.digests[t], table_digest(&conn, t).unwrap(), "{t}");
    }
    drop(conn);
    let path = snap.path.clone();
    drop(snap);
    assert!(!path.exists());
}

/// An export that cannot be made leaves nothing behind, and a file already at its place is never touched (agent-113's review).
#[test]
fn a_failed_export_leaves_no_copy_and_touches_no_file() {
    let dir = Scratch::new("export-fails");
    let (_hub, _) = hub_with_standby(&dir.0);
    let reader = crate::store::open_reader(&dir.0.join("hub.db")).unwrap();
    let there = dir.0.join("there.db");
    std::fs::write(&there, b"kept").unwrap();
    assert!(crate::store::export_from(&reader, &there).is_err());
    assert_eq!(std::fs::read(&there).unwrap(), b"kept");
    // A folder that does not exist: VACUUM INTO fails, nothing is left.
    let nowhere = dir.0.join("no-such-folder").join("x.db");
    assert!(crate::store::export_from(&reader, &nowhere).is_err());
    assert!(!nowhere.exists());
}

/// ADR-0086 Amendment D (agent-193): the hub stores what a machine sent, and the standby stores the stream's re-encoding, so the stored
/// bytes of one same event differ when it carries a field this build does not know, does not decode, or states another number or time
/// than the log's columns. The last-event hash is taken over the stream's form, so the two sides agree on it all the same; it differs
/// for any other event.
#[test]
fn the_last_event_hash_is_the_same_on_the_hub_and_on_a_streamed_copy() {
    use crate::store::{EventStore, StoredEvent};
    use prost::Message;
    let scratch = Scratch::new("last-event");
    let hub = SqliteStore::open(&scratch.0.join("hub.db")).unwrap();
    let copy = SqliteStore::open(&scratch.0.join("copy.db")).unwrap();
    let known = agora_protocol::v1::Event {
        producer_id: "n1".into(),
        seq: 1,
        at_ms: 1001,
        body: Some(agora_protocol::v1::event::Body::NodeOnline(
            agora_protocol::v1::NodeOnline {
                node_id: "n1".into(),
                hostname: "h".into(),
                ..Default::default()
            },
        )),
    }
    .encode_to_vec();
    // A field this build does not know (a newer machine's), after the known ones.
    let mut unknown = known.clone();
    prost::encoding::encode_key(9_999, prost::encoding::WireType::Varint, &mut unknown);
    prost::encoding::encode_varint(7, &mut unknown);
    // The payload says another time than the column.
    let mut other_time = agora_protocol::v1::Event::decode(known.as_slice()).unwrap();
    other_time.at_ms = 5;
    let payloads: Vec<(&str, Vec<u8>)> = vec![
        ("known", known.clone()),
        ("unknown field", unknown),
        ("undecodable", vec![0xff, 0xff]),
        ("other time", other_time.encode_to_vec()),
    ];
    for (i, (_, payload)) in payloads.iter().enumerate() {
        let seq = i as u64 + 1;
        hub.append("n1", seq, 1000 + seq, payload).unwrap();
    }
    // What the stream carries, stored as the standby stores it (`standby_copy::Copy::events`).
    let streamed: Vec<StoredEvent> = {
        let conn = hub.lock().unwrap();
        (1..=payloads.len() as u64)
            .map(|pos| {
                let e = stream_event(event_at(&conn, pos).unwrap().unwrap());
                StoredEvent {
                    pos,
                    producer: e.producer_id.clone(),
                    seq: e.seq,
                    at_ms: e.at_ms,
                    payload: e.encode_to_vec(),
                }
            })
            .collect()
    };
    copy.append_replica(&streamed).unwrap().unwrap();
    let (h, c) = (hub.lock().unwrap(), copy.lock().unwrap());
    for (i, (name, _)) in payloads.iter().enumerate() {
        let pos = i as u64 + 1;
        let (on_hub, on_copy) = (
            event_at(&h, pos).unwrap().unwrap(),
            event_at(&c, pos).unwrap().unwrap(),
        );
        if *name != "known" {
            assert_ne!(
                on_hub.payload, on_copy.payload,
                "{name}: the stored bytes differ"
            );
        }
        assert_eq!(
            last_event_hash(Some(on_hub)),
            last_event_hash(Some(on_copy)),
            "{name}"
        );
    }
    // Another event at the position, or the same at another one, is another hash; no event is the empty one.
    let first = event_at(&h, 1).unwrap().unwrap();
    let hash = last_event_hash(Some(first.clone()));
    assert_eq!(hash.len(), 32);
    for changed in [
        StoredEvent {
            pos: 2,
            ..first.clone()
        },
        StoredEvent {
            producer: "n2".into(),
            ..first.clone()
        },
        StoredEvent {
            seq: 9,
            ..first.clone()
        },
        StoredEvent {
            at_ms: 9,
            ..first.clone()
        },
        StoredEvent {
            payload: payloads[2].1.clone(),
            ..first.clone()
        },
    ] {
        assert_ne!(last_event_hash(Some(changed)), hash);
    }
    assert!(last_event_hash(None).is_empty());
    assert!(event_at(&h, 0).unwrap().is_none());
    assert!(event_at(&h, 99).unwrap().is_none());
}

/// The hash is its documented bytes (docs/specs/protocol.md "Replication").
#[test]
fn the_last_event_hash_is_its_documented_bytes() {
    use crate::store::StoredEvent;
    use prost::Message;
    let e = StoredEvent {
        pos: 7,
        producer: "n1".into(),
        seq: 3,
        at_ms: 1003,
        payload: vec![0xff],
    };
    let carried = stream_event(e.clone()).encode_to_vec();
    let mut want = Sha256::new();
    want.update(b"agora-replica-last-event-v1\0");
    want.update(7u64.to_be_bytes());
    want.update(2u64.to_be_bytes());
    want.update(b"n1");
    want.update(3u64.to_be_bytes());
    want.update(1003u64.to_be_bytes());
    want.update((carried.len() as u64).to_be_bytes());
    want.update(&carried);
    assert_eq!(last_event_hash(Some(e)), want.finalize().to_vec());
}
