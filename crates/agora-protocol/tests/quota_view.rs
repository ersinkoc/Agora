//! ADR-0156 slice 2 (t-2155): golden fixtures for the new arms of `CommandRequest` (196 to 198) and `CommandOk` (88 to 90), whose own
//! fixtures (`schema/fixtures/v1`, sampled from the first arm of each oneof) say nothing about them. They live in
//! `schema/fixtures/quota-view/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never edited, only added.
//! To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test quota_view`.
#![allow(clippy::expect_used, clippy::panic)] // expect and panic are allowed in tests

use std::path::PathBuf;

use agora_protocol::v1::{self, command_ok, command_request};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/quota-view")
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
    assert_eq!(seen, 7, "one fixture per case");
}

/// What each case carries, read through the typed messages: the arms, a view with `share` off that says nothing else, the advice's three
/// lists with their reasons, and no percent anywhere (a route state has no field for one).
#[test]
fn the_cases_carry_what_slice_two_says() {
    let req = |case: &str| {
        v1::CommandRequest::decode(bin(case).as_slice())
            .expect("decode")
            .command
            .expect("a command")
    };
    let ok = |case: &str| {
        v1::CommandOk::decode(bin(case).as_slice())
            .expect("decode")
            .result
            .expect("a result")
    };
    let command_request::Command::ProjectQuotaViewGet(get) =
        req("agora.v1.CommandRequest.view_get")
    else {
        panic!("not ProjectQuotaViewGet");
    };
    assert_eq!(get.project_id, "github.com/acme/app#a1b2");
    let command_request::Command::TaskRouteAdviceGet(advice) =
        req("agora.v1.CommandRequest.advice_get")
    else {
        panic!("not TaskRouteAdviceGet");
    };
    assert_eq!(
        (
            advice.board_node_id.as_str(),
            advice.task_id.as_str(),
            advice.role
        ),
        ("laptop", "t-1", v1::TeamRole::Developer as i32)
    );
    assert!(matches!(
        req("agora.v1.CommandRequest.groups_get"),
        command_request::Command::QuotaGroupsGet(_)
    ));

    let command_ok::Result::ProjectQuotaView(view) = ok("agora.v1.CommandOk.view") else {
        panic!("not ProjectQuotaView");
    };
    assert!(view.share);
    assert_eq!(
        view.routes
            .iter()
            .map(|r| (
                r.route.as_str(),
                r.state.as_str(),
                r.level.as_str(),
                r.reason.as_str(),
                r.ready
            ))
            .collect::<Vec<_>>(),
        [
            ("team-max", "fresh", "critical", "", true),
            ("solo", "unknown", "", "never_observed", false)
        ]
    );
    assert_eq!(view.not_shared, ["desk"]);
    assert_eq!(view.allowed[1].would_start_on, ["laptop", "mini"]);
    assert_eq!(view.agents[0].state, v1::AgentState::Working as i32);
    let command_ok::Result::ProjectQuotaView(off) = ok("agora.v1.CommandOk.view_off") else {
        panic!("not ProjectQuotaView");
    };
    assert!(!off.share && off.routes.is_empty() && off.allowed.is_empty() && off.agents.is_empty());

    let command_ok::Result::TaskRouteAdvice(advice) = ok("agora.v1.CommandOk.advice") else {
        panic!("not TaskRouteAdvice");
    };
    assert_eq!(advice.ranked[0].give, "owner_start");
    assert!(
        advice.ranked[0].agent_id.is_empty()
            && advice.ranked[0].plan.as_ref().is_some_and(|p| p.ready)
    );
    assert_eq!(advice.listed[0].reason, "same_group_exhausted");
    assert_eq!(
        advice.listed[0].plan.as_ref().map(|p| p.state.as_str()),
        Some("exhausted")
    );
    assert_eq!(advice.excluded[0].reason, "route_not_allowed");
    assert!(
        advice.excluded[0].plan.is_none(),
        "a route not allowed is named only"
    );
    assert_eq!(advice.holder_leases[0].path, "src/a.rs");
    // The holder and its plan, which the place and `same_group_exhausted` are judged from (agora-ac's S1).
    assert_eq!(advice.holder_agent_id, "laptop/agent-1");
    assert_eq!(
        advice
            .holder_plan
            .as_ref()
            .map(|p| (p.route.as_str(), p.state.as_str())),
        Some(("team-max", "exhausted"))
    );

    let command_ok::Result::QuotaGroups(groups) = ok("agora.v1.CommandOk.groups") else {
        panic!("not QuotaGroups");
    };
    assert_eq!(groups.words[0].group, "team-max");
    assert!(groups.words[1].group.is_empty(), "a clear");
}
