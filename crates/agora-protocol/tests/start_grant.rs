//! ADR-0170's schema step (t-5861): golden fixtures for `StartGrantSet` / `StartGrantEnd` / `StartedAgentsStop` (CommandRequest 206 /
//! 207 / 208), the answer `StartGrantInfo` (CommandOk 97), `GrantListResult.start_grants`, `AgentStarted.start_grant_id` and
//! `HelperStart.from_project_id`, and t-5916's `AgentStartRefused.detail` and `AgentStarted.parent_run_id`, in `schema/fixtures/start-grant/` as `agora.v1.<Message>.<case>.json` plus `.bin`, and the grant's shape.
//! A fixture is never edited, only added. To create the `.bin` of a new JSON fixture:
//! `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test start_grant`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::start_grant::{message_of, shape, GrantShape, ISSUE_WINDOW_MS, MAX_GRANT_MS};
use agora_protocol::v1::{self, command_ok, command_request, event};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/start-grant")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn the_start_grant_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
                .expect("typed")
                .encode_to_vec(),
            "agora.v1.CommandOk" => v1::CommandOk::decode(bin.as_slice())
                .expect("typed")
                .encode_to_vec(),
            "agora.v1.GrantListResult" => v1::GrantListResult::decode(bin.as_slice())
                .expect("typed")
                .encode_to_vec(),
            "agora.v1.Event" => v1::Event::decode(bin.as_slice())
                .expect("typed")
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
            "agora.v1.CommandOk.start_grant.json",
            "agora.v1.CommandRequest.end.json",
            "agora.v1.CommandRequest.helper_start.json",
            "agora.v1.CommandRequest.set.json",
            "agora.v1.CommandRequest.stop.json",
            "agora.v1.Event.refused_detail.json",
            "agora.v1.Event.started_granted.json",
            "agora.v1.Event.started_parent_run.json",
            "agora.v1.GrantListResult.with_start_grant.json",
        ]
    );
}

/// The set fixture's grant is the first signing vector's grant: one text, signed one way.
fn set_grant() -> v1::StartGrant {
    let req = v1::CommandRequest::decode(fixture("agora.v1.CommandRequest.set.bin").as_slice())
        .expect("set");
    match req.command {
        Some(command_request::Command::StartGrantSet(v1::StartGrantSet { grant: Some(g) })) => g,
        other => panic!("not a StartGrantSet with a grant: {other:?}"),
    }
}

#[test]
fn the_commands_answers_and_events_read_as_the_start_grant_arms() {
    let g = set_grant();
    let vectors: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir().join("../signing/start-grant-v1.json")).expect("vectors"),
    )
    .expect("JSON");
    assert_eq!(
        hex(&message_of(&g)),
        vectors["cases"][0]["signed_hex"].as_str().expect("hex")
    );
    for (name, project) in [("end", "end"), ("stop", "stop")] {
        let req = v1::CommandRequest::decode(
            fixture(&format!("agora.v1.CommandRequest.{name}.bin")).as_slice(),
        )
        .expect(name);
        let id = match (project, req.command) {
            ("end", Some(command_request::Command::StartGrantEnd(e))) => e.project_id,
            ("stop", Some(command_request::Command::StartedAgentsStop(s))) => s.project_id,
            (_, other) => panic!("{name}: {other:?}"),
        };
        assert_eq!(id, "github.com/acme/shop");
    }
    let ok = v1::CommandOk::decode(fixture("agora.v1.CommandOk.start_grant.bin").as_slice())
        .expect("ok");
    match ok.result {
        Some(command_ok::Result::StartGrant(info)) => {
            assert_eq!(info.grant, Some(g.clone()));
            assert_eq!((info.running, info.starts_this_hour), (2, 3));
        }
        other => panic!("{other:?}"),
    }
    let list = v1::GrantListResult::decode(
        fixture("agora.v1.GrantListResult.with_start_grant.bin").as_slice(),
    )
    .expect("list");
    assert_eq!(list.start_grants.len(), 1);
    assert!(list.grants.is_empty() && list.remote_grants.is_empty());
    let ev =
        v1::Event::decode(fixture("agora.v1.Event.started_granted.bin").as_slice()).expect("event");
    match ev.body {
        Some(event::Body::AgentStarted(s)) => {
            assert_eq!(
                (s.parent_agent_id.as_str(), s.start_grant_id.as_str()),
                ("agent-3", g.grant_id.as_str())
            );
        }
        other => panic!("{other:?}"),
    }
    let helper =
        v1::CommandRequest::decode(fixture("agora.v1.CommandRequest.helper_start.bin").as_slice())
            .expect("helper");
    match helper.command {
        Some(command_request::Command::HelperStart(h)) => {
            assert_eq!(h.from_project_id, "github.com/acme/shop")
        }
        other => panic!("{other:?}"),
    }
}

