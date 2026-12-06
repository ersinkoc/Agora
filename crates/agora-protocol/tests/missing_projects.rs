//! ADR-0157 Amendment A: golden fixtures for the folders a machine could not open as its projects (`NodeOnline.missing_projects` 12,
//! `NodeSnapshot.missing_projects` 28) in `schema/fixtures/missing-projects/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture
//! is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test missing_projects`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/missing-projects")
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
fn the_missing_folders_round_trip_and_decode_in_the_typed_message() {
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
    assert_eq!(seen, 2, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

#[test]
fn the_typed_messages_read_the_missing_folders_in_order_and_an_older_start_reads_none() {
    let folders = [
        "/Users/fixture/code/moved-away",
        "/Users/fixture/code/no-commit-yet",
    ];
    let ev =
        v1::Event::decode(bin("agora.v1.Event.node_online_missing.bin").as_slice()).expect("event");
    let Some(v1::event::Body::NodeOnline(start)) = ev.body else {
        panic!("a node start");
    };
    assert_eq!(start.missing_projects, folders);
    let node =
        v1::NodeSnapshot::decode(bin("agora.v1.NodeSnapshot.missing_projects.bin").as_slice())
            .expect("node");
    assert_eq!(node.missing_projects, folders);

    // A start written before the field (ADR-0039 Amendment D's fixture) reads an empty list: none missing, today's behaviour.
    let older = v1::Event::decode(
        include_bytes!("../../../schema/fixtures/process-run/agora.v1.Event.process-run.bin")
            .as_slice(),
    )
    .expect("older start");
    let Some(v1::event::Body::NodeOnline(start)) = older.body else {
        panic!("an older node start");
    };
    assert!(start.missing_projects.is_empty());
}

/// The numbers the amendment gives: a field moved would break every peer of another version.
#[test]
fn the_missing_project_fields_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str| {
        let f = pool
            .get_message_by_name(message)
            .expect("message")
            .get_field_by_name("missing_projects")
            .expect("field");
        (f.number(), f.is_list())
    };
    assert_eq!(field("agora.v1.NodeOnline"), (12, true));
    assert_eq!(field("agora.v1.NodeSnapshot"), (28, true));
}
