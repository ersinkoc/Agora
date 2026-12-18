//! ADR-0155 Amendment B schema step (t-10723): the golden fixture for a refused carried give (`Event.team_give_refused` 142,
//! `TeamGiveRefused`) in `schema/fixtures/team-give-refused/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never
//! edited, only added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test
//! team_give_refused`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/team-give-refused")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_give_refusal_fixture_round_trips_and_decodes_in_the_typed_message() {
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
    assert_eq!(seen, 1, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

/// The fields are numbered as ADR-0155 Amendment B and the numbers the maintainer approved say.
#[test]
fn the_give_refusal_fields_keep_their_numbers() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect("message")
            .get_field_by_name(field)
            .map(|f| f.number())
    };
    assert_eq!(number("agora.v1.Event", "team_give_refused"), Some(142));
    let refused = "agora.v1.TeamGiveRefused";
    assert_eq!(number(refused, "project_id"), Some(1));
    assert_eq!(number(refused, "task_id"), Some(2));
    assert_eq!(number(refused, "node_id"), Some(3));
    assert_eq!(number(refused, "agent_id"), Some(4));
    assert_eq!(number(refused, "code"), Some(5));
}

/// The typed message reads what the fixture carries: the hub's word that a carried give waits for the owner's grant.
#[test]
fn the_typed_message_reads_the_refused_give() {
    let e = v1::Event::decode(bin("agora.v1.Event.grant_required.bin").as_slice()).expect("event");
    assert_eq!(e.producer_id, "hub");
    let Some(v1::event::Body::TeamGiveRefused(r)) = e.body else {
        panic!("not a refused give: {:?}", e.body);
    };
    assert_eq!(
        (
            r.project_id.as_str(),
            r.task_id.as_str(),
            r.node_id.as_str(),
            r.agent_id.as_str(),
            r.code.as_str()
        ),
        (
            "github.com/acme/shop",
            "t-42",
            "laptop",
            "a-3",
            "approval.grant_required"
        )
    );
}
