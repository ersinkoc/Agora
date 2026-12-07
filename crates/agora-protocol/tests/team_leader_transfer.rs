//! t-3205 S11 schema supplement (ADR-0156 slice 3, docs/reviews/2026-12-07-t3205-s11-schema-supplement.md): golden fixtures for the
//! leader's hand-on on the shared board (`TeamLeaderTransfer`, `TaskDispatch.leader_transfer` 9, `TaskCheckpointProbe.leader_transfer`
//! 4) in `schema/fixtures/team-leader-transfer/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only
//! added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test team_leader_transfer`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/team-leader-transfer")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.TeamLeaderTransfer" => re::<v1::TeamLeaderTransfer>(bin),
        "agora.v1.TaskDispatch" => re::<v1::TaskDispatch>(bin),
        "agora.v1.TaskCheckpointProbe" => re::<v1::TaskCheckpointProbe>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_supplement_fixtures_round_trip_and_decode_in_the_typed_messages() {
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

/// The fields are numbered as the accepted supplement numbers them.
#[test]
fn the_supplement_fields_keep_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(field)
            .map(|f| f.number())
    };
    assert_eq!(number("agora.v1.TaskDispatch", "leader_give"), Some(8));
    assert_eq!(number("agora.v1.TaskDispatch", "leader_transfer"), Some(9));
    assert_eq!(
        number("agora.v1.TaskCheckpointProbe", "leader_transfer"),
        Some(4)
    );
    for (field, n) in [
        ("team_version", 1),
        ("from_run_id", 2),
        ("grant", 3),
        ("task_id", 4),
        ("replace_claim_revision", 5),
        ("transfer_id", 6),
    ] {
        assert_eq!(
            number("agora.v1.TeamLeaderTransfer", field),
            Some(n),
            "{field}"
        );
    }
}

/// The typed messages read the hand-on the fixtures carry: the same transfer in the dispatch (beside the hub's reference, the outer
/// replaced revision left at zero) and in the probe, its grant holding `move_on_quota`.
#[test]
fn the_typed_messages_read_the_leaders_hand_on() {
    let transfer = v1::TeamLeaderTransfer::decode(
        bin("agora.v1.TeamLeaderTransfer.move_on_quota.bin").as_slice(),
    )
    .expect("transfer");
    assert_eq!(
        (
            transfer.team_version,
            transfer.from_run_id.len(),
            transfer.task_id.as_str(),
            transfer.replace_claim_revision,
            transfer.transfer_id.len(),
        ),
        (7, 16, "t-12", 5, 16)
    );
    let grant = transfer.grant.as_ref().expect("grant");
    assert!(grant.actions.iter().any(|a| a == "move_on_quota"));
    let dispatch =
        v1::TaskDispatch::decode(bin("agora.v1.TaskDispatch.leader_transfer.bin").as_slice())
            .expect("dispatch");
    assert!(dispatch.leader_give.is_none() && dispatch.replace_claim_revision == 0);
    assert_eq!(dispatch.dispatch_ref.len(), 32);
    assert_eq!(dispatch.task_id, transfer.task_id);
    assert_eq!(dispatch.leader_transfer.as_deref(), Some(&transfer));
    let probe = v1::TaskCheckpointProbe::decode(
        bin("agora.v1.TaskCheckpointProbe.leader_transfer.bin").as_slice(),
    )
    .expect("probe");
    assert_eq!(probe.leader_transfer.as_deref(), Some(&transfer));
    assert_eq!(
        probe.checkpoint.as_ref().map(|c| c.claim_revision),
        Some(transfer.replace_claim_revision)
    );
}
