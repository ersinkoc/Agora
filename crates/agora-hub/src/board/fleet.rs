//! The hub-wide fleet view (ADR-0112): every agent on the machines that agreed to show theirs, and the answers to it.

use super::*;

/// The word an agent's state is in an agent's answer (the UI word).
pub(super) fn state_word(s: agora_protocol::v1::AgentState) -> &'static str {
    use agora_protocol::v1::AgentState;
    match s {
        AgentState::Working => "working",
        AgentState::Blocked => "blocked",
        AgentState::Idle => "idle",
        AgentState::Done => "done",
        AgentState::Unspecified => "unknown",
    }
}

/// The folder an agent runs in on its machine: its worktree's, or for an agent started in a folder (a workspace, ADR-0052, as every
/// helper is, ADR-0057), which has no worktree, that workspace's (F1820). Empty when the hub knows neither.
pub(super) fn folder_of<'a>(
    view: &'a View,
    key: &str,
    a: &'a crate::projection::AgentView,
) -> &'a str {
    if let Some(w) = view.worktrees.get(&a.worktree_id) {
        return &w.path;
    }
    view.agent_workspaces
        .get(key)
        .and_then(|w| view.workspaces.get(w))
        .map_or("", |w| w.path.as_str())
}

/// ADR-0112: at most this many machines and agents in a `fleet_status` answer; past either the answer says `partial: true`.
pub const FLEET_MAX_MACHINES: usize = 64;
pub const FLEET_MAX_AGENTS: usize = 200;
/// The longest machine id, agent id, kind, project and folder in a `fleet_status` answer (bytes).
pub(super) const FLEET_ID_MAX: usize = 160;
pub(super) const FLEET_PATH_MAX: usize = 512;
/// ADR-0112: the most bytes the rows of one `fleet_status` answer take, serialized; past it the answer is cut and says `partial: true`.
/// The answer travels as a JSON string inside the MCP result, where each `"` or `\` of it becomes two bytes (control characters are
/// cleaned out first), so twice this, with room for the wrapping, stays under the hub's limit for a board result.
pub const FLEET_MAX_BYTES: usize = 384 * 1024;
const _: () = assert!(2 * FLEET_MAX_BYTES + 1024 < crate::server::MAX_BOARD_RESULT);

/// ADR-0112: `fleet_status`, the hub's read-only view for agents of every machine it knows and every running agent on an online
/// machine. Only facts the hub projects from node events: never a task, a label, `doing`, a message or a file name. A machine the
/// owner forgot is left out, as it is for windows. Who may see it is the caller's to decide ([`crate::hub::Hub::board_call`]).
/// Every text is put on one line without control or invisible characters (bidi marks included) and cut, as the node does
/// (`agora_mesh::awareness::clean`); at most [`FLEET_MAX_MACHINES`] machines, [`FLEET_MAX_AGENTS`] agents and [`FLEET_MAX_BYTES`].
///
/// Amendment A: only machines in `agreed` (their latest link agreed on `mesh.fleet_status.v1`) are listed, and only their agents. A
/// machine whose policy says `mesh.fleet = false`, or an older node, does not agree, so it and its agents are left out.
pub fn fleet(view: &View, agreed: &BTreeSet<String>) -> Value {
    fleet_within(view, agreed, FLEET_MAX_BYTES)
}

pub(super) fn fleet_within(view: &View, agreed: &BTreeSet<String>, max_bytes: usize) -> Value {
    use agora_mesh::awareness::clean;
    let mut partial = false;
    let mut room = max_bytes;
    // Takes `row` while it fits in what is left; a row that does not fit ends its list.
    let mut fits = |row: &Value| {
        let n = row.to_string().len() + 1;
        let ok = n <= room;
        if ok {
            room -= n;
        }
        ok
    };
    let mut machines: Vec<Value> = Vec::new();
    for (id, n) in view
        .nodes
        .iter()
        .filter(|(id, n)| !n.forgotten && agreed.contains(*id))
    {
        let row = json!({
            "id": clean(id, FLEET_ID_MAX), "online": n.online, "os": clean(&n.os, 64),
            "build": clean(&n.build, 64), "agents_running": n.agents_running,
            "last_seen_ms": n.last_event_ms,
        });
        if machines.len() == FLEET_MAX_MACHINES || !fits(&row) {
            partial = true;
            break;
        }
        machines.push(row);
    }
    let mut agents: Vec<Value> = Vec::new();
    for (key, a) in &view.agents {
        // The machine is the authenticated producer named in the hub-wide key, never the payload's `node_id`.
        let Some((node, _)) = key.split_once('/') else {
            continue;
        };
        if !a.running
            || a.forgotten
            || !agreed.contains(node)
            || !view
                .nodes
                .get(node)
                .is_some_and(|n| n.online && !n.forgotten)
        {
            continue;
        }
        let parent =
            (!a.parent_agent_id.is_empty()).then(|| clean(&a.parent_agent_id, FLEET_ID_MAX));
        let row = json!({
            "agent_id": clean(key, FLEET_ID_MAX), "kind": clean(&a.kind, 64), "machine": clean(node, FLEET_ID_MAX),
            "project": clean(&a.project_id, FLEET_ID_MAX), "state": state_word(a.state),
            "workspace": clean(folder_of(view, key, a), FLEET_PATH_MAX),
            "parent": parent,
        });
        if agents.len() == FLEET_MAX_AGENTS || !fits(&row) {
            partial = true;
            break;
        }
        agents.push(row);
    }
    json!({"machines": machines, "agents": agents, "partial": partial})
}

/// [`fleet`] as the MCP tool result a `BoardCall` answers with.
pub fn fleet_answer(view: &View, agreed: &BTreeSet<String>) -> Answer {
    answer(Verdict::Done {
        result: json!({"content": [{"type": "text", "text": fleet(view, agreed).to_string()}], "isError": false}),
        is_error: false,
    })
}

/// ADR-0112: the refusal of `fleet_status` on a hub with people besides the owner (no parameters).
pub fn fleet_refused() -> Answer {
    let text = json!({"error": {"code": ErrorCode::BoardNotAllowed.as_str(), "params": {}}});
    answer(Verdict::Done {
        result: json!({"content": [{"type": "text", "text": text.to_string()}], "isError": true}),
        is_error: true,
    })
}

/// `s` cut to at most `max` bytes on a character boundary.
pub(super) fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}
