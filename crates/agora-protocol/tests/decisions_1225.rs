//! The schema step of 2026-12-25 (docs/reviews/2026-12-25-schema-step-supplement.md): golden fixtures in `schema/fixtures/decisions-1225/` as
//! `agora.v1.<Message>.<case>.json` plus `.bin`, the numbers the table gives, what an older reader makes of the new parts, and the signed
//! bytes of `schema/fixtures/signing/remote-proxy-v1.json`, which a separate implementation wrote from the layout. A fixture is never
//! edited, only added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test
//! decisions_1225`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::frame::kinds;
use agora_protocol::gated_events::for_link;
use agora_protocol::handshake as cap;
use agora_protocol::remote_proxy::{operation_word, signed_message, ProxyRequest};
use agora_protocol::v1;
use agora_protocol::v1::event::Body;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/decisions-1225")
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
        "agora.v1.TaskFlowRun" => re::<v1::TaskFlowRun>(bin),
        "agora.v1.ReplicaMembers" => re::<v1::ReplicaMembers>(bin),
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
    assert_eq!(seen, 14, "one fixture per case");
}

fn event(case: &str) -> Vec<u8> {
    bin(&format!("agora.v1.Event.{case}.bin"))
}

fn body(payload: &[u8]) -> Option<Body> {
    v1::Event::decode(payload).expect("event").body
}

