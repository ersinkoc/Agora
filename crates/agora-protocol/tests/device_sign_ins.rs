//! ADR-0203: golden fixtures for `DeviceInfo.sign_ins` (12), `same_sign_in` (13) and `DeviceRevokeResult` (`CommandOk` 118). They live in
//! `schema/fixtures/device-sign-ins/`; a fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test device_sign_ins`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1::{self, command_ok, command_response};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/device-sign-ins")
}

fn fixture(case: &str) -> Vec<u8> {
    std::fs::read(dir().join(format!("agora.v1.CommandResponse.{case}.bin"))).expect("read bin")
}

fn result(case: &str) -> command_ok::Result {
    let r = v1::CommandResponse::decode(fixture(case).as_slice()).expect("typed decode");
    match r.result {
        Some(command_response::Result::Ok(ok)) => ok.result.expect("a result"),
        other => panic!("{case}: {other:?}"),
    }
}

#[test]
fn the_fixtures_round_trip() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let desc = pool
        .get_message_by_name("agora.v1.CommandResponse")
        .expect("message");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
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
        let decoded = DynamicMessage::decode(desc.clone(), bin.as_slice()).expect("decode bin");
        assert_eq!(decoded, from_json, "{path:?}: JSON differs from binary");
        let typed = v1::CommandResponse::decode(bin.as_slice()).expect("typed decode");
        assert_eq!(
            typed.encode_to_vec(),
            bin,
            "{path:?}: typed re-encode differs"
        );
        seen.push(
            path.file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned(),
        );
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            "agora.v1.CommandResponse.devices.json",
            "agora.v1.CommandResponse.removed.json",
            "agora.v1.CommandResponse.removed_none.json",
        ]
    );
}

/// None is said (0), and not said at all by an older hub: a window must tell the two apart.
#[test]
fn no_sign_in_and_an_older_hub_are_not_the_same() {
    let command_ok::Result::DeviceList(list) = result("devices") else {
        panic!("not a list");
    };
    let sign_ins: Vec<Option<u32>> = list.devices.iter().map(|d| d.sign_ins).collect();
    assert_eq!(sign_ins, [Some(2), Some(0), None]);
    let same: Vec<&[String]> = list
        .devices
        .iter()
        .map(|d| d.same_sign_in.as_slice())
        .collect();
    assert_eq!(same, [&["phone-new".to_string()][..], &[], &[]]);
    for (case, ended) in [("removed", 2), ("removed_none", 0)] {
        assert_eq!(
            result(case),
            command_ok::Result::DeviceRevoke(v1::DeviceRevokeResult {
                ended_sign_ins: ended
            }),
            "{case}"
        );
    }
}

/// `CommandResponse` and `CommandOk` as a window from before reads them: the arms it knows, and no 118.
#[derive(Clone, PartialEq, prost::Message)]
struct OlderResponse {
    #[prost(string, tag = "1")]
    request_id: String,
    #[prost(message, optional, tag = "2")]
    ok: Option<OlderOk>,
    #[prost(message, optional, tag = "3")]
    err: Option<v1::ErrorInfo>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct OlderOk {
    #[prost(message, optional, tag = "1")]
    empty: Option<v1::Empty>,
}

/// An older window reads the answer as one that worked, with no result it knows: never as a failure.
#[test]
fn an_older_window_reads_the_answer_as_done() {
    for case in ["removed", "removed_none"] {
        let r = OlderResponse::decode(fixture(case).as_slice()).expect("older decode");
        assert_eq!(r.request_id, "r-2");
        assert!(r.err.is_none(), "{case}");
        assert_eq!(r.ok, Some(OlderOk { empty: None }), "{case}");
    }
}
