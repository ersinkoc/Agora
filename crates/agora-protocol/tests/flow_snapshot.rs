//! ADR-0169 (t-6005) schema step: golden fixtures for each board's flow in force in a snapshot (`Snapshot.flows` 19, `FlowInForce`)
//! in `schema/fixtures/flow-snapshot/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To
//! create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test flow_snapshot`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/flow-snapshot")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Snapshot" => re::<v1::Snapshot>(bin),
        "agora.v1.FlowInForce" => re::<v1::FlowInForce>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_flow_snapshot_fixtures_round_trip_and_decode_in_the_typed_messages() {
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

/// The fields are numbered as the numbers posted for t-6005 say.
#[test]
fn the_flow_snapshot_fields_keep_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(field)
            .map(|f| f.number())
    };
    assert_eq!(number("agora.v1.Snapshot", "flows"), Some(19));
    assert_eq!(
        number("agora.v1.FlowInForce", "local_board_node_id"),
        Some(1)
    );
    assert_eq!(number("agora.v1.FlowInForce", "change"), Some(2));
}

/// The typed messages read what the fixtures carry: the owner's snapshot with a machine's enabled flow and the hub's shared board's
/// paused one, each with its statement and actor, and a member's snapshot of the same flows without them.
#[test]
fn the_typed_snapshot_reads_each_boards_flow_and_the_members_cut() {
    let owner =
        v1::Snapshot::decode(bin("agora.v1.Snapshot.flows_owner.bin").as_slice()).expect("owner");
    let member =
        v1::Snapshot::decode(bin("agora.v1.Snapshot.flows_member.bin").as_slice()).expect("member");
    let boards = |s: &v1::Snapshot| {
        s.flows
            .iter()
            .map(|f| {
                let c = f.change.as_ref().expect("change");
                (f.local_board_node_id.clone(), c.state, c.team_version)
            })
            .collect::<Vec<_>>()
    };
    let expected = vec![
        ("laptop".to_string(), v1::FlowState::Enabled as i32, 7),
        (String::new(), v1::FlowState::BudgetSpent as i32, 8),
    ];
    assert_eq!(boards(&owner), expected);
    assert_eq!(boards(&member), expected);
    for f in &owner.flows {
        let c = f.change.as_ref().expect("change");
        assert!(
            c.statement.is_some() && !c.actor_person_id.is_empty() && !c.actor_device_id.is_empty()
        );
    }
    for f in &member.flows {
        let c = f.change.as_ref().expect("change");
        assert!(
            c.statement.is_none() && c.actor_person_id.is_empty() && c.actor_device_id.is_empty()
        );
        assert_eq!(c.flow_sha256.len(), 32);
    }
    let shared =
        v1::FlowInForce::decode(bin("agora.v1.FlowInForce.shared_board_paused.bin").as_slice())
            .expect("shared");
    assert!(shared.local_board_node_id.is_empty());
    assert_eq!(shared, owner.flows[1]);
}
