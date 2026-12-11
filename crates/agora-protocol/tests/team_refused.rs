//! ADR-0174 schema step: golden fixtures for a machine's refusal of the hub's team (`Event.team_statement_refused` 134,
//! `TeamStatementRefused`, `ProjectTeam.refused_by` 6, `TeamRefusal`) in `schema/fixtures/team-refused/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test team_refused`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/team-refused")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.ProjectTeam" => re::<v1::ProjectTeam>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_refusal_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
    assert_eq!(seen, 4, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

/// The fields are numbered as ADR-0174 and the numbers posted for it say.
#[test]
fn the_refusal_fields_keep_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(field)
            .map(|f| f.number())
    };
    assert_eq!(
        number("agora.v1.Event", "team_statement_refused"),
        Some(134)
    );
    assert_eq!(number("agora.v1.ProjectTeam", "refused_by"), Some(6));
    let refused = "agora.v1.TeamStatementRefused";
    assert_eq!(number(refused, "project_id"), Some(1));
    assert_eq!(number(refused, "node_id"), Some(2));
    assert_eq!(number(refused, "kept_version"), Some(3));
    assert_eq!(number(refused, "hub_version"), Some(4));
    assert_eq!(number(refused, "cleared"), Some(5));
    let refusal = "agora.v1.TeamRefusal";
    assert_eq!(number(refusal, "node_id"), Some(1));
    assert_eq!(number(refusal, "kept_version"), Some(2));
    assert_eq!(number(refusal, "hub_version"), Some(3));
    assert_eq!(number(refusal, "since_ms"), Some(4));
}

/// The typed messages read what the fixtures carry: a refusal, its clearing, a machine of an earlier build that said no kept version,
/// and the team with the machines that refuse it.
#[test]
fn the_typed_messages_read_the_refusal_its_clearing_and_the_team() {
    let refusal = |name: &str| {
        let e = v1::Event::decode(bin(name).as_slice()).expect("event");
        assert_eq!(e.producer_id, "hub");
        match e.body {
            Some(v1::event::Body::TeamStatementRefused(r)) => r,
            other => panic!("not a refusal: {other:?}"),
        }
    };
    let said = refusal("agora.v1.Event.refused.bin");
    assert_eq!(
        (
            said.node_id.as_str(),
            said.kept_version,
            said.hub_version,
            said.cleared
        ),
        ("laptop", 9, 7, false)
    );
    let cleared = refusal("agora.v1.Event.cleared.bin");
    assert!(cleared.cleared);
    assert_eq!((cleared.kept_version, cleared.hub_version), (9, 7));
    assert_eq!(
        refusal("agora.v1.Event.refused_unknown_kept.bin").kept_version,
        0
    );
    let team = v1::ProjectTeam::decode(bin("agora.v1.ProjectTeam.refused_by.bin").as_slice())
        .expect("team");
    assert!(team.local_board_node_id.is_empty() && team.grant.is_none());
    assert_eq!(
        team.refused_by
            .iter()
            .map(|r| (
                r.node_id.as_str(),
                r.kept_version,
                r.hub_version,
                r.since_ms
            ))
            .collect::<Vec<_>>(),
        [
            ("laptop", 9, 7, 1_796_960_000_000),
            ("old-vps", 0, 7, 1_796_960_000_000)
        ]
    );
}
