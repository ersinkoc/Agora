//! ADR-0156 slice 3 (t-3205 S8): the holder's checkpoint on a task of the hub's board.
//!
//! The holder's node sends it as a `BoardCall` (`task_checkpoint`) stamped with the calling run. The hub takes it only from the task's
//! holder as it stands (the row's owner, its run the one the node names now) and pins it to the row's claim revision
//! (`board_revision`); it is kept as the hub's own event (`TaskCheckpointChanged`) with a `CHECKPOINT` history line (its text the
//! summary, as `TaskHistoryKind` says), so the board record
//! is not rewritten. Any later write of the task moves the revision and drops it (`projection`). A scoped window never sees it.

use super::*;
use agora_core::task_transfer::TaskCheckpoint;
use agora_protocol::v1::{TaskCheckpointChanged, TaskHistoryKind as Kind};
use agora_protocol::{Error, ErrorCode};
use serde_json::Value;

/// The least time between two checkpoints of one task, as on a node's board (agora-ac N1).
const MIN_CHECKPOINT_INTERVAL_MS: u64 = 1_000;

/// The tool's name as the node sends it.
pub(super) const TOOL: &str = agora_mesh::mcp::TASK_CHECKPOINT_TOOL;

/// What the holder asked to record, read from the tool's arguments.
struct Asked {
    task: String,
    summary: String,
    commits: Vec<String>,
    branch: String,
    paths: Vec<String>,
}

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

/// The arguments as the node's own board reads them: an absent list or branch is an empty one; any other type is refused, never read
/// as empty.
fn asked(arguments_json: &str) -> Result<Asked, Error> {
    let args: Value = serde_json::from_str(arguments_json).map_err(|_| invalid("arguments"))?;
    let task = args
        .get("task_id")
        .and_then(Value::as_str)
        .filter(|w| !w.is_empty() && w.len() <= 128 && !w.chars().any(char::is_control))
        .ok_or_else(|| invalid("task_id"))?;
    let summary = args
        .get("summary")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("summary"))?;
    let list = |k: &str| -> Result<Vec<String>, Error> {
        match args.get(k) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| v.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| invalid(k)),
            Some(_) => Err(invalid(k)),
        }
    };
    let branch = match args.get("branch") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(b)) => b.clone(),
        Some(_) => return Err(invalid("branch")),
    };
    Ok(Asked {
        task: task.to_owned(),
        summary: summary.to_owned(),
        commits: list("commits")?,
        branch,
        paths: list("paths")?,
    })
}

/// The checkpoint as the hub keeps and announces it. No reachability check: only the target's machine writes one, at a transfer.
fn public(checkpoint: &TaskCheckpoint, leases_released: bool) -> v1::TaskCheckpoint {
    v1::TaskCheckpoint {
        summary: checkpoint.summary.clone(),
        commits: checkpoint.commits.clone(),
        branch: checkpoint.branch.clone(),
        paths: checkpoint.paths.clone(),
        claim_revision: checkpoint.claim_revision,
        written_at_ms: checkpoint.written_at_ms,
        holder_agent_id: checkpoint.holder.as_str().to_owned(),
        leases_released,
        check: None,
    }
}

impl Hub {
    /// `task_checkpoint` from `node` for its agent `call.from_agent`, on the shared board of `project`. Stored before it is answered;
    /// the answer is `{task_id, claim_revision}`, as a node's own board gives it.
    pub(super) fn checkpoint_call(
        &self,
        g: &mut Inner,
        node: &str,
        call: &v1::BoardCall,
        project: &str,
        now_ms: u64,
    ) -> crate::board::Answer {
        let answer = |result: Result<Value, Error>| {
            crate::board::answer(match result {
                Ok(value) => crate::board::Verdict::Done {
                    result: agora_mesh::mcp::ok_tool_result(&value),
                    is_error: false,
                },
                Err(e) => crate::board::Verdict::Done {
                    result: agora_mesh::mcp::protocol_error_result(&e),
                    is_error: true,
                },
            })
        };
        answer(self.write_checkpoint(g, node, call, project, now_ms))
    }

