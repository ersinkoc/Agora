//! ADR-0169's schema step (t-6001): golden fixtures for `FlowEnable` / `FlowStop` / `FlowCheckRun` (CommandRequest 214 / 215 / 216),
//! the answers `FlowInfo` and `FlowCheckResult` (CommandOk 102 / 103), `FlowChanged` (Event 132) and `TaskSnapshot.flow_run` (18), and
//! a node board's `LocalTaskBoardRow.flow_run` (12, t-6003 S3b-3c), a shared project's flow give `TaskDispatch.flow_give` (10) and its
//! history kind `FLOW_STEP` (20, ADR-0169 Amendment A, t-6269), and a shared card's `TaskChanged.flow_run` (7, ADR-0169 Amendment A), in
//! `schema/fixtures/flow/` as `agora.v1.<Message>.<case>.json` plus `.bin`, and the statement's shape. A fixture is never edited, only
//! added. To create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test flow`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::path::PathBuf;

use agora_protocol::flow::{message_of, shape, FlowShape, ISSUE_WINDOW_MS, MAX_FLOW_MS};
use agora_protocol::v1::{self, command_ok, command_request, event, flow_role_binding};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage, Kind};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema/fixtures/flow")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(dir().join(name)).expect("read bin (run with AGORA_WRITE_FIXTURES=1)")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The fixture's JSON with every number in its proto3 JSON string form (allowed for every numeric type). In a workspace build agora-hub
/// turns on serde_json's `arbitrary_precision`, which hands a number to a `double` field as a map (as replica.rs, 27300f819); a string
/// reads the same either way, and the fixture itself stays as published.
fn numbers_as_strings(json: &str) -> String {
    fn walk(v: serde_json::Value) -> serde_json::Value {
        use serde_json::Value;
        match v {
            Value::Number(n) => Value::String(n.to_string()),
            Value::Array(a) => Value::Array(a.into_iter().map(walk).collect()),
            Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, walk(v))).collect()),
            other => other,
        }
    }
    walk(serde_json::from_str(json).expect("json")).to_string()
}

#[test]
fn the_flow_fixtures_round_trip_and_decode_in_the_typed_messages() {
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
        let json = numbers_as_strings(&std::fs::read_to_string(&path).expect("read json"));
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
            "agora.v1.Event" => v1::Event::decode(bin.as_slice())
                .expect("typed")
                .encode_to_vec(),
            "agora.v1.TaskSnapshot" => v1::TaskSnapshot::decode(bin.as_slice())
                .expect("typed")
                .encode_to_vec(),
            "agora.v1.LocalTaskBoardRow" => v1::LocalTaskBoardRow::decode(bin.as_slice())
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
            "agora.v1.CommandOk.check_result.json",
            "agora.v1.CommandOk.flow.json",
            "agora.v1.CommandRequest.check_run.json",
            "agora.v1.CommandRequest.enable.json",
            "agora.v1.CommandRequest.stop.json",
            "agora.v1.CommandRequest.task_dispatch_flow_give.json",
            "agora.v1.Event.flow_changed.json",
            "agora.v1.Event.task_changed_flow_paused_why.json",
            "agora.v1.Event.task_changed_flow_run.json",
            "agora.v1.Event.task_history_flow_step.json",
            "agora.v1.LocalTaskBoardRow.flow_paused_why.json",
            "agora.v1.LocalTaskBoardRow.with_flow_run.json",
            "agora.v1.TaskSnapshot.flow_paused_untaken.json",
            "agora.v1.TaskSnapshot.flow_paused_why.json",
            "agora.v1.TaskSnapshot.with_flow_run.json",
        ]
    );
}

/// The enable fixture's statement: the template of docs/specs/flows.md, signed as the first signing vector.
fn statement() -> v1::FlowStatement {
    let req = v1::CommandRequest::decode(fixture("agora.v1.CommandRequest.enable.bin").as_slice())
        .expect("enable");
    match req.command {
        Some(command_request::Command::FlowEnable(v1::FlowEnable {
            statement: Some(s),
            expected_team_version: 6,
        })) => s,
        other => panic!("not a FlowEnable at version 6: {other:?}"),
    }
}

