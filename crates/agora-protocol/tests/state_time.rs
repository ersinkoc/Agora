//! The Office state-time supplement (docs/reviews/2026-12-06-office-state-time-schema-supplement.md): golden fixtures for
//! `AgentSnapshot.state_since_ms` 62 and `ApprovalSnapshot.requested_at_ms` 10 in `schema/fixtures/state-time/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test state_time`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/state-time")
}

#[test]
fn the_state_times_round_trip_and_decode_in_the_typed_message() {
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
        assert_eq!(message, "agora.v1.Snapshot", "{file}: only snapshots here");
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
        let decoded = DynamicMessage::decode(desc, bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        let typed = v1::Snapshot::decode(bin.as_slice()).expect("typed decode");
        assert_eq!(
            typed.encode_to_vec(),
            bin,
            "{path:?}: typed re-encode differs"
        );
    }
    assert_eq!(seen, 1, "one fixture per case");
}

#[test]
fn the_typed_snapshot_reads_the_state_times_and_an_older_one_reads_zero() {
    let bin = std::fs::read(dir().join("agora.v1.Snapshot.state_time.bin")).expect("read bin");
    let snapshot = v1::Snapshot::decode(bin.as_slice()).expect("snapshot");
    let times: Vec<_> = snapshot
        .agents
        .iter()
        .map(|a| (a.agent_id.as_str(), a.state_since_ms))
        .collect();
    // The second agent's time is unknown: 0, absent on the wire.
    assert_eq!(
        times,
        [
            ("node-fixture/agent-1", 1_796_479_700_000),
            ("node-fixture/agent-2", 0)
        ]
    );
    let approval = snapshot.approvals.first().expect("an approval");
    assert_eq!(approval.requested_at_ms, 1_796_479_700_000);

    // A snapshot written before the fields (ADR-0147 Amendment A's fixture) reads 0: unknown, today's behaviour.
    let older = v1::Snapshot::decode(
        include_bytes!("../../../schema/fixtures/mesh-unread/agora.v1.Snapshot.unread.bin")
            .as_slice(),
    )
    .expect("older snapshot");
    assert!(older.agents.iter().all(|a| a.state_since_ms == 0));
}

/// The numbers the supplement gives: a field moved would break every window of another version.
#[test]
fn the_state_time_fields_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field")
            .number()
    };
    assert_eq!(field("agora.v1.AgentSnapshot", "state_since_ms"), 62);
    assert_eq!(field("agora.v1.ApprovalSnapshot", "requested_at_ms"), 10);
}
