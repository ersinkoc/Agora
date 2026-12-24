//! ADR-0205: golden fixtures for the fields appended to `AgentInterrupted` (`not_brought_back`, 13; `not_brought_back_code`, 14) and
//! `AgentSnapshot` (the same two, 72 and 73): why an agent did not come back at a machine's restart. The fixtures live in
//! `schema/fixtures/not-brought-back/` as `agora.v1.<Message>.<case>.json` plus `.bin`; a fixture is never edited, only added. To create
//! the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test not_brought_back`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/not-brought-back")
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

#[test]
fn the_fixtures_round_trip_and_decode_in_the_typed_messages() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = 0;
    for entry in std::fs::read_dir(dir()).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        seen += 1;
        let file = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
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
    }
    assert_eq!(seen, 3, "one fixture per case");
}

#[test]
fn the_typed_messages_read_the_new_fields() {
    let left =
        v1::AgentInterrupted::decode(bin("agora.v1.AgentInterrupted.not_covered.bin").as_slice())
            .expect("decode");
    assert_eq!(left.not_brought_back, "not_covered");
    assert!(left.not_brought_back_code.is_empty() && left.resumable);
    let refused =
        v1::AgentInterrupted::decode(bin("agora.v1.AgentInterrupted.refused.bin").as_slice())
            .expect("decode");
    let shown = v1::AgentSnapshot::decode(bin("agora.v1.AgentSnapshot.refused.bin").as_slice())
        .expect("decode");
    assert!(shown.interrupted && !shown.running);
    for (why, code) in [
        (&refused.not_brought_back, &refused.not_brought_back_code),
        (&shown.not_brought_back, &shown.not_brought_back_code),
    ] {
        assert_eq!(
            (why.as_str(), code.as_str()),
            ("refused", "agent.folder_changed")
        );
    }
}

#[test]
fn the_fields_have_the_numbers_the_record_gives_them() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    for (message, why, code) in [
        ("agora.v1.AgentInterrupted", 13, 14),
        ("agora.v1.AgentSnapshot", 72, 73),
    ] {
        let m = pool.get_message_by_name(message).expect("message");
        let number = |name| m.get_field_by_name(name).expect("field").number();
        assert_eq!(number("not_brought_back"), why, "{message}");
        assert_eq!(number("not_brought_back_code"), code, "{message}");
    }
}

#[test]
fn an_interruption_from_a_node_that_does_not_say_why_has_no_reason() {
    let old = v1::AgentInterrupted {
        agent_id: "agent-7".into(),
        resumable: true,
        ..Default::default()
    };
    let back = v1::AgentInterrupted::decode(old.encode_to_vec().as_slice()).expect("decode");
    assert!(back.not_brought_back.is_empty() && back.not_brought_back_code.is_empty());
}