/// t-5916: a refusal names the param that decided it, and a start under a grant the run that asked; an event without them reads
/// both empty, as an older node's does.
#[test]
fn a_refusal_carries_its_deciding_param_and_a_started_agent_the_run_that_asked() {
    let ev = v1::Event::decode(fixture("agora.v1.Event.refused_detail.bin").as_slice())
        .expect("refused");
    match ev.body {
        Some(event::Body::AgentStartRefused(r)) => {
            assert_eq!(
                (r.code.as_str(), r.detail.as_str()),
                ("agent.start_quota", "project_hour")
            );
        }
        other => panic!("{other:?}"),
    }
    let ev = v1::Event::decode(fixture("agora.v1.Event.started_parent_run.bin").as_slice())
        .expect("started");
    match ev.body {
        Some(event::Body::AgentStarted(s)) => {
            assert_eq!(s.parent_agent_id, "agent-3");
            assert_eq!(s.parent_run_id, (0u8..16).collect::<Vec<_>>());
        }
        other => panic!("{other:?}"),
    }
    let older =
        v1::Event::decode(fixture("agora.v1.Event.started_granted.bin").as_slice()).expect("event");
    match older.body {
        Some(event::Body::AgentStarted(s)) => assert!(s.parent_run_id.is_empty()),
        other => panic!("{other:?}"),
    }
}

/// The shape a machine holds a grant to before it checks the signature, each rule on its own.
#[test]
fn a_start_grants_shape_is_checked_before_its_signature() {
    let good = set_grant();
    let now = good.issued_at_ms + 1;
    assert_eq!(shape(&good, now), Ok(()));
    let with = |f: &dyn Fn(&mut v1::StartGrant)| {
        let mut g = good.clone();
        f(&mut g);
        shape(&g, now)
    };
    let words = |w: &[&str]| w.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    for (case, f) in [
        (
            "no who",
            &(|g: &mut v1::StartGrant| g.who.clear()) as &dyn Fn(&mut v1::StartGrant),
        ),
        ("an unknown who", &|g| g.who = words(&["everyone"])),
        ("who not sorted", &|g| g.who = words(&["leader", "any"])),
        ("who repeated", &|g| g.who = words(&["any", "any"])),
        ("no kinds", &|g| g.kinds.clear()),
        ("a kind with a comma", &|g| g.kinds = words(&["a,b"])),
        ("a kind in capitals", &|g| g.kinds = words(&["Codex"])),
        ("kinds not sorted", &|g| {
            g.kinds = words(&["codex", "claude-code"])
        }),
        ("no folders", &|g| g.folders.clear()),
        ("an empty folder", &|g| g.folders = words(&[""])),
        ("a folder with a NUL", &|g| g.folders = words(&["/a\0b"])),
        ("folders not sorted", &|g| g.folders = words(&["/b", "/a"])),
        ("no running agents", &|g| g.max_running = 0),
        ("too many running agents", &|g| g.max_running = 65),
        ("no starts an hour", &|g| g.starts_per_hour = 0),
        ("too many starts an hour", &|g| g.starts_per_hour = 361),
        ("no quota share", &|g| g.quota_percent = 0),
        ("a quota share past the window", &|g| g.quota_percent = 101),
        ("an end before its start", &|g| {
            g.expires_at_ms = g.issued_at_ms
        }),
        ("more than 30 days", &|g| {
            g.expires_at_ms = g.issued_at_ms + MAX_GRANT_MS + 1
        }),
        ("no machine", &|g| g.node_id.clear()),
        ("no project", &|g| g.project_id.clear()),
    ] {
        assert_eq!(with(f), Err(GrantShape::Invalid), "{case}");
    }
    assert_eq!(
        with(&|g| g.expires_at_ms = g.issued_at_ms + MAX_GRANT_MS),
        Ok(())
    );
    assert_eq!(shape(&good, good.expires_at_ms), Err(GrantShape::Expired));
    for (case, f) in [
        (
            "no signer",
            &(|g: &mut v1::StartGrant| g.signer_device_id.clear()) as &dyn Fn(&mut v1::StartGrant),
        ),
        ("a grant id in capitals", &|g| {
            g.grant_id = g.grant_id.to_uppercase()
        }),
        ("a short grant id", &|g| g.grant_id.truncate(31)),
        ("a short signature", &|g| g.signature.truncate(63)),
        ("signed too long ago", &|g| {
            g.issued_at_ms = now - ISSUE_WINDOW_MS - 1
        }),
    ] {
        assert_eq!(with(f), Err(GrantShape::Signature), "{case}");
    }
}
