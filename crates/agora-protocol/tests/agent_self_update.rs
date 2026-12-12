//! ADR-0166's schema step (t-5518): golden fixtures for `AgentSelfUpdatePlan` / `AgentSelfUpdate` (CommandRequest 204 / 205), their
//! answers `AgentSelfUpdatePlanResult` / `AgentSelfUpdateStarted` (CommandOk 95 / 96), the memory-only `AgentSelfUpdateOutput` (events
//! frame kind 8) and `AgentSelfUpdateFinished` (Event 130) in `schema/fixtures/agent-self-update/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`, and (ADR-0166 Amendment A) a kinds answer with `AgentKind.self_update` /
//! `update_check` (14 / 15). A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test agent_self_update`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::agent_self_update::{action_bytes, Action};
use agora_protocol::frame::kinds;
use agora_protocol::handshake;
use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/agent-self-update")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn the_self_update_fixtures_round_trip_and_decode_in_the_typed_messages() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = Vec::new();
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
        let typed = match message.as_str() {
            "agora.v1.CommandRequest" => v1::CommandRequest::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.CommandOk" => v1::CommandOk::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.AgentSelfUpdateOutput" => v1::AgentSelfUpdateOutput::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.Event" => v1::Event::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            other => panic!("{file}: unexpected message {other}"),
        };
        assert_eq!(typed, bin, "{path:?}: typed re-encode differs");
        seen.push(file);
    }
    seen.sort();
    assert_eq!(
        seen,
        [
            "agora.v1.AgentSelfUpdateOutput.line.json",
            "agora.v1.AgentSelfUpdateOutput.stderr_cut.json",
            "agora.v1.CommandOk.kinds_self_update.json",
            "agora.v1.CommandOk.plan_result.json",
            "agora.v1.CommandOk.plan_result_check.json",
            "agora.v1.CommandOk.started.json",
            "agora.v1.CommandRequest.plan.json",
            "agora.v1.CommandRequest.plan_check_while_running.json",
            "agora.v1.CommandRequest.update.json",
            "agora.v1.Event.finished.json",
            "agora.v1.Event.finished_check.json",
            "agora.v1.Event.finished_failed.json",
        ]
    );
}

/// ADR-0166 Amendment A: a kinds answer says which kinds update themselves (Claude Code, WrongStack) and which can check (WrongStack);
/// the chat kind that runs the same program says neither.
#[test]
fn a_kinds_answer_says_which_kinds_update_themselves_and_which_can_check() {
    use v1::command_ok::Result as Ok_;
    let ok = v1::CommandOk::decode(fixture("agora.v1.CommandOk.kinds_self_update.bin").as_slice())
        .expect("ok");
    let Some(Ok_::AgentKinds(k)) = ok.result else {
        panic!("not a kinds answer");
    };
    let says: Vec<_> = k
        .kinds
        .iter()
        .map(|x| (x.kind.as_str(), x.self_update, x.update_check))
        .collect();
    assert_eq!(
        says,
        [
            ("claude-code", true, false),
            ("claude-acp", false, false),
            ("wrongstack", true, true)
        ]
    );
}

#[test]
fn the_commands_and_answers_read_as_the_self_update_arms() {
    use v1::command_ok::Result as Ok_;
    use v1::command_request::Command;
    let plan = v1::CommandRequest::decode(fixture("agora.v1.CommandRequest.plan.bin").as_slice())
        .expect("plan");
    let Some(Command::AgentSelfUpdatePlan(p)) = plan.command else {
        panic!("not a plan: {plan:?}")
    };
    assert_eq!(p.kind, "claude-code");
    assert!(!p.check && !p.allow_while_running);
    let update =
        v1::CommandRequest::decode(fixture("agora.v1.CommandRequest.update.bin").as_slice())
            .expect("update");
    let Some(Command::AgentSelfUpdate(u)) = update.command else {
        panic!("not an update: {update:?}")
    };
    let auth = u.authorization.expect("authorization");
    assert_eq!(auth.signature.len(), 64);
    assert_eq!(u.action_hash.len(), 32);
    let ok = v1::CommandOk::decode(fixture("agora.v1.CommandOk.plan_result.bin").as_slice())
        .expect("plan result");
    let Some(Ok_::AgentSelfUpdatePlan(r)) = ok.result else {
        panic!("not a plan result: {ok:?}")
    };
    assert_eq!(r.action_hash, u.action_hash, "the update signs this plan");
    assert_eq!(r.running_agent_ids, ["agent-4"]);
    let ok = v1::CommandOk::decode(fixture("agora.v1.CommandOk.started.bin").as_slice())
        .expect("started");
    assert!(matches!(ok.result, Some(Ok_::AgentSelfUpdateStarted(s)) if s.update_id == "su-7"));
}

