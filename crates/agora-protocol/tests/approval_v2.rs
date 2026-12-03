//! ADR-0028 Amendment A: golden fixtures for `signed_detail`, appended to `ApprovalRequested` and `ApprovalSnapshot`. The fixtures in
//! `schema/fixtures/v1` and `approval-always` (no such field set) are never edited; these live in `schema/fixtures/approval-v2/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test approval_v2`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/approval-v2")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.Snapshot" => re::<v1::Snapshot>(bin),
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
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        seen += 1;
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
        let decoded = DynamicMessage::decode(desc.clone(), bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        assert_eq!(
            typed_reencode(&message, &bin),
            bin,
            "{path:?}: typed re-encode differs"
        );
    }
    assert_eq!(seen, 2, "one fixture per case");
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

#[test]
fn the_typed_messages_read_signed_detail() {
    let ev =
        v1::Event::decode(bin("agora.v1.Event.approval_requested_signed_detail.bin").as_slice())
            .expect("event");
    let Some(v1::event::Body::ApprovalRequested(r)) = ev.body else {
        panic!("an approval request");
    };
    assert!(r.signed_detail);
    let snap = v1::Snapshot::decode(bin("agora.v1.Snapshot.approval_signed_detail.bin").as_slice())
        .expect("snapshot");
    assert!(snap.approvals[0].signed_detail);
    // A request from before the field reads it as false: the signer then signs `agora-approval-v1`.
    let old = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
        "../../schema/fixtures/approval-always/agora.v1.Event.approval_requested_always.bin",
    ))
    .expect("older fixture");
    let Some(v1::event::Body::ApprovalRequested(r)) =
        v1::Event::decode(old.as_slice()).expect("event").body
    else {
        panic!("an approval request");
    };
    assert!(!r.signed_detail);
}
