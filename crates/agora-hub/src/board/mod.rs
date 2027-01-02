//! The shared board of a project (ADR-0039): tasks, path leases and handoffs for a project that has checkouts on two or
//! more online nodes. The hub is the single writer, so a claim or a lease is decided in one place.
//!
//! A board is the same broker a node runs ([`agora_mesh::broker::Mesh`]) with agents named `<node>/<agent>`, so there is one
//! implementation of the rules. The board's agents are not kept by hand: before each call they are made to match the hub's
//! view (running agents of that project), so an agent that ended gives its tasks and leases back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use agora_core::lease::{fold_path, normalize_acquire_path, paths_overlap};
use agora_core::{AgentId, LeaseError, LeaseTable, TaskId};
use agora_mesh::broker::{
    AgentInfo, CardChanges, Limits, LiveLeaseBatch, Mesh, ProjectCards, ReviewReport, TaskEntry,
};
use agora_mesh::mcp::{
    channel_text, protocol_error_result, send_message_args, team_board_tool, SendMessageArgs,
    BOARD_TOOLS, SUBTASK_TOOL, TEAM_ROLE_TOOL, TEAM_STATUS_TOOL,
};
use agora_protocol::v1::{
    event::Body, TaskFields, TaskPriority, TaskReview, TaskReviewReport, TaskReviewState,
};
use agora_protocol::{Error, ErrorCode};
use prost::Message;
use serde_json::{json, Value};

use crate::projection::View;

mod fleet;
mod promotion;
mod provenance;
pub(crate) mod teams;

use fleet::*;
pub use fleet::{
    fleet, fleet_answer, fleet_refused, FLEET_MAX_AGENTS, FLEET_MAX_BYTES, FLEET_MAX_MACHINES,
};

/// A handoff the hub must now pass to the receiving agent's node, after the board accepted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    pub project_id: String,
    pub task_id: Option<String>,
    pub to_node: String,
    pub to_agent: String,
    pub from_node: String,
    pub from_agent: String,
    pub body: String,
    pub refs: Vec<String>,
    pub(crate) anchor_before: Option<agora_protocol::v1::TaskAnchor>,
    pub(crate) anchor_revision: Option<u64>,
    /// The claim this hand-over made, as the board marks it: only that claim is undone when the message does not arrive.
    pub(crate) mark: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// The project is not on two online nodes: nothing was done; the node runs the tool on its own broker.
    NotShared,
    /// The tool ran on the board: its MCP result and whether it is a tool error.
    Done { result: Value, is_error: bool },
    /// The call itself is malformed (unknown tool, bad arguments).
    Invalid(Error),
}

/// A `#channel` message on a shared project: one copy for every other running agent of the project, on any node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fanout {
    pub from_node: String,
    pub from_agent: String,
    /// `(node, agent)` of each receiver.
    pub targets: Vec<(String, String)>,
    pub body: String,
    pub refs: Vec<String>,
    /// ADR-0147 Amendment B (t-3966): the post's id, the same in every copy ([`new_post_id`]).
    pub post_id: String,
}

/// ADR-0147 Amendment B (t-3966): a new channel post's id for every copy of it (`MeshPost.post_id`), 16 random bytes as 32 lowercase
/// hex characters; empty when the system has no randomness to give, and the copies are then counted one by one as before.
pub(crate) fn new_post_id() -> String {
    let mut b = [0u8; 16];
    if getrandom::getrandom(&mut b).is_err() {
        return String::new();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Debug)]
pub struct Answer {
    pub fanout: Option<Fanout>,
    pub verdict: Verdict,
    /// Audit events the call produced, to be published as hub events.
    pub events: Vec<Body>,
    pub handoff: Option<Handoff>,
    /// ADR-0155 slice 2 (t-2128 S7c): a leader's give the hub decided to carry, sent outside the lock to the target's machine, whose
    /// answer becomes the tool's.
    pub give: Option<LeaderGive>,
    /// ADR-0156 slice 3 (t-3205 S11b): a leader's hand-on the hub decided to carry, probed and dispatched outside the lock; the
    /// transfer's result becomes the tool's.
    pub(crate) transfer: Option<Box<crate::hub::task_transfer::Pending>>,
    /// Board notices for agents to send with the answer (ADR-0115: the owners of tasks a merge of older boards gave new ids, #1150).
    pub notices: Vec<Notice>,
}

/// ADR-0155 slice 2 (t-2128 S7c): a leader's give the hub decided to carry: the dispatch, with `leader_give`, for the target's machine.
#[derive(Debug, Clone, PartialEq)]
pub struct LeaderGive {
    pub to_node: String,
    pub dispatch: agora_protocol::v1::TaskDispatch,
}

pub(crate) fn answer(verdict: Verdict) -> Answer {
    Answer {
        verdict,
        events: Vec::new(),
        handoff: None,
        give: None,
        transfer: None,
        fanout: None,
        notices: Vec::new(),
    }
}

/// Known `(node, project)` memberships from checkouts, selected workspaces and still-running agents.
/// Facts can repeat and include offline nodes.
pub fn project_memberships(view: &View) -> impl Iterator<Item = (&str, &str)> {
    view.checkouts
        .values()
        .map(|(node, project, _)| (node.as_str(), project.as_str()))
        .chain(
            view.workspaces
                .values()
                .map(|workspace| (workspace.node_id.as_str(), workspace.project_id.as_str())),
        )
        .chain(view.agents.iter().filter_map(|(id, agent)| {
            if !agent.running {
                return None;
            }
            // Running sessions keep their original project when folder metadata changes. The qualified key names the
            // authenticated producer; the payload's node_id must not manufacture another node's membership.
            id.split_once('/')
                .map(|(node, _)| (node, agent.project_id.as_str()))
        }))
}

/// The distinct online nodes with a checkout, selected workspace or running session of `project`.
pub fn nodes_with(view: &View, project: &str) -> Vec<String> {
    let mut nodes: Vec<String> = project_memberships(view)
        .filter(|(node, p)| *p == project && view.nodes.get(*node).is_some_and(|v| v.online))
        .map(|(node, _)| node.to_string())
        .collect();
    nodes.sort();
    nodes.dedup();
    nodes
}

/// How long lease and claim calls on a project that just became shared wait for its nodes to hand over their local work
/// (ADR-0039 amendment B). A node that answers later still hands it over.
pub const JOIN_WAIT_MS: u64 = 5_000;
/// At most this many tasks and leases are taken from one node's answer, and a handed-over lease runs at most this long: the answer
/// is a node's word, and it must not fill the board or hold a path forever.
pub const MAX_JOIN_TASKS: usize = agora_mesh::broker::MAX_HANDOVER_TASKS;
const LEGACY_JOIN_CEILING: usize = agora_mesh::broker::MAX_SHARED_ACTIVE_TASKS + MAX_JOIN_TASKS;
pub const MAX_JOIN_LEASES: usize = agora_mesh::broker::MAX_HANDOVER_LEASES;
pub const MAX_JOIN_LEASE_MS: u64 = 60 * 60 * 1000;
/// Who the board names as a handed-over task's creator when the node's own agent is not running any more.
pub const BOARD_AGENT: &str = "hub/board";

/// A message the hub sends an agent about the board (ADR-0039 amendment B). The body is a small JSON object of stable codes, not
/// prose: `{"board": "task_moved", "from": ..., "to": ...}`, `{"board": "lease_refused", "path": ..., "holder": ...}`,
/// `{"board": "lease_conflict", "path": ..., "other": ...}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub to_node: String,
    pub to_agent: String,
    pub body: String,
}

/// A [`Notice`] for the agent `to` names (`<node>/<agent>`); none for an id without a node.
fn notice_to(to: &str, body: Value) -> Option<Notice> {
    let (to_node, to_agent) = to.split_once('/')?;
    Some(Notice {
        to_node: to_node.to_string(),
        to_agent: to_agent.to_string(),
        body: body.to_string(),
    })
}

fn lease_conflict_notices(path: &str, refused: &str, kept: &str) -> impl Iterator<Item = Notice> {
    [
        notice_to(
            refused,
            json!({"board": "lease_refused", "path": path, "holder": kept}),
        ),
        notice_to(
            kept,
            json!({"board": "lease_conflict", "path": path, "other": refused}),
        ),
    ]
    .into_iter()
    .flatten()
}

/// What [`Boards::merge_snapshots`] made of several boards (ADR-0115, #1150).
pub struct Merged {
    /// The merged board, as [`Boards::snapshot`] text.
    pub bytes: Vec<u8>,
    /// For the owner of each task given a new id: `task_moved`; for the holders of a path two boards' leases held: `lease_refused`
    /// to the one whose lease was dropped, `lease_conflict` to the one who keeps it (as after a join).
    pub notices: Vec<Notice>,
    /// Each task given a new id, and each task that kept an id another board also had: a window keys a task by project and id, so
    /// it showed the boards' tasks with one id as one, and each is stated again.
    pub restated: BTreeSet<String>,
    /// Rows with a parent or children whose metadata the merged board supplies.
    pub(crate) linked: BTreeSet<String>,
}

#[derive(Default)]
struct Joins {
    /// The online nodes with a checkout of each project at the last look.
    members: BTreeMap<String, BTreeSet<String>>,
    /// Projects whose nodes are handing over local work: until when calls wait, and the nodes not yet answered.
    pending: BTreeMap<String, (u64, BTreeSet<String>)>,
    /// Slots promised to legacy replies. These outlive the join wait: a late reply surrenders tasks too.
    legacy_slots: BTreeMap<String, usize>,
}

/// A project's board at one moment (see [`Boards::checkpoint`]).
pub struct Checkpoint(
    Option<Mesh>,
    BTreeMap<String, u64>,
    Option<Loaded>,
    Option<teams::HubFlows>,
);

/// A board restored from the store and not synced since: the hub position it was stored through, and for a board merged from parts
/// stored at different positions, each holder's own part's position (follow-ups, "Merged boards and the stored position"). A holder
/// not listed is judged by `through`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Loaded {
    through: u64,
    holders: BTreeMap<String, u64>,
}

impl Loaded {
    /// The position `holder`'s registrations stand for.
    fn of(&self, holder: &str) -> u64 {
        self.holders.get(holder).copied().unwrap_or(self.through)
    }
}

/// The per-holder positions a stored board carries (`positions`, written by a merge), each a whole number.
fn positions_of(v: &Value) -> BTreeMap<String, u64> {
    v["positions"]
        .as_object()
        .map(|m| {
            m.iter()
                .filter_map(|(k, pos)| Some((k.clone(), pos.as_u64()?)))
                .collect()
        })
        .unwrap_or_default()
}

/// The bytes of a board's record: `head` as `serde_json` writes it, with each card in the place of its empty `tasks`. The cards are built
/// and written one at a time (t-19270): a board holds tens of thousands, and one changed card stores the record anew.
fn write_record(head: &Value, tasks: impl Iterator<Item = TaskEntry>) -> Option<Vec<u8>> {
    let mut tasks = Some(tasks);
    let mut out = vec![b'{'];
    for (i, (key, value)) in head.as_object()?.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        // Writing a value into memory does not fail.
        serde_json::to_writer(&mut out, key).ok()?;
        out.push(b':');
        match tasks.take_if(|_| key == "tasks") {
            Some(tasks) => {
                out.push(b'[');
                for (i, task) in tasks.enumerate() {
                    if i > 0 {
                        out.push(b',');
                    }
                    serde_json::to_writer(&mut out, &task_json(&task)).ok()?;
                }
                out.push(b']');
            }
            None => serde_json::to_writer(&mut out, value).ok()?,
        }
    }
    out.push(b'}');
    Some(out)
}

/// What a stored board's record needs to become the board as it is now ([`Boards::record_changes`]).
pub(crate) struct RecordChanges {
    /// The record with no card in it.
    pub(crate) head: Vec<u8>,
    /// Each card that is another now, as the record would hold it, and each that is gone (`None`); in id order.
    pub(crate) cards: Vec<(String, Option<Vec<u8>>)>,
    /// The same, for the cards the caller keeps.
    pub(crate) changes: CardChanges,
}

/// One card of a board's record.
fn task_json(t: &TaskEntry) -> Value {
    use agora_mesh::broker::TaskStatus;
    let mut row = json!({
        "id": t.id.as_str(), "title": t.title, "detail": t.detail,
        "depends_on": t.depends_on.iter().map(agora_core::TaskId::as_str).collect::<Vec<_>>(),
        "parent_task_id": t.parent_task_id.as_ref().map(TaskId::as_str),
        "done": t.status == TaskStatus::Done,
        "owner": t.owner.as_ref().map(AgentId::as_str),
        "creator": t.creator.as_ref().map(AgentId::as_str),
        "summary": t.summary,
        "review": t.review.as_ref().map(review_json),
    });
    if let Some(fields) = &t.fields {
        row["fields"] = json!(fields.encode_to_vec());
    }
    // ADR-0155 (t-2931 slice 3d-1): its review provenance, so a restart keeps who may not review it.
    if let Some(reviews) = &t.reviews {
        row["reviews"] = json!(reviews.as_str());
    }
    if let Some(holders) = provenance::holders_json(&t.holders) {
        row["holders"] = holders;
    }
    if let Some(authors) = provenance::holders_json(&t.authors) {
        row["authors"] = authors;
    }
    row
}

// Reuse the metadata's protobuf encoding inside the board's JSON snapshot.
fn review_json(report: &ReviewReport) -> Value {
    json!({"metadata": report.metadata.encode_to_vec(), "refs": report.refs, "parent": report.parent.as_ref().map(crate::task_notice::parent_json)})
}

fn stored_review(value: &Value) -> Option<ReviewReport> {
    let bytes = serde_json::from_value::<Vec<u8>>(value["metadata"].clone()).ok()?;
    let mut metadata = TaskReview::decode(bytes.as_slice()).ok()?;
    // Words past their bounds are left out, and the board is read all the same.
    if !agora_protocol::local_review::kept_note_ok(&metadata) {
        metadata.return_note.clear();
    }
    Some(ReviewReport {
        metadata,
        refs: serde_json::from_value(value["refs"].clone()).ok()?,
        parent: crate::task_notice::parse_parent(&value["parent"]),
    })
}

/// The field bounds (labels, reason and identity strings) fit inside 2 KiB of protobuf.
const MAX_STORED_TASK_FIELDS: usize = 2048;

fn stored_task_fields(value: &Value) -> Option<TaskFields> {
    let encoded = value
        .as_array()
        .filter(|bytes| bytes.len() <= MAX_STORED_TASK_FIELDS)?;
    let bytes = encoded
        .iter()
        .map(|byte| u8::try_from(byte.as_u64()?).ok())
        .collect::<Option<Vec<_>>>()?;
    let fields = TaskFields::decode(bytes.as_slice()).ok()?;
    (TaskPriority::try_from(fields.priority).is_ok()
        // ADR-0163: a stage this hub knows (the Backlog or To do).
        && agora_protocol::v1::TaskStage::try_from(fields.stage).is_ok()
        && fields.labels.len() <= 8
        && fields.labels.iter().all(|label| {
            (1..=32).contains(&label.len())
                && !label
                    .chars()
                    .any(|c| c.is_control() || agora_core::text::is_hidden(c))
        })
        && fields.release_reason.len() <= 512
        && fields.created_by.len() <= 256
        && !fields.created_by.chars().any(char::is_control)
        && fields.released_by.len() <= 513
        && !fields.released_by.chars().any(char::is_control))
    .then_some(fields)
}

