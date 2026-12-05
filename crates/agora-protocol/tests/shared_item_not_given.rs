//! ADR-0122 Amendment B decision 7 (t-2316): golden fixtures for an item an agent was not given (`SharedItemRef.not_given_code` 3,
//! capability `share.items.not_given`) in `schema/fixtures/shared-item-not-given/` as `agora.v1.<Message>.<case>.json` plus `.bin`.
//! A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test shared_item_not_given`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/shared-item-not-given")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.SharedItemRef" => re::<v1::SharedItemRef>(bin),
        "agora.v1.AgentStarted" => re::<v1::AgentStarted>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_not_given_items_round_trip_and_decode_in_the_typed_messages() {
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
fn the_typed_messages_read_why_an_item_was_not_given() {
    let r = v1::SharedItemRef::decode(bin("agora.v1.SharedItemRef.not_given.bin").as_slice())
        .expect("ref");
    assert_eq!(
        (r.name.as_str(), r.not_given_code.as_str()),
        ("review", "skills_not_loaded")
    );
    let s = v1::AgentStarted::decode(bin("agora.v1.AgentStarted.not_given.bin").as_slice())
        .expect("started");
    let items: Vec<_> = s
        .shared_items
        .iter()
        .map(|i| (i.name.as_str(), i.not_given_code.as_str()))
        .collect();
    assert_eq!(items, [("lint", ""), ("review", "skill_policy_file")]);
}

/// A given item is the ref of before: the shared fixture of before this field decodes with it empty, and a given item encodes to the
/// same bytes as before (the field is never written when empty).
#[test]
fn a_given_item_is_the_ref_of_before() {
    let old = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/v1/agora.v1.SharedItemRef.bin"),
    )
    .expect("read the v1 fixture");
    let r = v1::SharedItemRef::decode(old.as_slice()).expect("ref");
    assert!(r.not_given_code.is_empty());
    assert_eq!(r.encode_to_vec(), old);
}

/// The numbers ADR-0122 Amendment B gives: a field moved would break every window and node of another version.
#[test]
fn the_not_given_field_has_its_number() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = pool
        .get_message_by_name("agora.v1.SharedItemRef")
        .expect("message")
        .get_field_by_name("not_given_code")
        .expect("field")
        .number();
    assert_eq!(number, 3);
    assert_eq!(
        agora_protocol::handshake::SHARE_ITEMS_NOT_GIVEN,
        "share.items.not_given"
    );
    assert!(agora_protocol::handshake::NAMED
        .contains(&agora_protocol::handshake::SHARE_ITEMS_NOT_GIVEN));
}
