//! ADR-0169 (t-6003 S3b-2): the owner's `FlowEnable` and `FlowStop` for a project this node's board writes.
//!
//! A flow is taken only when its statement is for this project (its folded id, a project of this node whose board this node writes), makes
//! the next team version, carries a flow this node reads and can run on that board (a `take` first, no `go_on`, no Review asked of a
//! board without it), binds every slot of the flow and no other, binds an agent only when it is one of the team's on this node, and
//! carries the signature of one of the owner's own trusted devices ([`crate::grants::Grants::flow_statement_action`]). The board then
//! takes it at the next team version ([`crate::mesh_server::MeshServer::enable_flow`]). A Stop only narrows, so it is not signed.

use super::actions::{capability_missing, invalid};
use super::*;
use crate::mesh_server::flow_writer::flow_info;
use crate::mesh_server::team_writer::{flow_of, identity_of};
use agora_protocol::v1::{flow_role_binding::To, FlowState};
use v1::command_ok::Result as Ok_;

pub(super) fn flow_command(ctx: &ControlContext, cmd: &Cmd) -> Result<v1::CommandOk, Error> {
    let mesh = ctx
        .mesh
        .as_ref()
        .filter(|mesh| mesh.team_writer())
        .ok_or_else(|| capability_missing(agora_protocol::handshake::FLOW_V1))?;
    let info = match cmd {
        Cmd::FlowEnable(enable) => flow_enable(ctx, mesh, enable, crate::grants::now_ms())?,
        Cmd::FlowStop(stop) => flow_stop(ctx, mesh, stop)?,
        _ => return Err(invalid("command")),
    };
    Ok(v1::CommandOk {
        result: Some(Ok_::Flow(info)),
    })
}

fn flow_enable(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    enable: &v1::FlowEnable,
    now: u64,
) -> Result<v1::FlowInfo, Error> {
    let s = enable
        .statement
        .as_ref()
        .ok_or_else(|| invalid("statement"))?;
    let project = s.project_id.as_str();
    if !ctx.has_project(project) || agora_core::fold_project_id(project) != project {
        return Err(invalid("project_id"));
    }
    if enable.expected_team_version.checked_add(1) != Some(s.team_version) {
        return Err(invalid("statement"));
    }
    // A shared project's flow is the hub's; a project this board does not write has no team to bind slots to.
    let review_on = mesh
        .flow_board_review(project)
        .ok_or_else(|| invalid("project_id"))?;
    let flow = agora_core::flow::parse(&s.flow).map_err(|_| invalid("flow"))?;
    if flow.name != s.name
        || agora_core::flow_run::runnable_on_node_board(&flow, review_on).is_err()
    {
        return Err(invalid("flow"));
    }
    // Every slot bound, and only the flow's: the shape already checked the bindings are sorted and without repeats.
    let mut slots = flow.slots.clone();
    slots.sort();
    if s.bindings.iter().map(|b| &b.slot).ne(slots.iter()) {
        return Err(invalid("flow"));
    }
    let team = mesh.flow_team(project);
    for binding in &s.bindings {
        if let Some(To::Agent(agent)) = &binding.to {
            let identity = identity_of(agent).ok_or_else(|| invalid("flow"))?;
            if identity.node.as_str() != ctx.node_id || team.member(&identity).is_none() {
                return Err(invalid("flow"));
            }
        }
    }
    let grants = ctx
        .local_review_grants
        .as_ref()
        .ok_or_else(|| capability_missing(agora_protocol::handshake::FLOW_V1))?;
    grants.flow_statement_action(s, now)?;
    let kept = flow_of(s).ok_or_else(|| invalid("flow"))?;
    mesh.enable_flow(project, enable.expected_team_version, kept.clone())?;
    Ok(flow_info(project, &kept, FlowState::Enabled))
}