/// The plan-result fixture is the plan of the first signing vector, so its hash is that vector's hash of `action_bytes` over fields 1
/// to 7 (the running agents, field 8, are shown and not signed).
#[test]
fn the_plan_result_fixture_hashes_as_the_first_signing_vector() {
    let ok = v1::CommandOk::decode(fixture("agora.v1.CommandOk.plan_result.bin").as_slice())
        .expect("plan result");
    let Some(v1::command_ok::Result::AgentSelfUpdatePlan(r)) = ok.result else {
        panic!("not a plan result")
    };
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/agent-self-update-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("vectors")).expect("JSON");
    let first = &doc["cases"][0];
    let bytes = action_bytes(&Action {
        node_id: &r.node_id,
        kind: &r.kind,
        check: r.check,
        executable: &r.executable,
        argv: &r.argv,
        from_version: &r.from_version,
        allow_while_running: r.allow_while_running,
    });
    assert_eq!(
        hex(&bytes),
        first["action_bytes_hex"].as_str().expect("bytes")
    );
    assert_eq!(
        hex(&r.action_hash),
        first["action_hash"].as_str().expect("hash")
    );
}

#[test]
fn the_output_and_the_outcome_read_as_written() {
    let line = v1::AgentSelfUpdateOutput::decode(
        fixture("agora.v1.AgentSelfUpdateOutput.stderr_cut.bin").as_slice(),
    )
    .expect("output");
    assert!(line.stderr && line.cut);
    assert_eq!(line.seq, 4);
    let ev =
        v1::Event::decode(fixture("agora.v1.Event.finished_failed.bin").as_slice()).expect("event");
    let Some(v1::event::Body::AgentSelfUpdateFinished(f)) = ev.body else {
        panic!("not finished: {ev:?}")
    };
    assert_eq!(f.error_code, "agent.update.failed");
    assert_eq!(f.exit_code, 2);
    assert!(f.to_version.is_empty());
}

#[test]
fn the_numbers_the_frame_kind_and_the_capability_are_the_reserved_ones() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let number = |message: &str, field: &str| {
        pool.get_message_by_name(message)
            .expect(message)
            .get_field_by_name(field)
            .expect(field)
            .number()
    };
    assert_eq!(
        number("agora.v1.CommandRequest", "agent_self_update_plan"),
        204
    );
    assert_eq!(number("agora.v1.CommandRequest", "agent_self_update"), 205);
    assert_eq!(number("agora.v1.CommandOk", "agent_self_update_plan"), 95);
    assert_eq!(
        number("agora.v1.CommandOk", "agent_self_update_started"),
        96
    );
    assert_eq!(number("agora.v1.Event", "agent_self_update_finished"), 130);
    // ADR-0166 Amendment A: which kinds the node would update and check, appended to `AgentKind`.
    assert_eq!(number("agora.v1.AgentKind", "self_update"), 14);
    assert_eq!(number("agora.v1.AgentKind", "update_check"), 15);
    assert_eq!(kinds::AGENT_SELF_UPDATE_OUTPUT, 8);
    assert_eq!(handshake::AGENT_SELF_UPDATE_V1, "agent.self_update.v1");
    assert!(handshake::NAMED.contains(&handshake::AGENT_SELF_UPDATE_V1));
}
