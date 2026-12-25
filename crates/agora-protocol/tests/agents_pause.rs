//! ADR-0210 (the schema step): golden fixtures for pause.proto in `schema/fixtures/agents-pause/` as `agora.v1.<Message>.<case>.json` plus
//! `.bin`, the numbers the record gives, and the signed bytes of `schema/fixtures/signing/agents-pause-v1.json` and
//! `agents-resume-v1.json`, which a separate implementation wrote from the layout. A fixture is never edited, only added. To create the
//! `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test agents_pause`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::handshake::{AGENTS_PAUSE_V1, NAMED};
use agora_protocol::pause::{pause_message, resume_message, PauseRequest};
use agora_protocol::v1;
use agora_protocol::v1::command_ok::Result as Ok_;
use agora_protocol::v1::command_request::Command;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/agents-pause")
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.AgentSnapshot" => re::<v1::AgentSnapshot>(bin),
        "agora.v1.NodeSnapshot" => re::<v1::NodeSnapshot>(bin),
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        "agora.v1.CommandResponse" => re::<v1::CommandResponse>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
    assert_eq!(seen, 13, "one fixture per case");
}

fn command(case: &str) -> Command {
    let file = format!("agora.v1.CommandRequest.{case}.bin");
    let request = v1::CommandRequest::decode(bin(&file).as_slice()).expect("request");
    assert_eq!(request.target_node, "laptop");
    request.command.expect("command")
}

fn answer(case: &str) -> Ok_ {
    let file = format!("agora.v1.CommandResponse.{case}.bin");
    let response = v1::CommandResponse::decode(bin(&file).as_slice()).expect("response");
    match response.result {
        Some(v1::command_response::Result::Ok(ok)) => ok.result.expect("answer"),
        other => panic!("{other:?}"),
    }
}

fn event(case: &str) -> v1::event::Body {
    let file = format!("agora.v1.Event.{case}.bin");
    let event = v1::Event::decode(bin(&file).as_slice()).expect("event");
    event.body.expect("body")
}

#[test]
fn the_requests_decode_to_their_arms() {
    assert!(matches!(command("preview"), Command::AgentsPausePreview(p) if p.project_id == "p-1"));
    let Command::AgentsPause(p) = command("pause") else {
        panic!("not an AgentsPause");
    };
    assert!(p.save_setting && p.authorization.is_some() && !p.off_message.is_empty());
    assert_eq!(p.after_restart(), v1::AgentsPauseAfterRestart::GoOn);
    for (case, change, wait) in [
        (
            "wait-longer",
            v1::AgentsPauseChangeKind::WaitLonger,
            300_000,
        ),
        ("cancel", v1::AgentsPauseChangeKind::Cancel, 0),
    ] {
        let Command::AgentsPauseChange(c) = command(case) else {
            panic!("not an AgentsPauseChange");
        };
        assert_eq!((c.change(), c.wait_ms), (change, wait));
    }
    assert!(matches!(command("resume"), Command::AgentsResume(r) if r.pause_id == "pause-7"));
}

#[test]
fn the_state_is_the_same_message_in_the_answer_the_event_and_the_snapshot() {
    let v1::event::Body::AgentsPauseChanged(waiting) = event("waiting") else {
        panic!("not an AgentsPauseChanged");
    };
    let v1::event::Body::AgentsPauseChanged(paused) = event("paused") else {
        panic!("not an AgentsPauseChanged");
    };
    // A pause as the hub hands it to an owner's window, with the name of who asked.
    assert!(
        matches!(event("named"), v1::event::Body::AgentsPauseChanged(p)
        if (p.person_id.as_str(), p.person_name.as_str()) == ("user-3", "Eda K."))
    );
    assert!(waiting.person_name.is_empty());
    assert!(matches!(answer("pause"), Ok_::AgentsPause(a) if a == waiting));
    let node = v1::NodeSnapshot::decode(bin("agora.v1.NodeSnapshot.two-pauses.bin").as_slice())
        .expect("snapshot");
    assert_eq!(node.agents_pause, [waiting, paused.clone()]);
    let row = &paused.rows[0];
    assert_eq!(
        (row.state(), row.code.as_str()),
        (v1::AgentsPauseRowState::Paused, "agent.folder_changed")
    );
    let Ok_::AgentsPausePreview(preview) = answer("preview") else {
        panic!("not a preview");
    };
    assert!(preview.starts_by_itself && preview.rows[1].terminal);
    assert_eq!(preview.go_on_refused, "restart_unknown");
}