#[test]
fn the_commands_answers_and_events_read_as_the_flow_arms() {
    let s = statement();
    let vectors: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir().join("../signing/flow-enable-v1.json")).expect("vectors"),
    )
    .expect("JSON");
    let first = &vectors["cases"][0];
    assert_eq!(
        hex(&message_of(&s)),
        first["signed_hex"].as_str().expect("hex")
    );
    assert_eq!(
        hex(&s.flow_sha256),
        first["flow_sha256_hex"].as_str().expect("sha")
    );
    // The flow's bytes are the template the format spec shows, exactly. A Windows checkout may give the spec CRLF line ends (it is
    // documentation, not a fixture): its lines are read as LF, as the fixture's bytes are.
    let spec = std::fs::read_to_string(dir().join("../../../docs/specs/flows.md"))
        .expect("spec")
        .replace("\r\n", "\n");
    let start = spec.find("```toml\n").expect("template") + "```toml\n".len();
    let end = start + spec[start..].find("```").expect("end of template");
    assert_eq!(s.flow, &spec.as_bytes()[start..end]);
    assert!(matches!(
        s.bindings[0].to,
        Some(flow_role_binding::To::Role(r)) if r == v1::TeamRole::Developer as i32
    ));

    let stop = v1::CommandRequest::decode(fixture("agora.v1.CommandRequest.stop.bin").as_slice())
        .expect("stop");
    match stop.command {
        Some(command_request::Command::FlowStop(f)) => {
            assert_eq!(
                (f.flow_sha256, f.task_id.as_str()),
                (s.flow_sha256.clone(), "t-12")
            );
        }
        other => panic!("{other:?}"),
    }
    let run =
        v1::CommandRequest::decode(fixture("agora.v1.CommandRequest.check_run.bin").as_slice())
            .expect("check run");
    let run_id = match run.command {
        Some(command_request::Command::FlowCheckRun(r)) => {
            // The node reads the check from the statement it carries, never from the request.
            assert_eq!(r.statement.as_ref(), Some(&s));
            assert_eq!((r.step_id.as_str(), r.run_id.len()), ("tests", 16));
            r.run_id
        }
        other => panic!("{other:?}"),
    };
    let ok = v1::CommandOk::decode(fixture("agora.v1.CommandOk.check_result.bin").as_slice())
        .expect("result");
    match ok.result {
        Some(command_ok::Result::FlowCheckResult(r)) => {
            assert_eq!(r.run_id, run_id);
            assert!(!r.outcome && r.has_metric);
            assert_eq!((r.metric, r.exit_status), (71.5, 1));
        }
        other => panic!("{other:?}"),
    }
    let ok = v1::CommandOk::decode(fixture("agora.v1.CommandOk.flow.bin").as_slice()).expect("ok");
    match ok.result {
        Some(command_ok::Result::Flow(info)) => {
            assert_eq!(info.state, v1::FlowState::Enabled as i32);
            assert_eq!(
                (info.team_version, info.expires_at_ms),
                (7, s.expires_at_ms)
            );
        }
        other => panic!("{other:?}"),
    }
    let ev =
        v1::Event::decode(fixture("agora.v1.Event.flow_changed.bin").as_slice()).expect("event");
    match ev.body {
        Some(event::Body::FlowChanged(c)) => {
            assert_eq!(c.statement.as_ref(), Some(&s));
            assert_eq!(c.actor_device_id, s.signer_device_id);
        }
        other => panic!("{other:?}"),
    }
    let task =
        v1::TaskSnapshot::decode(fixture("agora.v1.TaskSnapshot.with_flow_run.bin").as_slice())
            .expect("task");
    let run = task.flow_run.expect("flow run");
    assert_eq!(
        (run.step_id.as_str(), run.loop_count, run.state),
        ("wait-developer", 1, v1::TaskFlowRunState::Waiting as i32)
    );
    // t-6003 S3b-3c: a node board's card carries its run as field 12; an older row has none.
    let row = v1::LocalTaskBoardRow::decode(
        fixture("agora.v1.LocalTaskBoardRow.with_flow_run.bin").as_slice(),
    )
    .expect("row");
    let run = row.flow_run.expect("flow run");
    assert_eq!(
        (
            run.step_id.as_str(),
            run.loop_count,
            run.state,
            row.claim_revision
        ),
        ("tests", 1, v1::TaskFlowRunState::Running as i32, 7)
    );
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = pool
        .get_message_by_name("agora.v1.LocalTaskBoardRow")
        .and_then(|m| m.get_field_by_name("flow_run"))
        .expect("flow_run");
    assert_eq!(
        (
            field.number(),
            field.kind().as_message().map(|m| m.full_name().to_string())
        ),
        (12, Some("agora.v1.TaskFlowRun".to_string()))
    );
    let older = v1::LocalTaskBoardRow {
        task_id: "t-1".into(),
        ..Default::default()
    };
    assert!(
        v1::LocalTaskBoardRow::decode(older.encode_to_vec().as_slice())
            .expect("older")
            .flow_run
            .is_none()
    );
    // ADR-0169 Amendment A: a shared card's change carries its run as field 7; an older change has none.
    let event = v1::Event::decode(fixture("agora.v1.Event.task_changed_flow_run.bin").as_slice())
        .expect("event");
    let Some(v1::event::Body::TaskChanged(changed)) = event.body else {
        panic!("not a TaskChanged");
    };
    let run = changed.flow_run.expect("flow run");
    assert_eq!(
        (run.name.as_str(), run.step_id.as_str(), run.state),
        (
            "lead-dev-review",
            "tests",
            v1::TaskFlowRunState::Running as i32
        )
    );
    let field = pool
        .get_message_by_name("agora.v1.TaskChanged")
        .and_then(|m| m.get_field_by_name("flow_run"))
        .expect("flow_run");
    assert_eq!(
        (
            field.number(),
            field.kind().as_message().map(|m| m.full_name().to_string())
        ),
        (7, Some("agora.v1.TaskFlowRun".to_string()))
    );
    let older = v1::TaskChanged {
        task_id: "t-1".into(),
        ..Default::default()
    };
    assert!(v1::TaskChanged::decode(older.encode_to_vec().as_slice())
        .expect("older")
        .flow_run
        .is_none());
}