/// `leases_covering`'s `paths`: none to [`agora_mesh::awareness::COVER_PATHS_MAX`] strings (none asks only whether the project is the hub's) of at most
/// [`agora_mesh::awareness::COVER_PATH_BYTES`] bytes, none empty or holding a NUL; `None` for anything else.
fn cover_paths(args: &Value) -> Option<Vec<String>> {
    let list = args.get("paths")?.as_array()?;
    if list.len() > agora_mesh::awareness::COVER_PATHS_MAX {
        return None;
    }
    list.iter()
        .map(|p| {
            p.as_str()
                .filter(|p| {
                    !p.is_empty()
                        && p.len() <= agora_mesh::awareness::COVER_PATH_BYTES
                        && !p.contains('\0')
                })
                .map(str::to_string)
        })
        .collect()
}

/// Whether a board tool can change the board. `task_list` and `workspace_status` also repair stale assignments and expire leases.
pub fn changes_board(tool: &str) -> bool {
    BOARD_TOOLS.contains(&tool)
        || tool == "workspace_status"
        || tool == agora_mesh::awareness::LEASES_COVERING_TOOL
}

/// Cap on per-card `take_again` counters kept in memory (fail-safe epoch bump on overflow).
const MAX_STOPPED_CARD_EPOCHS: usize = 512;

/// Shared per-card `(project, task_id)` counter map bumped when `take_again` clears a stopped card.
/// The outer `u64` is a fail-safe epoch bumped when the map is cleared at `MAX_STOPPED_CARD_EPOCHS`.
pub(crate) type StoppedCardEpochs = std::sync::Arc<Mutex<(u64, BTreeMap<(String, String), u64>)>>;

#[derive(Default)]
pub struct Boards {
    /// Below it no new card is numbered, on any board ([`crate::store::number_floor`]).
    number_floor: u64,
    by_project: Mutex<BTreeMap<String, Mesh>>,
    joins: Mutex<Joins>,
    /// Per-card `(project, task_id)` generation bumped when `take_again` clears that card
    /// (ADR-0169 Amendment H replay safety: putting one card in To do must not drop another's stop).
    stopped_card_epochs: StoppedCardEpochs,
    /// Nodes whose process started again while this hub runs: a board restored later still names their dead agents.
    restarted: Mutex<BTreeSet<String>>,
    /// The run each agent was on each project's board as (the view's `run_since`, by project and hub-wide id): another run that
    /// took the agent's id is a new agent there, never the old one's heir. Taken after `by_project`, never before it.
    runs: Mutex<BTreeMap<(String, String), u64>>,
    /// Boards restored from the store and not synced since: the hub position each was stored through (each holder's own, for a merged
    /// board). Their agents were registered (as lease holders) with no run, so the first `sync` takes one whose run began after that
    /// position for a new run, never the old one's. Taken after `runs`, never before it.
    loaded: Mutex<BTreeMap<String, Loaded>>,
    /// t-3205 S11b (agora-ac's Q3): the person who set each shared project's grant in force, by project, with the grant's version:
    /// the owner a leader's hand-on acts for. Set from the hub's own team change that carried that grant, stored with the team and read
    /// back with it; a grant without one (set before this, or handed over with a machine's board) names nobody, and a leader's hand-on
    /// under it is refused. Taken after `by_project`, never before it.
    granted_by: Mutex<BTreeMap<String, (u64, String)>>,
    /// ADR-0169 Amendment A (t-6269 S3d-1a, S3d-2b): what the flow each shared project's team keeps has done (its state, its budget use,
    /// the task in hand and its run) and who enabled it, by project, for that flow only (its SHA-256). Stored with the team and read
    /// back with it, and put back with a checkpoint; a kept flow with nothing here is stopped. Taken after `by_project`, never before it.
    /// ADR-0169 Amendment D (t-11088 b3a): several flows a project, each under its own hash.
    flows: Mutex<BTreeMap<String, teams::HubFlows>>,
}

/// ADR-0124 Amendment B: the runs whose leases the project's board keeps while their agents are off it (their node started again and
/// the holder kept them): every agent of the project that runs, or waits to be announced again after its node listed that exact run
/// in `NodeOnline.retained_agent_runs`, or is paused (ADR-0210: its leases have an end of their own then), and is not forgotten; each with its run (`run_since`, which a new run moves).
pub(crate) fn kept_lease_runs(view: &View, project: &str) -> BTreeMap<AgentId, u64> {
    view.agents
        .iter()
        .filter(|(_, a)| {
            a.project_id == project
                && (a.running || a.awaiting_restart_start || a.paused.is_some())
                && !a.forgotten
        })
        .map(|(id, a)| (AgentId::new(id.as_str()), a.run_since))
        .collect()
}

/// Keeps the leases of exactly `runs`. A run kept before and no longer gives its leases back when its agent is off the board, or at
/// once when the agent's id now names another run; an agent still on the board loses them when it leaves, as any agent does.
fn keep_lease_runs(mesh: &mut Mesh, runs: BTreeMap<AgentId, u64>, now_ms: u64) {
    let registered = mesh.agent_ids();
    let next: BTreeSet<AgentId> = runs.keys().cloned().collect();
    for (agent, _) in mesh.retain_lease_runs(runs) {
        if !registered.contains(&agent) || next.contains(&agent) {
            mesh.release_agent_leases(&agent, now_ms);
        }
    }
}

pub(crate) fn tool_error(code: ErrorCode, key: &str, value: &str) -> Value {
    json!({
        "content": [{"type": "text", "text": json!({"error": {"code": code.as_str(), "params": {key: value}}}).to_string()}],
        "isError": true,
    })
}

pub(crate) fn subtasks_unavailable(project: &str) -> Answer {
    answer(Verdict::Done {
        result: tool_error(ErrorCode::BoardSubtasksUnavailable, "project_id", project),
        is_error: true,
    })
}

impl Boards {
    pub fn new() -> Self {
        Self::default()
    }

    /// Boards whose new cards are numbered from `number_floor` on.
    pub(crate) fn numbered_from(number_floor: u64) -> Self {
        Self {
            number_floor,
            ..Self::default()
        }
    }

    /// Per-card counter map bumped whenever a person moves that card back to To do (`take_again`).
    pub(crate) fn stopped_card_epochs(&self) -> StoppedCardEpochs {
        std::sync::Arc::clone(&self.stopped_card_epochs)
    }

    pub(crate) fn stopped_card_epoch(&self, project: &str, task: &str) -> (u64, u64) {
        let g = self
            .stopped_card_epochs
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        (
            g.0,
            g.1.get(&(project.to_owned(), task.to_owned()))
                .copied()
                .unwrap_or_default(),
        )
    }

    /// Makes the board's agents match the running agents of the project in `view`. An agent whose id another run now holds leaves
    /// first (its claims not kept across a restart, its leases and asks go with it, as when it ends), so a new run that reuses a
    /// local id inherits nothing, even when no board call came between the old run's end and the new one's start.
    fn sync(&self, mesh: &mut Mesh, view: &View, project: &str, now_ms: u64) {
        let wanted: BTreeMap<&String, &crate::projection::AgentView> = view
            .agents
            .iter()
            .filter(|(_, a)| a.project_id == project && a.running)
            .collect();
        // ADR-0124 Amendment B: what the view says now about whose leases stand while they are off the board.
        keep_lease_runs(mesh, kept_lease_runs(view, project), now_ms);
        let mut runs = self.runs.lock().unwrap_or_else(|e| e.into_inner());
        runs.retain(|(p, agent), _| p != project || wanted.contains_key(agent));
        // The first sync of a restored board: what was registered at its load stands for runs no later than the stored position.
        let through = self
            .loaded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(project);
        for (key, a) in &wanted {
            let id = AgentId::new(key.as_str());
            let seen = runs.insert((project.to_string(), key.to_string()), a.run_since);
            let another_run = match seen {
                Some(run) => run != a.run_since,
                None => through
                    .as_ref()
                    .is_some_and(|l| a.run_since > l.of(key.as_str())),
            };
            if another_run {
                // The old run's leases are not the new run's, even when the new one's are kept (ADR-0124 Amendment B).
                mesh.release_agent_leases(&id, now_ms);
                if mesh.agent_ids().contains(&id) {
                    mesh.unregister(&id, now_ms);
                }
            }
            if !mesh.agent_ids().contains(&id) {
                mesh.register(AgentInfo {
                    id,
                    kind: a.kind.clone(),
                    node: a.node_id.clone(),
                    project: project.to_string(),
                    label: key.to_string(),
                    worktree: String::new(),
                    state: "idle".into(),
                });
            }
        }
        for id in mesh.agent_ids() {
            if !wanted.contains_key(&id.as_str().to_string()) {
                mesh.unregister(&id, now_ms);
            }
        }
        // t-6322 (ADR-0167 Amendment B, step 2b-2b): the project's dormant agents (stopped by their own end, their node said
        // `resume`) stay on the board as dormant, so a handoff can hold a task for one; when that ends (the word cleared: a start, a
        // forget, the node's next start, the dormancy's time) it leaves, and what it held goes back to the board.
        let dormant: BTreeMap<&String, &crate::projection::AgentView> = view
            .agents
            .iter()
            .filter(|(_, a)| a.project_id == project && a.dormant())
            .collect();
        for (key, a) in &dormant {
            let id = AgentId::new(key.as_str());
            if !mesh.agent_ids().contains(&id) && mesh.dormant_project(&id).is_none() {
                mesh.keep_dormant(
                    AgentInfo {
                        id,
                        kind: a.kind.clone(),
                        node: a.node_id.clone(),
                        project: project.to_string(),
                        label: key.to_string(),
                        worktree: String::new(),
                        state: "idle".into(),
                    },
                    u64::MAX,
                );
            }
        }
        for id in mesh.dormant_ids() {
            if !dormant.contains_key(&id.as_str().to_string()) {
                mesh.release_agent_claims(&id);
                mesh.forget_dormant(&id);
            }
        }
    }

