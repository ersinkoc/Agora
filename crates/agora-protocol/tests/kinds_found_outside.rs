//! ADR-0069 Amendment B (t-2572): golden fixtures for a kind found in a fixed folder off the node's PATH (`AgentKind.found_outside`
//! 11, capability `kinds.found_outside`) in `schema/fixtures/kinds-found-outside/` as `agora.v1.<Message>.<case>.json` plus `.bin`.
//! A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test kinds_found_outside`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/kinds-found-outside")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.AgentKind" => re::<v1::AgentKind>(bin),
        "agora.v1.AgentKindsResult" => re::<v1::AgentKindsResult>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_found_outside_kinds_round_trip_and_decode_in_the_typed_messages() {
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
fn the_typed_messages_read_where_a_kind_was_found() {
    let k = v1::AgentKind::decode(bin("agora.v1.AgentKind.found_outside.bin").as_slice())
        .expect("kind");
    assert_eq!(
        (k.program.as_str(), k.installed, k.found_outside.as_str()),
        ("codex", false, "~/.bun/bin")
    );
    let r =
        v1::AgentKindsResult::decode(bin("agora.v1.AgentKindsResult.found_outside.bin").as_slice())
            .expect("kinds");
    let kinds: Vec<_> = r
        .kinds
        .iter()
        .map(|k| (k.kind.as_str(), k.installed, k.found_outside.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [("claude-code", true, ""), ("codex", false, "~/.bun/bin")]
    );
}

/// A kind without it is the kind of before: the v1 fixture of before this field decodes with it empty and re-encodes to the same bytes
/// (the field is never written when empty).
#[test]
fn a_kind_without_it_is_the_kind_of_before() {
    let old = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/v1/agora.v1.AgentKind.bin"),
    )
    .expect("read the v1 fixture");
    let k = v1::AgentKind::decode(old.as_slice()).expect("kind");
    assert!(k.found_outside.is_empty());
    assert_eq!(k.encode_to_vec(), old);
}

/// The number ADR-0069 Amendment B gives: a field moved would break every window and node of another version.
#[test]
fn the_found_outside_field_has_its_number() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = pool
        .get_message_by_name("agora.v1.AgentKind")
        .expect("message")
        .get_field_by_name("found_outside")
        .expect("field")
        .number();
    assert_eq!(number, 11);
    assert_eq!(
        agora_protocol::handshake::KINDS_FOUND_OUTSIDE,
        "kinds.found_outside"
    );
    assert!(
        agora_protocol::handshake::NAMED.contains(&agora_protocol::handshake::KINDS_FOUND_OUTSIDE)
    );
}
