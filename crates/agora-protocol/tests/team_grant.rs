//! ADR-0155 slice 2 (t-2128): golden fixtures for the leader's grant (`TeamGrant`, `TeamGrantSet`, `CommandRequest.team_grant_set` 190,
//! capability `team.leader_give.v1`) in `schema/fixtures/team-grant/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never
//! edited, only added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test team_grant`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/team-grant")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.TeamGrant" => re::<v1::TeamGrant>(bin),
        "agora.v1.TeamGrantSet" => re::<v1::TeamGrantSet>(bin),
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_grant_fixtures_round_trip_and_decode_in_the_typed_messages() {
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

/// The typed grant reads every field, and its signed text is the one the signing vectors fix (so the fixture and the vector describe the
/// same grant).
#[test]
fn the_typed_grant_reads_its_fields_and_signs_the_vectors_bytes() {
    let g = v1::TeamGrant::decode(bin("agora.v1.TeamGrant.default_actions.bin").as_slice())
        .expect("grant");
    let leader = g.leader.clone().expect("leader");
    assert_eq!(
        (
            g.project_id.as_str(),
            leader.node_id.as_str(),
            leader.agent_id.as_str(),
            g.team_version,
            g.actions.clone(),
            g.include_skip_permissions,
            g.expires_at_ms - g.issued_at_ms,
            g.signature.len(),
        ),
        (
            "github.com/acme/shop",
            "laptop",
            "agent-1",
            7,
            vec!["create".to_string(), "give".to_string()],
            false,
            agora_protocol::team_grant::DEFAULT_GRANT_MS,
            64,
        )
    );
    let vectors: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../schema/fixtures/signing/team-grant-v1.json"),
        )
        .expect("vectors"),
    )
    .expect("JSON");
    let hex: String = agora_protocol::team_grant::message_of(&g)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        hex,
        vectors["cases"][0]["signed_hex"].as_str().expect("hex")
    );
    let set =
        v1::TeamGrantSet::decode(bin("agora.v1.TeamGrantSet.end.bin").as_slice()).expect("end");
    assert_eq!(set.change, Some(v1::team_grant_set::Change::End(true)));
}

/// The command is arm 190 of `CommandRequest`, as ADR-0155's approved schema numbers it, and its capability is named.
#[test]
fn the_grant_command_is_arm_190_and_its_capability_is_named() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let req = pool
        .get_message_by_name("agora.v1.CommandRequest")
        .expect("CommandRequest");
    assert_eq!(
        req.get_field_by_name("team_grant_set").map(|f| f.number()),
        Some(190)
    );
    assert!(
        agora_protocol::handshake::NAMED.contains(&agora_protocol::handshake::TEAM_LEADER_GIVE_V1)
    );
    let r =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.team_grant_set.bin").as_slice())
            .expect("request");
    assert!(matches!(
        r.command,
        Some(v1::command_request::Command::TeamGrantSet(_))
    ));
}