    /// t-15779: gives back what the board holds for agents that run no more, as the next board call would ([`Self::sync`]): the events
    /// to store.
    pub(crate) fn settle_ended(&self, view: &View, project: &str, now_ms: u64) -> Vec<Body> {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mesh) = boards.get_mut(project) else {
            return Vec::new();
        };
        self.sync(mesh, view, project, now_ms);
        mesh.release_orphans();
        mesh.take_events()
    }

    /// `send_message` to `#channel`: the same limits as a local message, then one copy per other running agent.
    fn channel(view: &View, node: &str, agent: &str, project: &str, args: &Value) -> Answer {
        let limits = Limits::default();
        let invalid = |f: &str| {
            answer(Verdict::Invalid(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", f),
            ))
        };
        // As the broker reads them (the node checks first; this is the last guard).
        let Some(SendMessageArgs { to, body, refs, .. }) = send_message_args(args) else {
            return invalid("arguments");
        };
        if !to.starts_with('#') || to.len() < 2 {
            return invalid("to");
        }
        // Receivers get the channel's name in front of the text and refuse a body over the limit, so that text is what is checked,
        // before any copy goes out.
        let body = channel_text(to, body);
        let done = |result: Value, is_error: bool| Verdict::Done { result, is_error };
        if let Err(e) = limits.check_content(&body, &refs) {
            return answer(done(protocol_error_result(&e.to_error(&limits)), true));
        }
        let me = format!("{node}/{agent}");
        let mut targets: Vec<(String, String)> = view
            .agents
            .iter()
            .filter(|(k, a)| {
                a.project_id == project
                    && a.running
                    && **k != me
                    && view.nodes.get(&a.node_id).is_some_and(|n| n.online)
            })
            .filter_map(|(k, a)| {
                k.strip_prefix(&format!("{}/", a.node_id))
                    .map(|local| (a.node_id.clone(), local.to_string()))
            })
            .collect();
        targets.sort();
        let text = json!({"delivered_to": targets.len()});
        let mut a = answer(done(
            json!({"content": [{"type": "text", "text": text.to_string()}], "isError": false}),
            false,
        ));
        // The channel's name stays in front of the text: receivers get it as a message from the sender, like any cross-node one.
        a.fanout = Some(Fanout {
            from_node: node.to_string(),
            from_agent: agent.to_string(),
            targets,
            body,
            refs,
            post_id: new_post_id(),
        });
        a
    }

    /// `workspace_status` on a shared project: the hub's facts about every running agent of the project on an online node (kind,
    /// machine, state, the board task it claimed, the paths it holds, who started it), the board's open tasks and live leases, and how
    /// many machines are online. Read only; the calling node merges it with what it knows of its own agents.
    /// t-6692: the live leases of `project` that cover any of `paths` (a lease on a folder covers what is below it, a path and a lease
    /// both folded as leases compare), as `workspace_status` shows a lease (`path`, `owner`, `ttl`) but with the whole path and with no
    /// count limit, so the node can tell that a path is unleased however many leases the project holds. The answer is bounded
    /// ([`agora_mesh::awareness::COVER_ANSWER_BYTES`]); past it `truncated` is true and the list is a part. The scope is
    /// `workspace_status`'s: the caller is a node of the project, and what it can learn is a lease of the project that covers a path it
    /// names, which a refused `lease_acquire` tells an agent of the project already.
    fn leases_covering(&self, view: &View, project: &str, paths: &[String], now_ms: u64) -> Answer {
        let mut guard = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = guard
            .entry(project.to_string())
            .or_insert_with(|| Mesh::new(Limits::default()));
        self.sync(mesh, view, project, now_ms);
        mesh.release_orphans();
        mesh.expire_leases(now_ms);
        let asked: Vec<String> = paths.iter().map(|p| fold_path(p).into_owned()).collect();
        let mut leases: Vec<Value> = Vec::new();
        let mut size = 0usize;
        let mut truncated = false;
        for (path, holder, expires) in mesh.live_leases(project, now_ms) {
            let held = fold_path(&path);
            let held = held.trim_matches('/');
            if held.is_empty() || !asked.iter().any(|p| paths_overlap(held, p)) {
                continue;
            }
            let row = json!({"path": path, "owner": holder.as_str(),
                             "ttl": expires.saturating_sub(now_ms).div_ceil(1000)});
            size += row.to_string().len();
            if size > agora_mesh::awareness::COVER_ANSWER_BYTES {
                truncated = true;
                break;
            }
            leases.push(row);
        }
        let text = json!({"project": project, "leases": leases, "truncated": truncated});
        let mut a = answer(Verdict::Done {
            result: json!({"content": [{"type": "text", "text": text.to_string()}], "isError": false}),
            is_error: false,
        });
        a.events = mesh.take_events();
        a
    }

    fn status(&self, view: &View, project: &str, caller: &AgentId, now_ms: u64) -> Answer {
        let mut guard = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = guard
            .entry(project.to_string())
            .or_insert_with(|| Mesh::new(Limits::default()));
        self.sync(mesh, view, project, now_ms);
        mesh.release_orphans();
        mesh.expire_leases(now_ms);
        let agents: Vec<Value> = view
            .agents
            .iter()
            .filter(|(_, a)| {
                a.project_id == project
                    && a.running
                    && view.nodes.get(&a.node_id).is_some_and(|n| n.online)
            })
            .take(agora_mesh::awareness::MAX_AGENTS)
            .map(|(key, a)| {
                let id = AgentId::new(key.as_str());
                json!({
                    "id": key, "kind": a.kind, "machine": a.node_id, "state": state_word(a.state),
                    "holds": mesh.holds(&id, now_ms), "task": mesh.claimed_task(&id),
                    "parent": (!a.parent_agent_id.is_empty()).then_some(a.parent_agent_id.as_str()),
                    "workspace": folder_of(view, key, a),
                })
            })
            .collect();
        let open_tasks: Vec<Value> = mesh.status_tasks(project, caller)
            .take(agora_mesh::awareness::MAX_TASKS)
            .map(|(id, title, owner)| json!({"id": id, "title": cut(title, 512), "owner": owner.map(AgentId::as_str)}))
            .collect();
        let leases: Vec<Value> = mesh
            .live_leases(project, now_ms)
            .iter()
            .take(agora_mesh::awareness::MAX_LEASES)
            .map(|(path, holder, expires)| {
                json!({"path": cut(path, 512), "owner": holder.as_str(),
                       "ttl": expires.saturating_sub(now_ms).div_ceil(1000)})
            })
            .collect();
        let text = json!({
            "project": project, "machines_online": nodes_with(view, project).len(),
            "agents": agents, "open_tasks": open_tasks, "leases": leases,
        });
        let mut a = answer(Verdict::Done {
            result: json!({"content": [{"type": "text", "text": text.to_string()}], "isError": false}),
            is_error: false,
        });
        a.events = mesh.take_events();
        a
    }

    /// A copy of a project's board as it is now, to put back with [`restore`](Self::restore) when a change cannot be stored.
    pub fn checkpoint(&self, project: &str) -> Checkpoint {
        let g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        // The runs the board's agents were on go back with it: a rolled-back call must not leave the new run recorded beside the old
        // registration it removed (the next `sync` would then keep that registration and its claims).
        let runs = self
            .runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|((p, _), _)| p == project)
            .map(|((_, agent), run)| (agent.clone(), *run))
            .collect();
        let loaded = self
            .loaded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .cloned();
        // t-6269 S3d-2b: what its flow has done goes back with it, so a flow's step and its card change are undone together.
        let flow = self
            .flows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .cloned();
        Checkpoint(g.get(project).cloned(), runs, loaded, flow)
    }

    /// Puts a project's board back as [`checkpoint`](Self::checkpoint) saw it (no board then: none now).
    pub fn restore(&self, project: &str, saved: Checkpoint) {
        let mut g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        match saved.0 {
            Some(mesh) => {
                g.insert(project.to_string(), mesh);
            }
            None => {
                g.remove(project);
            }
        }
        let mut runs = self.runs.lock().unwrap_or_else(|e| e.into_inner());
        runs.retain(|(p, _), _| p != project);
        runs.extend(
            saved
                .1
                .into_iter()
                .map(|(agent, run)| ((project.to_string(), agent), run)),
        );
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        match saved.2 {
            Some(l) => loaded.insert(project.to_string(), l),
            None => loaded.remove(project),
        };
        let mut flows = self.flows.lock().unwrap_or_else(|e| e.into_inner());
        match saved.3 {
            Some(f) => flows.insert(project.to_string(), f),
            None => flows.remove(project),
        };
    }

    /// Undoes a handoff whose message could not be delivered: the task goes back to the giver, unless the hand-over's claim is no longer
    /// the one that stands (a person took the task back, or it was claimed again). Returns the audit events.
    pub fn revert_handoff(&self, h: &Handoff) -> Vec<Body> {
        let (Some(task), Some(mark)) = (&h.task_id, h.mark) else {
            return Vec::new();
        };
        let mut g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mesh) = g.get_mut(&h.project_id) else {
            return Vec::new();
        };
        let giver = AgentId::new(format!("{}/{}", h.from_node, h.from_agent));
        let receiver = AgentId::new(format!("{}/{}", h.to_node, h.to_agent));
        mesh.undo_handoff(task, mark, &receiver, &giver);
        mesh.take_events()
    }

    /// Compensate a tracked delivery only while the board still holds the receiver's claim.
    pub(crate) fn revert_tracked(
        &self,
        pending: &crate::handoff::Pending,
        view: &View,
        now_ms: u64,
    ) -> Vec<Body> {
        let delivery = &pending.delivery;
        let project = &pending.board_project;
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mesh) = boards.get_mut(project) else {
            return Vec::new();
        };
        let receiver = AgentId::new(format!("{}/{}", pending.receiver_node, delivery.agent_id));
        let still_claimed = mesh.export_tasks().1.iter().any(|task| {
            task.id.as_str() == delivery.task_id
                && task.status == agora_mesh::broker::TaskStatus::Claimed
                && task.owner.as_ref() == Some(&receiver)
        });
        if !still_claimed {
            return Vec::new();
        }
        let giver = format!("{}/{}", delivery.sender_node, delivery.sender_agent_id);
        let giver = view
            .agents
            .get(&giver)
            .filter(|a| {
                a.running
                    && a.project_id == *project
                    && match a.run_id {
                        Some(run) => run.as_slice() == pending.giver_run,
                        None => {
                            pending.giver_run.is_empty()
                                && a.started_seq == pending.giver_started_seq
                        }
                    }
            })
            .map_or("", |_| giver.as_str());
        self.sync(mesh, view, project, now_ms);
        mesh.reassign_task(&delivery.task_id, &receiver, &AgentId::new(giver));
        mesh.take_events()
    }

    /// A board restored later may still name agents from before this startup.
    pub(crate) fn note_restart(&self, node: &str) {
        self.restarted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(node.to_string());
    }

    pub(crate) fn loaded_projects(&self) -> Vec<String> {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect()
    }

    pub(crate) fn has_events(&self, project: &str) -> bool {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .is_some_and(Mesh::has_events)
    }

    /// Whether keeping only `retained` would stop keeping a claim the project's board keeps now (ADR-0124 Amendment A: that claim may
    /// then be given back, a change to store).
    pub(crate) fn retain_would_drop(
        &self,
        project: &str,
        retained: &BTreeMap<TaskId, AgentId>,
    ) -> bool {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .is_some_and(|mesh| {
                mesh.retained_claims()
                    .iter()
                    .any(|(task, agent)| retained.get(task) != Some(agent))
            })
    }

    /// Whether keeping only `kept` would stop keeping a run whose leases the project's board keeps now (ADR-0124 Amendment B: its
    /// leases may then be given back, a change to store).
    pub(crate) fn lease_retention_would_drop(
        &self,
        project: &str,
        kept: &BTreeMap<AgentId, u64>,
    ) -> bool {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .is_some_and(|mesh| {
                mesh.retained_lease_runs()
                    .iter()
                    .any(|(agent, run)| kept.get(agent) != Some(run))
            })
    }

    /// The loaded boards that keep `agent`'s leases while it is off the board (ADR-0124 Amendment B), so that its end gives them back.
    pub(crate) fn keeping_leases_of(&self, agent: &str) -> Vec<String> {
        let id = AgentId::new(agent);
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, mesh)| {
                mesh.retained_lease_runs().contains_key(&id) && mesh.holds_leases(&id)
            })
            .map(|(project, _)| project.clone())
            .collect()
    }

    /// ADR-0210: `agent`'s leases on the project's board now end at `until_ms` ([`Mesh::end_leases_at`]).
    pub(crate) fn end_leases_at(
        &self,
        project: &str,
        agent: &str,
        until_ms: u64,
        now_ms: u64,
    ) -> Vec<Body> {
        let mut g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        g.get_mut(project).map_or_else(Vec::new, |mesh| {
            mesh.end_leases_at(&AgentId::new(agent), until_ms, now_ms);
            mesh.take_events()
        })
    }

    pub(crate) fn defer_events(&self, project: &str, events: Vec<Body>) {
        let mut g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mesh) = g.get_mut(project) {
            mesh.defer_events(events);
        }
    }

    /// A claim that ends without a word, as when a give's prompt did not reach its agent.
    #[cfg(test)]
    pub(crate) fn release_for_test(&self, project: &str, task: &str, owner: &str) -> bool {
        let mut g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        g.get_mut(project)
            .is_some_and(|mesh| mesh.task_release(&AgentId::new(owner), task))
    }

    /// Refresh continuity holds before releasing claims and leases on startup.
    pub(crate) fn reconcile_runs(
        &self,
        project: &str,
        retained: BTreeMap<TaskId, AgentId>,
        kept_leases: BTreeMap<AgentId, u64>,
        lost: &[(String, AgentId)],
        restarted: impl IntoIterator<Item = impl AsRef<str>>,
        now_ms: u64,
    ) -> Vec<Body> {
        let mut g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mesh) = g.get_mut(project) else {
            return Vec::new();
        };
        // A claim no longer kept whose owner is not on the board (its run ended while it was kept across a restart) is given back;
        // an owner still registered gives it back through `sync` when it leaves, as any agent does.
        let registered = mesh.agent_ids();
        for (task, owner) in mesh.retain_claims(retained) {
            if !registered.contains(&owner) {
                mesh.task_release(&owner, task.as_str());
            }
        }
        for (task, receiver) in lost {
            mesh.task_release(receiver, task);
        }
        // ADR-0124 Amendment B: a run the holder kept keeps its leases while its node's agents leave the board below.
        keep_lease_runs(mesh, kept_leases, now_ms);
        for node in restarted {
            let prefix = format!("{}/", node.as_ref());
            let agents: BTreeSet<AgentId> = mesh
                .agent_ids()
                .into_iter()
                .chain(mesh.claim_owners().cloned())
                .filter(|id| id.as_str().starts_with(&prefix))
                .collect();
            for id in agents {
                mesh.unregister(&id, now_ms);
            }
        }
        mesh.take_events()
    }

    #[cfg(test)]
    fn node_restarted(&self, node: &str, now_ms: u64) -> Vec<(String, Vec<Body>)> {
        self.note_restart(node);
        self.loaded_projects()
            .into_iter()
            .filter_map(|project| {
                let events = self.reconcile_runs(
                    &project,
                    BTreeMap::new(),
                    BTreeMap::new(),
                    &[],
                    [node],
                    now_ms,
                );
                (!events.is_empty()).then_some((project, events))
            })
            .collect()
    }

    /// True while the project's board has a task that is not done or a lease that has not ended.
    fn holds_unfinished_work(&self, project: &str, now_ms: u64) -> bool {
        use agora_mesh::broker::TaskStatus;
        let g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mesh) = g.get(project) else {
            return false;
        };
        if mesh.pinned_shared_board() {
            return true;
        }
        let (_, tasks) = mesh.export_tasks();
        tasks
            .iter()
            .any(|t| t.project == project && t.status != TaskStatus::Done)
            || mesh
                .export_leases(project, now_ms)
                .iter()
                .any(|(_, _, expires)| *expires > now_ms)
    }

    pub fn has(&self, project: &str) -> bool {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(project)
    }

    /// Captures a board without a log position, for import into another hub.
    pub fn snapshot(&self, project: &str, now_ms: u64) -> Option<Vec<u8>> {
        self.snapshot_through(project, now_ms, 0)
    }

    /// The project's tasks as stored text (ADR-0039: the board is part of the hub's SQLite file and its backup).
    pub(crate) fn snapshot_through(
        &self,
        project: &str,
        now_ms: u64,
        through: u64,
    ) -> Option<Vec<u8>> {
        self.snapshot_at(project, now_ms, through, None)
    }

    /// [`Self::snapshot_through`] with the hub's own event `hub_seq`, the last one stored with it in one transaction (t-15684): a log
    /// that says more of this board than that event is ahead of it, as on a copy taken over between its events and its tables.
    pub(crate) fn snapshot_at(
        &self,
        project: &str,
        now_ms: u64,
        through: u64,
        hub_seq: Option<u64>,
    ) -> Option<Vec<u8>> {
        let g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = g.get(project)?;
        self.record(mesh, project, now_ms, through, hub_seq)
    }

    /// [`snapshot_at`](Self::snapshot_at) and the very cards it was written from, for a later [`record_changes`](Self::record_changes):
    /// under one lock, since a card that changed between the two would stay unwritten until the next start.
    pub(crate) fn snapshot_and_cards(
        &self,
        project: &str,
        now_ms: u64,
        through: u64,
        hub_seq: Option<u64>,
    ) -> Option<(Vec<u8>, ProjectCards)> {
        let g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = g.get(project)?;
        let record = self.record(mesh, project, now_ms, through, hub_seq)?;
        Some((record, mesh.project_cards(project)))
    }

    fn record(
        &self,
        mesh: &Mesh,
        project: &str,
        now_ms: u64,
        through: u64,
        hub_seq: Option<u64>,
    ) -> Option<Vec<u8>> {
        let head = self.record_head(mesh, project, now_ms, through, hub_seq);
        let (_, tasks) = mesh.each_task();
        write_record(&head, tasks.filter(|t| t.project == project))
    }

    /// t-19419: [`snapshot_at`](Self::snapshot_at) without the cards that are as they were in `before`: a board holds tens of thousands,
    /// and one claim changes one. A card's text comes from the card alone ([`task_json`]), so the same card is the same text.
    pub(crate) fn record_changes(
        &self,
        project: &str,
        now_ms: u64,
        through: u64,
        hub_seq: Option<u64>,
        before: &ProjectCards,
    ) -> Option<RecordChanges> {
        let g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = g.get(project)?;
        let head = self.record_head(mesh, project, now_ms, through, hub_seq);
        let changes = mesh.cards_changed(project, before);
        let cards = mesh
            .changed_entries(&changes)
            .map(|(id, card)| {
                let text = card.map(|t| serde_json::to_vec(&task_json(&t)));
                Some((id.as_str().to_owned(), text.transpose().ok()?))
            })
            .collect::<Option<_>>()?;
        Some(RecordChanges {
            head: write_record(&head, std::iter::empty())?,
            cards,
            changes,
        })
    }

    /// Everything of a board's record but its cards, their place empty.
    fn record_head(
        &self,
        mesh: &Mesh,
        project: &str,
        now_ms: u64,
        through: u64,
        hub_seq: Option<u64>,
    ) -> Value {
        // Not synced since it was restored: its registrations still date from the position it was stored through (each holder's
        // own, for a merged board), and a later one written now would let a run begun in between pass for the old one at the next
        // restore.
        let loaded = self
            .loaded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .cloned();
        let positions: Option<BTreeMap<String, u64>> =
            loaded.as_ref().filter(|l| !l.holders.is_empty()).map(|l| {
                l.holders
                    .iter()
                    .map(|(h, pos)| (h.clone(), through.min(*pos)))
                    .collect()
            });
        let through = loaded.map_or(through, |l| through.min(l.through));
        let (next, _) = mesh.each_task();
        // ADR-0040 decision 3 (t-3451): a lease keeps its id across a hub restart on every shared board, so its holder's release
        // (and its node's next renewal) still finds it; ids come from the board's own counter, below `next`.
        let mut lease_ids = BTreeMap::new();
        for grant in mesh.live_lease_batches(project, now_ms) {
            if grant.id.starts_with("l-") {
                lease_ids.extend(grant.paths.into_iter().map(|path| (path, grant.id.clone())));
            }
        }
        let leases: Vec<Value> = mesh
            .export_leases(project, now_ms)
            .iter()
            .map(|(path, holder, exp)| {
                let mut row =
                    json!({"path": path, "holder": holder.as_str(), "expires_at_ms": exp});
                if let Some(id) = lease_ids.get(path) {
                    row["lease_id"] = json!(id);
                }
                row
            })
            .collect();
        let mut stored = json!({"next": next, "tasks": [], "leases": leases, "through": through});
        stored[provenance::MARKER] = json!(1);
        if mesh.pinned_shared_board() {
            stored["durable_writer"] = json!(true);
        }
        if let Some(positions) = positions {
            stored["positions"] = json!(positions);
        }
        if let Some(seq) = hub_seq {
            stored["hub_seq"] = json!(seq);
        }
        // ADR-0155 (t-2931 slice 3a): the project's team, which an older hub ignores.
        let team = mesh.team(project);
        if let Some(mut team_json) =
            teams::team_json(&team, self.granted_by_locked(project, &team).as_deref())
        {
            // ADR-0169 Amendment A (t-6269 S3d-1a): its flow, which an older hub ignores.
            if let Some(flow) = teams::flow_json(&team, self.flow_locked(project, &team).as_ref()) {
                team_json["flow"] = flow;
            }
            // ADR-0169 Amendment D (t-11088 b3a): what its other flows have done, which an older hub ignores.
            if let Some(runs) = teams::flow_runs_json(&team, &self.flows_locked(project)) {
                team_json["flow_runs"] = runs;
            }
            stored["team"] = team_json;
        }
        stored
    }

    /// ADR-0115: one stored board from several of one project's boards (an older hub kept one per spelling of a
    /// GitHub, GitLab, Bitbucket or Codeberg path), to load as that project's board. The first is taken as it is; a
    /// task of a later one whose id is already taken gets a new one above every id of all of them (its own `depends_on` follows, and
    /// its owner is told, as `task_moved` after a join, unless the task is done), and where several boards' live leases hold one
    /// path, or paths one of which is inside the other (`src` and `src/a.rs`), one holder keeps it, the others' leases are passed on
    /// as ended and both are told (see the lease rules below; `running` says whether an agent runs in the project).
    /// A dependency on a task its own board no longer has stays unmet: when another board's task has that id, it is given an id of
    /// its own that no task has or will have, instead of naming that task (#1150). A damaged one is left out.
    pub fn merge_snapshots(
        &self,
        parts: &[Vec<u8>],
        now_ms: u64,
        running: impl Fn(&str) -> bool,
    ) -> Merged {
        let boards: Vec<Value> = parts
            .iter()
            .filter_map(|b| serde_json::from_slice::<Value>(b).ok())
            .filter(Value::is_object)
            // ADR-0155 (agora-ac's F1 on 3d-1): a part stored before provenance closes its cards before it is merged.
            .map(|mut b| {
                provenance::close_unmarked(&mut b);
                b
            })
            .collect();
        let tasks_of =
            |b: &Value| -> Vec<Value> { b["tasks"].as_array().cloned().unwrap_or_default() };
        let id_of = |t: &Value| t["id"].as_str().unwrap_or("").to_string();
        let task_number = |id: &str| id.strip_prefix("t-").and_then(|n| n.parse::<u64>().ok());
        // Above every id any of them names, including dependencies and review links to missing cards.
        let mut next = boards
            .iter()
            .map(|b| b["next"].as_u64().unwrap_or(1))
            .chain(boards.iter().flat_map(|b| {
                tasks_of(b)
                    .into_iter()
                    .flat_map(|t| {
                        let deps = t["depends_on"].as_array().cloned().unwrap_or_default();
                        std::iter::once(t["id"].clone())
                            .chain(deps)
                            .chain(t.get("reviews").cloned())
                    })
                    .filter_map(|id| id.as_str().and_then(task_number))
                    .map(|n| n.saturating_add(1))
            }))
            // And above every stored lease id, so an id given to a lease below never meets one either.
            .chain(boards.iter().flat_map(|b| {
                b["leases"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|l| {
                        l["lease_id"]
                            .as_str()
                            .and_then(|id| id.strip_prefix("l-"))
                            .and_then(|n| n.parse::<u64>().ok())
                    })
                    .map(|n| n.saturating_add(1))
            }))
            .max()
            .unwrap_or(1);
        // Each board's new ids, and every id the merged board holds.
        let mut taken = BTreeSet::<String>::new();
        let mut renames = Vec::<BTreeMap<String, String>>::new();
        let mut restated = BTreeSet::<String>::new();
        let mut linked = BTreeSet::<String>::new();
        let mut notices = Vec::new();
        for board in &boards {
            let mine = tasks_of(board);
            let mut renamed = BTreeMap::<String, String>::new();
            for t in &mine {
                let id = id_of(t);
                if taken.contains(&id) {
                    let to = format!("t-{next}");
                    next = next.saturating_add(1);
                    let done = t["done"].as_bool().unwrap_or(false);
                    if let Some(owner) = t["owner"].as_str().filter(|_| !done) {
                        notices.extend(notice_to(
                            owner,
                            json!({"board": "task_moved", "from": id, "to": to}),
                        ));
                    }
                    restated.insert(id.clone());
                    restated.insert(to.clone());
                    renamed.insert(id, to);
                }
            }
            for t in &mine {
                let id = id_of(t);
                taken.insert(renamed.get(&id).cloned().unwrap_or(id));
            }
            renames.push(renamed);
        }
        let mut tasks = Vec::<Value>::new();
        let mut all_leases = Vec::<Value>::new();
        // Each board counted its own lease ids (ADR-0040 decision 3, t-3451): an id an earlier board already used is given a new one
        // above every id of all of them (one per id of that board, so a grant's paths stay one grant), and the first keeps its own.
        let mut lease_ids_used = BTreeSet::<String>::new();
        for (board, renamed) in boards.iter().zip(&renames) {
            let mine = tasks_of(board);
            let own: BTreeSet<String> = mine.iter().map(id_of).collect();
            let mut unmet = BTreeMap::<String, String>::new();
            for mut t in mine {
                let rename = |id: &str| renamed.get(id).cloned().unwrap_or_else(|| id.to_string());
                t["id"] = Value::String(rename(&id_of(&t)));
                let mut reference = |id: &str| {
                    if own.contains(id) {
                        rename(id)
                    } else if taken.contains(id) {
                        // Keep a missing reference distinct from another board's task with that id.
                        unmet
                            .entry(id.to_string())
                            .or_insert_with(|| {
                                let id = format!("t-{next}");
                                next = next.saturating_add(1);
                                id
                            })
                            .clone()
                    } else {
                        id.to_string()
                    }
                };
                if let Some(deps) = t["depends_on"].as_array_mut() {
                    for d in deps.iter_mut() {
                        if let Some(id) = d.as_str() {
                            *d = Value::String(reference(id));
                        }
                    }
                }
                if let Some(parent) = t["parent_task_id"].as_str().filter(|id| own.contains(*id)) {
                    let parent = rename(parent);
                    linked.insert(id_of(&t));
                    linked.insert(parent.clone());
                    t["parent_task_id"] = json!(parent);
                }
                // ADR-0155: a review link stays with its recorded authors after the reviewed task has been purged.
                if let Some(reviewed) = t["reviews"].as_str() {
                    t["reviews"] = Value::String(reference(reviewed));
                }
                tasks.push(t);
            }
            let mut leases = board["leases"].as_array().cloned().unwrap_or_default();
            let mut lease_renamed = BTreeMap::<String, String>::new();
            let mine: BTreeSet<String> = leases
                .iter()
                .filter_map(|l| l["lease_id"].as_str().map(str::to_string))
                .collect();
            for l in &mut leases {
                let Some(id) = l["lease_id"].as_str().map(str::to_string) else {
                    continue;
                };
                if lease_ids_used.contains(&id) {
                    let to = lease_renamed
                        .entry(id)
                        .or_insert_with(|| {
                            let to = format!("l-{next}");
                            next = next.saturating_add(1);
                            to
                        })
                        .clone();
                    l["lease_id"] = json!(to);
                }
            }
            lease_ids_used.extend(mine);
            lease_ids_used.extend(lease_renamed.into_values());
            all_leases.extend(leases);
        }
        // Leases (#1150). A live lease whose holder runs keeps its path before one whose holder is gone (not running in the project,
        // or on a node that started again since this hub opened: `load` and the next `sync` free those), first board first. Every
        // other holder's live lease on that path, or on a path above or below it, is passed on as ended, so `load` says it released
        // (a window still shows the older hub's grant) and both holders are told, as when a join finds the path held. An ended lease
        // is passed on too, for the same reason, unless its holder has a live lease on that path (its release would end that lease
        // in the window's view).
        let restarted = self
            .restarted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let gone = |holder: &str| {
            !running(holder)
                || holder
                    .split_once('/')
                    .is_some_and(|(node, _)| restarted.contains(node))
        };
        let fields = |l: &Value| -> Option<(String, String, u64)> {
            Some((
                l["path"].as_str()?.to_string(),
                l["holder"].as_str()?.to_string(),
                l["expires_at_ms"].as_u64()?,
            ))
        };
        let live = |l: &&Value| fields(l).is_some_and(|(_, _, expires)| expires > now_ms);
        // Which live lease keeps its path is decided as `load` grants them: a lease conflicts with another holder's on the same path
        // or one above or below it (`src` and `src/a.rs`), never with its own holder's. `refused` names, for each lease that loses,
        // the holder that keeps the path it overlaps. A path the board cannot take is left to `load`, as before.
        let mut table = agora_core::LeaseTable::new();
        let lease_key =
            |path: &str, holder: &str| (fold_path(path).into_owned(), holder.to_string());
        let mut refused = BTreeMap::<(String, String), String>::new();
        for pass_gone in [false, true] {
            for (path, holder, expires) in all_leases.iter().filter(live).filter_map(fields) {
                let key = lease_key(&path, &holder);
                if gone(&holder) != pass_gone || refused.contains_key(&key) {
                    continue;
                }
                let by = AgentId::new(&holder);
                if let Err(agora_core::LeaseError::Conflict { holder: kept, .. }) =
                    table.acquire(&path, &by, now_ms, expires - now_ms)
                {
                    refused.insert(key, kept.as_str().to_string());
                }
            }
        }
        let mut leases = Vec::<Value>::new();
        // Live ones first: a holder's kept or refused lease is passed on once, and its ended one then adds nothing.
        let mut passed = BTreeSet::<(String, String)>::new();
        let (live_ones, ended_ones): (Vec<&Value>, Vec<&Value>) = all_leases.iter().partition(live);
        for l in live_ones.into_iter().chain(ended_ones) {
            let Some((path, holder, expires)) = fields(l) else {
                continue;
            };
            let key = lease_key(&path, &holder);
            if !passed.insert(key.clone()) {
                continue;
            }
            // An ended lease whose holder keeps a live one on that path was passed on above.
            if expires <= now_ms {
                leases.push(l.clone());
                continue;
            }
            let Some(kept) = refused.get(&key).cloned() else {
                leases.push(l.clone());
                continue;
            };
            let mut ended = l.clone();
            ended["expires_at_ms"] = json!(0);
            leases.push(ended);
            notices.extend(lease_conflict_notices(&path, &holder, &kept));
        }
        // Each part was stored through its own position. The merged board keeps the earliest as `through` (an older hub reads only that,
        // the safe way: a run that began after any part was stored never inherits), and each holder's own part's position in
        // `positions` (follow-ups, "Merged boards and the stored position"): a holder is judged by the part that held its work, so a run
        // that began between two parts' positions keeps a later part's work it did hold. A holder in a part with no position (an older
        // hub) is given 0, never another part's position, which could be later than its own: its run is taken for a new one and gives
        // the work back, as when it ends. A holder in several parts takes the earliest. With no positioned part at all nothing changes.
        let through = boards
            .iter()
            .filter_map(|b| b["through"].as_u64())
            .filter(|pos| *pos != 0)
            .min();
        let mut positions = BTreeMap::<String, u64>::new();
        if through.is_some() {
            for b in &boards {
                let pos = b["through"].as_u64().unwrap_or(0);
                // A part merged before (its own `positions`) keeps each of its holders' own; anyone else in it, the part's.
                let own = positions_of(b);
                let mut holders = BTreeSet::<String>::new();
                for l in b["leases"].as_array().into_iter().flatten() {
                    if let Some(h) = l["holder"].as_str() {
                        holders.insert(h.to_string());
                    }
                }
                for t in tasks_of(b) {
                    if let Some(o) = t["owner"].as_str() {
                        holders.insert(o.to_string());
                    }
                }
                for h in holders {
                    let mine = own.get(&h).copied().unwrap_or(pos);
                    positions
                        .entry(h)
                        .and_modify(|p| *p = (*p).min(mine))
                        .or_insert(mine);
                }
            }
        }
        let mut stored =
            json!({"next": next, "tasks": tasks, "leases": leases, "through": through});
        stored[provenance::MARKER] = json!(1);
        if boards
            .iter()
            .any(|board| board["durable_writer"].as_bool() == Some(true))
        {
            stored["durable_writer"] = json!(true);
        }
        if !positions.is_empty() {
            stored["positions"] = json!(positions);
        }
        // ADR-0155 (t-2931 slice 3a): the team at the highest version of those boards; the others' roles are dropped, and said so.
        let (team, dropped) = teams::merged_team(&boards);
        if let Some(team) = team {
            stored["team"] = team;
        }
        if !dropped.is_empty() {
            // Operational log, not UI text.
            crate::log_line!("board.merge: kept the team at the highest version, dropped teams at versions {dropped:?}");
        }
        Merged {
            bytes: stored.to_string().into_bytes(),
            notices,
            restated,
            linked,
        }
    }

    /// ADR-0115 (#1150): restate task rows that changed after a merge. Parent links follow separately so
    /// refreshing a link does not give an untouched task a new board revision (ADR-0109).
    pub fn task_changes(&self, project: &str, ids: &BTreeSet<String>) -> Vec<Body> {
        use agora_mesh::broker::TaskStatus;
        let g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mesh) = g.get(project) else {
            return Vec::new();
        };
        let (_, tasks) = mesh.export_tasks();
        // t-18379: a card held behind is not restated from this board: the log's word on it stands.
        let restated = || {
            tasks.iter().filter(|t| {
                t.project == project
                    && ids.contains(t.id.as_str())
                    && !mesh.is_behind(t.id.as_str())
            })
        };
        let changes = restated().map(|t| {
            Body::TaskChanged(agora_protocol::v1::TaskChanged {
                task_id: t.id.as_str().to_string(),
                project_id: project.to_string(),
                title: t.title.clone(),
                claimed_by_agent_id: t
                    .owner
                    .as_ref()
                    .map(|o| o.as_str().to_string())
                    .unwrap_or_default(),
                done: t.status == TaskStatus::Done,
                owner_redacted: false,
                flow_run: None,
                reviews: t.reviews.as_ref().map(|id| id.as_str().to_owned()),
            })
        });
        let links = tasks
            .iter()
            .filter(|t| t.project == project)
            .filter_map(|t| {
                Some(Body::TaskParentLinked(
                    agora_protocol::v1::TaskParentLinked {
                        project_id: project.to_string(),
                        task_id: t.id.as_str().to_string(),
                        parent_task_id: t.parent_task_id.as_ref()?.as_str().to_string(),
                    },
                ))
            });
        changes.chain(links).collect()
    }

    #[cfg(test)]
    fn load(&self, project: &str, bytes: &[u8], now_ms: u64) {
        self.load_retaining(
            project,
            bytes,
            now_ms,
            BTreeMap::new(),
            BTreeMap::new(),
            &BTreeMap::new(),
        );
    }

    /// Restores a stored board. A damaged snapshot is ignored.
    pub(crate) fn load_retaining(
        &self,
        project: &str,
        bytes: &[u8],
        now_ms: u64,
        retained: BTreeMap<TaskId, AgentId>,
        kept_leases: BTreeMap<AgentId, u64>,
        node_starts: &BTreeMap<String, u64>,
    ) -> Vec<Notice> {
        let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
            return Vec::new();
        };
        self.load_retaining_value(project, &v, now_ms, retained, kept_leases, node_starts)
    }

    /// Restores a stored board from an already-parsed JSON value (t-19456). A damaged value is ignored.
    pub(crate) fn load_retaining_value(
        &self,
        project: &str,
        v: &Value,
        now_ms: u64,
        retained: BTreeMap<TaskId, AgentId>,
        kept_leases: BTreeMap<AgentId, u64>,
        node_starts: &BTreeMap<String, u64>,
    ) -> Vec<Notice> {
        use agora_mesh::broker::{TaskEntry, TaskStatus};
        let marked = provenance::marked(v);
        let Some(task_values) = v["tasks"].as_array() else {
            return Vec::new();
        };
        let qualified_agent = |id: &str| {
            id.split_once('/').is_some_and(|(node, agent)| {
                !node.is_empty() && !agent.is_empty() && !agent.contains('/')
            })
        };
        for task in task_values {
            if task["id"].as_str().is_none()
                || task["title"].as_str().is_none()
                || task["detail"].as_str().is_none()
                || (!task["summary"].is_null() && task["summary"].as_str().is_none())
                || (!task["parent_task_id"].is_null() && !task["parent_task_id"].is_string())
            {
                return Vec::new();
            }
            let Some(dependencies) = task["depends_on"].as_array() else {
                return Vec::new();
            };
            if dependencies
                .iter()
                .any(|dependency| !dependency.is_string())
                || task["done"].as_bool().is_none()
            {
                return Vec::new();
            }
            if let Some(owner) = task["owner"].as_str() {
                if !qualified_agent(owner) {
                    return Vec::new();
                }
            } else if !task["owner"].is_null() {
                return Vec::new();
            }
        }
        let text = |t: &Value, k: &str| t[k].as_str().unwrap_or("").to_string();
        let mut tasks = Vec::with_capacity(task_values.len());
        for t in task_values {
            let owner = t["owner"].as_str().map(AgentId::new);
            let done = t["done"].as_bool().unwrap_or(false);
            let review: Option<ReviewReport> = if t["review"].is_null() {
                None
            } else {
                let Some(meta) = stored_review(&t["review"]) else {
                    return Vec::new();
                };
                let Some(summary) = t["summary"].as_str() else {
                    return Vec::new();
                };
                let r = &meta.metadata;
                // ADR-0163 Amendment A: a person's Send to review names the person and no agent, and the task then has no owner.
                let by_person = r.reporting_agent_id.is_empty()
                    && !r.reported_by_user_id.is_empty()
                    && r.reported_by_user_id.len() <= 256
                    && !r.reported_by_user_id.chars().any(char::is_control);
                let reporter = |owner: &Option<AgentId>| match owner {
                    Some(a) => a.as_str() == r.reporting_agent_id,
                    None => by_person,
                };
                // t-6485 (F2703): a decided report stays with its task as the person moves it on (Reopen and Mark done keep it,
                // protocol.md), so a board holding one is read back, not refused whole.
                let state_ok = match r.state() {
                    TaskReviewState::Pending => {
                        !done && r.reviewer_id.is_empty() && reporter(&owner)
                    }
                    // A done task with no owner was reopened and marked done by the person: whoever's report was accepted before.
                    TaskReviewState::Accepted => {
                        !r.reviewer_id.is_empty() && (!done || owner.is_none() || reporter(&owner))
                    }
                    TaskReviewState::Returned => !r.reviewer_id.is_empty(),
                    TaskReviewState::Unspecified => false,
                };
                if !state_ok
                    || r.report_revision == 0
                    || !(by_person || qualified_agent(&r.reporting_agent_id))
                    || Limits::default()
                        .check_content(summary, &meta.refs)
                        .is_err()
                {
                    return Vec::new();
                }
                Some(meta)
            };
            let fields = match t.get("fields") {
                None => None,
                Some(encoded) => {
                    let Some(fields) = stored_task_fields(encoded).filter(|fields| {
                        fields.released_by.is_empty()
                            // The flow's own give-back (a Blocked card) is stored under the board's own name for it.
                            || fields.released_by == agora_mesh::broker::Mesh::FLOW_RELEASER
                            || qualified_agent(&fields.released_by)
                    }) else {
                        return Vec::new();
                    };
                    Some(fields)
                }
            };
            // ADR-0155 (t-2931 slice 3d-1): its review provenance; a value this hub does not write refuses the board.
            let (Some(reviews), Some(holders), Some(authors)) = (
                provenance::reviews_of(t),
                provenance::holders_of(t, "holders"),
                provenance::holders_of(t, "authors"),
            ) else {
                return Vec::new();
            };
            // A board stored before provenance forgot who held its cards: held by unknown agents, nobody may review them.
            let holders = if marked {
                holders
            } else {
                agora_mesh::broker::Holders::new([], true)
            };
            tasks.push(TaskEntry {
                id: agora_core::TaskId::new(text(t, "id")),
                project: project.to_string(),
                title: text(t, "title"),
                detail: text(t, "detail"),
                depends_on: t["depends_on"]
                    .as_array()
                    .map(|d| {
                        d.iter()
                            .filter_map(|x| x.as_str().map(agora_core::TaskId::new))
                            .collect()
                    })
                    .unwrap_or_default(),
                parent_task_id: t["parent_task_id"].as_str().map(TaskId::new),
                status: match (&owner, done) {
                    // ADR-0163 Amendment A: a person's Mark done, or their Send to review still pending, names no agent.
                    (None, true) => TaskStatus::Done,
                    (None, false)
                        if review.as_ref().is_some_and(|r| {
                            r.metadata.state() == TaskReviewState::Pending
                                && r.metadata.reporting_agent_id.is_empty()
                        }) =>
                    {
                        TaskStatus::Review
                    }
                    (None, false) => TaskStatus::Open,
                    (Some(_), true) => TaskStatus::Done,
                    (Some(_), false)
                        if review
                            .as_ref()
                            .is_some_and(|r| r.metadata.state() == TaskReviewState::Pending) =>
                    {
                        TaskStatus::Review
                    }
                    (Some(_), false) => TaskStatus::Claimed,
                },
                owner,
                creator: t["creator"]
                    .as_str()
                    .filter(|id| qualified_agent(id))
                    .map(AgentId::new),
                summary: t["summary"].as_str().map(str::to_string),
                review,
                fields,
                reviews,
                holders,
                authors,
            });
        }
        let Some(next) = v["next"].as_u64() else {
            return Vec::new();
        };
        if next == 0 || next == u64::MAX {
            return Vec::new();
        }
        let mut ids = BTreeMap::new();
        // ADR-0163 Amendment A: a done task may name no agent (a person marked it done, or accepted their own Send to review); an owner
        // it does name is the agent of its accepted report (checked with the review above).
        for task in &tasks {
            let Some(number) = task
                .id
                .as_str()
                .strip_prefix("t-")
                .and_then(|value| value.parse::<u64>().ok())
            else {
                return Vec::new();
            };
            if number == 0 || number >= next || ids.insert(task.id.clone(), number).is_some() {
                return Vec::new();
            }
        }
        // A dependency names a task of this board, or an id below `next` that no task has: a merge (ADR-0115) points a dependency
        // whose task went to another id there, so the task keeps waiting, and no new task can ever take that id. Anything else (an
        // id at or above `next`, which a later task would get, or not a task id at all) refuses the board, and so does a cycle.
        let placeholder = |dependency: &agora_core::TaskId| {
            dependency
                .as_str()
                .strip_prefix("t-")
                .and_then(|value| value.parse::<u64>().ok())
                .is_some_and(|number| number > 0 && number < next)
        };
        let by_id: BTreeMap<&agora_core::TaskId, &TaskEntry> =
            tasks.iter().map(|task| (&task.id, task)).collect();
        if tasks.iter().any(|task| {
            task.depends_on
                .iter()
                .any(|dependency| !ids.contains_key(dependency) && !placeholder(dependency))
        }) {
            return Vec::new();
        }
        // Bound a task's ancestry walk as well as its fan-out. This also rejects cycles and dangling parents.
        use agora_mesh::broker::{MAX_TASK_CHILDREN, MAX_TASK_TREE_LEVELS};
        let mut child_counts = BTreeMap::new();
        for child in &tasks {
            let Some(parent) = &child.parent_task_id else {
                continue;
            };
            let count = child_counts.entry(parent).or_insert(0);
            *count += 1;
            if *count > MAX_TASK_CHILDREN {
                return Vec::new();
            }
            let mut ancestor = Some(parent);
            for _ in 1..MAX_TASK_TREE_LEVELS {
                let Some(id) = ancestor else { break };
                let Some(task) = by_id.get(id) else {
                    return Vec::new();
                };
                ancestor = task.parent_task_id.as_ref();
            }
            if ancestor.is_some() {
                return Vec::new();
            }
        }
        // Depth-first, without recursion: 0 not seen, 1 on the current path, 2 done.
        let mut mark: BTreeMap<&agora_core::TaskId, u8> = BTreeMap::new();
        for start in &tasks {
            if mark.get(&start.id).copied().unwrap_or(0) != 0 {
                continue;
            }
            let mut stack: Vec<(&agora_core::TaskId, usize)> = vec![(&start.id, 0)];
            mark.insert(&start.id, 1);
            while let Some((id, at)) = stack.pop() {
                let deps = by_id
                    .get(id)
                    .map_or(&[][..], |task| task.depends_on.as_slice());
                if let Some(next_dep) = deps.get(at) {
                    stack.push((id, at + 1));
                    if !by_id.contains_key(next_dep) {
                        continue;
                    }
                    match mark.get(next_dep).copied().unwrap_or(0) {
                        0 => {
                            mark.insert(next_dep, 1);
                            stack.push((next_dep, 0));
                        }
                        1 => return Vec::new(),
                        _ => {}
                    }
                } else {
                    mark.insert(id, 2);
                }
            }
        }
        let Some(lease_values) = v["leases"].as_array() else {
            return Vec::new();
        };
        let mut notices = Vec::new();
        let mut lease_check = LeaseTable::new();
        let mut legacy_paths: Vec<(String, AgentId)> = Vec::new();
        let mut live_paths = BTreeSet::new();
        let mut restored_leases = Vec::with_capacity(lease_values.len());
        let mut lease_ids = BTreeMap::new();
        for lease in lease_values {
            let (Some(path), Some(holder), Some(expires)) = (
                lease["path"].as_str(),
                lease["holder"].as_str(),
                lease["expires_at_ms"].as_u64(),
            ) else {
                return Vec::new();
            };
            if !qualified_agent(holder) {
                return Vec::new();
            }
            let holder = AgentId::new(holder);
            let mut end = expires;
            if expires > now_ms {
                let Ok(normalized) = normalize_acquire_path(path) else {
                    return Vec::new();
                };
                // Reject corruption that was already invalid under the old matching rule.
                if legacy_paths.iter().any(|(path, owner)| {
                    path == &normalized || (owner != &holder && paths_overlap(path, &normalized))
                }) {
                    return Vec::new();
                }
                legacy_paths.push((normalized.clone(), holder.clone()));
                let key = (holder.clone(), fold_path(&normalized).into_owned());
                // Restores old boards written before paths were folded. Same-holder aliases
                // collapse, and a lease that conflicts with an earlier one ends by itself.
                if live_paths.contains(&key) {
                    continue;
                }
                match lease_check.acquire(&normalized, &holder, now_ms, expires - now_ms) {
                    Ok(_) => {
                        live_paths.insert(key);
                    }
                    Err(LeaseError::Conflict { holder: kept, .. }) => {
                        end = 0;
                        notices.extend(lease_conflict_notices(
                            path,
                            holder.as_str(),
                            kept.as_str(),
                        ));
                    }
                    Err(_) => return Vec::new(),
                }
            }
            if end > now_ms {
                if let Some(id) = lease["lease_id"].as_str() {
                    if id
                        .strip_prefix("l-")
                        .and_then(|n| n.parse::<u64>().ok())
                        .is_none_or(|n| n == 0 || n >= next || id != format!("l-{n}"))
                    {
                        return Vec::new();
                    }
                    lease_ids.insert(path, id);
                }
            }
            restored_leases.push((path.to_string(), holder, end));
        }
        // An event ending an old alias would erase the live row kept by the same holder.
        restored_leases.retain(|(path, holder, end)| {
            *end > now_ms || !live_paths.contains(&(holder.clone(), fold_path(path).into_owned()))
        });
        let Some(live_lease_count) = u64::try_from(
            restored_leases
                .iter()
                .filter(|(_, _, expires)| *expires > now_ms)
                .count(),
        )
        .ok() else {
            return Vec::new();
        };
        if next.checked_add(live_lease_count).is_none() {
            return Vec::new();
        }
        let mut grants = BTreeMap::<String, LiveLeaseBatch>::new();
        let mut flat = Vec::new();
        let mut ended = Vec::new();
        for (path, holder, expires) in restored_leases {
            if expires <= now_ms {
                ended.push((path, holder, expires));
            } else if let Some(id) = lease_ids.get(path.as_str()) {
                let grant = grants
                    .entry((*id).to_owned())
                    .or_insert_with(|| LiveLeaseBatch {
                        id: (*id).to_owned(),
                        holder: holder.clone(),
                        paths: Vec::new(),
                        expires_at_ms: expires,
                    });
                if grant.holder != holder
                    || grant.expires_at_ms != expires
                    || grant.paths.len() == Limits::default().max_lease_paths
                {
                    return Vec::new();
                }
                grant.paths.push(path);
            } else {
                flat.push((path, holder, expires));
            }
        }
        // ADR-0155 (t-2931 slice 3a): its team, read before the board is taken; a damaged one is left out, the board kept.
        let team = teams::team_of(v);
        // t-3205 S11b: who set its grant, kept only for the grant restored with it.
        let granted_by = team
            .as_ref()
            .and_then(|team| Some((team.grant()?.version, teams::granted_by_of(v, team)?)));
        // ADR-0169 Amendment A (t-6269 S3d-1a, S3d-2b): what its flow has done, kept only for the flow restored with it.
        let mut flows = team
            .as_ref()
            .map(|team| teams::flows_of_keeping_check(v, team))
            .unwrap_or_default();
        let restarted = self
            .restarted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = g
            .entry(project.to_owned())
            .or_insert_with(|| Mesh::new(Limits::default()));
        let _ = mesh.retain_claims(retained);
        mesh.import_tasks(next, &tasks);
        for (sha256, hub_runs) in &mut flows {
            let parsed = team
                .as_ref()
                .and_then(|t| t.flow_of(sha256))
                .and_then(|kept| {
                    let (stmt, _) = agora_protocol::flow::record_parts(&kept.statement)?;
                    let flow = agora_core::flow::parse(&stmt.flow).ok()?;
                    Some((stmt, flow, kept.expires_at_ms))
                });
            hub_runs.runs.each_run(|rt| {
                let card = rt
                    .task
                    .as_deref()
                    .and_then(|id| tasks.iter().find(|t| t.id.as_str() == id));
                let _ = agora_mesh::flow_drive::settle_restored_check(
                    rt,
                    parsed.as_ref().map(|(s, f, e)| (s, f, *e)),
                    card,
                    now_ms,
                );
            });
        }
        if let Some(team) = team {
            // Checked by `team_of` as `import_team` checks it, its grant included (t-2128 S7a); a grant left out is said so.
            if v["team"].get("grant").is_some() && team.grant().is_none() {
                crate::log_line!("board.load: the leader's grant of {project} was not restored");
            }
            mesh.install_team(project, team);
        }
        self.set_granted_by(project, granted_by);
        self.set_flows(project, flows);
        if v["durable_writer"].as_bool() == Some(true) {
            mesh.pin_shared_board();
        }
        // A holder that has not reannounced is registered until the next sync
        // confirms its run or releases its leases.
        for holder in flat
            .iter()
            .map(|row| &row.1)
            .chain(grants.values().map(|grant| &grant.holder))
        {
            if mesh.agent_info(holder).is_none() {
                mesh.register(AgentInfo {
                    id: holder.clone(),
                    kind: String::new(),
                    node: holder.as_str().split('/').next().unwrap_or("").to_string(),
                    project: project.to_string(),
                    label: holder.as_str().to_string(),
                    worktree: String::new(),
                    state: "idle".into(),
                });
            }
        }
        for grant in grants.values() {
            let _ = mesh.restore_lease_batch(project, grant, now_ms);
        }
        for (path, holder, expires) in flat {
            let _ = mesh.lease_acquire(
                &holder,
                std::slice::from_ref(&path),
                expires - now_ms,
                now_ms,
            );
        }
        // Those leases were granted before the hub stopped: not news. A board is loaded once, before any call, so nothing else waits.
        let _ = mesh.take_events();
        mesh.import_leases(project, &ended, now_ms);
        // Apply any startup the snapshot predates, including events the hub saved before a crash.
        // For snapshots written by an older hub, use the restarts this hub saw while the board was unloaded.
        let through = v["through"].as_u64().filter(|pos| *pos != 0);
        // A merged board's holders each stand for their own part's position (`positions`); the rest for `through`.
        let loaded_now = through.map(|through| Loaded {
            through,
            holders: positions_of(v),
        });
        let dead: BTreeSet<AgentId> = tasks
            .iter()
            .filter_map(|t| t.owner.clone())
            .chain(mesh.agent_ids())
            .filter(|id| {
                id.as_str()
                    .split_once('/')
                    .is_some_and(|(node, _)| match &loaded_now {
                        Some(l) => node_starts
                            .get(node)
                            .is_some_and(|start| *start > l.of(id.as_str())),
                        None => restarted.contains(node),
                    })
            })
            .collect();
        // ADR-0124 Amendment B: the leases of a run the holder kept stand; only a run no later than the stored position can have
        // taken them (a board from an older hub, with no position, keeps none).
        let _ = mesh.retain_lease_runs(
            kept_leases
                .into_iter()
                .filter(|(id, run)| {
                    loaded_now
                        .as_ref()
                        .is_some_and(|l| *run <= l.of(id.as_str()))
                })
                .collect(),
        );
        for id in &dead {
            mesh.unregister(id, now_ms);
        }
        // A board loaded again (a merge, or a store that refused) starts over: no run is known for what it registered.
        let mut runs = self.runs.lock().unwrap_or_else(|e| e.into_inner());
        runs.retain(|(p, _), _| p != project);
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        match loaded_now {
            Some(l) => loaded.insert(project.to_string(), l),
            None => loaded.remove(project),
        };
        notices
    }

    pub(crate) fn bind_review_parent(
        &self,
        project: &str,
        task: &str,
        revision: u64,
        parent: agora_mesh::broker::ReviewParent,
    ) {
        if let Some(mesh) = self
            .by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(project)
        {
            mesh.bind_review_parent(task, revision, parent);
        }
    }

    pub(crate) fn review_parent(
        &self,
        project: &str,
        task: &str,
        revision: u64,
    ) -> Option<agora_mesh::broker::ReviewParent> {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)?
            .review_parent(task, revision)
    }

    pub(crate) fn review_report(
        &self,
        project: &str,
        task: &str,
        revision: u64,
    ) -> Result<TaskReviewReport, Error> {
        let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = boards
            .get(project)
            .ok_or_else(|| Error::new(ErrorCode::TaskNotFound).with("task_id", task))?;
        mesh.review_report(project, task, revision)
            .map_err(|e| e.to_error(&mesh.limits()))
    }

    /// ADR-0169 Amendment F: [`Mesh::flow_report`] on `project`'s board.
    pub(crate) fn flow_report(&self, project: &str, task: &str) -> Option<u64> {
        let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        boards.get(project)?.flow_report(project, task)
    }

    /// ADR-0169 Amendment F: [`Mesh::flow_send_back`] on `project`'s board.
    pub(crate) fn flow_send_back(
        &self,
        project: &str,
        task: &str,
        report: u64,
        flow: &str,
        now_ms: u64,
    ) -> Result<Vec<Body>, Error> {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = boards
            .get_mut(project)
            .ok_or_else(|| Error::new(ErrorCode::TaskNotFound).with("task_id", task))?;
        mesh.flow_send_back(project, task, report, flow, now_ms)
            .map_err(|e| e.to_error(&mesh.limits()))?;
        Ok(mesh.take_events())
    }

    /// [`agora_mesh::broker::Mesh::returned_note`] of `task`.
    pub(crate) fn returned_note(&self, project: &str, task: &str) -> Option<String> {
        let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let note = boards.get(project)?.returned_note(task)?;
        Some(agora_core::text::visible(note))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn review_decide(
        &self,
        project: &str,
        task: &str,
        revision: u64,
        reviewer: &str,
        answer: agora_mesh::broker::ReviewAnswer<'_>,
        now_ms: u64,
        kept: bool,
    ) -> Result<Vec<Body>, Error> {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = boards
            .get_mut(project)
            .ok_or_else(|| Error::new(ErrorCode::TaskNotFound).with("task_id", task))?;
        mesh.review_decide_kept(project, task, revision, reviewer, answer, now_ms, kept)
            .map_err(|e| e.to_error(&mesh.limits()))?;
        Ok(mesh.take_events())
    }

    #[allow(clippy::too_many_arguments)]
    /// Runs one board tool for `agent` of `node` (both as the hub knows them: `node` from the connection's certificate).
    pub fn call(
        &self,
        view: &View,
        node: &str,
        agent: &str,
        project: &str,
        tool: &str,
        arguments_json: &str,
        now_ms: u64,
    ) -> Answer {
        let bad = |field: &str| {
            answer(Verdict::Invalid(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field),
            ))
        };
        // F2452: the caller, and a handoff's receiver, have the shape the saved board is read back with, or nothing happens.
        if !crate::projection::plain_agent_id(agent) {
            return bad("from_agent");
        }
        let channel = tool == "send_message";
        let status = tool == "workspace_status";
        // t-6692: the node's own held-work look asks which leases cover the paths it names (never an agent's tool).
        let covering = tool == agora_mesh::awareness::LEASES_COVERING_TOOL;
        // ADR-0155 (t-3069): the board writes the project's team, so it answers the team tools too.
        let team = matches!(
            tool,
            TEAM_STATUS_TOOL | TEAM_ROLE_TOOL | agora_mesh::mcp::SPECIALIST_READ
        );
        if !channel && !status && !covering && !team && !BOARD_TOOLS.contains(&tool) {
            return bad("tool");
        }
        let Ok(mut args) = serde_json::from_str::<Value>(arguments_json) else {
            return bad("arguments_json");
        };
        if !args.is_object() {
            return bad("arguments_json");
        }
        if tool == "handoff" {
            if let Some(to) = args.get("to").and_then(Value::as_str) {
                let receiver = to.split_once('/').map_or(to, |(_, agent)| agent);
                if !crate::projection::plain_agent_id(receiver) {
                    return bad("to");
                }
            }
        }
        let nodes = nodes_with(view, project);
        let review_enabled = view.review_projects.contains(project);
        if tool == SUBTASK_TOOL && !review_enabled {
            return subtasks_unavailable(project);
        }
        // A node can only speak for a project represented by its checkout, workspace or running session. A board is in use while two nodes share the project, and (ADR-0039
        // amendment A) while it still holds a task that is not done or a lease that has not ended: a node that drops must not make
        // the other one fall back to a local broker that knows nothing of the hub's tasks.
        if !nodes.iter().any(|n| n == node)
            || (nodes.len() < 2 && !self.holds_unfinished_work(project, now_ms))
        {
            return answer(Verdict::NotShared);
        }
        if channel {
            return Self::channel(view, node, agent, project, &args);
        }
        if status {
            return self.status(
                view,
                project,
                &AgentId::new(format!("{node}/{agent}")),
                now_ms,
            );
        }
        if covering {
            let Some(paths) = cover_paths(&args) else {
                return bad("arguments_json");
            };
            return self.leases_covering(view, project, &paths, now_ms);
        }
        // ADR-0039 amendment B: while the project's nodes are handing over their local work, nothing is granted against work the
        // board has not seen yet.
        if matches!(tool, "lease_acquire" | "task_claim") && self.joining(project, now_ms) {
            return answer(Verdict::Done {
                result: tool_error(ErrorCode::BoardUnavailable, "project_id", project),
                is_error: true,
            });
        }
        let caller = format!("{node}/{agent}");
        let mut guard = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = guard
            .entry(project.to_string())
            .or_insert_with(|| Mesh::new(Limits::default()));
        if review_enabled && !mesh.review_enabled(project) {
            mesh.enable_review(project);
        }
        self.sync(mesh, view, project, now_ms);
        mesh.release_orphans();
        mesh.expire_leases(now_ms);

        let mut target: Option<(String, String)> = None;
        if tool == "handoff" {
            let Some(to) = args.get("to").and_then(Value::as_str) else {
                return bad("to");
            };
            // A bare name is an agent on the caller's own node.
            let qualified = if to.contains('/') {
                to.to_string()
            } else {
                format!("{node}/{to}")
            };
            if let Some((n, a)) = qualified.split_once('/') {
                target = Some((n.to_string(), a.to_string()));
            }
            // Fail before anything changes: a handoff to a node that cannot take the message must not move the task.
            if let Some((n, _)) = &target {
                if !view.nodes.get(n).is_some_and(|v| v.online) {
                    let r = tool_error(ErrorCode::NodeOffline, "node_id", n);
                    return answer(Verdict::Done {
                        result: r,
                        is_error: true,
                    });
                }
            }
            args["to"] = json!(qualified);
        }

        let caller = AgentId::new(caller);
        let result = if tool == agora_mesh::mcp::TASK_RELEASE_TOOL {
            let Some(task) = args.get("task_id").and_then(Value::as_str) else {
                return bad("task_id");
            };
            let Some(reason) = args.get("reason").and_then(Value::as_str) else {
                return bad("reason");
            };
            match mesh.give_back(&caller, task, reason) {
                Ok(()) => agora_mesh::mcp::ok_tool_result(&json!({"task_id": task})),
                Err(error) => agora_mesh::mcp::protocol_error_result(&error),
            }
        } else if let Some(error) = matches!(tool, "task_create" | SUBTASK_TOOL)
            .then(|| {
                self.make_room_and_check_growth(mesh, project, 1, &named_tasks(&args))
                    .and_then(|()| self.skip_logged_numbers(mesh, view, project))
                    .err()
            })
            .flatten()
        {
            agora_mesh::mcp::protocol_error_result(&error)
        } else {
            // ADR-0155 (t-3069): who the caller is in the team, as its own machine announced it (`AgentStarted.first_run_id`, from
            // that machine's connection only): never a word of the call.
            let announced = view
                .agents
                .get(&crate::projection::qualified(node, agent))
                .filter(|a| a.node_id == node && agora_core::same_project(&a.project_id, project));
            let identity =
                announced
                    .and_then(|a| a.first_run)
                    .map(|first| agora_core::team::AgentIdentity {
                        node: agora_core::NodeId::new(node),
                        agent: AgentId::new(agent),
                        first_run: agora_core::RunId::new(first),
                    });
            if tool == agora_mesh::mcp::SPECIALIST_READ {
                let Some(run) = announced.filter(|a| a.running).and_then(|a| a.run_id) else {
                    return bad("from_agent");
                };
                let Some(id) = identity.filter(|id| {
                    args["first_run"] == json!(id.first_run.as_bytes()) && args["run"] == json!(run)
                }) else {
                    return bad("from_agent");
                };
                let Some(language) = args["language"].as_str() else {
                    return bad("arguments_json");
                };
                agora_mesh::mcp::ok_tool_result(&agora_mesh::mcp::specialist_role(
                    &mesh.team(project),
                    Some(&id),
                    Some(run),
                    Some(language),
                ))
            } else {
                let Some(result) = team_board_tool(&caller, tool, &args, mesh, now_ms, identity)
                else {
                    return bad("arguments_json");
                };
                result
            }
        };
        let is_error = result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let events = mesh.take_events();
        let handoff = match (&target, is_error, tool) {
            (Some((to_node, to_agent)), false, "handoff") => Some(Handoff {
                project_id: project.to_string(),
                task_id: args
                    .get("task_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                to_node: to_node.clone(),
                to_agent: to_agent.clone(),
                from_node: node.to_string(),
                from_agent: agent.to_string(),
                anchor_before: None,
                anchor_revision: None,
                mark: args["task_id"]
                    .as_str()
                    .and_then(|task| mesh.handed_mark(task)),
                body: args
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                refs: args
                    .get("refs")
                    .and_then(Value::as_array)
                    .map(|r| {
                        r.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default(),
            }),
            _ => None,
        };
        Answer {
            verdict: Verdict::Done { result, is_error },
            events,
            handoff,
            give: None,
            transfer: None,
            fanout: None,
            notices: Vec::new(),
        }
    }
}

impl Boards {
    /// ADR-0039 amendment B. Compares the online nodes with a checkout of each project with the last look and returns the
    /// `(node, project)` pairs that must now hand over their local work: every such node when a project becomes shared (reaches
    /// two nodes), and a node that joins an already shared project. Calls that grant something then wait (see [`JOIN_WAIT_MS`]).
    pub fn membership(&self, view: &View, now_ms: u64) -> Vec<(String, String)> {
        let mut members = BTreeMap::<String, BTreeSet<String>>::new();
        for (node, project) in project_memberships(view) {
            if view.nodes.get(node).is_some_and(|n| n.online) {
                members
                    .entry(project.to_string())
                    .or_default()
                    .insert(node.to_string());
            }
        }
        let mut j = self.joins.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        for (project, nodes) in &members {
            if nodes.len() < 2 {
                continue;
            }
            let join: Vec<String> =
                if let Some(before) = j.members.get(project).filter(|p| p.len() >= 2) {
                    nodes.difference(before).cloned().collect()
                } else {
                    nodes.iter().cloned().collect()
                };
            if join.is_empty() {
                continue;
            }
            let entry = j
                .pending
                .entry(project.clone())
                .or_insert_with(|| (0, BTreeSet::new()));
            // A hold that is still running keeps its end: joins one after another never hold grants longer than one wait.
            if entry.0 <= now_ms {
                entry.0 = now_ms.saturating_add(JOIN_WAIT_MS);
                entry.1.clear();
            }
            entry.1.extend(join.iter().cloned());
            out.extend(join.into_iter().map(|n| (n, project.clone())));
        }
        // A project can lose its last fact when a folder is reassigned and its last agent ends.
        j.members = members;
        out
    }

    /// #1036: `nodes` went offline since the last look (see [`Boards::membership`]): they are no longer remembered as members of
    /// any project, as a look while they were offline would have recorded, so each is asked again when it is back.
    pub fn forget_members(&self, nodes: &BTreeSet<String>) {
        if nodes.is_empty() {
            return;
        }
        let mut j = self.joins.lock().unwrap_or_else(|e| e.into_inner());
        for members in j.members.values_mut() {
            members.retain(|n| !nodes.contains(n));
        }
    }

    /// `node` will not answer for `project` (it is offline, or too old to know `BoardJoin`): calls stop waiting for it.
    pub fn join_settled(&self, node: &str, project: &str) {
        let mut j = self.joins.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, nodes)) = j.pending.get_mut(project) {
            nodes.remove(node);
            if nodes.is_empty() {
                j.pending.remove(project);
            }
        }
    }

    /// Reserve an entire legacy reply before asking an older node to give up ownership of its tasks.
    /// The caller holds the hub lock, which also serializes all writers of the board.
    pub(crate) fn reserve_legacy_join(&self, project: &str) -> bool {
        let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let active = boards
            .get(project)
            .map_or(0, |mesh| mesh.active_task_count(project));
        let mut joins = self.joins.lock().unwrap_or_else(|e| e.into_inner());
        let slots = joins.legacy_slots.entry(project.to_owned()).or_default();
        if active.saturating_add(*slots).saturating_add(MAX_JOIN_TASKS) > LEGACY_JOIN_CEILING {
            return false;
        }
        *slots += MAX_JOIN_TASKS;
        true
    }

    /// ADR-0156 slice 3 (t-3205 S8): whether `agent` (`<node>/<agent>`) holds a live lease on the shared board of `project`.
    pub(crate) fn holds_live_lease(&self, project: &str, agent: &str, now_ms: u64) -> bool {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .is_some_and(|mesh| {
                mesh.live_leases(project, now_ms)
                    .iter()
                    .any(|(_, holder, _)| holder.as_str() == agent)
            })
    }

    /// ADR-0156 slice 3 (t-3205 S8b): the paths `agent` holds live leases on in `project`, as a transfer refuses them.
    pub(crate) fn live_lease_paths(&self, project: &str, agent: &str, now_ms: u64) -> Vec<String> {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .map(|mesh| {
                mesh.live_leases(project, now_ms)
                    .into_iter()
                    .filter(|(_, holder, _)| holder.as_str() == agent)
                    .map(|(path, _, _)| path)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn release_legacy_join(&self, project: &str) {
        let mut joins = self.joins.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slots) = joins.legacy_slots.get_mut(project) {
            *slots -= MAX_JOIN_TASKS;
            if *slots == 0 {
                joins.legacy_slots.remove(project);
            }
        }
    }

    fn legacy_join_room(&self, mesh: &Mesh, project: &str) -> usize {
        let joins = self.joins.lock().unwrap_or_else(|e| e.into_inner());
        let slots = joins.legacy_slots.get(project).copied().unwrap_or_default();
        LEGACY_JOIN_CEILING
            .saturating_sub(mesh.active_task_count(project))
            .saturating_sub(slots)
    }

    /// ADR-0177 (a): a card an agent creates (or the GitHub investigation the board makes) archives the oldest Done cards at the
    /// active limit, as a person's create does, then meets the same growth check.
    fn make_room_and_check_growth(
        &self,
        mesh: &mut Mesh,
        project: &str,
        added: usize,
        protect: &[TaskId],
    ) -> Result<(), Error> {
        mesh.make_shared_room(project, added, protect)?;
        self.check_board_growth(mesh, project, added)
    }

    /// `board.full` for the legacy join ceiling (ADR-0177 (c)): the cards on the board plus those reserved for older machines' joins.
    fn legacy_join_full(&self, mesh: &Mesh, project: &str) -> Error {
        let joins = self.joins.lock().unwrap_or_else(|e| e.into_inner());
        let reserved = joins.legacy_slots.get(project).copied().unwrap_or_default();
        Error::board_full(
            project,
            agora_protocol::board_limit::LEGACY_JOIN,
            mesh.active_task_count(project).saturating_add(reserved),
            LEGACY_JOIN_CEILING,
        )
    }

    fn check_board_growth(&self, mesh: &Mesh, project: &str, added: usize) -> Result<(), Error> {
        mesh.check_shared_task_capacity(project, added)?;
        if self.legacy_join_room(mesh, project) < added {
            return Err(self.legacy_join_full(mesh, project));
        }
        Ok(())
    }

    /// ADR-0173 (t-5974 step 2b): whether `project`'s board is in use, by the rule `board_call` answers a node's call with (two
    /// online nodes, or a task not done or a lease not ended), so the hub tells a folder's held work exactly where a node's look took
    /// its leases from this board and kept still itself.
    pub(crate) fn board_in_use(&self, view: &View, project: &str, now_ms: u64) -> bool {
        nodes_with(view, project).len() >= 2 || self.holds_unfinished_work(project, now_ms)
    }

    pub(crate) fn github_board_ready(&self, view: &View, project: &str, now_ms: u64) -> bool {
        !self.joining(project, now_ms)
            && (nodes_with(view, project).len() >= 2 || self.holds_unfinished_work(project, now_ms))
    }

    /// Whether `flow`, by its run `rt`, keeps card `task` for itself ([`agora_mesh::flow_drive::keeps_for_its_give`]).
    pub(crate) fn flow_keeps(
        &self,
        project: &str,
        review_on: bool,
        flow: &agora_core::flow::Flow,
        rt: &agora_mesh::flow_drive::FlowRuntime,
        task: &str,
    ) -> bool {
        let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        boards.get(project).is_some_and(|mesh| {
            agora_mesh::flow_drive::keeps_for_its_give(flow, rt, mesh, project, review_on, task)
        })
    }

    pub(crate) fn board_task(
        &self,
        project: &str,
        task: &str,
    ) -> Result<agora_mesh::broker::TaskEntry, Error> {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .ok_or_else(|| Error::new(ErrorCode::TaskNotFound).with("task_id", task))?
            .board_task(project, task)
    }

    /// The reviewer's reason of a review task a flow made for `task`, given back and not closed yet (t-15676).
    pub(crate) fn flow_refused_review(
        &self,
        project: &str,
        review: &str,
        task: &str,
    ) -> Option<String> {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)?
            .flow_refused_review(project, review, task)
    }

    /// The refused review an earlier run of `task` left ([`agora_mesh::broker::Mesh::flow_left_review`], t-17069).
    pub(crate) fn flow_left_review(&self, project: &str, task: &str) -> Option<String> {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)?
            .flow_left_review(project, task)
            .map(str::to_owned)
    }

    /// Why the card a flow gives now was given back before, which is no longer on it (t-15894), and the board's events of that.
    pub(crate) fn flow_take_given_back(
        &self,
        project: &str,
        task: &str,
    ) -> (Option<String>, Vec<Body>) {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mesh) = boards.get_mut(project) else {
            return (None, Vec::new());
        };
        let reason = mesh.flow_take_given_back(project, task);
        (reason, mesh.take_events())
    }

    /// t-17069: a card the person took back goes to the Backlog ([`Mesh::to_backlog`]).
    pub(crate) fn to_backlog(&self, project: &str, task: &str) -> Vec<Body> {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mesh) = boards.get_mut(project) else {
            return Vec::new();
        };
        mesh.to_backlog(&TaskId::new(task));
        mesh.take_events()
    }

    /// t-17137: the claim of a flow's give marks a review card ([`Mesh::flow_marks_review`]).
    pub(crate) fn flow_marks_review(&self, project: &str, task: &str) -> Vec<Body> {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mesh) = boards.get_mut(project) else {
            return Vec::new();
        };
        mesh.flow_marks_review(&TaskId::new(task));
        mesh.take_events()
    }

    /// t-18379: holds `ids` of `project`'s board behind (the log, as `view` shows it, knows more of them than the board), replacing any held.
    pub(crate) fn hold_behind(&self, view: &View, project: &str, ids: &BTreeSet<String>) {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mesh) = boards.get_mut(project) {
            mesh.hold_behind(ids.iter().map(|id| {
                let holder = logged_holder(view, project, id).map(AgentId::new);
                (TaskId::new(id.as_str()), holder)
            }));
        }
    }

    /// The cards of `project`'s board held behind.
    pub(crate) fn behind(&self, project: &str) -> Vec<String> {
        let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        boards.get(project).map_or_else(Vec::new, |mesh| {
            mesh.behind().map(|id| id.as_str().to_owned()).collect()
        })
    }

    /// Whether card `task` of `project`'s board is held behind.
    pub(crate) fn is_behind(&self, project: &str, task: &str) -> bool {
        let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        boards.get(project).is_some_and(|mesh| mesh.is_behind(task))
    }

    /// t-18379: card `task` of `project`, held behind, takes the log's word ([`Mesh::adopt`]), in memory only: the person's step that asks
    /// for it stores it with its own change, or puts the board back from the checkpoint taken before. Whether it was held.
    pub(crate) fn adopt(
        &self,
        view: &View,
        project: &str,
        task: &str,
        (history, history_cut): (Vec<String>, bool),
    ) -> bool {
        let Some(mut logged) = logged_row(view, project, task) else {
            return false;
        };
        logged.history = history.into_iter().map(AgentId::new).collect();
        logged.history_cut = history_cut;
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        boards
            .get_mut(project)
            .is_some_and(|mesh| mesh.adopt(task, &logged))
    }

    /// t-18379: of `project`'s cards held behind, those the log shows given back (open, held by nobody, not archived, no review waiting)
    /// take the log's word at the load, in memory: nobody works on them. The load's store, or the next, says the board as it is.
    pub(crate) fn adopt_given_back(
        &self,
        view: &View,
        project: &str,
        history: impl Fn(&str) -> (Vec<String>, bool),
    ) {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mesh) = boards.get_mut(project) else {
            return;
        };
        let held: Vec<String> = mesh.behind().map(|id| id.as_str().to_owned()).collect();
        for id in held {
            if let Some(mut logged) = logged_row(view, project, &id).filter(|l| {
                l.status == agora_mesh::broker::TaskStatus::Open
                    && !l.archived
                    && l.review.is_none()
            }) {
                let (named, cut) = history(&id);
                logged.history = named.into_iter().map(AgentId::new).collect();
                logged.history_cut = cut;
                mesh.adopt(&id, &logged);
            }
        }
    }

    pub(crate) fn take_back(
        &self,
        project: &str,
        task: &str,
        owner: &str,
    ) -> Result<Vec<Body>, Error> {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = boards
            .get_mut(project)
            .ok_or_else(|| Error::new(ErrorCode::TaskNotFound).with("task_id", task))?;
        mesh.take_back(project, task, &AgentId::new(owner))?;
        Ok(mesh.take_events())
    }

    pub(crate) fn edit_board(
        &self,
        view: &View,
        project: &str,
        actor: &str,
        edit: agora_protocol::v1::board_edit::Edit,
        now_ms: u64,
    ) -> Result<(String, Vec<Body>), Error> {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = boards
            .entry(project.to_owned())
            .or_insert_with(|| Mesh::new(Limits::default()));
        // t-6485 (F2704): a board restored after a hub start knows the project's Review from the view, as an agent's call does, so a
        // person's Send to review is not refused before an agent has touched the board.
        if view.review_projects.contains(project) && !mesh.review_enabled(project) {
            mesh.enable_review(project);
        }
        use agora_protocol::v1::board_edit::Edit;
        let growing = match &edit {
            Edit::Create(_) => mesh.check_shared_task_capacity(project, 1).is_ok(),
            Edit::Archive(edit) => !edit.archived,
            _ => false,
        };
        if growing && self.legacy_join_room(mesh, project) == 0 {
            return Err(self.legacy_join_full(mesh, project));
        }
        if matches!(edit, Edit::Create(_)) {
            self.skip_logged_numbers(mesh, view, project)?;
        }
        // t-15828: a flow's own move of a card (it reopens work it sends back) is no word of the person's.
        let to_do = agora_mesh::flow_drive::put_in_to_do(&edit)
            .filter(|_| actor != Mesh::FLOW_RELEASER)
            .map(str::to_owned);
        let id = mesh.edit_board(project, actor, edit, now_ms)?;
        if let Some(task) = to_do {
            let mut flows = self.flows.lock().unwrap_or_else(|e| e.into_inner());
            let mut cleared = false;
            for flow in flows
                .get_mut(project)
                .into_iter()
                .flat_map(|f| f.values_mut())
            {
                cleared |= flow.runs.take_again(&task);
            }
            if cleared {
                let mut g = self
                    .stopped_card_epochs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let key = (project.to_owned(), task);
                if !g.1.contains_key(&key) && g.1.len() >= MAX_STOPPED_CARD_EPOCHS {
                    g.1.clear();
                    g.0 = g.0.wrapping_add(1);
                }
                *g.1.entry(key).or_default() += 1;
            }
        }
        mesh.pin_shared_board();
        Ok((id.as_str().to_owned(), mesh.take_events()))
    }

    /// Moves the board's counter past every number the hub's log already gave a card of `project`, before a card is made: a shared
    /// number must not take the projection key of another card, be it a machine's own, a Done one, or (t-15811) one made just before a
    /// takeover, which the log knows and the copied board does not. Every way to make a card on a shared board calls it.
    /// Nor does it take a number below the hub's floor ([`crate::store::number_floor`]), which a restored backup may not know as given.
    pub(super) fn skip_logged_numbers(
        &self,
        mesh: &mut Mesh,
        view: &View,
        project: &str,
    ) -> Result<(), Error> {
        let next = (mesh.next_id().max(self.number_floor)..u64::MAX)
            .find(|id| {
                let key = format!("{project}/t-{id}");
                !view.tasks.contains_key(&key) && !view.archived_tasks.contains_key(&key)
            })
            .ok_or_else(|| Error::board_full_cause(project, agora_protocol::board_limit::ID))?;
        mesh.import_tasks(next, &[]);
        Ok(())
    }

    pub(crate) fn github_investigation(
        &self,
        view: &View,
        project: &str,
        reference: &str,
        url: &str,
    ) -> Result<(String, Vec<Body>), Error> {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = boards
            .entry(project.to_string())
            .or_insert_with(|| Mesh::new(Limits::default()));
        self.make_room_and_check_growth(mesh, project, 1, &[])?;
        self.skip_logged_numbers(mesh, view, project)?;
        Self::board_agent(mesh, project);
        let task = mesh
            .task_create(&AgentId::new(BOARD_AGENT), reference, url, &[])
            .map_err(|e| e.to_error(&mesh.limits()))?;
        Ok((task.as_str().to_string(), mesh.take_events()))
    }

    /// Registers [`BOARD_AGENT`] on a project's board so it can be named as a creator (the next sync removes it; tasks stay).
    fn board_agent(mesh: &mut Mesh, project: &str) {
        let id = AgentId::new(BOARD_AGENT);
        if !mesh.agent_ids().contains(&id) {
            mesh.register(AgentInfo {
                id,
                kind: "board".into(),
                node: crate::ca::RESERVED_HUB_ID.into(),
                project: project.to_string(),
                label: BOARD_AGENT.into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        }
    }

    pub(crate) fn joining(&self, project: &str, now_ms: u64) -> bool {
        let mut j = self.joins.lock().unwrap_or_else(|e| e.into_inner());
        if j.pending
            .get(project)
            .is_some_and(|(until, _)| now_ms >= *until)
        {
            j.pending.remove(project);
            return false;
        }
        j.pending
            .get(project)
            .is_some_and(|(_, nodes)| !nodes.is_empty())
    }

    /// Puts what `node` handed over for `project` on the board (ADR-0039 amendment B): each lease for its holder, refused (and both
    /// holders told) where the board already has a lease on an overlapping path; each task created anew and claimed again by its
    /// owner, who is told the new id. Returns the board's audit events and the notices to send.
    pub fn joined(
        &self,
        view: &View,
        node: &str,
        project: &str,
        work: &agora_protocol::v1::BoardJoinResult,
        now_ms: u64,
    ) -> (Vec<Body>, Vec<Notice>) {
        self.joined_with_known(view, node, project, work, &BTreeMap::new(), now_ms)
    }

    /// An ordinary join repeated after a lost answer uses the same shared ID, even if a person
    /// has since edited or removed that card. `known` came from the hub's committed map.
    pub fn joined_with_known(
        &self,
        view: &View,
        node: &str,
        project: &str,
        work: &agora_protocol::v1::BoardJoinResult,
        known: &BTreeMap<String, String>,
        now_ms: u64,
    ) -> (Vec<Body>, Vec<Notice>) {
        self.join_settled(node, project);
        let mut notices = Vec::new();
        let notice = |to: &str, body: Value| -> Option<Notice> {
            let (to_node, to_agent) = to.split_once('/')?;
            Some(Notice {
                to_node: to_node.to_string(),
                to_agent: to_agent.to_string(),
                body: body.to_string(),
            })
        };
        let mut guard = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = guard
            .entry(project.to_string())
            .or_insert_with(|| Mesh::new(Limits::default()));
        self.sync(mesh, view, project, now_ms);
        mesh.expire_leases(now_ms);
        let max_text = mesh.limits().max_body_bytes;
        // G020: a title the node kept from before the title limit lands cut, not refused.
        let max_title = mesh.limits().max_title_bytes;
        for l in work.leases.iter().take(MAX_JOIN_LEASES) {
            if l.expires_at_ms <= now_ms {
                continue;
            }
            // F2452: a holder of another shape is not put on the board (its saved copy could not be read back).
            if !crate::projection::plain_agent_id(&l.agent_id) {
                continue;
            }
            let holder = format!("{node}/{}", l.agent_id);
            match mesh.lease_acquire(
                &AgentId::new(&holder),
                std::slice::from_ref(&l.path),
                (l.expires_at_ms - now_ms).min(MAX_JOIN_LEASE_MS),
                now_ms,
            ) {
                Ok(_) => {}
                Err(agora_mesh::broker::MeshError::LeaseHeld { holder: other, .. }) => {
                    let other = other.as_str().to_string();
                    notices.extend(notice(
                        &holder,
                        json!({"board": "lease_refused", "path": l.path, "holder": other}),
                    ));
                    notices.extend(notice(
                        &other,
                        json!({"board": "lease_conflict", "path": l.path, "other": holder}),
                    ));
                }
                // The holder is not running any more (or the path is not one the board takes): nothing to keep.
                Err(_) => {}
            }
        }
        let running: BTreeSet<AgentId> = mesh.agent_ids().into_iter().collect();
        let mut retirements = Vec::new();
        let limit = self.legacy_join_room(mesh, project).min(MAX_JOIN_TASKS);
        let wanted = work
            .tasks
            .iter()
            .filter(|task| !known.contains_key(&task.task_id))
            .count();
        if wanted > limit {
            crate::log_line!(
                "board: legacy join for {project} from {node}: {} tasks exceeded the reserved capacity",
                wanted - limit
            );
        }
        let mut created = 0;
        for t in work.tasks.iter().take(MAX_JOIN_TASKS) {
            if let Some(shared_id) = known.get(&t.task_id) {
                let owner = format!("{node}/{}", t.owner_agent_id);
                let creator = format!("{node}/{}", t.creator_agent_id);
                let told = if crate::projection::plain_agent_id(&t.owner_agent_id)
                    && running.contains(&AgentId::new(&owner))
                {
                    Some(owner)
                } else if crate::projection::plain_agent_id(&t.creator_agent_id)
                    && running.contains(&AgentId::new(&creator))
                {
                    Some(creator)
                } else {
                    None
                };
                if let Some(told) = told {
                    notices.extend(notice(
                        &told,
                        json!({"board": "task_moved", "from": t.task_id, "to": shared_id}),
                    ));
                }
                continue;
            }
            if created >= limit {
                continue;
            }
            let (title, detail) = (cut(&t.title, max_title), cut(&t.detail, max_text));
            // The node already let the task go, so it must land: when its creator is not running (it ended, or the hub has not
            // seen it yet) the board itself is named as the creator.
            let creator = AgentId::new(format!("{node}/{}", t.creator_agent_id));
            let creator = if crate::projection::plain_agent_id(&t.creator_agent_id)
                && running.contains(&creator)
            {
                creator
            } else {
                Self::board_agent(mesh, project);
                AgentId::new(BOARD_AGENT)
            };
            if self.skip_logged_numbers(mesh, view, project).is_err() {
                continue;
            }
            let Ok(id) = mesh.task_create(&creator, title, detail, &[]) else {
                continue;
            };
            created += 1;
            if let Some(fields) = t
                .fields
                .as_ref()
                .and_then(|fields| agora_mesh::broker::transferred_task_fields(fields, node))
            {
                mesh.import_join_fields(&id, fields);
            }
            if !t.task_id.is_empty()
                && t.task_id.len() <= 128
                && !t.task_id.contains('/')
                && !t.task_id.chars().any(char::is_control)
            {
                retirements.push(Body::LegacyTaskRetired(
                    agora_protocol::v1::LegacyTaskRetired {
                        project_id: project.to_owned(),
                        source_node_id: node.to_owned(),
                        source_task_id: t.task_id.clone(),
                        shared_task_id: id.as_str().to_owned(),
                    },
                ));
            }
            let owner = AgentId::new(format!("{node}/{}", t.owner_agent_id));
            // A task whose owner ended is open on the board, as it would be after any agent ends.
            let told = if crate::projection::plain_agent_id(&t.owner_agent_id)
                && running.contains(&owner)
            {
                let _ = mesh.task_claim(&owner, id.as_str());
                Some(owner)
            } else {
                (creator.as_str() != BOARD_AGENT).then_some(creator)
            };
            if let Some(told) = told {
                notices.extend(notice(
                    told.as_str(),
                    json!({"board": "task_moved", "from": t.task_id, "to": id.as_str()}),
                ));
            }
        }
        // The hub stores the retirement and the replacement together. Windows see the retirement first and refresh once.
        retirements.extend(mesh.take_events());
        (retirements, notices)
    }
}

/// The tasks a create call names (`depends_on`, `parent_task_id`, `reviews`): when the archive is full, making room must not purge them
/// (as an owner's create protects its `depends_on`).
fn named_tasks(args: &Value) -> Vec<TaskId> {
    let mut named: Vec<TaskId> = args
        .get("depends_on")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(TaskId::new)
        .collect();
    for key in ["parent_task_id", "reviews"] {
        if let Some(id) = args.get(key).and_then(Value::as_str) {
            named.push(TaskId::new(id));
        }
    }
    named
}

/// t-18379: card `key`'s (`<project>/<task>`) row in the hub's log, and whether it is archived there.
fn logged_view<'v>(view: &'v View, key: &str) -> Option<(&'v crate::projection::TaskView, bool)> {
    let live = view.tasks.get(key).map(|row| (&**row, false));
    live.or_else(|| view.archived_tasks.get(key).map(|row| (&**row, true)))
        .filter(|(row, _)| row.legacy_writer.is_none() && row.board_revision.is_some())
}

