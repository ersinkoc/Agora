//! ADR-0197 (t-11275, the schema step): golden fixtures for jobs.proto in `schema/fixtures/jobs/` as `agora.v1.<Message>.<case>.json`
//! plus `.bin`: an agent's resources (`Event.agent_resources` 146), a job waiting for memory and the same job done (`Event.job_changed` 147),
//! the owner's cancel and a tail read (`CommandRequest` 236, 237) and the tail (`CommandOk.job_tail` 113). A fixture is never edited,
//! only added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test jobs`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/jobs")
}

fn bin(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.Event" => re::<v1::Event>(bin),
        "agora.v1.CommandRequest" => re::<v1::CommandRequest>(bin),
        "agora.v1.CommandResponse" => re::<v1::CommandResponse>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_job_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
    assert_eq!(seen, 6, "one fixture per case");
}

/// The arms carry what they say: the usage's figures and children, a waiting job's place and reason, a finished job's exit, and the
/// cancel and tail read by node and job.
#[test]
fn the_job_messages_decode_to_their_arms() {
    let usage =
        v1::Event::decode(bin("agora.v1.Event.agent-resources.bin").as_slice()).expect("event");
    let Some(v1::event::Body::AgentResources(u)) = usage.body else {
        panic!("not an AgentResources");
    };
    assert_eq!(
        (
            u.agent_id.as_str(),
            u.cpu_permille,
            u.processes,
            u.outliving
        ),
        ("agent-7", 184, 23, 1)
    );
    assert_eq!(u.children.len(), 2);
    let waiting =
        v1::Event::decode(bin("agora.v1.Event.job-waiting.bin").as_slice()).expect("event");
    let Some(v1::event::Body::JobChanged(w)) = waiting.body else {
        panic!("not a JobChanged");
    };
    assert_eq!(w.state(), v1::JobState::Waiting);
    assert_eq!(w.waits_for(), v1::JobWaitsFor::Memory);
    assert_eq!((w.position, w.job_class()), (2, v1::JobClass::Test));
    let done = v1::Event::decode(bin("agora.v1.Event.job-done.bin").as_slice()).expect("event");
    let Some(v1::event::Body::JobChanged(d)) = done.body else {
        panic!("not a JobChanged");
    };
    assert_eq!((d.state(), d.exit), (v1::JobState::Done, 101));
    let cancel =
        v1::CommandRequest::decode(bin("agora.v1.CommandRequest.job-cancel.bin").as_slice())
            .expect("request");
    assert!(
        matches!(cancel.command, Some(v1::command_request::Command::JobCancel(c)) if c.node_id == "laptop" && c.job_id.len() == 16)
    );
    let tail = v1::CommandResponse::decode(bin("agora.v1.CommandResponse.job-tail.bin").as_slice())
        .expect("response");
    assert!(matches!(
        tail.result,
        Some(v1::command_response::Result::Ok(v1::CommandOk { result: Some(v1::command_ok::Result::JobTail(t)) })) if t.cut
    ));
}