    fn write_checkpoint(
        &self,
        g: &mut Inner,
        node: &str,
        call: &v1::BoardCall,
        project: &str,
        now_ms: u64,
    ) -> Result<Value, Error> {
        let asked = asked(&call.arguments_json)?;
        let caller = crate::projection::qualified(node, &call.from_agent);
        let not_yours = || Error::new(ErrorCode::TaskNotOwner).with("task_id", asked.task.as_str());
        let row = g
            .view
            .tasks
            .get(&format!("{project}/{}", asked.task))
            .filter(|row| row.board_revision.is_some() && row.legacy_writer.is_none())
            .ok_or_else(|| {
                Error::new(ErrorCode::TaskNotFound).with("task_id", asked.task.as_str())
            })?;
        if row.done || row.owner != caller {
            return Err(not_yours());
        }
        // The holder's run as it runs now: the node names it, and only the hub's view of that agent says it is the one running.
        let run = <[u8; 16]>::try_from(call.from_run_id.as_slice()).map_err(|_| not_yours())?;
        let running = g.view.agents.get(&caller).is_some_and(|a| {
            a.running
                && !a.forgotten
                && a.node_id == node
                && a.run_id == Some(run)
                && agora_core::fold_project_id(&a.project_id) == project
        });
        if !running {
            return Err(not_yours());
        }
        // A clock that went back (the last one written "later" than now) allows the write instead of refusing it until it catches up.
        if row.checkpoint.as_ref().is_some_and(|c| {
            now_ms >= c.written_at_ms && now_ms - c.written_at_ms < MIN_CHECKPOINT_INTERVAL_MS
        }) {
            return Err(Error::new(ErrorCode::MeshRateLimited));
        }
        let revision = row.board_revision.unwrap_or_default();
        let checkpoint = TaskCheckpoint::new(
            &asked.summary,
            &asked.commits,
            &asked.branch,
            &asked.paths,
            revision,
            now_ms,
            agora_core::AgentId::new(caller.as_str()),
        )
        .map_err(|e| invalid(e.field()))?;
        let leases_released = !self.boards.holds_live_lease(project, &caller, now_ms);
        let events = vec![
            Body::TaskCheckpointChanged(TaskCheckpointChanged {
                project_id: project.to_owned(),
                task_id: asked.task.clone(),
                checkpoint: Some(public(&checkpoint, leases_released)),
            }),
            super::task_history::history(
                project,
                &asked.task,
                Kind::Checkpoint,
                now_ms,
                "",
                &caller,
                "",
                &checkpoint.summary,
            ),
        ];
        self.store_hub_events(g, events, &[], None, now_ms)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "board.store"))?;
        Ok(serde_json::json!({"task_id": asked.task, "claim_revision": revision}))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::board::Verdict;
    use agora_protocol::v1::{
        board_edit::Edit, AgentStarted, BoardEdit, BoardTaskCreate, CheckoutDiscovered,
    };
    use serde_json::json;

    const C1: &str = "1111111111111111111111111111111111111111";

    /// A project on two machines (its board the hub's), each running agent `a` (run `[1; 16]` on alpha, `[2; 16]` on beta), and one task
    /// alpha/a holds.
    fn held() -> (Hub, String) {
        held_in(SqliteStore::open_in_memory().unwrap())
    }

    fn held_in(store: SqliteStore) -> (Hub, String) {
        for (node, run) in [("alpha", 1), ("beta", 2)] {
            let bodies = [
                Body::CheckoutDiscovered(CheckoutDiscovered {
                    project_id: "p".into(),
                    checkout_id: "c".into(),
                    node_id: node.into(),
                    path: "/p".into(),
                }),
                Body::AgentStarted(AgentStarted {
                    project_id: "p".into(),
                    node_id: node.into(),
                    agent_id: "a".into(),
                    kind: "fixture".into(),
                    run_id: vec![run; 16],
                    ..Default::default()
                }),
            ];
            for (seq, body) in (1..).zip(bodies) {
                let event = Event {
                    producer_id: node.into(),
                    seq,
                    at_ms: 10,
                    body: Some(body),
                };
                store.append(node, seq, 10, &event.encode_to_vec()).unwrap();
            }
        }
        let hub = Hub::open(store).unwrap();
        for node in ["alpha", "beta"] {
            hub.node_link_opened(node, Vec::new(), 20).unwrap();
        }
        let task = hub
            .board_edit(
                "owner",
                BoardEdit {
                    project_id: "p".into(),
                    edit: Some(Edit::Create(BoardTaskCreate {
                        title: "Work".into(),
                        ..Default::default()
                    })),
                },
                21,
            )
            .unwrap();
        let claimed = call(&hub, "alpha", 1, "task_claim", json!({"task_id": task}), 22);
        assert!(
            matches!(
                claimed.verdict,
                Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            claimed.verdict
        );
        (hub, task)
    }

    fn call(
        hub: &Hub,
        node: &str,
        run: u8,
        tool: &str,
        args: Value,
        at: u64,
    ) -> crate::board::Answer {
        hub.board_call(
            node,
            &v1::BoardCall {
                project_id: "p".into(),
                from_agent: "a".into(),
                tool: tool.into(),
                arguments_json: args.to_string(),
                from_run_id: vec![run; 16],
                ..Default::default()
            },
            at,
        )
    }

    /// The tool's answer: its value, or its error code.
    fn result(answer: crate::board::Answer) -> Result<Value, String> {
        let Verdict::Done { result, is_error } = answer.verdict else {
            panic!("{:?}", answer.verdict)
        };
        let text = result["content"][0]["text"].as_str().unwrap();
        let value: Value = serde_json::from_str(text).unwrap();
        if is_error {
            Err(value["error"]["code"].as_str().unwrap().to_owned())
        } else {
            Ok(value)
        }
    }

    fn row(hub: &Hub, task: &str) -> crate::projection::TaskView {
        (*hub.view().0.tasks[&format!("p/{task}")]).clone()
    }

    /// t-3205 S8 (red first): the holder's run records its checkpoint, pinned to the claim revision, with its history line; it is kept
    /// across the hub's restart (it is the hub's own event in the log) and dropped by the task's next write.
    #[test]
    fn the_holder_records_a_checkpoint_pinned_to_its_claim() {
        let (hub, task) = held();
        let revision = row(&hub, &task).board_revision.unwrap();
        let args = json!({"task_id": task, "summary": "Half done.", "commits": [C1], "branch": "main", "paths": ["src/a.rs"]});
        let done = result(call(&hub, "alpha", 1, TOOL, args.clone(), 1_000)).unwrap();
        assert_eq!(done, json!({"task_id": task, "claim_revision": revision}));
        let kept = row(&hub, &task).checkpoint.unwrap();
        assert_eq!(
            (
                kept.summary.as_str(),
                kept.commits.clone(),
                kept.branch.as_str(),
                kept.paths.clone()
            ),
            (
                "Half done.",
                vec![C1.to_owned()],
                "main",
                vec!["src/a.rs".to_owned()]
            )
        );
        assert_eq!(
            (
                kept.claim_revision,
                kept.written_at_ms,
                kept.holder_agent_id.as_str()
            ),
            (revision, 1_000, "alpha/a")
        );
        assert!(kept.leases_released && kept.check.is_none());
        let g = hub.lock();
        let line = g.task_history.for_task("p", &task).last().unwrap().clone();
        drop(g);
        assert_eq!(
            (
                line.kind(),
                line.actor_agent_id.as_str(),
                line.text.as_str()
            ),
            (Kind::Checkpoint, "alpha/a", "Half done.")
        );

        // One a second per task; a later one replaces it.
        assert_eq!(
            result(call(&hub, "alpha", 1, TOOL, args.clone(), 1_500)),
            Err("mesh.rate_limited".into())
        );
        let later = json!({"task_id": task, "summary": "Nearly done.", "branch": "main"});
        result(call(&hub, "alpha", 1, TOOL, later, 2_000)).unwrap();
        assert_eq!(row(&hub, &task).checkpoint.unwrap().summary, "Nearly done.");

        // The next write of the task (the holder gives it back) moves the revision: the checkpoint goes with it.
        result(call(
            &hub,
            "alpha",
            1,
            agora_mesh::mcp::TASK_RELEASE_TOOL,
            json!({"task_id": task, "reason": "x"}),
            3_000,
        ))
        .unwrap();
        assert!(row(&hub, &task).checkpoint.is_none());
    }

    /// It is the hub's own event in the log: a hub that starts again reads it back with the task.
    #[test]
    fn a_checkpoint_is_kept_across_the_hubs_restart() {
        let dir = std::env::temp_dir().join(format!("agt-hub-checkpoint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        let (hub, task) = held_in(SqliteStore::open(&path).unwrap());
        result(call(
            &hub,
            "alpha",
            1,
            TOOL,
            json!({"task_id": task, "summary": "s", "branch": "main"}),
            1_000,
        ))
        .unwrap();
        let kept = row(&hub, &task).checkpoint;
        drop(hub);
        let again = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert_eq!(row(&again, &task).checkpoint, kept);
        assert!(kept.is_some());
        drop(again);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_holders_running_run_records_one_and_only_in_bounds() {
        let (hub, task) = held();
        let args = |extra: Value| {
            let mut a = json!({"task_id": task, "summary": "s", "commits": [C1]});
            a.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            a
        };
        // Another machine's agent of the same name, and the holder under a run that is not the one running.
        assert_eq!(
            result(call(&hub, "beta", 2, TOOL, args(json!({})), 1_000)),
            Err("task.not_owner".into())
        );
        assert_eq!(
            result(call(&hub, "alpha", 9, TOOL, args(json!({})), 1_000)),
            Err("task.not_owner".into())
        );
        let missing = json!({"task_id": "t-404", "summary": "s", "commits": [C1]});
        assert_eq!(
            result(call(&hub, "alpha", 1, TOOL, missing, 1_000)),
            Err("task.not_found".into())
        );
        for bad in [
            json!({"commits": ["abc"]}),
            json!({"commits": [], "branch": "-x"}),
            json!({"commits": []}),
            json!({"paths": ["../x"]}),
        ] {
            assert_eq!(
                result(call(&hub, "alpha", 1, TOOL, args(bad.clone()), 1_000)),
                Err("protocol.invalid_message".into()),
                "{bad}"
            );
        }
        assert!(
            row(&hub, &task).checkpoint.is_none(),
            "nothing refused was kept"
        );
    }

    /// agora-ac's redaction rule (S1 review), at its strictest: a scoped window's cut of the shared board carries no checkpoint, even
    /// where the holder is visible; the owner's view does.
    #[test]
    fn a_scoped_window_never_gets_the_checkpoint() {
        let (hub, task) = held();
        result(call(
            &hub,
            "alpha",
            1,
            TOOL,
            json!({"task_id": task, "summary": "s", "branch": "main"}),
            1_000,
        ))
        .unwrap();
        let view = hub.view().0;
        let cut = crate::scope::Scope::from_view(["alpha/p".into()].into_iter().collect(), &view)
            .with_shared_boards()
            .filter_view(&view);
        let seen = &cut.tasks[&format!("p/{task}")];
        assert_eq!(seen.owner, "alpha/a");
        assert!(seen.checkpoint.is_none());
        assert!(view.tasks[&format!("p/{task}")].checkpoint.is_some());

        // Nor through the task's history (agora-ac F1): the line is there, its words are not, though the holder is in sight.
        let read = agora_protocol::v1::TaskRead {
            project_id: "p".into(),
            task_id: task.clone(),
        };
        let line = |scope: Option<&crate::scope::Scope>| {
            hub.task_read(&read, scope, 1_100)
                .unwrap()
                .history
                .into_iter()
                .find(|e| e.kind() == Kind::Checkpoint)
                .unwrap()
        };
        let scope = crate::scope::Scope::from_view(["alpha/p".into()].into_iter().collect(), &view)
            .with_shared_boards();
        let scoped = line(Some(&scope));
        assert_eq!(
            (scoped.text.as_str(), scoped.actor_agent_id.as_str()),
            ("", "alpha/a")
        );
        assert!(scoped.at_ms > 0);
        assert_eq!(line(None).text, "s");
    }

    #[test]
    fn the_arguments_are_read_as_a_nodes_board_reads_them() {
        let a =
            asked(r#"{"task_id":"t-1","summary":"s","commits":["a"],"branch":"main"}"#).unwrap();
        assert_eq!(
            (
                a.task.as_str(),
                a.commits.len(),
                a.branch.as_str(),
                a.paths.len()
            ),
            ("t-1", 1, "main", 0)
        );
        for (args, field) in [
            (r#"{"summary":"s"}"#, "task_id"),
            (r#"{"task_id":"t-1"}"#, "summary"),
            (
                r#"{"task_id":"t-1","summary":"s","commits":"a"}"#,
                "commits",
            ),
            (
                r#"{"task_id":"t-1","summary":"s","commits":[1]}"#,
                "commits",
            ),
            (r#"{"task_id":"t-1","summary":"s","paths":{}}"#, "paths"),
            (r#"{"task_id":"t-1","summary":"s","branch":1}"#, "branch"),
            ("[", "arguments"),
        ] {
            let e = asked(args).err().unwrap();
            assert_eq!(
                e.params.get("field"),
                Some(&agora_protocol::ParamValue::Str(field.into())),
                "{args}"
            );
        }
    }
}