/// t-18379: whether `id` is a holder the board can keep and read back (a hub-wide `node/agent`), as its stored provenance checks it.
pub(crate) fn qualified_holder(id: &str) -> bool {
    provenance::qualified(id)
}

/// t-18379: whether the hub's log shows card `key` (`<project>/<task>`) reported and waiting for its review.
pub(crate) fn view_waits(view: &View, key: &str) -> bool {
    view.task_reviews
        .get(key)
        .is_some_and(|r| r.state() == TaskReviewState::Pending)
}

/// t-18379: who the hub's log says holds card `task` of `project` by a claim: never a report waiting for its review, a done card or an
/// archived one.
pub(crate) fn logged_holder(view: &View, project: &str, task: &str) -> Option<String> {
    let key = format!("{project}/{task}");
    let (row, archived) = logged_view(view, &key)?;
    (!archived && !row.done && !row.owner.is_empty() && !view_waits(view, &key))
        .then(|| row.owner.clone())
}

/// t-18379: what the hub's log says of card `task` of `project`, for [`Mesh::adopt`].
fn logged_row(view: &View, project: &str, task: &str) -> Option<agora_mesh::broker::Logged> {
    use agora_mesh::broker::TaskStatus;
    let key = format!("{project}/{task}");
    let (row, archived) = logged_view(view, &key)?;
    let status = if row.done {
        TaskStatus::Done
    } else if view_waits(view, &key) {
        TaskStatus::Review
    } else if row.owner.is_empty() {
        TaskStatus::Open
    } else {
        TaskStatus::Claimed
    };
    Some(agora_mesh::broker::Logged {
        owner: (!row.owner.is_empty()).then(|| AgentId::new(row.owner.clone())),
        status,
        review: view.task_reviews.get(&key).cloned(),
        fields: row.fields.clone(),
        archived,
        history: Vec::new(),
        history_cut: false,
    })
}