/// The owner's Stop. It checks no caller: only this node's own control socket (the person at this machine) brings it today. When a hub
/// relays `FlowStop` (S3d), the node must take it only from the owner's devices or under the project leader's grant (ADR-0169), never
/// from any window, with a test there.
fn flow_stop(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    stop: &v1::FlowStop,
) -> Result<v1::FlowInfo, Error> {
    if !ctx.has_project(&stop.project_id) {
        return Err(invalid("project_id"));
    }
    if stop.flow_sha256.len() != 32 {
        return Err(invalid("flow_sha256"));
    }
    // One task's run is stopped by the runner (t-6003 S3b-3); until then there is none to stop.
    if !stop.task_id.is_empty() {
        return Err(Error::new(ErrorCode::FlowNotEnabled));
    }
    mesh.stop_flow(&stop.project_id, &stop.flow_sha256)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::super::team::tests::{node_with, set, who, Node, P, RUN_A};
    use super::*;
    use std::collections::BTreeSet;

    const NONCE: &str = "00112233445566778899aabbccddeeff";

    /// The template of `docs/specs/flows.md`, with `ask` for `go_on` instead of the Review when `go_on`.
    fn template(go_on: bool) -> Vec<u8> {
        let ask = if go_on {
            "for = \"go_on\"\ntext = \"Go on?\""
        } else {
            "for = \"review\""
        };
        format!(
            r#"format = 1
name = "lead-dev-review"
slots = ["developer", "reviewer"]

[[steps]]
id = "take"
kind = "take"
next = "give-developer"

[[steps]]
id = "give-developer"
kind = "give"
slot = "developer"
next = "wait-developer"

[[steps]]
id = "wait-developer"
kind = "wait"
for = "reported"
next = "tests"

[[steps]]
id = "tests"
kind = "check"
argv = ["cargo", "test"]
next = "tests-passed"

[[steps]]
id = "tests-passed"
kind = "branch"
if_true = "give-reviewer"
if_false = {{ to = "give-developer", note = "The tests failed.", tail = true }}

[[steps]]
id = "give-reviewer"
kind = "give"
slot = "reviewer"
next = "wait-reviewer"

[[steps]]
id = "wait-reviewer"
kind = "wait"
for = "reported"
next = "review"

[[steps]]
id = "review"
kind = "ask"
{ask}
next = "tell-leader"

[[steps]]
id = "tell-leader"
kind = "message"
to = "leader"
text = "A task passed its review."
next = "take"
"#
        )
        .into_bytes()
    }

    fn role(slot: &str, role: v1::TeamRole) -> v1::FlowRoleBinding {
        v1::FlowRoleBinding {
            slot: slot.into(),
            to: Some(To::Role(role as i32)),
        }
    }

    /// The owner's statement for `flow`, made at `expected` + 1, signed by `key` as `device`.
    fn statement(
        key: &ring::signature::EcdsaKeyPair,
        device: &str,
        flow: Vec<u8>,
        bindings: Vec<v1::FlowRoleBinding>,
        expected: u64,
    ) -> Cmd {
        signed(key, device, flow, bindings, expected, |_| {})
    }

    /// [`statement`], changed by `edit` before it is signed.
    fn signed(
        key: &ring::signature::EcdsaKeyPair,
        device: &str,
        flow: Vec<u8>,
        bindings: Vec<v1::FlowRoleBinding>,
        expected: u64,
        edit: impl FnOnce(&mut v1::FlowStatement),
    ) -> Cmd {
        let now = crate::grants::now_ms();
        let mut s = v1::FlowStatement {
            project_id: P.into(),
            name: "lead-dev-review".into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            bindings,
            team_version: expected + 1,
            issued_at_ms: now,
            expires_at_ms: now + 60 * 60 * 1000,
            nonce: NONCE.into(),
            signer_device_id: device.into(),
            ..Default::default()
        };
        edit(&mut s);
        let rng = ring::rand::SystemRandom::new();
        s.signature = key
            .sign(&rng, &agora_protocol::flow::message_of(&s))
            .unwrap()
            .as_ref()
            .to_vec();
        Cmd::FlowEnable(v1::FlowEnable {
            statement: Some(s),
            expected_team_version: expected,
        })
    }

    fn bound() -> Vec<v1::FlowRoleBinding> {
        vec![
            role("developer", v1::TeamRole::Developer),
            role("reviewer", v1::TeamRole::Reviewer),
        ]
    }

    fn info(n: &Node, cmd: Cmd) -> Result<v1::FlowInfo, Error> {
        match flow_command(&n.ctx, &cmd)?.result {
            Some(Ok_::Flow(info)) => Ok(info),
            other => panic!("not a flow: {other:?}"),
        }
    }

    fn stop(sha: &[u8]) -> Cmd {
        Cmd::FlowStop(v1::FlowStop {
            project_id: P.into(),
            flow_sha256: sha.to_vec(),
            task_id: String::new(),
        })
    }

    /// A node whose board writes `p` with Review, with a as its leader (team version 1).
    fn led(tag: &str) -> Node {
        let n = node_with(tag, &BTreeSet::from([P.to_string()]));
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        n
    }

    /// ADR-0169 decision 5 (t-6003 S3b-2): the owner's flow is taken at the next team version, kept on disk with the team (the store then
    /// at version 5) and read back after a restart; the lookup a node's checks use finds it while it is enabled.
    #[test]
    fn the_owners_flow_is_kept_with_the_team_and_found_while_it_is_enabled() {
        let n = led("flow-ok");
        let flow = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        assert_eq!(
            (flow.team_version, flow.state, flow.name.as_str()),
            (2, FlowState::Enabled as i32, "lead-dev-review")
        );
        assert_eq!(n.mesh.local_team(P).version(), 2);
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(
            stored["version"], 5,
            "a store holding a flow is at version 5"
        );
        assert_eq!(stored["flows"][0]["state"], "enabled");
        let in_force = n.mesh.flows_in_force();
        let (version, kept) = in_force(P).expect("the flow in force");
        assert_eq!((version, kept.flow_sha256), (2, flow.flow_sha256.clone()));
        // A restart reads the flow back exactly.
        let again = Arc::new(
            crate::mesh_server::MeshServer::new(
                &n.dir.join("m2"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        again.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        again.set_team_writer(true);
        assert_eq!(again.flow_info(P), Some(flow));
    }

    /// ADR-0169: a statement the board cannot take is refused and changes nothing: another version than the team's, a statement that
    /// does not make the next version, another device's signature, an unbound slot, a step the schema has no card for.
    #[test]
    fn a_flow_the_writer_cannot_take_is_refused_and_nothing_changes() {
        let n = led("flow-refused");
        let code = |r: Result<v1::FlowInfo, Error>| r.unwrap_err().code;
        assert_eq!(
            code(info(
                &n,
                statement(&n.owner, "dev-1", template(false), bound(), 0)
            )),
            ErrorCode::FlowStaleVersion
        );
        let Cmd::FlowEnable(mut skewed) = statement(&n.owner, "dev-1", template(false), bound(), 1)
        else {
            unreachable!()
        };
        skewed.expected_team_version = 2;
        assert_eq!(
            code(info(&n, Cmd::FlowEnable(skewed))),
            ErrorCode::ProtocolInvalidMessage
        );
        assert_eq!(
            code(info(
                &n,
                statement(&n.owner, "dev-2", template(false), bound(), 1)
            )),
            ErrorCode::ApprovalSignatureInvalid
        );
        let one_slot = vec![role("developer", v1::TeamRole::Developer)];
        assert_eq!(
            code(info(
                &n,
                statement(&n.owner, "dev-1", template(false), one_slot, 1)
            )),
            ErrorCode::ProtocolInvalidMessage
        );
        assert_eq!(
            code(info(
                &n,
                statement(&n.owner, "dev-1", template(true), bound(), 1)
            )),
            ErrorCode::ProtocolInvalidMessage
        );
        assert_eq!(n.mesh.local_team(P).version(), 1);
        assert_eq!(n.mesh.flow_info(P), None);
    }

    /// t-6003 Q8: a board adopted for its team has no Review, so a flow that asks for one is refused there.
    #[test]
    fn a_flow_that_asks_for_a_review_is_refused_on_a_board_without_review() {
        let n = node_with("flow-review-off", &BTreeSet::new());
        n.run(set(0, who("a", 1), &RUN_A, v1::TeamRole::Leader))
            .unwrap();
        let refused = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        );
        assert_eq!(refused.unwrap_err().code, ErrorCode::ProtocolInvalidMessage);
    }

    /// ADR-0169 decision 7: Stop names the flow in force; it is written durably, the flow is no longer in force, and enabling the same
    /// flow again (at the next version) goes on with it.
    #[test]
    fn a_stopped_flow_is_not_in_force_until_the_owner_enables_it_again() {
        let n = led("flow-stop");
        let flow = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        assert_eq!(
            info(&n, stop(&[0; 32])).unwrap_err().code,
            ErrorCode::FlowNotEnabled
        );
        let stopped = info(&n, stop(&flow.flow_sha256)).unwrap();
        assert_eq!(stopped.state, FlowState::Stopped as i32);
        assert!(n.mesh.flows_in_force()(P).is_none());
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["flows"][0]["state"], "stopped");
        assert_eq!(
            info(&n, stop(&flow.flow_sha256)).unwrap_err().code,
            ErrorCode::FlowNotEnabled,
            "nothing to stop"
        );
        let again = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 2),
        )
        .unwrap();
        assert_eq!(
            (again.team_version, again.state),
            (3, FlowState::Enabled as i32)
        );
        assert!(n.mesh.flows_in_force()(P).is_some());
    }

    /// t-6003 S3b-3a: a flow with no give or check, `take` → `message` to the leader → `move` to Blocked → `take`.
    const TRIAGE: &str = r#"format = 1
