//! ADR-0161's schema step (docs/reviews/2026-12-06-adr-0161-activity-schema-supplement.md): golden fixtures for `AgentActivity` and
//! `AgentSnapshot.activity` 63 in `schema/fixtures/agent-activity/` as `agora.v1.<Message>.<case>.json` plus `.bin`. A fixture is never
//! edited, only added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test
//! agent_activity`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::frame::kinds;
use agora_protocol::handshake;
use agora_protocol::v1;
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/agent-activity")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

#[test]
fn the_activity_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
            "agora.v1.AgentActivity" => v1::AgentActivity::decode(bin.as_slice())
                .expect("typed decode")
                .encode_to_vec(),
            "agora.v1.Snapshot" => v1::Snapshot::decode(bin.as_slice())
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
            "agora.v1.AgentActivity.adapter_tool.json",
            "agora.v1.AgentActivity.clear.json",
            "agora.v1.AgentActivity.cut.json",
            "agora.v1.AgentActivity.plan.json",
            "agora.v1.AgentActivity.plan_only.json",
            "agora.v1.AgentActivity.step.json",
            "agora.v1.AgentActivity.tool.json",
            "agora.v1.AgentActivity.window.json",
            "agora.v1.Snapshot.activity.json",
            "agora.v1.Snapshot.plan.json",
        ]
    );
}

#[test]
fn the_typed_messages_read_each_kind_of_line() {
    let tool = v1::AgentActivity::decode(fixture("agora.v1.AgentActivity.tool.bin").as_slice())
        .expect("tool");
    assert_eq!(
        (
            tool.agent_id.as_str(),
            tool.tool_kind(),
            tool.path.as_str(),
            tool.since_ms
        ),
        (
            "agent-3",
            v1::ToolKind::Edit,
            "src/auth.rs",
            1_796_587_000_000
        )
    );
    assert!(tool.node_id.is_empty() && tool.tool.is_empty() && tool.step.is_empty() && !tool.cut);

    let step = v1::AgentActivity::decode(fixture("agora.v1.AgentActivity.step.bin").as_slice())
        .expect("step");
    assert_eq!(step.tool_kind(), v1::ToolKind::Unspecified);
    assert_eq!(step.step, "Write the migration for the sessions table");

    let adapter =
        v1::AgentActivity::decode(fixture("agora.v1.AgentActivity.adapter_tool.bin").as_slice())
            .expect("adapter tool");
    assert_eq!(
        (adapter.tool.as_str(), adapter.tool_kind()),
        ("read_file", v1::ToolKind::Unspecified)
    );

    let cut = v1::AgentActivity::decode(fixture("agora.v1.AgentActivity.cut.bin").as_slice())
        .expect("cut");
    assert!(cut.cut);
    assert_eq!(cut.step.chars().count(), 120);

    // Toward a window the hub names the machine and the agent's hub-wide id.
    let window = v1::AgentActivity::decode(fixture("agora.v1.AgentActivity.window.bin").as_slice())
        .expect("window");
    assert_eq!(
        (
            window.agent_id.as_str(),
            window.node_id.as_str(),
            window.tool_kind()
        ),
        (
            "node-fixture/agent-3",
            "node-fixture",
            v1::ToolKind::Execute
        )
    );

    // A clear names only the agent.
    let clear = v1::AgentActivity::decode(fixture("agora.v1.AgentActivity.clear.bin").as_slice())
        .expect("clear");
    assert_eq!(
        clear,
        v1::AgentActivity {
            agent_id: "agent-3".into(),
            ..Default::default()
        }
    );
}

#[test]
fn the_snapshot_carries_the_last_line_and_an_older_one_has_none() {
    let snapshot = v1::Snapshot::decode(fixture("agora.v1.Snapshot.activity.bin").as_slice())
        .expect("snapshot");
    let lines: Vec<_> = snapshot
        .agents
        .iter()
        .map(|a| {
            (
                a.agent_id.as_str(),
                a.activity.as_ref().map(|l| l.path.as_str()),
            )
        })
        .collect();
    assert_eq!(
        lines,
        [
            ("node-fixture/agent-3", Some("src/auth.rs")),
            ("node-fixture/agent-4", None)
        ]
    );

    // A snapshot written before the field (the state-time supplement's fixture) has no line: today's behaviour.
    let older = v1::Snapshot::decode(
        include_bytes!("../../../schema/fixtures/state-time/agora.v1.Snapshot.state_time.bin")
            .as_slice(),
    )
    .expect("older snapshot");
    assert!(older.agents.iter().all(|a| a.activity.is_none()));
}