/// t-18379: the cards of `project`'s board as it was `stored` whose holder, done mark, review (its revision and state) or archive mark the
/// hub's log says otherwise: a board taken over from an older copy. On a hub that only stopped the two agree, as the board and its events
/// are stored in one transaction. Read from the stored bytes, before the claims of ended runs are given back, so a card whose agent
/// ended while the hub was away is not one of them. Only a card both know counts: one only the board knows (made in a merge) is left
/// alone, and one only the log knows keeps its number (t-15811).
/// t-19456: reads the cards behind the log from an already-parsed JSON value. `None` (no record or unreadable JSON) yields an empty set.
pub(crate) fn behind_cards_value(
    view: &View,
    project: &str,
    board: Option<&Value>,
) -> BTreeSet<String> {
    let mut behind = BTreeSet::new();
    let Some(board) = board else {
        return behind;
    };
    let Some(tasks) = board["tasks"].as_array() else {
        return behind;
    };
    for task in tasks {
        let Some(id) = task["id"].as_str() else {
            continue;
        };
        let key = format!("{project}/{id}");
        let Some((row, archived)) =
            logged_view(view, &key).filter(|(row, _)| row.project_id == project)
        else {
            continue;
        };
        let owner = task["owner"].as_str().unwrap_or_default();
        let done = task["done"].as_bool().unwrap_or_default();
        let stored_review = (!task["review"].is_null())
            .then(|| stored_review(&task["review"]))
            .flatten()
            .map(|r| (r.metadata.report_revision, r.metadata.state()));
        let logged_review = view
            .task_reviews
            .get(&key)
            .map(|r| (r.report_revision, r.state()));
        let stored_archived = task
            .get("fields")
            .and_then(stored_task_fields)
            .is_some_and(|fields| fields.archived);
        if row.owner != owner
            || row.done != done
            || stored_review != logged_review
            || stored_archived != archived
        {
            behind.insert(id.to_owned());
        }
    }
    behind
}

