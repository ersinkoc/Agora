//! ADR-0155 slice 2 schema supplement (t-2128, docs/reviews/2026-12-06-t2128-schema-supplement.md): golden fixtures for the grant on the
//! team (`ProjectTeam.grant` 5, `TeamChanged.grant` 9 and `grant_ended` 10), the leader's give (`TaskDispatch.leader_give` 8,
//! `TeamLeaderGive`) and the hub's team statement (`CommandRequest.team_statement` 201) in `schema/fixtures/team-grant-supplement/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test team_grant_supplement`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/team-grant-supplement")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.ProjectTeam" => re::<v1::ProjectTeam>(bin),
        "agora.v1.TeamChanged" => re::<v1::TeamChanged>(bin),
        "agora.v1.TaskDispatch" => re::<v1::TaskDispatch>(bin),
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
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
    assert_eq!(seen, 5, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

/// The fields are numbered as the approved supplement numbers them; the statement's arm is 201, because 199 (the number the supplement
/// was written with) was published for `TaskTransfer` first.
#[test]
fn the_supplement_fields_keep_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(field)
            .map(|f| f.number())
    };
    assert_eq!(number("agora.v1.ProjectTeam", "grant"), Some(5));
    assert_eq!(number("agora.v1.TeamChanged", "grant"), Some(9));
    assert_eq!(number("agora.v1.TeamChanged", "grant_ended"), Some(10));
    assert_eq!(number("agora.v1.TaskDispatch", "leader_give"), Some(8));
    assert_eq!(
        number("agora.v1.CommandRequest", "team_statement"),
        Some(201)
    );
    assert_eq!(
        number("agora.v1.CommandRequest", "task_transfer"),
        Some(199)
    );
    assert_eq!(number("agora.v1.TeamLeaderGive", "team_version"), Some(1));
    assert_eq!(number("agora.v1.TeamLeaderGive", "from_run_id"), Some(2));
    assert_eq!(number("agora.v1.TeamLeaderGive", "grant"), Some(3));
}

/// The typed messages read what the fixtures carry: the grant on the team and in a give is the grant fixture's, an end is a flag, and
/// the statement is a full restatement.
#[test]
fn the_typed_messages_read_the_grant_the_give_and_the_statement() {
    let grant = v1::TeamGrant::decode(
        std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../schema/fixtures/team-grant/agora.v1.TeamGrant.default_actions.bin"),
        )
        .expect("grant bin")
        .as_slice(),
    )
    .expect("grant");
    let team = v1::ProjectTeam::decode(bin("agora.v1.ProjectTeam.with_grant.bin").as_slice())
        .expect("team");
    assert_eq!(team.grant.as_deref(), Some(&grant));
    let issued = v1::TeamChanged::decode(bin("agora.v1.TeamChanged.grant_issued.bin").as_slice())
        .expect("issued");
    assert!(issued.grant.is_some() && !issued.grant_ended);
    let ended = v1::TeamChanged::decode(bin("agora.v1.TeamChanged.grant_ended.bin").as_slice())
        .expect("ended");
    assert!(ended.grant.is_none() && ended.grant_ended);
    let give = v1::TaskDispatch::decode(bin("agora.v1.TaskDispatch.leader_give.bin").as_slice())
        .expect("give")
        .leader_give
        .expect("leader_give");
    assert_eq!(
        (
            give.team_version,
            give.from_run_id.len(),
            give.grant.as_ref()
        ),
        (7, 16, Some(&grant))
    );
    let r =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.team_statement.bin").as_slice())
            .expect("request");
    let Some(v1::command_request::Command::TeamStatement(statement)) = r.command else {
        panic!("not a team statement: {:?}", r.command);
    };
    assert!(statement.full && statement.local_board_node_id.is_empty());
    assert_eq!(statement.grant.as_deref(), Some(&grant));
}
