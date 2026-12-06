//! ADR-0156 slice 3 (t-3205 S6b, the maintainer's OK 2026-12-06): golden fixtures for a node board's claim revision,
//! `LocalTaskBoardRow.claim_revision` 11 and `TaskSnapshot.claim_revision` 17, in `schema/fixtures/claim-revision/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test claim_revision`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/claim-revision")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.LocalTaskBoardRow" => re::<v1::LocalTaskBoardRow>(bin),
        "agora.v1.TaskSnapshot" => re::<v1::TaskSnapshot>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_claim_revision_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
        let decoded = DynamicMessage::decode(desc, bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        assert_eq!(
            typed_reencode(&message, &bin),
            bin,
            "{path:?}: typed re-encode differs"
        );
    }
    assert_eq!(seen, 2, "one fixture per case");
}

/// The typed messages read the claim revision; a row or card written before the field reads 0 (not known), today's behaviour.
#[test]
fn the_typed_messages_read_the_claim_revision_and_an_older_one_reads_zero() {
    let read = |name: &str| std::fs::read(dir().join(name)).expect("read bin");
    let row =
        v1::LocalTaskBoardRow::decode(read("agora.v1.LocalTaskBoardRow.claimed.bin").as_slice())
            .expect("row");
    assert_eq!((row.task_id.as_str(), row.claim_revision), ("t-7", 12));
    let card =
        v1::TaskSnapshot::decode(read("agora.v1.TaskSnapshot.node_board_claimed.bin").as_slice())
            .expect("card");
    assert_eq!(
        (card.local_board_node_id.as_str(), card.claim_revision),
        ("node-fixture", 12)
    );
    let older = v1::LocalTaskBoardRow {
        task_id: "t-7".into(),
        claimed_by_agent_id: "node-fixture/agent-1".into(),
        ..Default::default()
    }
    .encode_to_vec();
    assert_eq!(
        v1::LocalTaskBoardRow::decode(older.as_slice())
            .expect("older row")
            .claim_revision,
        0
    );
}

/// The numbers the maintainer approved: a field moved would break every window and node of another version.
#[test]
fn the_claim_revision_fields_have_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = |message: &str, name: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(name)
            .expect("field")
            .number()
    };
    assert_eq!(field("agora.v1.LocalTaskBoardRow", "claim_revision"), 11);
    assert_eq!(field("agora.v1.TaskSnapshot", "claim_revision"), 17);
}