#[test]
fn an_end_says_that_a_pause_stopped_it_and_an_older_one_does_not() {
    let v1::event::Body::AgentExited(e) = event("agent-exited-paused") else {
        panic!("not an AgentExited");
    };
    assert_eq!((e.paused, e.pause_id.as_str()), (true, "pause-7"));
    let old = v1::AgentExited {
        agent_id: "agent-7".into(),
        restartable: true,
        ..Default::default()
    };
    let old = v1::AgentExited::decode(old.encode_to_vec().as_slice()).expect("decode");
    assert!(!old.paused && old.pause_id.is_empty());
}

#[test]
fn the_fields_have_the_numbers_the_record_gives_them() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    for (message, field, number) in [
        ("CommandRequest", "agents_pause_preview", 240),
        ("CommandRequest", "agents_pause", 241),
        ("CommandRequest", "agents_pause_change", 242),
        ("CommandRequest", "agents_resume", 243),
        ("CommandOk", "agents_pause_preview", 116),
        ("CommandOk", "agents_pause", 117),
        ("Event", "agents_pause_changed", 149),
        ("AgentsPauseChanged", "person_name", 8),
        ("AgentExited", "paused", 5),
        ("AgentExited", "pause_id", 6),
        ("AgentSnapshot", "paused_at_ms", 75),
        ("AgentSnapshot", "pause_id", 76),
        ("AgentSnapshot", "pause_code", 77),
        ("NodeSnapshot", "agents_pause", 38),
    ] {
        let name = format!("agora.v1.{message}");
        let message = pool.get_message_by_name(&name).expect("message");
        let found = message.get_field_by_name(field).expect(field).number();
        assert_eq!(found, number, "{name}.{field}");
    }
    assert_eq!(AGENTS_PAUSE_V1, "agents.pause.v1");
    assert!(NAMED.contains(&AGENTS_PAUSE_V1));
}

fn cases(file: &str) -> Vec<serde_json::Value> {
    let path = dir().join("../signing").join(file);
    let text = std::fs::read_to_string(path).expect("fixture");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases").clone();
    assert_eq!(cases.len(), 3, "{file}");
    cases
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash(text: &str) -> [u8; 32] {
    let bytes = (0..32).map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).expect("hex"));
    bytes.collect::<Vec<_>>().try_into().expect("32 bytes")
}

#[test]
fn the_signed_bytes_follow_the_documented_layout() {
    for c in cases("agents-pause-v1.json") {
        let s = |k: &str| c[k].as_str().expect(k);
        let n = |k: &str| c[k].as_u64().expect(k);
        let after = i32::try_from(n("after_restart")).expect("after_restart");
        let request = PauseRequest {
            node_id: s("node_id"),
            pause_id: s("pause_id"),
            project_id: s("project_id"),
            message_sha256: &hash(s("message_sha256")),
            off_message_sha256: &hash(s("off_message_sha256")),
            wait_ms: n("wait_ms"),
            after_restart: v1::AgentsPauseAfterRestart::try_from(after).expect("after_restart"),
            save_setting: c["save_setting"].as_bool().expect("save_setting"),
        };
        let bytes = pause_message(&request, s("nonce"), n("expires_at_ms"));
        assert_eq!(hex(&bytes), s("signed_hex"), "{}", s("name"));
    }
    for c in cases("agents-resume-v1.json") {
        let s = |k: &str| c[k].as_str().expect(k);
        let end = c["expires_at_ms"].as_u64().expect("expires_at_ms");
        let (node, pause, project) = (s("node_id"), s("pause_id"), s("project_id"));
        let bytes = resume_message(node, pause, project, s("nonce"), end);
        assert_eq!(hex(&bytes), s("signed_hex"), "{}", s("name"));
    }
}
