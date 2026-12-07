//! ADR-0041 Amendment C: golden fixtures for how a machine gates typing into its terminals (`NodeTyping`, Event body 129,
//! `NodeSnapshot.typing` 29) in `schema/fixtures/node-typing/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never
//! edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test node_typing`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/node-typing")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.NodeSnapshot" => re::<v1::NodeSnapshot>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_typing_reports_round_trip_and_decode_in_the_typed_message() {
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
        let json = std::fs::read_to_string(&path).expect("read json");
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
    assert_eq!(seen, 3, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

fn typing_of(name: &str) -> v1::NodeTyping {
    let ev = v1::Event::decode(bin(name).as_slice()).expect("event");
    let Some(v1::event::Body::NodeTyping(typing)) = ev.body else {
        panic!("a typing report");
    };
    typing
}

#[test]
fn the_typed_messages_read_the_mode_and_its_reason_and_an_older_snapshot_reads_none() {
    let free = typing_of("agora.v1.Event.node_typing_free.bin");
    assert_eq!(free.mode(), v1::NodeTypingMode::Free);
    assert!(free.reason.is_empty(), "only UNREAD carries a reason");
    let unread = typing_of("agora.v1.Event.node_typing_unread.bin");
    assert_eq!(unread.mode(), v1::NodeTypingMode::Unread);
    assert_eq!(unread.reason, "policy.signed_commands_unparseable");

    let node =
        v1::NodeSnapshot::decode(bin("agora.v1.NodeSnapshot.typing.bin").as_slice()).expect("node");
    assert_eq!(
        node.typing.as_ref().map(v1::NodeTyping::mode),
        Some(v1::NodeTypingMode::Team)
    );

    // A snapshot written before the field (ADR-0157 Amendment A's fixture) has no report: not known, today's behaviour.
    let older = v1::NodeSnapshot::decode(
        include_bytes!(
            "../../../schema/fixtures/missing-projects/agora.v1.NodeSnapshot.missing_projects.bin"
        )
        .as_slice(),
    )
    .expect("older snapshot");
    assert!(older.typing.is_none());
}

/// The numbers the amendment gives: a field or value moved would break every peer of another version.
#[test]
fn the_typing_report_has_its_numbers_and_capability() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(field)
            .expect("field")
            .number()
    };
    assert_eq!(number("agora.v1.Event", "node_typing"), 129);
    assert_eq!(number("agora.v1.NodeSnapshot", "typing"), 29);
    assert_eq!(number("agora.v1.NodeTyping", "mode"), 1);
    assert_eq!(number("agora.v1.NodeTyping", "reason"), 2);
    let modes = pool
        .get_enum_by_name("agora.v1.NodeTypingMode")
        .expect("enum")
        .values()
        .map(|v| (v.name().to_owned(), v.number()))
        .collect::<Vec<_>>();
    assert_eq!(
        modes,
        [
            ("NODE_TYPING_MODE_UNSPECIFIED".to_owned(), 0),
            ("NODE_TYPING_MODE_ASKS".to_owned(), 1),
            ("NODE_TYPING_MODE_FREE".to_owned(), 2),
            ("NODE_TYPING_MODE_TEAM".to_owned(), 3),
            ("NODE_TYPING_MODE_UNREAD".to_owned(), 4),
        ]
    );
    assert_eq!(agora_protocol::handshake::NODE_TYPING_V1, "node.typing.v1");
    assert!(agora_protocol::handshake::NAMED.contains(&"node.typing.v1"));
}
