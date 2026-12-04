//! ADR-0086 Amendment B (t-947): golden fixtures for the standby grant (`StandbyGrant`, `CommandRequest.standby_grant_draft` 180 and
//! `.standby_grant_set` 181, `CommandOk.standby_grant_draft` 80, `Event.standby_grant_changed` 120, `NodeSnapshot.standby_grant` 25) in `schema/fixtures/standby-grant/` as `agora.v1.<Message>.<case>.json`
//! plus `.bin`, and the signed bytes (`signing-v1.json`, written by hand). A fixture is never edited, only added. To create the `.bin`
//! of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test standby_grant`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/standby-grant")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        "agora.v1.CommandOk" => re::<v1::CommandOk>(bin),
        "agora.v1.StandbyGrant" => re::<v1::StandbyGrant>(bin),
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.NodeSnapshot" => re::<v1::NodeSnapshot>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_new_shapes_round_trip_and_decode_in_the_typed_message() {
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
    assert_eq!(seen, 7, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

#[test]
fn the_typed_messages_read_the_standby_fields() {
    use v1::command_request::Command;
    let req =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.standby_grant_set.bin").as_slice())
            .expect("request");
    let Some(Command::StandbyGrantSet(s)) = req.command else {
        panic!("a standby grant set");
    };
    let g = s.grant.expect("grant");
    assert!(g.allowed && g.serial == 1 && g.node_id == "laptop" && g.signature.len() == 64);
    let ok = v1::CommandOk::decode(bin("agora.v1.CommandOk.standby_grant_draft.bin").as_slice())
        .expect("ok");
    let Some(v1::command_ok::Result::StandbyGrantDraft(d)) = ok.result else {
        panic!("a draft");
    };
    let d = d.grant.expect("grant");
    assert!(d.signature.is_empty() && d.signer_device_id.is_empty() && d.serial == 1);
    let ev = v1::Event::decode(bin("agora.v1.Event.standby_grant_changed.bin").as_slice())
        .expect("event");
    let Some(v1::event::Body::StandbyGrantChanged(c)) = ev.body else {
        panic!("a standby grant change");
    };
    assert_eq!(c.grant.expect("grant").node_id, "laptop");
    let node = v1::NodeSnapshot::decode(bin("agora.v1.NodeSnapshot.standby_grant.bin").as_slice())
        .expect("node");
    assert!(node.standby_grant.expect("grant").allowed);
    let off = v1::StandbyGrant::decode(bin("agora.v1.StandbyGrant.withdrawn.bin").as_slice())
        .expect("withdrawal");
    assert!(!off.allowed && off.serial == 2);
}

/// The signed bytes, against vectors written by hand.
#[test]
fn the_signed_bytes_are_the_vectors() {
    let text = std::fs::read_to_string(dir().join("signing-v1.json")).expect("vectors");
    let v: serde_json::Value = serde_json::from_str(&text).expect("json");
    let cases = v["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 3);
    for c in cases {
        let g = v1::StandbyGrant {
            group_id: c["group_id"].as_str().expect("group").into(),
            node_id: c["node_id"].as_str().expect("node").into(),
            allowed: c["allowed"].as_bool().expect("allowed"),
            serial: c["serial"].as_u64().expect("serial"),
            issued_at_ms: c["issued_at_ms"].as_u64().expect("ms"),
            signer_device_id: c["signer_device_id"].as_str().expect("signer").into(),
            signature: vec![7; 64],
        };
        let hex: String = agora_protocol::standby_grant::signed_message(&g)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hex, c["signed_hex"].as_str().expect("hex"), "{}", c["name"]);
    }
}
