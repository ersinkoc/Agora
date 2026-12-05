//! ADR-0156 slice 1 (t-2154): golden fixtures for the new arms of `CommandRequest` (192 to 195), `CommandOk` (87) and `Event` (126), whose
//! own fixtures (`schema/fixtures/v1`, sampled from the first arm of each oneof) say nothing about them. They live in
//! `schema/fixtures/quota-routes/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added.
//! To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test quota_routes`.
#![allow(clippy::expect_used, clippy::panic)] // expect and panic are allowed in tests

use std::path::PathBuf;

use agora_protocol::v1::{self, command_ok, command_request, event};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/quota-routes")
}

fn bin(case: &str) -> Vec<u8> {
    std::fs::read(dir().join(format!("{case}.bin"))).expect("read bin")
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
        let typed = match message.as_str() {
            "agora.v1.Event" => v1::Event::decode(bin.as_slice()).map(|m| m.encode_to_vec()),
            "agora.v1.CommandRequest" => {
                v1::CommandRequest::decode(bin.as_slice()).map(|m| m.encode_to_vec())
            }
            "agora.v1.CommandOk" => {
                v1::CommandOk::decode(bin.as_slice()).map(|m| m.encode_to_vec())
            }
            other => panic!("no typed decoder for {other}"),
        };
        assert_eq!(
            typed.expect("typed decode"),
            bin,
            "{path:?}: typed re-encode differs"
        );
    }
    assert_eq!(seen, 9, "one fixture per case");
}

/// What each case carries, read through the typed messages: the arms, the default login as an empty account, a reading with no owner
/// route, and no percent in the coarse view.
#[test]
fn the_cases_carry_what_slice_one_says() {
    let set = v1::CommandRequest::decode(bin("agora.v1.CommandRequest.group_set").as_slice())
        .expect("decode");
    assert_eq!(set.target_node, "laptop");
    let Some(command_request::Command::QuotaGroupSet(set)) = set.command else {
        panic!("not a QuotaGroupSet");
    };
    assert_eq!(
        (set.kind.as_str(), set.account.as_str()),
        ("claude-code", "")
    );
    assert!(agora_protocol::quota_share::is_group_name(&set.group));
    assert_eq!(set.signature.len(), 64);

    let named =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.group_set_account").as_slice())
            .expect("decode");
    let Some(command_request::Command::QuotaGroupSet(named)) = named.command else {
        panic!("not a QuotaGroupSet");
    };
    assert_eq!(
        (named.account.as_str(), named.group.as_str()),
        ("acct-2", "solo-b")
    );

    let clear = v1::CommandRequest::decode(bin("agora.v1.CommandRequest.group_clear").as_slice())
        .expect("decode");
    assert!(matches!(
        clear.command,
        Some(command_request::Command::QuotaGroupClear(_))
    ));

    let project =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.project_settings_set").as_slice())
            .expect("decode");
    let Some(command_request::Command::ProjectQuotaSettingsSet(project)) = project.command else {
        panic!("not a ProjectQuotaSettingsSet");
    };
    assert!(project.share);
    assert_eq!(project.routes, ["solo", "team-max"]);
    assert!(
        project.routes.windows(2).all(|w| w[0] < w[1]),
        "sorted, no repeats"
    );

    let get =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.project_settings_get").as_slice())
            .expect("decode");
    assert!(matches!(
        get.command,
        Some(command_request::Command::ProjectQuotaSettingsGet(_))
    ));

    let ok = v1::CommandOk::decode(bin("agora.v1.CommandOk.project_settings").as_slice())
        .expect("decode");
    let Some(command_ok::Result::ProjectQuotaSettings(ok)) = ok.result else {
        panic!("not ProjectQuotaSettings");
    };
    assert_eq!(ok.routes, project.routes);

    let route = |case: &str| {
        let e = v1::Event::decode(bin(case).as_slice()).expect("decode");
        let Some(event::Body::QuotaRouteObserved(r)) = e.body else {
            panic!("{case}: not QuotaRouteObserved");
        };
        r
    };
    let run = route("agora.v1.Event.route_run");
    assert_eq!(
        (
            run.route.as_str(),
            run.level.as_str(),
            run.attribution.as_str(),
            run.source.as_str()
        ),
        ("team-max", "critical", "run", "statusline")
    );
    let exhausted = route("agora.v1.Event.route_exhausted");
    assert_eq!(exhausted.level, "exhausted");
    assert_eq!(exhausted.attribution, "default_login");
    let mixed = route("agora.v1.Event.route_mixed_file");
    assert_eq!(
        (
            mixed.route.as_str(),
            mixed.attribution.as_str(),
            mixed.source.as_str()
        ),
        ("", "mixed", "file")
    );
    for r in [&run, &exhausted, &mixed] {
        assert_eq!(r.percent, None, "slice 1 never sets the percent");
    }
}
