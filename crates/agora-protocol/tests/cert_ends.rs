//! t-6183 (M7.3): golden fixtures for when a machine's certificate ends (`NodeSnapshot.cert_ends_at_ms` 31) in
//! `schema/fixtures/cert-ends/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the
//! `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test cert_ends`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/cert-ends")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.NodeSnapshot" => re::<v1::NodeSnapshot>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_cert_end_fixtures_round_trip_and_decode_in_the_typed_message() {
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
fn the_typed_message_reads_the_end_and_an_older_hub_reads_not_known() {
    let ends = v1::NodeSnapshot::decode(bin("agora.v1.NodeSnapshot.cert_ends.bin").as_slice())
        .expect("node");
    assert_eq!(ends.cert_ends_at_ms, 1_797_605_800_000);
    let unknown =
        v1::NodeSnapshot::decode(bin("agora.v1.NodeSnapshot.cert_unknown.bin").as_slice())
            .expect("node");
    assert_eq!(unknown.cert_ends_at_ms, 0, "not known");
    // A snapshot written before the field (ADR-0157 Amendment A's fixture) reads 0: not known.
    let older = v1::NodeSnapshot::decode(
        include_bytes!(
            "../../../schema/fixtures/missing-projects/agora.v1.NodeSnapshot.missing_projects.bin"
        )
        .as_slice(),
    )
    .expect("older node");
    assert_eq!(older.cert_ends_at_ms, 0);
}

/// The number the decision gives: a field moved would break every peer of another version.
#[test]
fn the_cert_end_field_has_its_number() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let f = pool
        .get_message_by_name("agora.v1.NodeSnapshot")
        .expect("message")
        .get_field_by_name("cert_ends_at_ms")
        .expect("field");
    assert_eq!(f.number(), 31);
}
