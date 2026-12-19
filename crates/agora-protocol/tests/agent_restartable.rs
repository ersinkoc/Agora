//! ADR-0060 Amendment C: golden fixtures for the fields appended to `AgentExited` (`restartable`, 3; `resumable`, 4) and
//! `AgentSnapshot` (`restartable`, 71): an ended agent a person may bring back. The fixtures live in `schema/fixtures/agent-restartable/`
//! as `agora.v1.<Message>.<case>.json` plus `.bin`; a fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test agent_restartable`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/agent-restartable")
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
    assert_eq!(seen, 2, "one fixture per case");
}

#[test]
fn the_typed_messages_read_the_new_fields() {
    let e = v1::AgentExited::decode(bin("agora.v1.AgentExited.restartable.bin").as_slice())
        .expect("decode");
    assert_eq!(e.agent_id, "agent-4");
    assert!(e.restartable && e.resumable);
    let s = v1::AgentSnapshot::decode(bin("agora.v1.AgentSnapshot.restartable.bin").as_slice())
        .expect("decode");
    assert!(s.restartable && s.resumable && !s.running && !s.interrupted);
}

#[test]
fn an_exit_from_a_node_that_does_not_say_it_offers_no_restart() {
    // The message as it was published: agent id and exit code only.
    let old = v1::AgentExited {
        agent_id: "agent-4".into(),
        exit_code: 0,
        ..Default::default()
    };
    let back = v1::AgentExited::decode(old.encode_to_vec().as_slice()).expect("decode");
    assert!(!back.restartable && !back.resumable);
}
