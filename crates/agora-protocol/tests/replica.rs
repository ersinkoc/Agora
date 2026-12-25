//! ADR-0086 step 4 (t-947 slice 4a): golden fixtures for the replication messages (`replica.proto`) in `schema/fixtures/replica/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`, the role and the frame kinds of a standby's connection. A fixture is never edited,
//! only added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test replica`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::frame::kinds;
use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/replica")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.ReplicaHello" => re::<v1::ReplicaHello>(bin),
        "agora.v1.ReplicaWelcome" => re::<v1::ReplicaWelcome>(bin),
        "agora.v1.ReplicaRefused" => re::<v1::ReplicaRefused>(bin),
        "agora.v1.ReplicaEvents" => re::<v1::ReplicaEvents>(bin),
        "agora.v1.ReplicaSnapshotChunk" => re::<v1::ReplicaSnapshotChunk>(bin),
        "agora.v1.ReplicaTable" => re::<v1::ReplicaTable>(bin),
        "agora.v1.ReplicaAck" => re::<v1::ReplicaAck>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

/// The fixture's JSON with every number in its proto3 JSON string form (allowed for every numeric type). In a workspace build another
/// crate turns on serde_json's `arbitrary_precision`, which hands a number to a `double` field as a map (CI run 47248835085); a string
/// reads the same either way, and the fixture itself stays as published.
fn numbers_as_strings(json: &str) -> String {
    fn walk(v: serde_json::Value) -> serde_json::Value {
        use serde_json::Value;
        match v {
            Value::Number(n) => Value::String(n.to_string()),
            Value::Array(a) => Value::Array(a.into_iter().map(walk).collect()),
            Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, walk(v))).collect()),
            other => other,
        }
    }
    walk(serde_json::from_str(json).expect("json")).to_string()
}

