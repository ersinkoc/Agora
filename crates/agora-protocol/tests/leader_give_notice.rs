//! t-6239 (ADR-0130 Amendment B, decision 13 a): golden fixtures for a person's notice of a task their leader gave
//! (`PersonalNotice.by_leader` 7) in `schema/fixtures/leader-give-notice/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is
//! never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test leader_give_notice`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/leader-give-notice")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.PersonalNotice" => re::<v1::PersonalNotice>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_notice_fixtures_round_trip_and_decode_in_the_typed_message() {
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
fn the_typed_message_reads_who_gave_and_an_older_notice_reads_the_person() {
    let by_leader =
        v1::PersonalNotice::decode(bin("agora.v1.PersonalNotice.by_leader.bin").as_slice())
            .expect("notice");
    assert!(by_leader.by_leader);
    let by_person =
        v1::PersonalNotice::decode(bin("agora.v1.PersonalNotice.by_person.bin").as_slice())
            .expect("notice");
    assert!(!by_person.by_leader);
    // A notice written before the field (the published v1 fixture) reads false: the person gave it.
    let older = v1::PersonalNotice::decode(
        include_bytes!("../../../schema/fixtures/v1/agora.v1.PersonalNotice.bin").as_slice(),
    )
    .expect("older notice");
    assert!(!older.by_leader);
}

/// The number the decision gives: a field moved would break every peer of another version.
#[test]
fn the_by_leader_field_has_its_number() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let f = pool
        .get_message_by_name("agora.v1.PersonalNotice")
        .expect("message")
        .get_field_by_name("by_leader")
        .expect("field");
    assert_eq!(f.number(), 7);
}