name = "triage"
slots = []

[[steps]]
id = "take"
kind = "take"
next = "tell"

[[steps]]
id = "tell"
kind = "message"
to = "leader"
text = "Look at this task."
next = "park"

[[steps]]
id = "park"
kind = "move"
column = "blocked"
next = "take"
"#;

    fn agent_task(n: &Node, title: &str) -> String {
        n.mesh
            .board_change_for_test(P, |m| {
                m.task_create(&AgentId::new("b"), title, "", &[])
                    .map_err(|_| invalid("task"))
            })
            .unwrap()
            .as_str()
            .to_string()
    }

    /// The daemon's guard over `n`'s flows, with the machine's `flow` policy on while the switch holds.
    fn guarded(n: &Node) -> Arc<std::sync::atomic::AtomicBool> {
        use crate::mesh_server::flow_driver::FlowHalt;
        let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (grants, policy) = (n.ctx.local_review_grants.clone().unwrap(), Arc::clone(&on));
        n.mesh.set_flow_guard(Box::new(move |statement, now| {
            if !policy.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(FlowHalt::PolicyOff);
            }
            grants
                .flow_statement_vouched(statement, now)
                .map_err(|_| FlowHalt::Signature)
        }));
        on
    }

    fn flow_notices(n: &Node, agent: &str) -> Vec<String> {
        let mesh = n.mesh.mesh();
        let mesh = mesh.lock().unwrap();
        mesh.inbox(&AgentId::new(agent), None, 100)
            .unwrap()
            .iter()
            .filter(|m| m.kind == "flow")
            .map(|m| m.body.clone())
            .collect()
    }

    fn reason(n: &Node, task: &str) -> String {
        let mesh = n.mesh.mesh();
        let entry = mesh.lock().unwrap().board_task(P, task).unwrap();
        entry.fields.map(|f| f.release_reason).unwrap_or_default()
    }

    /// t-6003 S3b-3a (ADR-0169 decisions 3 and 7, Q9): the driver takes the cards in the board's order, tells the leader the flow's
    /// fixed text, sets each card aside as Blocked (given back by the flow, so `take todo` never takes it again) and, with its tasks
    /// spent, pauses the whole flow (BUDGET_SPENT, written and told). Every step is in the store, read back after a restart.
    #[test]
    fn the_driver_takes_tells_and_sets_aside_until_the_tasks_are_spent() {
        let n = led("flow-drive");
        guarded(&n);
        let first = agent_task(&n, "first");
        let second = agent_task(&n, "second");
        let third = agent_task(&n, "third");
        let enable = signed(&n.owner, "dev-1", TRIAGE.into(), Vec::new(), 1, |s| {
            s.name = "triage".into();
            s.budget = Some(v1::FlowBudget {
                tasks: 2,
                ..Default::default()
            });
        });
        info(&n, enable).unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        let steps = n.mesh.drive_flows(now, &mut cache);
        assert!(
            steps >= 6,
            "two cards taken, told and set aside, then the pause: {steps}"
        );
        assert_eq!(reason(&n, &first), "blocked");
        assert_eq!(reason(&n, &second), "blocked");
        assert_eq!(reason(&n, &third), "", "the budget took two tasks");
        assert_eq!(
            flow_notices(&n, "a"),
            vec!["[flow triage] Look at this task.".to_string(); 2]
        );
        assert!(flow_notices(&n, "b").is_empty(), "the leader only");
        let paused = n.mesh.flow_info(P).unwrap();
        assert_eq!(paused.state, FlowState::BudgetSpent as i32);
        assert!(n.mesh.flows_in_force()(P).is_none());
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["flows"][0]["state"], "budget_spent");
        assert_eq!(stored["flows"][0]["tasks_taken"], 2);
        // Nothing more happens while it is paused.
        assert_eq!(n.mesh.drive_flows(now + 1000, &mut cache), 0);
        // A restart reads it back as it was.
        let again = Arc::new(
            crate::mesh_server::MeshServer::new(
                &n.dir.join("m2"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        again.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        again.set_team_writer(true);
        assert_eq!(again.flow_info(P), Some(paused));
    }

    /// t-6003 S3b-3a (Q4): a run that stands at a give (S3b-3b gives) waits there through a restart; Stop pauses it and enabling the
    /// same flow again goes on with the same task; past its end the flow is EXPIRED.
    #[test]
    fn a_run_waits_through_a_restart_pauses_on_stop_and_goes_on_when_enabled_again() {
        let n = led("flow-wait");
        guarded(&n);
        let task = agent_task(&n, "work");
        let flow = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        let run = |stored: &serde_json::Value| stored["flows"][0]["run"].clone();
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(stored["flows"][0]["task"], task.as_str());
        assert_eq!(run(&stored)["step"], 1, "at give-developer");
        assert_eq!(run(&stored)["phase"]["kind"], "at");
        assert_eq!(
            n.mesh.drive_flows(now + 1000, &mut cache),
            0,
            "it waits at the give"
        );
        // A restarted node finds it waiting at the same step, and does nothing of it again.
        let restarted = Arc::new(
            crate::mesh_server::MeshServer::new(
                &n.dir.join("m3"),
                agora_mesh::broker::Limits::default(),
            )
            .unwrap(),
        );
        restarted.open_local_boards(&n.dir.join("data"), "n", &BTreeSet::from([P.to_string()]));
        restarted.set_team_writer(true);
        let before = n.store().unwrap();
        assert_eq!(
            restarted.drive_flows(now + 2000, &mut Default::default()),
            0
        );
        assert_eq!(n.store().unwrap(), before, "nothing written");
        drop(restarted);
        info(&n, stop(&flow.flow_sha256)).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(run(&stored)["paused"], "stopped");
        let again = info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 2),
        )
        .unwrap();
        assert_eq!(again.state, FlowState::Enabled as i32);
        let stored: serde_json::Value = serde_json::from_slice(&n.store().unwrap()).unwrap();
        assert_eq!(
            stored["flows"][0]["task"],
            task.as_str(),
            "the same task in hand"
        );
        assert!(run(&stored).get("paused").is_none(), "going on");
        // Past the statement's end the flow is EXPIRED and its run waits.
        n.mesh.drive_flows(now + 2 * 60 * 60 * 1000, &mut cache);
        assert_eq!(
            n.mesh.flow_info(P).unwrap().state,
            FlowState::Expired as i32
        );
    }

    /// t-6003 Q9: a flow that moves a card to Doing is refused on a machine's own board; there a card is Doing only by a give.
    #[test]
    fn a_flow_that_moves_a_card_to_doing_is_refused_on_a_machines_board() {
        let n = led("flow-doing");
        let doing = TRIAGE.replace("column = \"blocked\"", "column = \"doing\"");
        let enable = signed(&n.owner, "dev-1", doing.into_bytes(), Vec::new(), 1, |s| {
            s.name = "triage".into();
        });
        assert_eq!(
            info(&n, enable).unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
    }

    /// agent-224 on S3b-3a: each step checks the owner's statement and the machine's policy again. With the policy off the run in hand
    /// pauses (written once) and nothing more is done; with no guard nothing runs at all.
    #[test]
    fn a_flow_pauses_when_the_machine_turns_its_policy_off() {
        let n = led("flow-policy");
        let task = agent_task(&n, "work");
        info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        assert_eq!(
            n.mesh.drive_flows(now, &mut cache),
            0,
            "no guard: nothing runs"
        );
        let on = guarded(&n);
        on.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            n.mesh.drive_flows(now, &mut cache),
            0,
            "policy off: no take"
        );
        assert!(stored(&n)["flows"][0].get("task").is_none());
        on.store(true, std::sync::atomic::Ordering::SeqCst);
        n.mesh.drive_flows(now, &mut cache);
        assert_eq!(stored(&n)["flows"][0]["task"], task.as_str());
        assert!(stored(&n)["flows"][0]["run"].get("paused").is_none());
        // The policy goes off with the run in hand: it pauses before its next step, written once.
        on.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(n.mesh.drive_flows(now + 1000, &mut cache), 1);
        assert_eq!(stored(&n)["flows"][0]["run"]["paused"], "refused");
        assert_eq!(n.mesh.drive_flows(now + 2000, &mut cache), 0);
    }

    /// agent-224 on S3b-3a: an owner's device removed while its flow is enabled stops the flow's next step here: the run in hand
    /// pauses (refused) and stays paused when the flow is driven again.
    #[test]
    fn a_flow_pauses_when_its_signing_device_is_no_longer_trusted() {
        let n = led("flow-untrusted");
        guarded(&n);
        let task = agent_task(&n, "work");
        info(
            &n,
            statement(&n.owner, "dev-1", template(false), bound(), 1),
        )
        .unwrap();
        let mut cache = crate::mesh_server::flow_driver::FlowCache::default();
        let now = crate::grants::now_ms();
        n.mesh.drive_flows(now, &mut cache);
        let stored = |n: &Node| -> serde_json::Value {
            serde_json::from_slice(&n.store().unwrap()).unwrap()
        };
        assert_eq!(stored(&n)["flows"][0]["task"], task.as_str());
        assert!(stored(&n)["flows"][0]["run"].get("paused").is_none());
        std::fs::remove_file(
            n.dir
                .join("data")
                .join(crate::approvals::TRUSTED_DEVICES_FILE),
        )
        .unwrap();
        assert_eq!(
            n.mesh.drive_flows(now + 1000, &mut cache),
            1,
            "the pause, written"
        );
        assert_eq!(stored(&n)["flows"][0]["run"]["paused"], "refused");
        assert_eq!(
            n.mesh.drive_flows(now + 2000, &mut cache),
            0,
            "written once"
        );
    }
}