#[test]
fn the_replication_messages_round_trip_and_decode_in_the_typed_message() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = 0;
    for entry in std::fs::read_dir(dir()).expect("read dir") {
        let path = entry.expect("entry").path();
        let file = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        if !file.starts_with("agora.v1.") || !file.ends_with(".json") {
            continue;
        }
        seen += 1;
        let message = file.split('.').take(3).collect::<Vec<_>>().join(".");
        let desc = pool.get_message_by_name(&message).expect("message");
        let json = numbers_as_strings(&std::fs::read_to_string(&path).expect("read json"));
        let mut de = serde_json::Deserializer::from_str(&json);
        let from_json = DynamicMessage::deserialize(desc.clone(), &mut de).expect("parse json");
        let bin_path = path.with_extension("bin");
        if write && !bin_path.exists() {
            std::fs::write(&bin_path, from_json.encode_to_vec()).expect("write bin");
        }
        let bin = std::fs::read(&bin_path).expect("read bin (run with AGORA_WRITE_FIXTURES=1)");
        assert_eq!(
            from_json.encode_to_vec(),
            bin,
            "{path:?}: JSON differs from binary"
        );
        let decoded = DynamicMessage::decode(desc.clone(), bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        assert_eq!(
            typed_reencode(&message, &bin),
            bin,
            "{path:?}: typed re-encode differs"
        );
    }
    assert_eq!(seen, 13, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

#[test]
fn the_typed_messages_read_the_replication_fields() {
    use v1::replica_cell::Value;
    let hello = v1::ReplicaHello::decode(bin("agora.v1.ReplicaHello.continuing.bin").as_slice())
        .expect("hello");
    assert_eq!(
        (
            hello.after_pos,
            hello.audit_after_id,
            hello.chain_after_seq,
            hello.schema_version
        ),
        (146_350, 325_681, 331_090, 26)
    );
    let cold =
        v1::ReplicaHello::decode(bin("agora.v1.ReplicaHello.cold.bin").as_slice()).expect("cold");
    assert!(cold.group_id.is_empty() && cold.after_pos == 0);
    let refused =
        v1::ReplicaRefused::decode(bin("agora.v1.ReplicaRefused.withdrawn.bin").as_slice())
            .expect("refused");
    let w = refused.withdrawal.expect("the signed withdrawal");
    assert!(!w.allowed && w.serial == 2 && w.signature.len() == 64);
    assert_eq!(
        refused.error.expect("error").code,
        "hub.standby_not_allowed"
    );
    let plain =
        v1::ReplicaRefused::decode(bin("agora.v1.ReplicaRefused.not_allowed.bin").as_slice())
            .expect("plain refusal");
    assert!(plain.withdrawal.is_none());
    let events = v1::ReplicaEvents::decode(bin("agora.v1.ReplicaEvents.two.bin").as_slice())
        .expect("events");
    let at: Vec<(u64, &str, u64)> = events
        .events
        .iter()
        .map(|p| {
            let e = p.event.as_ref().expect("event");
            (p.pos, e.producer_id.as_str(), e.seq)
        })
        .collect();
    assert_eq!(
        at,
        vec![(146_351, "laptop", 9001), (146_352, "hub", 40_211)]
    );
    let chunk =
        v1::ReplicaSnapshotChunk::decode(bin("agora.v1.ReplicaSnapshotChunk.last.bin").as_slice())
            .expect("chunk");
    assert!(
        chunk.last
            && chunk.sha256.len() == 32
            && chunk.offset + chunk.bytes.len() as u64 == chunk.size
    );
    let table =
        v1::ReplicaTable::decode(bin("agora.v1.ReplicaTable.whole.bin").as_slice()).expect("table");
    assert!(!table.append && table.last && table.digest.len() == 32);
    let cells: Vec<Option<Value>> = table.rows[0]
        .cells
        .iter()
        .map(|c| c.value.clone())
        .collect();
    assert_eq!(
        cells,
        vec![
            Some(Value::Text("ayse".into())),
            Some(Value::Text("member".into())),
            Some(Value::Integer(1_764_800_000_000)),
            Some(Value::Real(0.5)),
            Some(Value::Blob(vec![0, 1, 2])),
            Some(Value::Null(true)),
        ]
    );
    assert_eq!(table.columns.len(), cells.len());
    let tail =
        v1::ReplicaTable::decode(bin("agora.v1.ReplicaTable.append.bin").as_slice()).expect("tail");
    assert!(tail.append && tail.name == "audit_chain" && tail.rows.len() == 2);
    assert!(
        !tail.round_last,
        "a fixture from before the field reads as not the round's last frame"
    );
    let ends = v1::ReplicaTable::decode(bin("agora.v1.ReplicaTable.round_last.bin").as_slice())
        .expect("a round's last frame");
    assert!(ends.round_last && ends.append && ends.last && ends.feed_seq == 814);
    let ack = v1::ReplicaAck::decode(bin("agora.v1.ReplicaAck.after_commit.bin").as_slice())
        .expect("ack");
    assert_eq!(
        (ack.pos, ack.feed_seq, ack.audit_id, ack.chain_seq),
        (146_352, 813, 325_682, 331_092)
    );
}

/// A standby's connection says so in its `Hello`; the number is fixed for good.
#[test]
fn the_standby_role_is_four() {
    assert_eq!(v1::Role::Standby as i32, 4);
    assert_eq!(v1::Role::try_from(4), Ok(v1::Role::Standby));
}

/// The replication kinds sit on stream 2 above its other kinds, so no frame is read as both, and only they are replica kinds.
#[test]
fn the_replication_kinds_are_their_own_on_stream_two() {
    let replica = [
        kinds::REPLICA_HELLO,
        kinds::REPLICA_WELCOME,
        kinds::REPLICA_REFUSED,
        kinds::REPLICA_EVENTS,
        kinds::REPLICA_SNAPSHOT_CHUNK,
        kinds::REPLICA_TABLE,
        kinds::REPLICA_ACK,
        // t-3558. 17 between them is a node's link's.
        kinds::REPLICA_MEMBERS,
    ];
    assert_eq!(replica, [10, 11, 12, 13, 14, 15, 16, 18]);
    let others = [
        kinds::EVENT,
        kinds::EVENT_ACK,
        kinds::SUBSCRIBE,
        kinds::SNAPSHOT,
        kinds::POSITIONED_EVENT,
        kinds::PAIR_REQUESTED,
        kinds::PAIR_DECIDED,
        kinds::EVENT_REFUSED,
    ];
    for k in 0..=u8::MAX {
        assert_eq!(kinds::is_replica(k), replica.contains(&k), "kind {k}");
    }
    for k in others {
        assert!(!kinds::is_replica(k), "stream 2's kind {k}");
    }
}

/// ADR-0086 Amendment D (t-2320): the copy's last-event hash in its hello and the hub's head with its events.
#[test]
fn the_typed_messages_read_the_head_fields() {
    let hello = v1::ReplicaHello::decode(bin("agora.v1.ReplicaHello.with_hash.bin").as_slice())
        .expect("hello");
    assert_eq!(hello.after_pos, 146_350);
    assert_eq!(hello.last_event_hash.len(), 32);
    let old = v1::ReplicaHello::decode(bin("agora.v1.ReplicaHello.continuing.bin").as_slice())
        .expect("an older standby's hello");
    assert!(old.last_event_hash.is_empty());
    let events = v1::ReplicaEvents::decode(bin("agora.v1.ReplicaEvents.with_head.bin").as_slice())
        .expect("events");
    assert_eq!((events.events.len(), events.head_pos), (1, 146_360));
    let old = v1::ReplicaEvents::decode(bin("agora.v1.ReplicaEvents.two.bin").as_slice())
        .expect("an older hub's events");
    assert_eq!(old.head_pos, 0);
}