/// A link that did not agree gets the count alone; one that did gets everything, not copied.
#[test]
fn the_unread_parts_go_only_where_they_were_agreed() {
    let whole = event("unread-box");
    let unread = |agreed: &[&str]| match body(&for_link(&whole, agreed)) {
        Some(Body::AgentUnreadChanged(u)) => (u.count, u.wake_turn, u.r#box),
        other => panic!("{other:?}"),
    };
    let base = cap::MESH_UNREAD_V1;
    assert_eq!(unread(&[base]), (2, 0, 0));
    assert_eq!(unread(&[base, cap::MESH_WAKE_TURN_V1]), (2, 1, 0));
    assert_eq!(unread(&[base, cap::MESH_UNREAD_BOX_V1]), (2, 0, 1));
    assert_eq!(
        unread(&[base, cap::MESH_WAKE_TURN_V1, cap::MESH_UNREAD_BOX_V1]),
        (2, 1, 1)
    );
}

#[test]
fn the_new_events_go_only_where_they_were_agreed() {
    for (case, capability) in [
        ("standby-ready", cap::HUB_STANDBY_READY_V1),
        ("job-resources", cap::JOB_RESOURCES_V1),
    ] {
        let whole = event(case);
        assert!(body(&for_link::<&str>(&whole, &[])).is_none(), "{case}");
        assert_eq!(for_link(&whole, &[capability]).as_ref(), whole, "{case}");
    }
}

/// What an older sender does not say reads as "not known", never as an answer.
#[test]
fn what_is_not_said_is_not_known() {
    let started = v1::AgentStarted::default();
    assert_eq!(started.kept(), v1::KeptThroughRestart::Unspecified);
    let job = v1::JobChanged::default();
    assert!(job.reason.is_empty() && job.memory_cap_bytes.is_none() && job.resources.is_none());
    let node = v1::NodeSnapshot::default();
    assert!(node.confinement_sockets.is_empty() && node.confinement_offline.is_empty());
    assert!(node.standby_ready.is_none() && node.ssh_tunnel.is_none());
    assert_eq!(
        v1::StandbyReadyChanged::default().state(),
        v1::StandbyReady::Unspecified
    );
    // A cap of 0 bytes and no cap are two things on the wire.
    let file = bin("agora.v1.NodeSnapshot.whole.bin");
    let node = v1::NodeSnapshot::decode(file.as_slice()).expect("snapshot");
    assert_eq!(node.jobs[0].memory_cap_bytes, Some(0));
}

#[test]
fn the_kind_of_the_members_is_a_replication_connections() {
    assert_eq!(kinds::REPLICA_MEMBERS, 18);
    assert!(kinds::is_replica(kinds::REPLICA_MEMBERS));
    assert!(!kinds::is_replica(kinds::EVENT_REFUSED) && !kinds::is_replica(19));
}

#[test]
fn the_fields_have_the_numbers_the_table_gives_them() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    for (message, field, number) in [
        ("AgentUnreadChanged", "wake_turn", 7),
        ("AgentUnreadChanged", "box", 8),
        ("AgentSnapshot", "unread_wake_turn", 74),
        ("AgentSnapshot", "unread_box", 78),
        ("AgentSnapshot", "kept", 79),
        ("AgentSnapshot", "browsers", 80),
        ("AgentStarted", "kept", 44),
        ("AgentInterrupted", "kept", 15),
        ("JobChanged", "reason", 15),
        ("JobChanged", "memory_cap_bytes", 16),
        ("JobChanged", "resources", 17),
        ("NodeOnline", "confinement_sockets", 17),
        ("NodeOnline", "confinement_offline", 18),
        ("NodeSnapshot", "confinement_sockets", 37),
        ("NodeSnapshot", "confinement_offline", 39),
        ("NodeSnapshot", "standby_ready", 40),
        ("NodeSnapshot", "ssh_tunnel", 41),
        ("Event", "standby_ready_changed", 150),
        ("Event", "job_resources", 151),
        ("Event", "ssh_tunnel_changed", 152),
        ("TaskFlowRun", "note", 8),
        ("TaskFlowRun", "check_output", 9),
        ("CommandRequest", "remote_proxy", 244),
        ("CommandOk", "remote_proxy", 119),
    ] {
        let name = format!("agora.v1.{message}");
        let message = pool.get_message_by_name(&name).expect("message");
        let found = message.get_field_by_name(field).expect(field).number();
        assert_eq!(found, number, "{name}.{field}");
    }
    // Held for ADR-0206, which is not decided.
    for (message, number) in [("CommandRequest", 239), ("CommandOk", 115)] {
        let message = pool
            .get_message_by_name(&format!("agora.v1.{message}"))
            .expect("message");
        assert!(message.get_field(number).is_none(), "{number}");
    }
    for (word, name) in [
        (cap::MESH_UNREAD_BOX_V1, "mesh.unread_box.v1"),
        (cap::MESH_WAKE_TURN_V1, "mesh.wake_turn.v1"),
        (cap::JOB_RESOURCES_V1, "job.resources.v1"),
        (cap::HUB_STANDBY_READY_V1, "hub.standby_ready.v1"),
        (cap::BROWSER_SEEN_KEPT_V1, "browser.seen.kept.v1"),
        (cap::REMOTE_PROXY_V1, "remote.proxy.v1"),
        (cap::HUB_REPLICA_MEMBERS_V1, "hub.replica.members.v1"),
    ] {
        assert_eq!(word, name);
        assert!(cap::NAMED.contains(&word), "{word}");
    }
}

#[test]
fn the_signed_bytes_follow_the_documented_layout() {
    let path = dir().join("../signing/remote-proxy-v1.json");
    let text = std::fs::read_to_string(path).expect("fixture");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    let cases = doc["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 3);
    for c in cases {
        let s = |k: &str| c[k].as_str().expect(k);
        let bytes = signed_message(&ProxyRequest {
            node_id: s("node_id"),
            signer_device_id: s("signer_device_id"),
            operation: s("operation"),
            header: s("header"),
            host: s("host"),
            expires_at_ms: c["expires_at_ms"].as_u64().expect("expires_at_ms"),
            nonce: s("nonce"),
        });
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, s("signed_hex"), "{}", s("name"));
    }
    let word = |op: v1::RemoteProxyOp| operation_word(op as i32);
    assert_eq!(word(v1::RemoteProxyOp::On), Some("proxy-on"));
    assert_eq!(word(v1::RemoteProxyOp::Off), Some("proxy-off"));
    assert_eq!(word(v1::RemoteProxyOp::Unspecified), None);
    assert_eq!(operation_word(9), None);
}
