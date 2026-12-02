use agora_protocol::v1::{event::Body, TaskAnchor, TaskAnchorChanged, TaskOwnerContext};

use crate::projection::View;

pub(crate) fn change(project: &str, task: &str, anchor: Option<TaskAnchor>) -> Body {
    Body::TaskAnchorChanged(TaskAnchorChanged {
        project_id: project.to_owned(),
        task_id: task.to_owned(),
        anchor,
    })
}

pub(crate) fn capture(
    view: &View,
    attestation: Option<(&str, &TaskOwnerContext)>,
    project: &str,
    task: &str,
    owner: &str,
    now_ms: u64,
) -> Option<Body> {
    let (machine, _) = owner.split_once('/')?;
    let agent = view.agents.get(owner).filter(|agent| {
        agent.running
            && !agent.forgotten
            && !agent.awaiting_restart_start
            && agent.node_id == machine
            && agora_core::fold_project_id(&agent.project_id) == project
    })?;
    let run = agent.run_id?;
    let bound = view.agent_workspaces.get(owner);
    let workspace = bound.and_then(|id| view.workspaces.get(id)).filter(|ws| {
        ws.node_id == machine && agora_core::fold_project_id(&ws.project_id) == project
    });
    let legacy_workspace = if bound.is_none() {
        view.worktrees.get(&agent.worktree_id).and_then(|wt| {
            let (node, id, _) = view.checkouts.get(&wt.checkout_id)?;
            (node == machine && agora_core::fold_project_id(id) == project)
                .then_some(&agent.worktree_id)
        })
    } else {
        None
    };
    let mut context = TaskOwnerContext {
        run_id: run.to_vec(),
        workspace_id: workspace
            .map(|ws| &ws.workspace_id)
            .or(legacy_workspace)
            .map_or_else(String::new, |id| workspace_key(id)),
        ..Default::default()
    };
    if let Some((_, attested)) = attestation
        .filter(|(node, ctx)| machine == *node && ctx.run_id == run && ctx.workspace_id.is_empty())
    {
        if attested.conversation_id.len() == 16 {
            context
                .conversation_id
                .clone_from(&attested.conversation_id);
        }
        if attested.branch.len() <= 256 && !attested.branch.chars().any(|c| c.is_control()) {
            context.branch.clone_from(&attested.branch);
        }
        if matches!(attested.head.len(), 40 | 64)
            && attested
                .head
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            context.head.clone_from(&attested.head);
        }
    }
    Some(change(
        project,
        task,
        Some(TaskAnchor {
            agent_id: owner.to_owned(),
            captured_at_ms: now_ms,
            context: Some(context),
        }),
    ))
}

fn workspace_key(id: &str) -> String {
    use ring::digest::{Context, SHA256};
    let mut hash = Context::new(&SHA256);
    hash.update(b"task-workspace-v1\0");
    hash.update(id.as_bytes());
    hash.finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