/// ADR-0169 Amendment E decision 6: a paused run says why in `TaskFlowRun.paused_why` (7), on all three cards that carry a run; a run
/// from before the field has none.
#[test]
fn a_paused_flow_run_says_why_and_an_older_one_says_nothing() {
    let task =
        v1::TaskSnapshot::decode(fixture("agora.v1.TaskSnapshot.flow_paused_why.bin").as_slice())
            .expect("task");
    let untaken = fixture("agora.v1.TaskSnapshot.flow_paused_untaken.bin");
    let untaken = v1::TaskSnapshot::decode(untaken.as_slice()).expect("task");
    let row = v1::LocalTaskBoardRow::decode(
        fixture("agora.v1.LocalTaskBoardRow.flow_paused_why.bin").as_slice(),
    )
    .expect("row");
    let event =
        v1::Event::decode(fixture("agora.v1.Event.task_changed_flow_paused_why.bin").as_slice())
            .expect("event");
    let Some(v1::event::Body::TaskChanged(changed)) = event.body else {
        panic!("not a TaskChanged");
    };
    for (run, why) in [
        (task.flow_run, "confinement"),
        (untaken.flow_run, "untaken"),
        (row.flow_run, "lost"),
        (changed.flow_run, "checks"),
    ] {
        let run = run.expect("flow run");
        assert_eq!(
            (run.state, run.paused_why.as_str()),
            (v1::TaskFlowRunState::Paused as i32, why)
        );
    }
    let field = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET)
        .expect("descriptor set")
        .get_message_by_name("agora.v1.TaskFlowRun")
        .and_then(|m| m.get_field_by_name("paused_why"))
        .expect("paused_why");
    assert_eq!((field.number(), field.kind()), (7, Kind::String));
    // The run published before the field: nothing is said of a cause.
    let before =
        v1::TaskSnapshot::decode(fixture("agora.v1.TaskSnapshot.with_flow_run.bin").as_slice())
            .expect("task")
            .flow_run
            .expect("flow run");
    assert!(before.paused_why.is_empty());
}

/// ADR-0169 Amendment A (t-6269 schema step): a shared project's flow give rides in `TaskDispatch.flow_give` (10) and a flow's step is a
/// task history line of kind `FLOW_STEP` (20); an older dispatch carries no give, and an older history kind reads as before.
#[test]
fn a_shared_flows_give_and_its_history_step_read_as_their_fields() {
    let req = v1::CommandRequest::decode(
        fixture("agora.v1.CommandRequest.task_dispatch_flow_give.bin").as_slice(),
    )
    .expect("request");
    let Some(command_request::Command::TaskDispatch(d)) = req.command else {
        panic!("{req:?}");
    };
    let give = d.flow_give.expect("flow give");
    assert_eq!(give.flow_sha256, statement().flow_sha256);
    assert_eq!(
        (give.slot.as_str(), give.team_version, d.by_user.as_str()),
        ("developer", 8, "flow:lead-dev-review")
    );
    assert!(
        d.leader_give.is_none() && d.leader_transfer.is_none() && d.replace_claim_revision == 0
    );
    let ev = v1::Event::decode(fixture("agora.v1.Event.task_history_flow_step.bin").as_slice())
        .expect("event");
    let Some(event::Body::TaskHistoryRecorded(h)) = ev.body else {
        panic!("{ev:?}");
    };
    let entry = h.entry.expect("entry");
    assert_eq!(entry.kind, v1::TaskHistoryKind::FlowStep as i32);
    assert_eq!(v1::TaskHistoryKind::FlowStep as i32, 20);
    assert_eq!(entry.actor_user_id, "flow:lead-dev-review");
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let field = pool
        .get_message_by_name("agora.v1.TaskDispatch")
        .and_then(|m| m.get_field_by_name("flow_give"))
        .expect("flow_give");
    assert_eq!(
        (
            field.number(),
            field.kind().as_message().map(|m| m.full_name().to_string())
        ),
        (10, Some("agora.v1.FlowGive".to_string()))
    );
    let older = v1::TaskDispatch {
        task_id: "t-1".into(),
        ..Default::default()
    };
    assert!(v1::TaskDispatch::decode(older.encode_to_vec().as_slice())
        .expect("older")
        .flow_give
        .is_none());
}

