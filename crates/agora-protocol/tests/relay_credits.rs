//! ADR-0139: golden fixtures for the field appended to `Subscribe` (`relay_credits`) and for `RelayCredit`, the window's credit on
//! control stream 0, kind 7. The fixtures in `schema/fixtures/v1` are never edited; these live in `schema/fixtures/relay-credits/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added.
//! To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test relay_credits`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::frame::kinds;
use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/relay-credits")
}

#[test]
fn each_fixture_round_trips_and_decodes_in_the_typed_message() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = Vec::new();
    for entry in std::fs::read_dir(dir()).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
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
        let decoded = DynamicMessage::decode(desc, bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        match message.as_str() {
            "agora.v1.Subscribe" => {
                let s = v1::Subscribe::decode(bin.as_slice()).expect("typed decode");
                assert!(s.relay_credits, "{path:?}");
                assert_eq!(s.encode_to_vec(), bin, "{path:?}: typed re-encode differs");
            }
            "agora.v1.RelayCredit" => {
                let c = v1::RelayCredit::decode(bin.as_slice()).expect("typed decode");
                assert_eq!(c.bytes, 65536, "{path:?}");
                assert_eq!(c.encode_to_vec(), bin, "{path:?}: typed re-encode differs");
            }
            other => panic!("unexpected fixture {other}"),
        }
        seen.push(message);
    }
    seen.sort();
    assert_eq!(seen, ["agora.v1.RelayCredit", "agora.v1.Subscribe"]);
}

/// An older window's `Subscribe` (no field 2) still decodes, as not paced; the credit's frame kind is the next free one on stream 0.
#[test]
fn an_older_subscribe_is_not_paced_and_the_credit_kind_follows_pong() {
    let old = v1::Subscribe {
        after_pos: Some(7),
        relay_credits: false,
        ..Default::default()
    }
    .encode_to_vec();
    assert!(
        !v1::Subscribe::decode(old.as_slice())
            .expect("decode")
            .relay_credits
    );
    assert_eq!(kinds::RELAY_CREDIT, kinds::PONG + 1);
}