#[cfg(test)]
mod record_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod legacy_ceiling_tests {
    use super::*;
    use agora_mesh::broker::MAX_SHARED_ACTIVE_TASKS;
    use agora_protocol::v1::{board_edit::Edit, BoardJoinResult, BoardJoinTask, BoardTaskCreate};

    #[test]
    fn legacy_join_reservations_cannot_cross_the_ceiling() {
        let boards = Boards::new();
        let view = View::default();
        let work = BoardJoinResult {
            tasks: (1..=MAX_JOIN_TASKS)
                .map(|id| BoardJoinTask {
                    fields: None,
                    title: format!("Work {id}"),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        for node in ["one", "two"] {
            assert!(boards.reserve_legacy_join("p"));
            boards.release_legacy_join("p");
            boards.joined(&view, node, "p", &work, 10);
        }
        let count = || boards.by_project.lock().unwrap()["p"].active_task_count("p");
        assert_eq!(count(), MAX_SHARED_ACTIVE_TASKS);
        assert!(boards.reserve_legacy_join("p"));
        assert!(!boards.reserve_legacy_join("p"));
        boards.release_legacy_join("p");
        boards.joined(&view, "three", "p", &work, 11);
        assert_eq!(count(), LEGACY_JOIN_CEILING);
        assert!(!boards.reserve_legacy_join("p"));
        // A second reply at the ceiling cannot create any rows, even if it is received.
        boards.joined(&view, "four", "p", &work, 12);
        assert_eq!(count(), LEGACY_JOIN_CEILING);
    }

    #[test]
    fn a_repeated_ordinary_join_never_recreates_a_card_even_if_it_is_gone() {
        let boards = Boards::new();
        let work = BoardJoinResult {
            tasks: vec![BoardJoinTask {
                task_id: "t-4".into(),
                title: "Already moved".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let known = BTreeMap::from([("t-4".into(), "t-9".into())]);
        let (events, _) = boards.joined_with_known(&View::default(), "n", "p", &work, &known, 11);
        assert!(events.is_empty());
        assert_eq!(
            boards.by_project.lock().unwrap()["p"].active_task_count("p"),
            0
        );

        let mut next = work;
        next.tasks.push(BoardJoinTask {
            task_id: "t-5".into(),
            title: "New card".into(),
            ..Default::default()
        });
        let (events, _) = boards.joined_with_known(&View::default(), "n", "p", &next, &known, 12);
        let retired: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Body::LegacyTaskRetired(row) => {
                    Some((row.source_task_id.as_str(), row.shared_task_id.as_str()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(retired, [("t-5", "t-1")]);
        assert_eq!(
            boards.by_project.lock().unwrap()["p"].active_task_count("p"),
            1
        );
    }

    #[test]
    fn owner_create_skips_a_key_in_the_archive_projection() {
        let mut view = View::default();
        for body in [
            Body::TaskChanged(agora_protocol::v1::TaskChanged {
                project_id: "p".into(),
                task_id: "t-1".into(),
                title: "Kept".into(),
                ..Default::default()
            }),
            Body::TaskFieldsChanged(agora_protocol::v1::TaskFieldsChanged {
                project_id: "p".into(),
                task_id: "t-1".into(),
                purged: false,
                fields: Some(TaskFields {
                    archived: true,
                    ..Default::default()
                }),
            }),
        ] {
            view.apply(&agora_protocol::v1::Event {
                producer_id: crate::ca::RESERVED_HUB_ID.into(),
                body: Some(body),
                ..Default::default()
            });
        }
        let (id, _) = Boards::new()
            .edit_board(
                &view,
                "p",
                "owner",
                Edit::Create(BoardTaskCreate {
                    title: "New".into(),
                    ..Default::default()
                }),
                10,
            )
            .unwrap();
        assert_eq!(id, "t-2");
    }

    /// ADR-0177 (c): a create refused by the legacy join ceiling says so, with the cards counted and the ceiling.
    #[test]
    fn a_create_refused_by_the_legacy_join_ceiling_names_that_limit() {
        let boards = Boards::new();
        {
            let mut guard = boards.by_project.lock().unwrap();
            let mesh = guard
                .entry("p".to_string())
                .or_insert_with(|| Mesh::new(Limits::default()));
            let rows: Vec<_> = (1..=MAX_JOIN_TASKS)
                .map(|id| agora_mesh::broker::TaskEntry {
                    id: agora_core::TaskId::new(format!("t-{id}")),
                    project: "p".into(),
                    title: "fixture".into(),
                    detail: String::new(),
                    depends_on: Vec::new(),
                    parent_task_id: None,
                    status: agora_mesh::broker::TaskStatus::Open,
                    owner: None,
                    creator: None,
                    summary: None,
                    review: None,
                    fields: None,
                    reviews: None,
                    holders: Default::default(),
                    authors: Default::default(),
                })
                .collect();
            mesh.import_tasks(MAX_JOIN_TASKS as u64 + 1, &rows);
        }
        assert!(boards.reserve_legacy_join("p"));
        assert!(boards.reserve_legacy_join("p"));
        let refused = boards
            .edit_board(
                &View::default(),
                "p",
                "owner",
                Edit::Create(BoardTaskCreate {
                    title: "New".into(),
                    ..Default::default()
                }),
                10,
            )
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::BoardFull);
        let text = |k: &str| refused.params.get(k).cloned();
        assert_eq!(
            text("limit"),
            Some(agora_protocol::ParamValue::Str("legacy_join".into()))
        );
        assert_eq!(
            text("count"),
            Some(agora_protocol::ParamValue::Int(LEGACY_JOIN_CEILING as i64))
        );
        assert_eq!(
            text("max"),
            Some(agora_protocol::ParamValue::Int(LEGACY_JOIN_CEILING as i64))
        );
    }
}
