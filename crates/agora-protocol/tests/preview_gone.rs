//! ADR-0088 Amendment B's schema step (t-11655): the golden fixtures for a suggestion the node withdrew, in
//! `schema/fixtures/preview-gone/` as `agora.v1.Event.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the
//! `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test preview_gone`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::handshake;
use agora_protocol::v1::{self, event};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/preview-gone")
}

#[test]
fn the_fixtures_round_trip_and_read_as_the_adr_says() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let desc = pool.get_message_by_name("agora.v1.Event").expect("Event");
    let mut seen = Vec::new();
    for entry in std::fs::read_dir(dir()).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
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
        let typed = v1::Event::decode(bin.as_slice()).expect("typed");
        assert_eq!(
            typed.encode_to_vec(),
            bin,
            "{path:?}: typed re-encode differs"
        );
        let Some(event::Body::PreviewSuggestionGone(gone)) = typed.body else {
            panic!("{path:?}: not a PreviewSuggestionGone");
        };
        seen.push((
            path.file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned(),
            gone.agent_id,
            gone.port,
        ));
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            (
                "agora.v1.Event.preview-suggestion-gone-machine.json".to_string(),
                String::new(),
                3000
            ),
            (
                "agora.v1.Event.preview-suggestion-gone.json".to_string(),
                "agent-7".to_string(),
                5173
            ),
        ]
    );
}

#[test]
fn the_arm_and_the_capability_are_the_ones_the_adr_names() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let event = pool.get_message_by_name("agora.v1.Event").expect("Event");
    let arm = event
        .get_field_by_name("preview_suggestion_gone")
        .expect("arm");
    assert_eq!(arm.number(), 148);
    assert_eq!(
        handshake::PREVIEW_SUGGEST_GONE_V1,
        "preview.suggest_gone.v1"
    );
    assert!(handshake::NAMED.contains(&handshake::PREVIEW_SUGGEST_GONE_V1));
}
