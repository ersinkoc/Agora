//! ADR-0176's schema step: golden fixtures for a flow's use (`FlowUse`, `FlowUseChanged` as `Event` 138, `FlowInForce.use` 3) and a
//! folder's held work in a snapshot (`Snapshot.workspace_held` 20), in `schema/fixtures/flow-use/` as `agora.v1.<Message>.<case>.json`
//! plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test flow_use`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::{gated_events, handshake, v1};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/flow-use")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.FlowInForce" => re::<v1::FlowInForce>(bin),
        "agora.v1.Snapshot" => re::<v1::Snapshot>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

#[test]
fn the_flow_use_fixtures_round_trip_and_decode_in_the_typed_messages() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = Vec::new();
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
        let message = file.split('.').take(3).collect::<Vec<_>>().join(".");
        let desc = pool.get_message_by_name(&message).expect("message");
        let json = std::fs::read_to_string(&path).expect("read json");
        let mut de = serde_json::Deserializer::from_str(&json);
        let from_json = DynamicMessage::deserialize(desc.clone(), &mut de).expect("parse json");
        let bin_path = path.with_extension("bin");
        if write && !bin_path.exists() {
            std::fs::write(&bin_path, from_json.encode_to_vec()).expect("write bin");
        }
        let bytes = std::fs::read(&bin_path).expect("read bin (run with AGORA_WRITE_FIXTURES=1)");
        assert_eq!(
            from_json.encode_to_vec(),
            bytes,
            "{path:?}: JSON differs from binary"
        );
        let decoded = DynamicMessage::decode(desc, bytes.as_slice()).expect("decode bin");
        assert_eq!(
            decoded.encode_to_vec(),
            bytes,
            "{path:?}: re-encode differs"
        );
        assert_eq!(
            typed_reencode(&message, &bytes),
            bytes,
            "{path:?}: typed re-encode differs"
        );
        seen.push(file);
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            "agora.v1.Event.flow_use_changed_checks_left.json",
            "agora.v1.Event.flow_use_changed_hub.json",
            "agora.v1.FlowInForce.with_use.json",
            "agora.v1.Snapshot.workspace_held.json",
        ]
    );
}

/// The numbers ADR-0176 decided, checked free on main before the step.
#[test]
fn the_flow_use_fields_keep_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect(message)
            .get_field_by_name(field)
            .map(|f| f.number())
    };
    assert_eq!(number("agora.v1.Event", "flow_use_changed"), Some(138));
    assert_eq!(number("agora.v1.FlowInForce", "use"), Some(3));
    assert_eq!(number("agora.v1.Snapshot", "workspace_held"), Some(20));
    assert_eq!(number("agora.v1.FlowUse", "tasks_taken"), Some(1));
    assert_eq!(number("agora.v1.FlowUse", "checks_this_hour"), Some(2));
    assert_eq!(number("agora.v1.FlowUseChanged", "project_id"), Some(1));
    assert_eq!(number("agora.v1.FlowUseChanged", "flow_sha256"), Some(2));
    assert_eq!(number("agora.v1.FlowUseChanged", "use"), Some(3));
}

/// The typed messages read what the fixtures carry: the hub's count for a shared flow, a machine's after a check left the hour (no
/// check counted, so `checks_this_hour` is zero on the wire), a flow in force with its use, and a snapshot's held folder.
#[test]
fn the_typed_messages_read_each_count_and_the_held_folder() {
    let use_of = |name: &str| {
        let ev = v1::Event::decode(bin(name).as_slice()).expect("event");
        let Some(v1::event::Body::FlowUseChanged(c)) = ev.body else {
            panic!("{name}: not a flow use");
        };
        assert_eq!(c.flow_sha256.len(), 32, "{name}");
        (ev.producer_id, c.r#use.expect("use"))
    };
    let (producer, hub) = use_of("agora.v1.Event.flow_use_changed_hub.bin");
    assert_eq!(
        (producer.as_str(), hub.tasks_taken, hub.checks_this_hour),
        ("hub", 2, 6)
    );
    let (producer, left) = use_of("agora.v1.Event.flow_use_changed_checks_left.bin");
    assert_eq!(
        (producer.as_str(), left.tasks_taken, left.checks_this_hour),
        ("laptop", 2, 0)
    );
    let f =
        v1::FlowInForce::decode(bin("agora.v1.FlowInForce.with_use.bin").as_slice()).expect("flow");
    assert_eq!(
        f.r#use,
        Some(v1::FlowUse {
            tasks_taken: 2,
            checks_this_hour: 6
        })
    );
    let s = v1::Snapshot::decode(bin("agora.v1.Snapshot.workspace_held.bin").as_slice())
        .expect("snapshot");
    let [held] = s.workspace_held.as_slice() else {
        panic!("one held folder");
    };
    assert_eq!(held.workspace_id, "laptop/directory:/home/a/src/shop");
    assert_eq!(
        (held.held_paths, held.ahead_commits, held.threshold_ms),
        (12, 3, 7_200_000)
    );
}

/// `FlowUseChanged` goes only on a link that agreed `flow.use.v1`, which the protocol names; an older hub gets the event without it.
#[test]
fn a_flow_use_goes_only_where_both_sides_agreed() {
    assert!(handshake::NAMED.contains(&handshake::FLOW_USE_V1));
    let bytes = bin("agora.v1.Event.flow_use_changed_hub.bin");
    assert_eq!(
        gated_events::needed_capability(&bytes),
        Some(handshake::FLOW_USE_V1)
    );
}