/// The shape the writer and a node hold a statement to before its signature, each rule on its own.
#[test]
fn a_flow_statements_shape_is_checked_before_its_signature() {
    let good = statement();
    let now = good.issued_at_ms + 1;
    assert_eq!(shape(&good, now), Ok(()));
    let with = |f: &dyn Fn(&mut v1::FlowStatement)| {
        let mut s = good.clone();
        f(&mut s);
        shape(&s, now)
    };
    let role = |slot: &str| v1::FlowRoleBinding {
        slot: slot.into(),
        to: Some(flow_role_binding::To::Role(v1::TeamRole::Developer as i32)),
    };
    for (case, f) in [
        (
            "no project",
            &(|s: &mut v1::FlowStatement| s.project_id.clear()) as &dyn Fn(&mut v1::FlowStatement),
        ),
        ("a name in capitals", &|s| s.name = "Lead".into()),
        ("no flow", &|s| s.flow.clear()),
        ("a flow past 64 KiB", &|s| {
            s.flow = vec![b'#'; 64 * 1024 + 1]
        }),
        ("a short hash", &|s| s.flow_sha256.truncate(31)),
        ("bindings not sorted", &|s| {
            s.bindings = vec![role("reviewer"), role("developer")]
        }),
        ("a slot bound twice", &|s| {
            s.bindings = vec![role("developer"), role("developer")]
        }),
        ("a slot bound to nothing", &|s| s.bindings[0].to = None),
        ("a slot bound to no role", &|s| {
            s.bindings[0].to = Some(flow_role_binding::To::Role(0))
        }),
        ("a slot bound to an agent with no run", &|s| {
            s.bindings[0].to = Some(flow_role_binding::To::Agent(v1::TeamAgentIdentity {
                node_id: "blackview".into(),
                agent_id: "agent-3".into(),
                first_run_id: Vec::new(),
            }))
        }),
        ("too many tasks", &|s| {
            s.budget = Some(v1::FlowBudget {
                tasks: 101,
                ..Default::default()
            })
        }),
        ("too many checks an hour", &|s| {
            s.budget = Some(v1::FlowBudget {
                checks_per_hour: 121,
                ..Default::default()
            })
        }),
        ("no team version", &|s| s.team_version = 0),
        ("an end before its start", &|s| {
            s.expires_at_ms = s.issued_at_ms
        }),
        ("more than 24 hours", &|s| {
            s.expires_at_ms = s.issued_at_ms + MAX_FLOW_MS + 1
        }),
    ] {
        assert_eq!(with(f), Err(FlowShape::Invalid), "{case}");
    }
    assert_eq!(
        with(&|s| s.expires_at_ms = s.issued_at_ms + MAX_FLOW_MS),
        Ok(())
    );
    assert_eq!(with(&|s| s.bindings.clear()), Ok(()));
    assert_eq!(shape(&good, good.expires_at_ms), Err(FlowShape::Expired));
    for (case, f) in [
        (
            "no signer",
            &(|s: &mut v1::FlowStatement| s.signer_device_id.clear())
                as &dyn Fn(&mut v1::FlowStatement),
        ),
        ("a nonce in capitals", &|s| s.nonce = s.nonce.to_uppercase()),
        ("a short nonce", &|s| s.nonce.truncate(31)),
        ("a short signature", &|s| s.signature.truncate(63)),
        ("signed too long ago", &|s| {
            s.issued_at_ms = now - ISSUE_WINDOW_MS - 1
        }),
    ] {
        assert_eq!(with(f), Err(FlowShape::Signature), "{case}");
    }
}