/// ADR-0161 Amendment A (t-12306): the counts of this turn's plan ride on the line, beside a tool call or a step, or alone.
#[test]
fn the_line_counts_the_plans_steps() {
    let plan = v1::AgentActivity::decode(fixture("agora.v1.AgentActivity.plan.bin").as_slice())
        .expect("plan");
    assert_eq!(
        (
            plan.tool_kind(),
            plan.path.as_str(),
            plan.plan_done,
            plan.plan_total
        ),
        (v1::ToolKind::Edit, "src/auth.rs", 2, 5)
    );

    // Every step done and the agent writing its answer: the counts alone are the line.
    let only =
        v1::AgentActivity::decode(fixture("agora.v1.AgentActivity.plan_only.bin").as_slice())
            .expect("plan only");
    assert_eq!(
        only,
        v1::AgentActivity {
            agent_id: "agent-3".into(),
            plan_done: 5,
            plan_total: 5,
            ..Default::default()
        }
    );

    let snapshot =
        v1::Snapshot::decode(fixture("agora.v1.Snapshot.plan.bin").as_slice()).expect("snapshot");
    let line = snapshot.agents[0].activity.as_ref().expect("line");
    assert_eq!(
        (line.step.as_str(), line.plan_done, line.plan_total),
        ("Write the migration for the sessions table", 2, 5)
    );

    // A line written before the counts has none: no plan, nothing drawn.
    for name in [
        "agora.v1.AgentActivity.tool.bin",
        "agora.v1.AgentActivity.step.bin",
        "agora.v1.AgentActivity.window.bin",
    ] {
        let older = v1::AgentActivity::decode(fixture(name).as_slice()).expect("older line");
        assert_eq!((older.plan_done, older.plan_total), (0, 0), "{name}");
    }
}

/// `AgentActivity` as a peer built before Amendment A reads it (fields 1 to 8 only).
#[derive(Clone, PartialEq, prost::Message)]
struct OlderAgentActivity {
    #[prost(string, tag = "1")]
    agent_id: String,
    #[prost(string, tag = "2")]
    node_id: String,
    #[prost(int32, tag = "3")]
    tool_kind: i32,
    #[prost(string, tag = "4")]
    path: String,
    #[prost(string, tag = "5")]
    tool: String,
    #[prost(string, tag = "6")]
    step: String,
    #[prost(bool, tag = "7")]
    cut: bool,
    #[prost(uint64, tag = "8")]
    since_ms: u64,
}

/// Version skew: an older hub or window decodes a line with counts as the same line without them, and a counts-only line as one with
/// no tool kind, path, tool or step, which it reads as a clear (no line drawn, as before the amendment).
#[test]
fn an_older_peer_reads_the_line_without_its_counts() {
    let plan = OlderAgentActivity::decode(fixture("agora.v1.AgentActivity.plan.bin").as_slice())
        .expect("older decode");
    assert_eq!(
        (
            plan.agent_id.as_str(),
            plan.tool_kind,
            plan.path.as_str(),
            plan.since_ms
        ),
        (
            "agent-3",
            v1::ToolKind::Edit as i32,
            "src/auth.rs",
            1_796_587_010_000
        )
    );

    let only =
        OlderAgentActivity::decode(fixture("agora.v1.AgentActivity.plan_only.bin").as_slice())
            .expect("older decode");
    assert_eq!(
        only,
        OlderAgentActivity {
            agent_id: "agent-3".into(),
            ..Default::default()
        }
    );
}

/// The numbers, the frame kind and the capability the supplement gives: one moved would break every peer of another version.
#[test]
fn the_activity_numbers_kind_and_capability_are_fixed() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let message = |name: &str| pool.get_message_by_name(name).expect("message");
    let number = |msg: &str, field: &str| {
        message(msg)
            .get_field_by_name(field)
            .expect("field")
            .number()
    };
    assert_eq!(number("agora.v1.AgentSnapshot", "activity"), 63);
    let fields: Vec<_> = [
        "agent_id",
        "node_id",
        "tool_kind",
        "path",
        "tool",
        "step",
        "cut",
        "since_ms",
        "plan_done",
        "plan_total",
    ]
    .iter()
    .map(|f| number("agora.v1.AgentActivity", f))
    .collect();
    assert_eq!(fields, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(kinds::AGENT_ACTIVITY, 7);
    // Distinct from every other kind on the events stream.
    for other in [
        kinds::EVENT,
        kinds::EVENT_ACK,
        kinds::SUBSCRIBE,
        kinds::SNAPSHOT,
        kinds::POSITIONED_EVENT,
        kinds::PAIR_REQUESTED,
        kinds::PAIR_DECIDED,
    ] {
        assert_ne!(other, kinds::AGENT_ACTIVITY);
    }
    assert!(!kinds::is_replica(kinds::AGENT_ACTIVITY));
    assert_eq!(handshake::AGENT_ACTIVITY_V1, "agent.activity.v1");
}
