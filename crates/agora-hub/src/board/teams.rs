//! ADR-0155 (t-2931 slice 3a): a shared board's team in the hub's stored board.
//!
//! The stored board is free-form JSON that a hub reads key by key (`Boards::load_retaining`), so a `team` key is ignored by an older
//! hub: on a downgrade the board is kept and its team is lost. A team is stored only at a positive version (a team keeps its
//! version after every role is cleared, so a statement made against an older version stays refused), and a damaged one is left out
//! without the board. ADR-0155 slice 2 (t-2128 S7a): the leader's grant in force is kept beside it as the owner's signed statement
//! (`grant`, hex), and read back from those bytes only, so what the hub keeps cannot say other than what the owner signed; a damaged one
//! is left out without the team. An expired grant is kept: the hub's sweep states its end (`Hub::end_expired_grants`).
//! ADR-0169 Amendment A (t-6269 S3d-1a): the flow the owner enabled is kept the same way (`flow`: its signed statement, hex, and its
//! state), read back from the statement only; a damaged one is left out without the team, and a state the hub cannot read is a stop.
//! S3d-2b: beside them, what the flow has done (`run`: its budget use and the task in hand, [`agora_mesh::flow_store::StoredRuntime`])
//! and who enabled it (`by`), stored with the board in the same row as the cards a step changes; a run the hub cannot read stops the
//! flow, so nothing runs that it cannot account for.

use agora_core::team::{
    AgentIdentity, GrantAction, KeptFlow, LeaderGrant, Role, TeamMember, TeamState,
};
use agora_core::{AgentId, NodeId, RunId};
use agora_mesh::flow_drive::FlowRuntime;
use agora_mesh::flow_runs::FlowRuns;
use agora_protocol::v1::FlowState;
use serde_json::{json, Value};

/// The most members one stored team holds (the writer's own cap).
const MAX_MEMBERS: usize = 256;

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    unhex_up_to(text, MAX_STATEMENT)
}

fn unhex_up_to(text: &str, max: usize) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || text.len() > 2 * max {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// The most bytes one stored grant statement holds (a `TeamGrant` is far smaller: ids, two runs, four actions, a signature).
const MAX_STATEMENT: usize = 16 * 1024;

/// ADR-0169 Amendment A: the most bytes one stored flow statement holds: the flow at its cap, and room for the rest of the statement
/// (32 bindings, the ids, a signature).
const MAX_FLOW_STATEMENT: usize = agora_protocol::flow::MAX_FLOW_BYTES + 16 * 1024;

/// ADR-0169 Amendment A (t-6269 S3d-1a): what an owner's flow statement says, for the team, read from `statement` alone (the node's
/// `flow_of`): `None` for one that does not decode, makes no team version, or whose flow is not the SHA-256 it states. The statement is
/// kept as received.
pub(crate) fn flow_from_statement(statement: &[u8]) -> Option<KeptFlow> {
    if statement.len() > MAX_FLOW_STATEMENT {
        return None;
    }
    // An ADR-0185 pinned flow keeps its complete enable record (it starts with a zero byte, never a valid statement tag); the digest and
    // version are the statement's inside it. Every other record is read exactly as before.
    let s: agora_protocol::v1::FlowStatement = if statement.first() == Some(&0) {
        match agora_protocol::flow::decode_record(statement)? {
            agora_protocol::flow::StoredFlow::Specialist(e) => e.statement?,
            agora_protocol::flow::StoredFlow::Ordinary(_) => return None,
        }
    } else {
        prost::Message::decode(statement).ok()?
    };
    let sha256: [u8; 32] = s.flow_sha256.as_slice().try_into().ok()?;
    if s.team_version == 0
        || ring::digest::digest(&ring::digest::SHA256, &s.flow).as_ref() != sha256
    {
        return None;
    }
    Some(KeptFlow {
        sha256,
        version: s.team_version,
        expires_at_ms: s.expires_at_ms,
        statement: statement.to_vec(),
    })
}

/// The word a stored board keeps for a flow's state. Only the states a kept flow can be in: a replaced flow is no longer kept.
fn state_word(state: FlowState) -> &'static str {
    match state {
        FlowState::Enabled => "enabled",
        FlowState::BudgetSpent => "budget_spent",
        FlowState::Expired => "expired",
        FlowState::Stopped | FlowState::Replaced | FlowState::Unspecified => "stopped",
    }
}

/// What the hub keeps of a shared project's flow beside the statement the team keeps: what it has done, and the person who enabled it
/// (the actor of its history, and whose devices must still vouch for it at each step).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HubFlow {
    pub(crate) run: FlowRuntime,
    pub(crate) by: String,
}

/// ADR-0169 Amendment D (t-11088 b3a): what each flow of a project has done, by the flow's hash.
pub(crate) type HubFlows = std::collections::BTreeMap<[u8; 32], HubRuns>;

/// ADR-0169 Amendment G (t-15782): a shared flow with every card it has in hand, as the board keeps it. A [`HubFlow`] is one card of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HubRuns {
    /// Only for cards still in hand. Beside the strict runtime so older readers keep that runtime.
    pub(crate) deliveries: std::collections::BTreeMap<String, Delivery>,
    pub(crate) runs: FlowRuns,
    pub(crate) by: String,
}

/// ADR-0169 I: the claim made by a give, and how to stand there again. The card's release reason stays separate from the signed flow.
/// The reason can contain an agent's own words. Never log it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Delivery {
    pub(crate) claim: u64,
    pub(crate) step: usize,
    pub(crate) text: bool,
    pub(crate) tail: bool,
    pub(crate) again: u8,
    /// Only a return of this exact claim before delivery opens the reason to a retry.
    pub(crate) reason: Option<String>,
    pub(crate) retry: bool,
    /// t-18337: the start of the flow (its version) the give was claimed under; `None` in a row of an earlier hub.
    pub(crate) start: Option<u64>,
    /// The SHA-256 of the give's reference, by which a machine names a claim it got no answer to; `None` likewise.
    pub(crate) digest: Option<[u8; 32]>,
}

impl Delivery {
    fn read(value: &Value) -> Option<Self> {
        let reason = value["reason"]
            .as_str()
            .map(|s| {
                let end = s.floor_char_boundary(agora_mesh::mcp::TASK_RELEASE_REASON_BYTES);
                &s[..end]
            })
            .filter(|s| !s.is_empty() && agora_core::text::visible(s) == *s)
            .map(str::to_owned);
        Some(Self {
            retry: reason.is_some() && value["retry"] == true,
            reason,
            claim: value["claim"].as_u64()?,
            step: value["step"].as_u64()?.try_into().ok()?,
            text: value["text"].as_bool()?,
            tail: value["tail"].as_bool()?,
            again: value["again"].as_u64()?.try_into().ok()?,
            start: value["start"].as_u64(),
            digest: value["digest"]
                .as_str()
                .and_then(unhex)
                .and_then(|d| d.try_into().ok()),
        })
    }
}

impl HubRuns {
    fn retain_held(&mut self) {
        self.deliveries
            .retain(|task, _| self.runs.held().any(|id| id == task));
    }

    /// The runtime of the oldest card in hand, or the one without a card.
    fn oldest(&self) -> HubFlow {
        HubFlow {
            run: self.runs.oldest(),
            by: self.by.clone(),
        }
    }
}

impl From<HubFlow> for HubRuns {
    fn from(flow: HubFlow) -> Self {
        Self {
            deliveries: Default::default(),
            runs: flow.run.into(),
            by: flow.by,
        }
    }
}

/// t-18379: what a leader is told when a flow's run pauses because only the log knows who holds or reported its card; the card's id follows.
const BEHIND_RUN_NOTICE: &str =
    "The flow has paused, because only the log knows who holds or reported this task. A person decides it with one press in the window (Take back, Mark done, Archive or moving it to To do, or Accept or Return to Backlog in Review), then its owner can set the flow up again:";

/// What a step of a shared project's flow did on its board ([`super::Boards::flow_step`]), to be stored.
/// ADR-0169 Amendment A (t-6269 S3d-3b): what one step of a shared flow came to.
pub(crate) enum Stepped {
    /// Made on the board, the run set: to be stored.
    Wrote(Box<FlowStepped>),
    /// A give, decided and not made: the hub gives it to a machine, and the claim the machine makes stores its run.
    Give(Box<agora_mesh::flow_drive::Give>),
    /// A check, decided and not written: the hub writes its run as sent, then sends it to the holder's machine (S3d-4b).
    Check(Box<agora_mesh::flow_drive::Check>),
}

pub(crate) struct FlowStepped {
    /// The board's own events of the card change it made.
    pub(crate) events: Vec<agora_protocol::v1::event::Body>,
    /// What the flow has done now.
    pub(crate) run: FlowRuntime,
    /// To send once stored.
    pub(crate) notices: Vec<agora_mesh::flow_drive::Notice>,
    /// For the cards' history.
    pub(crate) taken: Vec<agora_mesh::flow_drive::Taken>,
    /// ADR-0169 Amendment B: the `message` steps to the person taken, for the person who signed the statement.
    pub(crate) to_person: Vec<agora_mesh::flow_drive::PersonMessage>,
}

/// ADR-0169 Amendment A (t-6269 S3d-1a, S3d-2b): `team`'s flow as the stored board keeps it beside the team (`team.flow`), with what it
/// has done (`flow`, for that very flow only); `None` when the team keeps none. A flow with nothing known of it is stored stopped, so
/// nothing the hub cannot account for runs.
pub(crate) fn flow_json(team: &TeamState, flow: Option<&HubRuns>) -> Option<Value> {
    let kept = team.flow()?;
    let mut stored = run_json(kept.sha256, flow);
    stored["statement"] = json!(kept
        .statement
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>());
    Some(stored)
}

/// What a flow of hash `sha256` has done, as the stored board keeps it: its state word, its run and who enabled it (a flow with
/// nothing known of it, or another flow's run, is stored stopped with nothing done).
fn run_json(sha256: [u8; 32], flow: Option<&HubRuns>) -> Value {
    let flow = flow.filter(|f| f.runs.sha256() == sha256);
    let mut stored = json!({
        "state": state_word(flow.map_or(FlowState::Stopped, |f| f.runs.state())),
    });
    if let Some(f) = flow {
        let oldest = f.runs.oldest();
        if let Ok(run) = serde_json::to_value(agora_mesh::flow_store::store_runtime(&oldest)) {
            stored["run"] = run;
        }
        put_beside(&mut stored, &oldest);
        // Amendment G (t-15782): the cards in hand beside the oldest, beside the run too, and only while there is one: an older hub goes on
        // with the run it reads, and leaves the other cards with their agents.
        let others = agora_mesh::flow_store::store_others(&f.runs);
        if !others.is_empty() {
            let rows = f.runs.rows().into_iter().skip(1);
            stored["others"] = others
                .iter()
                .zip(rows)
                .map(|(card, rt)| {
                    let mut entry = json!({ "card": card });
                    put_beside(&mut entry, &rt);
                    entry
                })
                .collect();
        }
        for (task, d) in &f.deliveries {
            stored["deliveries"][task] = json!({
                "claim": d.claim, "step": d.step, "text": d.text, "tail": d.tail, "again": d.again
            });
            if let Some(reason) = &d.reason {
                stored["deliveries"][task]["reason"] = json!(reason);
                stored["deliveries"][task]["retry"] = json!(d.retry);
            }
            if let Some(start) = d.start {
                stored["deliveries"][task]["start"] = json!(start);
            }
            if let Some(digest) = d.digest {
                stored["deliveries"][task]["digest"] = json!(hex(&digest));
            }
        }
        stored["by"] = json!(f.by);
    }
    stored
}

/// Puts beside the run of `rt` in `entry` why it stands refused (Amendment E decision 6) and what it knows of its report (Amendment F):
/// never in the run, since an older hub refuses a run with a field it does not know, and reads nothing here that it does not look for.
fn put_beside(entry: &mut Value, rt: &FlowRuntime) {
    let paused = rt.run.as_ref().and_then(|r| r.paused);
    if let Some(why) = rt
        .refused_why
        .filter(|_| paused == Some(agora_core::flow_run::Pause::Refused))
    {
        entry["refused_why"] = json!(why.word());
    }
    if let Some(said) = rt.said_of_report() {
        entry["report"] = json!(said);
    }
}

/// What [`put_beside`] put in `entry`, back on the run of `rt`.
fn read_beside(entry: &Value, rt: &mut FlowRuntime) {
    let word = |key| entry.get(key).and_then(Value::as_str);
    if rt.run.as_ref().and_then(|r| r.paused) == Some(agora_core::flow_run::Pause::Refused) {
        rt.refused_why = word("refused_why").and_then(agora_mesh::flow_drive::CheckRefusal::of);
    }
    if let Some(said) = word("report") {
        rt.read_of_report(said);
    }
}

/// ADR-0169 Amendment D (t-11088 b3a): what the other flows in force (beside the one enabled last, [`flow_json`]) have done, as
/// `team.flow_runs`: one entry per flow, named by its hash, in the order enabled. `None` with one flow or none. An older hub ignores it.
pub(crate) fn flow_runs_json(team: &TeamState, runs: &HubFlows) -> Option<Value> {
    let flows = team.flows();
    let others = flows.get(..flows.len().checked_sub(1)?)?;
    if others.is_empty() {
        return None;
    }
    Some(Value::Array(
        others
            .iter()
            .map(|kept| {
                let mut stored = run_json(kept.sha256, runs.get(&kept.sha256));
                stored["sha256"] = json!(hex(&kept.sha256));
                stored
            })
            .collect(),
    ))
}

/// ADR-0169 Amendment A (t-6269 S3d-1a, S3d-2b): what a stored board keeps of `team`'s flow (`team` as [`team_of`] read it): `None`
/// when the team keeps no flow. A state word the hub does not know is a stop; a run it cannot read stops the flow afresh (logged).
#[cfg(test)]
pub(crate) fn flow_of(stored: &Value, team: &TeamState) -> Option<HubRuns> {
    let sha256 = team.flow()?.sha256;
    let flow = stored.get("team")?.get("flow")?;
    Some(run_of(flow, sha256))
}

/// ADR-0169 Amendment D (t-11088 b3a): what each flow in force of `team` has done, by hash, as a stored board keeps it: the one enabled
/// last from `team.flow`, each other from its own entry in `team.flow_runs`, keeping any [`agora_core::flow_run::Phase::CheckSent`]
/// intact so board load can settle it against the restored cards (t-18437).
pub(crate) fn flows_of_keeping_check(stored: &Value, team: &TeamState) -> HubFlows {
    let mut runs = HubFlows::new();
    if let Some(last) = team.flow().and_then(|f| {
        Some(run_of_with(
            stored.get("team")?.get("flow")?,
            f.sha256,
            false,
        ))
    }) {
        runs.insert(last.runs.sha256(), last);
    }
    let entries = stored
        .get("team")
        .and_then(|t| t.get("flow_runs"))
        .and_then(Value::as_array);
    let flows = team.flows();
    for kept in flows.iter().take(flows.len().saturating_sub(1)) {
        let named = hex(&kept.sha256);
        if let Some(entry) = entries
            .into_iter()
            .flatten()
            .find(|e| e.get("sha256").and_then(Value::as_str) == Some(named.as_str()))
        {
            runs.insert(kept.sha256, run_of_with(entry, kept.sha256, false));
        }
    }
    runs
}

/// What one stored flow entry says the flow of hash `sha256` has done. A state word the hub does not know is a stop; a run it cannot
/// read stops the flow afresh (logged).
#[cfg(test)]
fn run_of(flow: &Value, sha256: [u8; 32]) -> HubRuns {
    run_of_with(flow, sha256, true)
}

fn run_of_with(flow: &Value, sha256: [u8; 32], lose_check: bool) -> HubRuns {
    let state = match flow.get("state").and_then(Value::as_str) {
        Some("enabled") => FlowState::Enabled,
        Some("budget_spent") => FlowState::BudgetSpent,
        Some("expired") => FlowState::Expired,
        _ => FlowState::Stopped,
    };
    let by = flow
        .get("by")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let fresh = |state| FlowRuntime {
        state,
        ..FlowRuntime::enabled(sha256)
    };
    let run = match flow.get("run") {
        // Stored before its runner (S3d-1a): nothing done yet.
        None => fresh(state),
        Some(run) => serde_json::from_value(run.clone())
            .ok()
            .and_then(|s| {
                if lose_check {
                    agora_mesh::flow_store::restore_runtime(sha256, state, s)
                } else {
                    agora_mesh::flow_store::restore_runtime_keeping_check(sha256, state, s)
                }
            })
            .unwrap_or_else(|| {
                crate::log_line!("board.load: a flow's run could not be read; the flow is stopped");
                fresh(FlowState::Stopped)
            }),
    };
    let others = match flow.get("others") {
        None => Some(Vec::new()),
        Some(others) => others.as_array().and_then(|others| {
            others
                .iter()
                .map(|o| serde_json::from_value(o.get("card")?.clone()).ok())
                .collect()
        }),
    };
    let beside = flow.get("others").and_then(Value::as_array);
    let mut beside = std::iter::once(flow).chain(beside.into_iter().flatten());
    let runs = others
        .and_then(|others| {
            if lose_check {
                agora_mesh::flow_store::restore_others(run, others)
            } else {
                agora_mesh::flow_store::restore_others_keeping_check(run, others)
            }
        })
        .map(|mut runs| {
            runs.each_run(|rt| {
                if let Some(entry) = beside.next() {
                    read_beside(entry, rt);
                }
            });
            runs
        })
        .unwrap_or_else(|| {
            crate::log_line!("board.load: a flow's cards could not be read; the flow is stopped");
            fresh(FlowState::Stopped).into()
        });
    let deliveries = runs
        .held()
        .filter_map(|task| {
            let d = Delivery::read(flow.get("deliveries")?.get(task)?)?;
            Some((task.clone(), d))
        })
        .collect();
    HubRuns {
        runs,
        by,
        deliveries,
    }
}

/// The owner's signed grant as the protocol carries it, read from the statement the team keeps (`None` if it does not decode).
pub(crate) fn wire_grant(grant: &LeaderGrant) -> Option<agora_protocol::v1::TeamGrant> {
    prost::Message::decode(grant.statement.as_slice()).ok()
}

/// ADR-0155 slice 2 (t-2128 S7a): what a signed `TeamGrant` says, for the team, read from `statement` alone (the node's `grant_of`):
/// `None` for one the hub does not take (an unknown action, a run or first run not of 16 bytes, no leader, an id the hub would not
/// keep). The statement is kept as received.
pub(crate) fn grant_from_statement(statement: &[u8]) -> Option<LeaderGrant> {
    if statement.len() > MAX_STATEMENT {
        return None;
    }
    let g: agora_protocol::v1::TeamGrant = prost::Message::decode(statement).ok()?;
    let leader = g.leader.as_ref()?;
    if leader.node_id.is_empty() || !crate::projection::plain_agent_id(&leader.agent_id) {
        return None;
    }
    let actions = g
        .actions
        .iter()
        .map(|a| GrantAction::parse(a))
        .collect::<Option<std::collections::BTreeSet<_>>>()?;
    Some(LeaderGrant {
        leader: AgentIdentity {
            node: NodeId::new(leader.node_id.as_str()),
            agent: AgentId::new(leader.agent_id.as_str()),
            first_run: RunId::new(leader.first_run_id.as_slice().try_into().ok()?),
        },
        bound_run: RunId::new(g.bound_run_id.as_slice().try_into().ok()?),
        version: g.team_version,
        actions,
        include_skip_permissions: g.include_skip_permissions,
        expires_at_ms: g.expires_at_ms,
        statement: statement.to_vec(),
    })
}

fn run(text: &str) -> Option<RunId> {
    if text.len() != 32 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(RunId::new(bytes))
}

/// `team` as the stored board keeps it, or `None` for a team at version 0. `granted_by`: the person who set its grant in force
/// (t-3205 S11b), kept beside the grant with its version.
pub(crate) fn team_json(team: &TeamState, granted_by: Option<&str>) -> Option<Value> {
    (team.version() > 0).then(|| {
        let mut stored = json!({
            "version": team.version(),
            "members": team
                .members()
                .map(|(identity, member)| json!({
                    "node": identity.node.as_str(),
                    "agent": identity.agent.as_str(),
                    "first_run": hex(identity.first_run.as_bytes()),
                    "role": member.role.as_str(),
                    "binding": member.binding.map(|r| hex(r.as_bytes())),
                }))
                .collect::<Vec<_>>(),
        });
        if let Some(grant) = team.grant() {
            stored["grant"] = json!(grant
                .statement
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>());
            if let Some(user) = granted_by {
                stored["grant_by"] = json!({"version": grant.version, "user": user});
            }
        }
        // ADR-0169 Amendment D (t-11088): the other flows in force, beside the one enabled last (`flow`, which the board writes with what
        // it has done), as the owner's statements in the order enabled. An older hub ignores them and keeps the one enabled last.
        let flows = team.flows();
        if flows.len() > 1 {
            stored["flows"] = json!(flows[..flows.len() - 1]
                .iter()
                .map(|f| f
                    .statement
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>())
                .collect::<Vec<_>>());
        }
        if team.definitions().next().is_some() {
            // The enclosing board owns the project key, including after alias merges.
            let wire = agora_mesh::specialists::catalogue("", team);
            stored["specialists"] = json!(prost::Message::encode_to_vec(&wire)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>());
        }
        stored
    })
}

/// The team a stored board holds (`team`), with its grant when that is whole and still holds in it, or `None` when it holds no team
/// or a damaged one.
pub(crate) fn team_of(stored: &Value) -> Option<TeamState> {
    let team = stored.get("team")?;
    let version = team["version"].as_u64().filter(|v| *v > 0)?;
    let rows = team["members"].as_array()?;
    if rows.len() > MAX_MEMBERS {
        return None;
    }
    let members = rows
        .iter()
        .map(|row| {
            // The rule every agent id the hub keeps follows (no control character either).
            let id = |key: &str| {
                row[key]
                    .as_str()
                    .filter(|s| crate::projection::plain_agent_id(s))
            };
            let binding = match &row["binding"] {
                Value::Null => None,
                v => Some(run(v.as_str()?)?),
            };
            Some((
                AgentIdentity {
                    node: NodeId::new(id("node")?),
                    agent: AgentId::new(id("agent")?),
                    first_run: run(row["first_run"].as_str()?)?,
                },
                TeamMember {
                    role: Role::parse(row["role"].as_str()?)?,
                    binding,
                },
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    // What a writer could not have written (two leaders, one identity twice) is refused here too.
    let bare = TeamState::restore(version, members.clone()).ok()?;
    let grant = team
        .get("grant")
        .and_then(Value::as_str)
        .and_then(unhex)
        .and_then(|bytes| grant_from_statement(&bytes));
    // A grant that does not hold in this team (another leader, run or a later version) is left out, the team kept.
    let team_now = match grant {
        Some(grant) => TeamState::restore_with_grant(version, members, Some(grant)).unwrap_or(bare),
        None => bare,
    };
    let team_now = if let Some(value) = team.get("specialists") {
        let bytes = unhex_up_to(value.as_str()?, agora_mesh::specialists::MAX_BYTES)?;
        let wire: agora_protocol::v1::SpecialistCatalogue =
            prost::Message::decode(bytes.as_slice()).ok()?;
        if prost::Message::encode_to_vec(&wire) != bytes {
            return None;
        }
        agora_mesh::specialists::restore("", team_now, wire)?
    } else {
        team_now
    };
    // ADR-0169 Amendment A: the flow, from its statement alone; one made at a later version than the team's is left out, the team kept.
    let flow = team
        .get("flow")
        .and_then(|f| f.get("statement"))
        .and_then(Value::as_str)
        .and_then(|text| unhex_up_to(text, MAX_FLOW_STATEMENT))
        .and_then(|bytes| flow_from_statement(&bytes));
    let Some(flow) = flow else {
        return Some(team_now);
    };
    // ADR-0169 Amendment D (t-11088): the other flows in force, each from its statement alone, kept only beside the one enabled last and
    // only all together as a set the team can hold; a damaged set is left out, the one enabled last kept.
    let others = team
        .get("flows")
        .and_then(Value::as_array)
        .filter(|all| all.len() < agora_core::team::MAX_FLOWS)
        .and_then(|all| {
            all.iter()
                .map(|text| {
                    unhex_up_to(text.as_str()?, MAX_FLOW_STATEMENT)
                        .and_then(|bytes| flow_from_statement(&bytes))
                })
                .collect::<Option<Vec<_>>>()
        })
        .filter(|others| others.iter().all(|o| o.version < flow.version));
    if let Some(mut set) = others {
        set.push(flow.clone());
        if let Ok(with) = team_now.clone().with_flows(set) {
            return Some(with);
        }
    }
    if team.get("flows").is_some() {
        // Operational log, not UI text: the person would otherwise see flows vanish after a restart without a word (agent-249).
        crate::log_line!("board.load: a team's other flows could not be read back; the flow enabled last is kept");
    }
    Some(team_now.clone().with_flow(Some(flow)).unwrap_or(team_now))
}

/// t-3205 S11b: the person a stored board says set `team`'s grant in force (`team` as [`team_of`] read it from `stored`): only for
/// that very grant (its version), a plain person id; `None` otherwise.
pub(crate) fn granted_by_of(stored: &Value, team: &TeamState) -> Option<String> {
    let grant = team.grant()?;
    let by = stored.get("team")?.get("grant_by")?;
    if by["version"].as_u64() != Some(grant.version) {
        return None;
    }
    by["user"]
        .as_str()
        .filter(|user| plain_person(user))
        .map(str::to_owned)
}

/// A person id the hub keeps as who set a grant: not empty, bounded, no control character.
fn plain_person(user: &str) -> bool {
    !user.is_empty() && user.len() <= 256 && !user.chars().any(char::is_control)
}

/// ADR-0115: of several stored boards of one project, the team at the highest version (a damaged one is left out), and the versions
/// of the teams left out beside it, so the merge can say which roles were dropped. At the same version the first in `boards`'
/// order wins (the board's own record first, then the other spellings' in sorted order, as `restore_board` reads them), and the
/// tie is among the dropped versions the merge logs.
pub(crate) fn merged_team(boards: &[Value]) -> (Option<Value>, Vec<u64>) {
    let mut teams: Vec<(u64, Value)> = boards
        .iter()
        .filter_map(|b| team_of(b).map(|team| (team.version(), b["team"].clone())))
        .collect();
    // A stable sort: at one version the order of `boards` decides.
    teams.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
    let mut teams = teams.into_iter();
    let kept = teams.next().map(|(_, team)| team);
    (kept, teams.map(|(version, _)| version).collect())
}

fn wire_identity(identity: &AgentIdentity) -> agora_protocol::v1::TeamAgentIdentity {
    agora_protocol::v1::TeamAgentIdentity {
        node_id: identity.node.as_str().to_string(),
        agent_id: identity.agent.as_str().to_string(),
        first_run_id: identity.first_run.as_bytes().to_vec(),
    }
}

fn wire_role(role: Role) -> agora_protocol::v1::TeamRole {
    use agora_protocol::v1::TeamRole as W;
    match role {
        Role::Leader => W::Leader,
        Role::Developer => W::Developer,
        Role::Reviewer => W::Reviewer,
        Role::Communications => W::Communications,
        Role::BoardKeeper => W::BoardKeeper,
    }
}

fn wire_member(identity: &AgentIdentity, member: &TeamMember) -> agora_protocol::v1::TeamMember {
    agora_protocol::v1::TeamMember {
        agent: Some(wire_identity(identity)),
        role: wire_role(member.role) as i32,
        bound_run_id: member
            .binding
            .map(|r| r.as_bytes().to_vec())
            .unwrap_or_default(),
    }
}

/// ADR-0155 (t-2931 slice 3b): a shared board's team as the protocol carries it (`CommandOk.team`, `Snapshot.team`): no writer.
pub(crate) fn project_team(project: &str, team: &TeamState) -> agora_protocol::v1::ProjectTeam {
    agora_protocol::v1::ProjectTeam {
        // ADR-0155 slice 2 (t-2128 S7a): the grant in force (the owner's alone: `Scope`, the snapshot's `owner`).
        grant: team.grant().and_then(wire_grant).map(Box::new),
        // ADR-0174: the machines refusing this team are the view's (`TeamStatementRefused`), not the board's.
        refused_by: Vec::new(),
        project_id: project.to_string(),
        local_board_node_id: String::new(),
        team_version: team.version(),
        members: team.members().map(|(i, m)| wire_member(i, m)).collect(),
    }
}

/// ADR-0155 (t-2931 slice 3b): the hub's statement of a change to a shared board's team: the delta from `before` to `after` at
/// `after`'s version (members new or changed, identities gone), no writer. ADR-0155 slice 2 (t-2128 S7a): with the grant issued or
/// renewed at this version (`grant`), or `grant_ended` when the grant in force before is gone with none in its place (Remove, a leader
/// change or unbind, an expiry); a renewal states only its new grant.
pub(crate) fn delta(
    project: &str,
    before: &TeamState,
    after: &TeamState,
) -> agora_protocol::v1::TeamChanged {
    agora_protocol::v1::TeamChanged {
        project_id: project.to_string(),
        local_board_node_id: String::new(),
        team_version: after.version(),
        upserted: after
            .members()
            .filter(|(i, m)| before.member(i) != Some(*m))
            .map(|(i, m)| wire_member(i, m))
            .collect(),
        removed: before
            .members()
            .filter(|(i, _)| after.member(i).is_none())
            .map(|(i, _)| wire_identity(i))
            .collect(),
        grant: after
            .grant()
            .filter(|g| before.grant() != Some(*g))
            .and_then(wire_grant)
            .map(Box::new),
        grant_ended: before.grant().is_some() && after.grant().is_none(),
        ..Default::default()
    }
}

impl super::Boards {
    /// ADR-0155 (t-2931 slice 3b): `change` on `project`'s team on this board, put in place when it spends a version; the team before
    /// and after it, and what it changed (the identities to tell, t-3156). The caller stores the board, and puts its checkpoint back if
    /// that fails.
    pub(crate) fn change_team<E>(
        &self,
        project: &str,
        change: impl FnOnce(&mut TeamState) -> Result<agora_core::team::TeamApplied, E>,
    ) -> Result<(TeamState, TeamState, agora_core::team::TeamApplied), E> {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = boards.entry(project.to_owned()).or_insert_with(|| {
            agora_mesh::broker::Mesh::new(agora_mesh::broker::Limits::default())
        });
        let before = mesh.team(project);
        let mut after = before.clone();
        let applied = change(&mut after)?;
        mesh.install_team(project, after.clone());
        Ok((before, after, applied))
    }

    /// t-3205 S11b: who set `project`'s grant at `version` (`None`: nobody known; an old entry for another version is dropped).
    pub(crate) fn set_granted_by(&self, project: &str, granted: Option<(u64, String)>) {
        let mut by = self.granted_by.lock().unwrap_or_else(|e| e.into_inner());
        match granted.filter(|(_, user)| plain_person(user)) {
            Some(granted) => {
                by.insert(project.to_owned(), granted);
            }
            None => {
                by.remove(project);
            }
        }
    }

    /// t-3205 S11b: the person who set `team`'s grant in force on `project`'s board, for that grant's version only. Takes only the
    /// `granted_by` lock, so a caller may hold `by_project`.
    pub(crate) fn granted_by_locked(&self, project: &str, team: &TeamState) -> Option<String> {
        let version = team.grant()?.version;
        self.granted_by
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .filter(|(at, _)| *at == version)
            .map(|(_, user)| user.clone())
    }

    /// t-3205 S11b: the person who set `project`'s grant in force now, with that grant's version.
    pub(crate) fn granted_by(&self, project: &str) -> Option<(u64, String)> {
        let team = self.team(project);
        let user = self.granted_by_locked(project, &team)?;
        Some((team.grant()?.version, user))
    }

    /// t-15681: the waits of `project`'s flow `sha256` start `parted_ms` later, as the machine slept that long.
    pub(crate) fn flow_slept(&self, project: &str, sha256: &[u8; 32], parted_ms: i64) {
        let Some(runs) = self.runs_by(project, sha256) else {
            return;
        };
        for before in runs.runs.rows() {
            let after = {
                let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
                boards
                    .get(project)
                    .and_then(|mesh| before.slept(parted_ms, mesh, project))
            };
            if let Some(run) = after {
                self.step_flow(project, &before, &run);
            }
        }
    }

    /// The projects of the loaded boards that keep a flow.
    pub(crate) fn flow_projects(&self) -> Vec<String> {
        let flows = self.flows.lock().unwrap_or_else(|e| e.into_inner());
        flows.keys().cloned().collect()
    }

    /// t-15681: `run`, enabled again by the owner, gives its card again when it lies open on `project`'s board with no reason.
    pub(crate) fn give_again(
        &self,
        project: &str,
        flow: &agora_core::flow::Flow,
        run: &mut FlowRuntime,
    ) {
        let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mesh) = boards.get(project) {
            run.give_again(flow, mesh, project);
        }
    }

    /// Whether the owner's fresh pins let the run of `project`'s flow go on ([`FlowRuntime::confirmed_by`], t-15713).
    pub(crate) fn run_confirmed(
        &self,
        project: &str,
        run: &FlowRuntime,
        old: &agora_protocol::v1::FlowStatement,
        new: &agora_protocol::v1::FlowStatement,
    ) -> bool {
        let team = self.team(project);
        let reach = agora_mesh::flow_drive::Reach::Anywhere;
        let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        boards
            .get(project)
            .is_some_and(|mesh| run.confirmed_by(old, new, &team, reach, mesh, project))
    }

    /// ADR-0169 Amendment A (t-6269 S3d-2b): what one of `project`'s flows has done and who enabled it, kept under its own hash
    /// (ADR-0169 Amendment D: the project's other flows keep theirs); `None` forgets every flow of the project.
    #[cfg(test)]
    pub(crate) fn set_flow(&self, project: &str, flow: Option<HubFlow>) {
        match flow {
            Some(flow) => self.set_runs(project, flow.into()),
            None => {
                let mut flows = self.flows.lock().unwrap_or_else(|e| e.into_inner());
                flows.remove(project);
            }
        }
    }

    /// Sets what one of `project`'s flows has done, with every card it has in hand: a flow enabled, stopped, or put right at its load. A step
    /// of one card is [`Self::step_flow`]'s.
    pub(crate) fn set_runs(&self, project: &str, mut flow: HubRuns) {
        flow.retain_held();
        let mut flows = self.flows.lock().unwrap_or_else(|e| e.into_inner());
        flows
            .entry(project.to_owned())
            .or_default()
            .insert(flow.runs.sha256(), flow);
    }

    /// Takes the step from `before` to `after` of one card of one of `project`'s flows ([`FlowRuns::step`]); `false`, with nothing changed,
    /// when that card's run is `before` no longer. Takes only the `flows` lock, so a caller may hold `by_project`.
    pub(crate) fn step_flow(
        &self,
        project: &str,
        before: &FlowRuntime,
        after: &FlowRuntime,
    ) -> bool {
        self.step_with_delivery(project, before, after, |_| {})
    }

    /// A report, handoff or ordinary release confirms that the holder acted on the card.
    pub(crate) fn forget_delivery_reason(&self, project: &str, task: &str) {
        let mut flows = self.flows.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(runs) = flows.get_mut(project) {
            for run in runs.values_mut() {
                if let Some(d) = run.deliveries.get_mut(task) {
                    d.reason = None;
                    d.retry = false;
                }
            }
        }
    }

    /// The delivery record and the step succeed or fail together under the same lock.
    pub(crate) fn step_with_delivery(
        &self,
        project: &str,
        before: &FlowRuntime,
        after: &FlowRuntime,
        update: impl FnOnce(&mut HubRuns),
    ) -> bool {
        let mut flows = self.flows.lock().unwrap_or_else(|e| e.into_inner());
        let kept = flows
            .get_mut(project)
            .and_then(|runs| runs.get_mut(&before.sha256));
        let Some(kept) = kept else {
            return false;
        };
        match kept.runs.step(before, after) {
            Ok(next) => {
                kept.runs = next;
                update(kept);
                if before.task != after.task || before.review_task != after.review_task {
                    kept.retain_held();
                }
                true
            }
            Err(why) => {
                crate::log_line!(
                    "flow: {project}: a step of a run that moved on is dropped ({why:?})"
                );
                false
            }
        }
    }

    /// ADR-0169 Amendment D (t-11088 b3a): what each of `project`'s flows has done, all at once, as a stored board's load reads them.
    pub(crate) fn set_flows(
        &self,
        project: &str,
        runs: impl IntoIterator<Item = ([u8; 32], impl Into<HubRuns>)>,
    ) {
        let runs: HubFlows = runs.into_iter().map(|(sha, f)| (sha, f.into())).collect();
        let mut flows = self.flows.lock().unwrap_or_else(|e| e.into_inner());
        if runs.is_empty() {
            flows.remove(project);
        } else {
            flows.insert(project.to_owned(), runs);
        }
    }

    /// ADR-0169 Amendment D (t-11088 b3a): forgets what `project`'s flows that are not in `keep` have done (a flow the owner replaced),
    /// so the runner never steps a flow that is no longer in force.
    pub(crate) fn retain_flows(&self, project: &str, keep: &[[u8; 32]]) {
        let mut flows = self.flows.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(runs) = flows.get_mut(project) {
            runs.retain(|sha, _| keep.contains(sha));
            if runs.is_empty() {
                flows.remove(project);
            }
        }
    }

    /// ADR-0169 Amendment D (t-11088 b3a): what each of `project`'s flows has done, by hash (any flow, in force or not: the caller
    /// keeps those of its team). Takes only the `flows` lock, so a caller may hold `by_project`.
    pub(crate) fn flows_locked(&self, project: &str) -> HubFlows {
        self.flows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .cloned()
            .unwrap_or_default()
    }

    /// What the flow of hash `sha256` on `project` has done (`None`: nothing known of it). Takes only the `flows` lock.
    fn runs_locked(&self, project: &str, sha256: &[u8; 32]) -> Option<HubRuns> {
        self.flows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)?
            .get(sha256)
            .cloned()
    }

    /// What `project`'s flow has done, for `team`'s flow enabled last only (`None`: the team keeps no flow, or nothing is known of it).
    /// Takes only the `flows` lock, so a caller may hold `by_project`.
    pub(crate) fn flow_locked(&self, project: &str, team: &TeamState) -> Option<HubRuns> {
        self.runs_locked(project, &team.flow()?.sha256)
    }

    /// `kept` with what it has done on `project` (a kept flow with nothing known of it is stopped, and enabled by no one).
    fn with_runs(&self, project: &str, kept: &KeptFlow) -> (KeptFlow, HubRuns) {
        let flow = self
            .runs_locked(project, &kept.sha256)
            .unwrap_or_else(|| HubRuns {
                deliveries: Default::default(),
                runs: FlowRuns::from(FlowRuntime {
                    state: FlowState::Stopped,
                    ..FlowRuntime::enabled(kept.sha256)
                }),
                by: String::new(),
            });
        (kept.clone(), flow)
    }

    /// ADR-0169 Amendment A (t-6269 S3d-1a): the flow `project`'s team enabled last and what it has done (a kept flow with nothing known
    /// of it is stopped, and enabled by no one).
    pub(crate) fn flow(&self, project: &str) -> Option<(KeptFlow, HubFlow)> {
        let team = self.team(project);
        let (kept, flow) = self.with_runs(project, team.flow()?);
        Some((kept, flow.oldest()))
    }

    /// ADR-0169 Amendment D (t-11088 b3a): the flow of hash `sha256` that `project`'s team keeps in force, and what it has done: the
    /// runtime of its oldest card.
    pub(crate) fn flow_by(&self, project: &str, sha256: &[u8; 32]) -> Option<(KeptFlow, HubFlow)> {
        let team = self.team(project);
        let (kept, flow) = self.with_runs(project, team.flow_of(sha256)?);
        Some((kept, flow.oldest()))
    }

    /// The flow of hash `sha256` that `project`'s team keeps in force, with every card it has in hand.
    pub(crate) fn runs_by(&self, project: &str, sha256: &[u8; 32]) -> Option<HubRuns> {
        let team = self.team(project);
        Some(self.with_runs(project, team.flow_of(sha256)?).1)
    }

    /// [`Self::flow_by`] for one lane of that flow ([`FlowRuns::lane_named`]): the run of the task `card`, or the flow with no card, from
    /// which its next take is decided.
    pub(crate) fn flow_lane(
        &self,
        project: &str,
        sha256: &[u8; 32],
        card: Option<&str>,
    ) -> Option<(KeptFlow, HubFlow)> {
        let team = self.team(project);
        let (kept, flow) = self.with_runs(project, team.flow_of(sha256)?);
        let run = flow.runs.lane_named(card)?;
        Some((kept, HubFlow { run, by: flow.by }))
    }

    /// The run of `project`'s flow that `before` was read from, as it is now, while it has not moved ([`FlowRuns::stands`]).
    pub(crate) fn flow_stands(
        &self,
        project: &str,
        before: &FlowRuntime,
    ) -> Option<(KeptFlow, HubFlow)> {
        let team = self.team(project);
        let (kept, flow) = self.with_runs(project, team.flow_of(&before.sha256)?);
        let run = flow.runs.stands(before)?;
        Some((kept, HubFlow { run, by: flow.by }))
    }

    /// Amendment G: whose hands are free for a step of `project`'s flow `sha256`, read as `flow` ([`agora_mesh::flow_drive::Hands::of`]).
    pub(crate) fn flow_hands(
        &self,
        project: &str,
        sha256: &[u8; 32],
        flow: &agora_core::flow::Flow,
        on_the_way: Vec<(String, String)>,
        free: std::collections::BTreeSet<String>,
    ) -> agora_mesh::flow_drive::Hands {
        let all = self.runs_of(project);
        let boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let this = all.iter().find(|(kept, _)| &kept.sha256 == sha256);
        let (Some((_, this)), Some(mesh)) = (this, boards.get(project)) else {
            return Default::default();
        };
        agora_mesh::flow_drive::Hands::of(
            mesh,
            project,
            (&this.runs, flow),
            all.iter().map(|(_, flow)| &flow.runs),
            on_the_way,
            free,
        )
    }

    /// ADR-0169 Amendment D (t-11088 b3a): every flow `project`'s team keeps in force, in the order enabled, each with what it has done: a
    /// row for each card it has in hand, one without a card when it has none.
    pub(crate) fn flows(&self, project: &str) -> Vec<(KeptFlow, HubFlow)> {
        self.runs_of(project)
            .into_iter()
            .flat_map(|(kept, flow)| {
                let HubRuns { runs, by, .. } = flow;
                runs.rows().into_iter().map(move |run| {
                    let by = by.clone();
                    (kept.clone(), HubFlow { run, by })
                })
            })
            .collect()
    }

    /// [`Self::flows`], one row for each flow with all its cards.
    pub(crate) fn runs_of(&self, project: &str) -> Vec<(KeptFlow, HubRuns)> {
        let team = self.team(project);
        team.flows()
            .iter()
            .map(|kept| self.with_runs(project, kept))
            .collect()
    }

    /// ADR-0176: each shared flow in force (enabled, or paused with its budget spent, whose checks still leave the hour) and its use
    /// at `now_ms`, by project, for the hub's runner to tell.
    pub(crate) fn flow_uses(
        &self,
        now_ms: u64,
    ) -> Vec<(String, [u8; 32], agora_protocol::v1::FlowUse)> {
        self.flows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .flat_map(|(p, runs)| runs.values().map(move |f| (p, f)))
            .filter(|(_, f)| matches!(f.runs.state(), FlowState::Enabled | FlowState::BudgetSpent))
            .map(|(p, f)| {
                let used = agora_mesh::flow_drive::wire_use(f.runs.used(), now_ms);
                (p.clone(), f.runs.sha256(), used)
            })
            .collect()
    }

    pub(crate) fn flow_review_left(&self, project: &str, review: &str, task: &str) -> bool {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .is_some_and(|mesh| mesh.flow_review_left(project, review, task))
    }

    /// ADR-0169 Amendment A: each card `project`'s shared flow holds (the task in hand and the review task it made for it) with what it
    /// shows of the run, as a machine's board says it of its own (`LocalTaskBoardRow.flow_run`). Empty when the board keeps no flow, the
    /// run holds no task, or what was run is not the kept statement's flow.
    pub(crate) fn flow_runs_now(
        &self,
        project: &str,
    ) -> std::collections::BTreeMap<String, agora_protocol::v1::TaskFlowRun> {
        let mut runs = std::collections::BTreeMap::new();
        // ADR-0169 Amendment D: each flow in force holds its own cards (a card is in one run only).
        for (kept, flow) in self.flows(project) {
            let rt = &flow.run;
            let (Some(task), true) = (rt.task.as_ref(), rt.sha256 == kept.sha256) else {
                continue;
            };
            // A pinned flow's record (ADR-0185, a zero byte first) holds the statement inside its enable: read it as every other reader
            // does.
            let Some((statement, _)) =
                agora_protocol::flow::record_parts(kept.statement.as_slice())
            else {
                continue;
            };
            let view = rt.card_on_board(&statement, |r, t| self.flow_review_left(project, r, t));
            if let Some(review) = &rt.review_task {
                runs.insert(review.clone(), view.clone());
            }
            runs.insert(task.clone(), view);
        }
        runs
    }

    /// ADR-0169 Amendment D (t-11088 b3a): the cards the runs of `project`'s flows hold (the tasks in hand and the review tasks made for
    /// them), which every flow's `take` passes over: one task, one run.
    pub(crate) fn held_by_flows(&self, project: &str) -> Vec<String> {
        self.runs_of(project)
            .iter()
            .flat_map(|(_, flow)| flow.runs.held().cloned())
            .collect()
    }

    /// t-6269 S3d-2b: the flows that are enabled, each by its project and hash (ADR-0169 Amendment D: several a project, in the order
    /// enabled), for the runner to look at. Only a flow its team keeps in force.
    pub(crate) fn enabled_flows(&self) -> Vec<(String, [u8; 32])> {
        let projects: Vec<String> = self
            .flows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, runs)| runs.values().any(|f| f.runs.state() == FlowState::Enabled))
            .map(|(p, _)| p.clone())
            .collect();
        projects
            .into_iter()
            .flat_map(|project| {
                self.runs_of(&project)
                    .into_iter()
                    .filter(|(_, f)| f.runs.state() == FlowState::Enabled)
                    .map(move |(kept, _)| (project.clone(), kept.sha256))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// t-6269 S3d-2b: one step of `project`'s flow on its shared board, from `before` (what it has done, as read under the hub's lock),
    /// as [`agora_mesh::flow_drive::decide`] says: the card change it makes applied to the board, and what the flow has done set, both
    /// not stored yet (the caller stores the board, or puts its checkpoint back). A give or a check is returned undone, for the hub to
    /// send to a machine (S3d-3b, S3d-4b); a card change the board refuses pauses the run (refused), and one it cannot make now waits.
    /// `None` when the flow waits.
    pub(crate) fn flow_step(
        &self,
        view: &crate::projection::View,
        project: &str,
        step: &agora_mesh::flow_drive::StepIn<'_>,
        before: &HubFlow,
        log: &mut Vec<String>,
    ) -> Option<Stepped> {
        use agora_mesh::flow_drive::{decide, Decision};
        use agora_protocol::ErrorCode;
        let name = step.statement.name.as_str();
        // The run in hand paused for the owner, refused: `None` when there is none, or it waits already.
        let refused = |rt: &FlowRuntime| {
            let mut paused = rt.clone();
            let run = paused.run.as_mut().filter(|r| r.paused.is_none())?;
            run.paused = Some(agora_core::flow_run::Pause::Refused);
            Some(paused)
        };
        let waits = |code: ErrorCode| {
            matches!(
                code,
                ErrorCode::BoardUnavailable | ErrorCode::BoardFull | ErrorCode::FlowNotEnabled
            )
        };
        let mut g = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        let mesh = g.get_mut(project)?;
        // Before the board changes: a run that is `before` no longer takes no step.
        if !self.step_flow(project, &before.run, &before.run) {
            return None;
        }
        // t-18379: the card in hand, or its review card, is held behind (a board taken over from an older copy): the run pauses once,
        // refused, before anything else is marked, waited on or given, and the leader is told which card; the owner enabling the flow again
        // after a person decided it goes on.
        let held_card = [
            before.run.task.as_deref(),
            before.run.review_task.as_deref(),
        ]
        .into_iter()
        .flatten()
        .find(|t| mesh.is_behind(t))
        .map(str::to_owned);
        if let Some(task) = held_card {
            let run = refused(&before.run)?;
            let notices = agora_mesh::flow_drive::recipients(
                step.team,
                step.statement,
                &agora_core::flow::MessageTo::Leader,
                step.reach,
            )
            .into_iter()
            .map(|leader| agora_mesh::flow_drive::Notice {
                to: leader.agent,
                node: leader.node,
                flow: name.to_owned(),
                task: Some(task.clone()),
                text: format!("{BEHIND_RUN_NOTICE} {task}."),
            })
            .collect();
            log.push(format!(
                "flow: {project} {name}: task {task} is held behind the log: paused"
            ));
            let events = mesh.take_events();
            drop(g);
            if !self.step_flow(project, &before.run, &run) {
                return None;
            }
            return Some(Stepped::Wrote(Box::new(FlowStepped {
                events,
                run,
                notices,
                taken: Vec::new(),
                to_person: Vec::new(),
            })));
        }
        // t-17137: a review given before the update that marks them gets its mark first, in a step of its own.
        let review = before
            .run
            .review_task
            .as_deref()
            .map(agora_core::TaskId::new);
        if let Some(review) = review.filter(|id| mesh.flow_review_unmarked(id)) {
            mesh.flow_marks_review(&review);
            return Some(Stepped::Wrote(Box::new(FlowStepped {
                events: mesh.take_events(),
                run: before.run.clone(),
                notices: Vec::new(),
                taken: Vec::new(),
                to_person: Vec::new(),
            })));
        }
        let mut run_id = || {
            let mut id = [0u8; 16];
            ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut id)
                .ok()
                .map(|()| id)
        };
        let (run, notices, taken, told) = match decide(step, &before.run, mesh, &mut run_id, log) {
            Decision::Wait => return None,
            Decision::Write(w) => {
                let set = match &w.set_aside {
                    Some((task, reason)) => mesh.flow_set_aside(project, task, *reason),
                    None => Ok(()),
                };
                match set {
                    Ok(()) => (w.runtime, w.notices, w.taken, w.to_person),
                    Err(e) => {
                        log.push(format!(
                            "flow: {project} {name}: step not written ({:?})",
                            e.code
                        ));
                        if waits(e.code) {
                            return None;
                        }
                        (refused(&before.run)?, Vec::new(), Vec::new(), Vec::new())
                    }
                }
            }
            Decision::MakeReview {
                mut made,
                task,
                step_id,
            } => match self
                .skip_logged_numbers(mesh, view, project)
                .and_then(|()| mesh.flow_create_review(project, &task, step.now_ms))
            {
                Ok(review) => {
                    log.push(format!(
                        "flow: {project} {name}: task {task} step {step_id}: review task {} made",
                        review.as_str()
                    ));
                    made.review_task = Some(review.as_str().to_string());
                    (made, Vec::new(), Vec::new(), Vec::new())
                }
                Err(e) => {
                    log.push(format!(
                        "flow: {project} {name}: task {task}: no review task made ({:?})",
                        e.code
                    ));
                    if waits(e.code) {
                        return None;
                    }
                    (refused(&before.run)?, Vec::new(), Vec::new(), Vec::new())
                }
            },
            Decision::Give(give) => return Some(Stepped::Give(give)),
            Decision::Check(check) => return Some(Stepped::Check(check)),
        };
        let events = mesh.take_events();
        drop(g);
        if !self.step_flow(project, &before.run, &run) {
            return None;
        }
        Some(Stepped::Wrote(Box::new(FlowStepped {
            events,
            run,
            notices,
            taken,
            to_person: told,
        })))
    }

    /// Puts `team` in place on `project`'s board, as a stored board's load does.
    #[cfg(test)]
    pub(crate) fn install_team_for_test(&self, project: &str, team: TeamState) {
        let mut boards = self.by_project.lock().unwrap_or_else(|e| e.into_inner());
        boards
            .entry(project.to_owned())
            .or_insert_with(|| agora_mesh::broker::Mesh::new(agora_mesh::broker::Limits::default()))
            .install_team(project, team);
    }

    /// `project`'s team on this board now.
    pub(crate) fn team(&self, project: &str) -> TeamState {
        self.by_project
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(project)
            .map(|mesh| mesh.team(project))
            .unwrap_or_default()
    }
}

/// ADR-0155 (t-2931 slice 3d-2): a team a machine hands over with its board (`BoardJoinV2Result.team`): every member an identity of
/// that machine, well formed, at most one leader and the member cap, at a positive version (`TeamState::restore`). `None` refuses the
/// join.
pub(crate) fn joined_team(
    source: &str,
    team: &agora_protocol::v1::ProjectTeam,
) -> Option<TeamState> {
    if team.team_version == 0
        || team.members.len() > MAX_MEMBERS
        || !(team.local_board_node_id.is_empty() || team.local_board_node_id == source)
    {
        return None;
    }
    let members = team
        .members
        .iter()
        .map(|m| {
            let wire = m.agent.as_ref()?;
            if wire.node_id != source || !crate::projection::plain_agent_id(&wire.agent_id) {
                return None;
            }
            let role = match agora_protocol::v1::TeamRole::try_from(m.role).ok()? {
                agora_protocol::v1::TeamRole::Leader => Role::Leader,
                agora_protocol::v1::TeamRole::Developer => Role::Developer,
                agora_protocol::v1::TeamRole::Reviewer => Role::Reviewer,
                agora_protocol::v1::TeamRole::Communications => Role::Communications,
                agora_protocol::v1::TeamRole::BoardKeeper => Role::BoardKeeper,
                agora_protocol::v1::TeamRole::Unspecified => return None,
            };
            let binding = match m.bound_run_id.len() {
                0 => None,
                _ => Some(RunId::new(m.bound_run_id.as_slice().try_into().ok()?)),
            };
            Some((
                AgentIdentity {
                    node: NodeId::new(wire.node_id.as_str()),
                    agent: AgentId::new(wire.agent_id.as_str()),
                    first_run: RunId::new(wire.first_run_id.as_slice().try_into().ok()?),
                },
                TeamMember { role, binding },
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    TeamState::restore(team.team_version, members).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_core::team::TeamChange;

    /// The stored form of a flow with one card in hand, as every flow has it today.
    fn flow_json(team: &TeamState, flow: Option<&HubFlow>) -> Option<Value> {
        super::flow_json(team, flow.cloned().map(HubRuns::from).as_ref())
    }

    fn flow_of(stored: &Value, team: &TeamState) -> Option<HubFlow> {
        super::flow_of(stored, team).map(|kept| kept.oldest())
    }

    /// ADR-0169 Amendment G (t-15782): the cards beside the oldest are stored beside its run, which is the very run a flow with that card
    /// alone has, so an older hub reads it. They are read back in their order, each with why it stands. Cards no flow could have stop it.
    #[test]
    fn several_cards_are_stored_beside_the_oldest_run() {
        let kept = flow_from_statement(&flow_statement(3)).unwrap();
        let with_flow = team().with_flow(Some(kept.clone())).unwrap();
        let card = |n: usize| {
            let mut rt = FlowRuntime::enabled(kept.sha256);
            rt.used.tasks_taken = 16;
            rt.used.checks = vec![5, 9];
            rt.task = Some(format!("t-{n}"));
            rt.given_agent = Some(format!("n1/agent-{n}"));
            rt.review_task = n.is_multiple_of(2).then(|| format!("t-{}", 100 + n));
            rt.run = Some(agora_core::flow_run::RunState {
                step: n,
                phase: agora_core::flow_run::Phase::Waiting { since_ms: 5 },
                paused: (n == 2).then_some(agora_core::flow_run::Pause::Refused),
                loops: Default::default(),
                loop_count: 0,
                steps_used: 1,
                last_note: None,
                tail: None,
                carried: None,
                sent_back: false,
                given_to: agora_core::flow_run::Holder::Task,
                task_claim_revision: Some(n as u64),
                report: n as u64,
                refused: n.is_multiple_of(2),
                seen: 2 * n as u64,
            });
            // What is kept beside the stored run comes back to its own card.
            rt.refused_why = (n == 2).then_some(agora_mesh::flow_drive::CheckRefusal::Checkout);
            rt
        };
        let store = |cards: &[FlowRuntime]| {
            let runs = FlowRuns::of_cards(cards[0].clone(), &cards[1..]).unwrap();
            let by = "owner".into();
            let mut t = team_json(&with_flow, None).unwrap();
            t["flow"] = super::flow_json(
                &with_flow,
                Some(&HubRuns {
                    runs,
                    by,
                    deliveries: Default::default(),
                }),
            )
            .unwrap();
            t
        };
        let read = |t: &Value| {
            let t = json!({ "team": t });
            super::flow_of(&t, &team_of(&t).unwrap()).unwrap().runs
        };
        let alone = store(&[card(1)]);
        assert!(alone["flow"].get("others").is_none());
        for n in [2, 16] {
            let cards: Vec<_> = (1..=n).map(card).collect();
            let stored = store(&cards);
            assert_eq!(stored["flow"]["run"], alone["flow"]["run"]);
            assert_eq!(stored["flow"]["others"].as_array().unwrap().len(), n - 1);
            assert_eq!(read(&stored).rows(), cards);
        }
        let two = store(&[card(1), card(2)]);
        // t-17357: an older reader ignores delivery receipts beside the runs, even with multiple cards.
        let mut with_receipts = two.clone();
        with_receipts["flow"]["deliveries"] = json!({
            "t-1": {"claim": 1, "step": 0, "text": true, "tail": false, "again": 2},
            "t-102": {"claim": 9, "step": 1, "text": false, "tail": false, "again": 1}
        });
        assert_eq!(read(&with_receipts).rows(), read(&two).rows());
        // An older hub still reads a receipt with the optional retry reason beside its original fields.
        let receipt = |t: &Value| {
            let board = json!({ "team": t });
            super::flow_of(&board, &team_of(&board).unwrap())
                .unwrap()
                .deliveries
        };
        let old = receipt(&with_receipts);
        let mut newer = with_receipts.clone();
        let card = &mut newer["flow"]["deliveries"]["t-1"];
        card["reason"] = json!("Needs input");
        card["retry"] = json!(true);
        let new = receipt(&newer);
        assert_eq!(old["t-1"].claim, new["t-1"].claim);
        assert_eq!(old["t-1"].again, new["t-1"].again);
        assert_eq!(old["t-102"], new["t-102"]);
        assert_eq!(read(&newer).rows(), read(&two).rows());
        assert_eq!(old["t-1"].reason, None);
        assert!(!old["t-1"].retry);
        assert_eq!(new["t-1"].reason.as_deref(), Some("Needs input"));
        assert!(new["t-1"].retry);
        let mut both = super::flow_of(&json!({"team":newer}), &with_flow).unwrap();
        assert_eq!(
            super::flow_json(&with_flow, Some(&both)).unwrap()["deliveries"],
            newer["flow"]["deliveries"]
        );
        both.runs.stop_task("t-1").unwrap();
        both.retain_held();
        assert!(!both.deliveries.contains_key("t-1"));
        assert_eq!(both.deliveries["t-102"], new["t-102"]);
        let prefix = "a".repeat(511);
        newer["flow"]["deliveries"]["t-1"]["reason"] = json!(format!("{prefix}日"));
        assert_eq!(receipt(&newer)["t-1"].reason.as_ref(), Some(&prefix));
        for others in [
            json!("t-2"),
            json!([{ "card": { "task": "t-0" } }]),
            json!([{ "card": { "task": "t-1" } }]),
            json!([{ "card": { "task": "t-2", "later": 1 } }]),
        ] {
            let mut t = two.clone();
            t["flow"]["others"] = others;
            let back = read(&t);
            assert_eq!((back.state(), back.cards()), (FlowState::Stopped, 0));
        }
    }

    fn identity(node: &str, agent: &str, first: u8) -> AgentIdentity {
        AgentIdentity {
            node: NodeId::new(node),
            agent: AgentId::new(agent),
            first_run: RunId::new([first; 16]),
        }
    }

    fn team() -> TeamState {
        TeamState::restore(
            3,
            [
                (
                    identity("n1", "a", 1),
                    TeamMember {
                        role: Role::Leader,
                        binding: Some(RunId::new([0xab; 16])),
                    },
                ),
                (
                    identity("n2", "b", 2),
                    TeamMember {
                        role: Role::Reviewer,
                        binding: None,
                    },
                ),
            ],
        )
        .unwrap()
    }

    /// A signed grant for leader `a` of [`team`] (n1/a, bound to run 0xab), made at `version`, as the owner's window sends it.
    fn grant(version: u64, bound: u8, actions: &[&str]) -> LeaderGrant {
        let wire = agora_protocol::v1::TeamGrant {
            project_id: "p".into(),
            leader: Some(wire_identity(&identity("n1", "a", 1))),
            bound_run_id: vec![bound; 16],
            team_version: version,
            actions: actions.iter().map(|a| a.to_string()).collect(),
            include_skip_permissions: false,
            issued_at_ms: 1_000,
            expires_at_ms: 2_000,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: "d1".into(),
            signature: vec![7; 64],
        };
        grant_from_statement(&prost::Message::encode_to_vec(&wire)).unwrap()
    }

    fn granted(version: u64, actions: &[&str]) -> TeamState {
        let members: Vec<_> = team()
            .members()
            .map(|(i, m)| (i.clone(), m.clone()))
            .collect();
        TeamState::restore_with_grant(3, members, Some(grant(version, 0xab, actions))).unwrap()
    }

    /// t-2128 S7a: the grant in force is stored with the team as the owner's statement and read back from those bytes alone; an expired
    /// one is kept (the hub's sweep states its end).
    #[test]
    fn a_grant_comes_back_from_the_stored_board_as_it_was_signed() {
        let team = granted(3, &["create", "give"]);
        let stored = json!({"team": team_json(&team, None).unwrap()});
        let back = team_of(&stored).unwrap();
        assert_eq!(back, team);
        assert_eq!(
            back.grant().unwrap().statement,
            team.grant().unwrap().statement
        );
        assert_eq!(
            wire_grant(back.grant().unwrap()).unwrap().signature,
            vec![7; 64]
        );
        // Long past its expiry (2 000 ms): still restored.
        assert_eq!(back.grant().unwrap().expires_at_ms, 2_000);
    }

    /// t-3205 S11b (agora-ac's Q3): who set the grant is stored beside it and read back only for that grant's version, as a plain
    /// person id; a board without it (stored before), or one naming another version, names nobody.
    #[test]
    fn who_set_the_grant_comes_back_only_with_that_grant() {
        let with_grant = granted(3, &["give"]);
        let stored = json!({"team": team_json(&with_grant, Some("owner")).unwrap()});
        let back = team_of(&stored).unwrap();
        assert_eq!(granted_by_of(&stored, &back).as_deref(), Some("owner"));
        let mut older = stored.clone();
        older["team"].as_object_mut().unwrap().remove("grant_by");
        assert_eq!(granted_by_of(&older, &back), None);
        for bad in [
            json!({"version": 4, "user": "owner"}),
            json!({"version": 3, "user": ""}),
            json!({"version": 3, "user": "a\u{7}b"}),
            json!({"version": 3}),
        ] {
            let mut t = stored.clone();
            t["team"]["grant_by"] = bad.clone();
            assert_eq!(granted_by_of(&t, &back), None, "{bad}");
        }
        // No grant: nothing is stored or read, whoever is named.
        let bare = json!({"team": team_json(&team(), Some("owner")).unwrap()});
        assert!(bare["team"].get("grant_by").is_none());
        assert_eq!(granted_by_of(&stored, &team()), None);
    }

    /// The owner's flow statement for [`team`]'s project made at `version`, as the window sends it (signed bytes are not checked here).
    fn flow_statement(version: u64) -> Vec<u8> {
        let flow = b"format = 1\n".to_vec();
        prost::Message::encode_to_vec(&agora_protocol::v1::FlowStatement {
            project_id: "p".into(),
            name: "lead-dev".into(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            team_version: version,
            issued_at_ms: 1_000,
            expires_at_ms: 2_000,
            signer_device_id: "d1".into(),
            signature: vec![7; 64],
            ..Default::default()
        })
    }

    /// ADR-0169 Amendment A (t-6269 S3d-1a, S3d-2b): the flow is stored with the team as the owner's statement, its state, what it has
    /// done and who enabled it, and read back from those alone; a state the hub does not know is a stop, a run it cannot read stops the
    /// flow afresh, one stored before its runner has done nothing, and a damaged flow, or one made after the team's version, is left out
    /// with the team kept.
    #[test]
    fn a_flow_comes_back_from_the_stored_board_with_its_state_and_run() {
        let kept = flow_from_statement(&flow_statement(3)).unwrap();
        let with_flow = team().with_flow(Some(kept.clone())).unwrap();
        let mut done = FlowRuntime::enabled(kept.sha256);
        done.used.tasks_taken = 1;
        done.task = Some("t-2".into());
        let flow = |state| HubFlow {
            run: FlowRuntime {
                state,
                ..done.clone()
            },
            by: "owner".into(),
        };
        assert!(
            flow_json(&team(), Some(&flow(FlowState::Enabled))).is_none(),
            "no flow"
        );
        for (state, word) in [
            (Some(FlowState::Enabled), "enabled"),
            (Some(FlowState::Stopped), "stopped"),
            (Some(FlowState::BudgetSpent), "budget_spent"),
            (Some(FlowState::Expired), "expired"),
            (None, "stopped"),
        ] {
            let kept_flow = state.map(flow);
            let mut stored = team_json(&with_flow, None).unwrap();
            stored["flow"] = flow_json(&with_flow, kept_flow.as_ref()).unwrap();
            assert_eq!(stored["flow"]["state"], word);
            let stored = json!({ "team": stored });
            let back = team_of(&stored).unwrap();
            assert_eq!(back, with_flow);
            assert_eq!(back.flow(), Some(&kept));
            let read = flow_of(&stored, &back).unwrap();
            match kept_flow {
                Some(f) => assert_eq!(read, f),
                None => assert_eq!(
                    (read.run, read.by.as_str()),
                    (
                        FlowRuntime {
                            state: FlowState::Stopped,
                            ..FlowRuntime::enabled(kept.sha256)
                        },
                        ""
                    )
                ),
            }
        }
        // Another flow's run is not this one's: stored stopped, with nothing done.
        let mut other = flow(FlowState::Enabled);
        other.run.sha256 = [9; 32];
        assert_eq!(
            flow_json(&with_flow, Some(&other)).unwrap(),
            flow_json(&with_flow, None).unwrap()
        );
        let good = {
            let mut t = team_json(&with_flow, None).unwrap();
            t["flow"] = flow_json(&with_flow, Some(&flow(FlowState::Enabled))).unwrap();
            t
        };
        // Amendment E decision 6: a paused run's reason is stored beside the run, never in it (an older hub refuses a run with a field it
        // does not know, and ignores this one), and read back; none stored, or a word this hub does not know, leaves it unknown, and a
        // run that is not paused over a refusal has none.
        {
            use agora_mesh::flow_drive::CheckRefusal;
            let mut waiting = flow(FlowState::Enabled);
            let text = agora_core::flow::parse(
                b"format = 1\nname = \"f\"\nslots = [\"d\"]\n[[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n[[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"d\"\nnext = \"take\"\n",
            )
            .unwrap();
            let runner = agora_core::flow_run::Runner {
                flow: &text,
                budget: agora_core::flow_run::Budget::resolve(0, 0, 0).unwrap(),
                expires_at_ms: u64::MAX,
                sends_reported_back: false,
                takes_report_back: false,
            };
            waiting.run.run = Some(runner.start(&mut waiting.run.used));
            let store = |f: &HubFlow| {
                let mut t = team_json(&with_flow, None).unwrap();
                t["flow"] = flow_json(&with_flow, Some(f)).unwrap();
                t
            };
            let read = |t: Value| {
                let t = json!({ "team": t });
                flow_of(&t, &team_of(&t).unwrap()).unwrap().run
            };
            waiting.run.refused_why = Some(CheckRefusal::Start);
            assert!(store(&waiting)["flow"].get("refused_why").is_none());
            waiting.run.run.as_mut().unwrap().paused = Some(agora_core::flow_run::Pause::Refused);
            let stored = store(&waiting);
            assert_eq!(stored["flow"]["refused_why"], "start");
            assert!(!stored["flow"]["run"].to_string().contains("start"));
            assert_eq!(read(stored.clone()), waiting.run);
            for other in [Value::Null, json!("later"), json!(7)] {
                let mut t = stored.clone();
                t["flow"]["refused_why"] = other;
                let back = read(t);
                assert_eq!((back.refused_why, back.paused_why()), (None, "refused"));
            }
        }
        let mut unknown = good.clone();
        unknown["flow"]["state"] = json!("running");
        let unknown = json!({ "team": unknown });
        assert_eq!(
            flow_of(&unknown, &team_of(&unknown).unwrap()).map(|f| f.run.state),
            Some(FlowState::Stopped)
        );
        // Stored before its runner (S3d-1a): its state, nothing done.
        let mut older = good.clone();
        older["flow"].as_object_mut().unwrap().remove("run");
        older["flow"].as_object_mut().unwrap().remove("by");
        let older = json!({ "team": older });
        assert_eq!(
            flow_of(&older, &team_of(&older).unwrap()).map(|f| (f.run, f.by)),
            Some((FlowRuntime::enabled(kept.sha256), String::new()))
        );
        let mut damaged = good.clone();
        damaged["flow"]["run"]["task"] = json!("t-0");
        let damaged = json!({ "team": damaged });
        assert_eq!(
            flow_of(&damaged, &team_of(&damaged).unwrap()).map(|f| f.run),
            Some(FlowRuntime {
                state: FlowState::Stopped,
                ..FlowRuntime::enabled(kept.sha256)
            })
        );
        let later = hex_of(&flow_statement(4));
        let mut changed = flow_statement(3);
        let at = changed.len() - 70;
        changed[at] ^= 1;
        for statement in [later, hex_of(&changed), "zz".into(), String::new()] {
            let mut t = good.clone();
            t["flow"]["statement"] = json!(statement);
            let back = team_of(&json!({ "team": t })).unwrap();
            assert_eq!((back.flow(), back.version()), (None, 3), "{statement}");
        }
        assert!(flow_of(
            &json!({ "team": team_json(&team(), None).unwrap() }),
            &team()
        )
        .is_none());
    }

    /// ADR-0169 Amendment D (t-11088): several flows in force are stored beside the one enabled last (`flow`) as `flows`, the owner's
    /// statements in the order enabled, and read back as that set; one flow is stored as before. A damaged set (a statement that does
    /// not read, one enabled after the last, a hash twice, more than the cap) is left out with the one enabled last and the team kept.
    #[test]
    fn several_flows_are_stored_beside_the_last_and_read_back_as_a_set() {
        let statement = |version: u64, text: &str| {
            let flow = text.as_bytes().to_vec();
            prost::Message::encode_to_vec(&agora_protocol::v1::FlowStatement {
                project_id: "p".into(),
                name: text.into(),
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                    .as_ref()
                    .to_vec(),
                flow,
                team_version: version,
                expires_at_ms: 2_000,
                signature: vec![7; 64],
                ..Default::default()
            })
        };
        let kept = |version, text| flow_from_statement(&statement(version, text)).unwrap();
        let one = team().with_flow(Some(kept(1, "bugs"))).unwrap();
        assert!(
            team_json(&one, None).unwrap().get("flows").is_none(),
            "one flow is stored as before"
        );
        let three = team()
            .with_flows(vec![
                kept(1, "bugs"),
                kept(2, "features"),
                kept(3, "given back"),
            ])
            .unwrap();
        let mut good = team_json(&three, None).unwrap();
        assert_eq!(
            good["flows"],
            json!([
                hex_of(&statement(1, "bugs")),
                hex_of(&statement(2, "features"))
            ])
        );
        good["flow"] = flow_json(&three, None).unwrap();
        let back = team_of(&json!({ "team": good })).unwrap();
        assert_eq!(back, three);
        assert_eq!(back.flow().map(|f| f.version), Some(3));
        // What the board's flow has done is still the one enabled last's.
        assert_eq!(
            flow_of(&json!({ "team": good }), &back).map(|f| f.run.sha256),
            Some(kept(3, "given back").sha256)
        );
        let last_only = team().with_flow(Some(kept(3, "given back"))).unwrap();
        let damaged = |others: Value| {
            let mut t = good.clone();
            t["flows"] = others;
            team_of(&json!({ "team": t })).unwrap()
        };
        let nine: Vec<_> = (0..8)
            .map(|i| hex_of(&statement(1, &format!("f{i}"))))
            .collect();
        for others in [
            json!(["zz", hex_of(&statement(2, "features"))]),
            json!([
                hex_of(&statement(3, "later")),
                hex_of(&statement(1, "bugs"))
            ]),
            json!([hex_of(&statement(1, "bugs")), hex_of(&statement(2, "bugs"))]),
            json!([hex_of(&statement(1, "given back"))]),
            json!(nine),
            json!("not a list"),
        ] {
            assert_eq!(damaged(others.clone()), last_only, "{others}");
        }
    }

    fn hex_of(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// t-2128 S7a: a damaged grant, or one that does not hold in the stored team (another run, a later version, an unknown action), is
    /// left out and the team kept.
    #[test]
    fn a_damaged_or_stale_grant_is_left_out_the_team_kept() {
        let good = team_json(&granted(3, &["give"]), None).unwrap();
        let other_run = {
            let mut members: Vec<_> = team()
                .members()
                .map(|(i, m)| (i.clone(), m.clone()))
                .collect();
            members[0].1.binding = Some(RunId::new([0xcd; 16]));
            let t =
                TeamState::restore_with_grant(3, members, Some(grant(3, 0xcd, &["give"]))).unwrap();
            team_json(&t, None).unwrap()["grant"].clone()
        };
        let later = {
            let mut t = team_json(&granted(3, &["give"]), None).unwrap();
            let mut g = granted(3, &["give"]).grant().unwrap().clone();
            let mut wire = wire_grant(&g).unwrap();
            wire.team_version = 4;
            g.statement = prost::Message::encode_to_vec(&wire);
            t["grant"] = json!(g
                .statement
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>());
            t["grant"].clone()
        };
        let unknown = {
            let mut wire = wire_grant(granted(3, &["give"]).grant().unwrap()).unwrap();
            wire.actions = vec!["sudo".into()];
            json!(prost::Message::encode_to_vec(&wire)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>())
        };
        for bad in [
            json!("zz"),
            json!("abc"),
            json!(7),
            other_run,
            later,
            unknown,
        ] {
            let mut t = good.clone();
            t["grant"] = bad.clone();
            let back = team_of(&json!({ "team": t })).unwrap_or_else(|| panic!("{bad}"));
            assert_eq!(back, team(), "{bad}");
            assert!(back.grant().is_none(), "{bad}");
        }
    }

    /// t-2128 S7a: the hub's statement carries the grant issued or renewed at its version, and `grant_ended` only when the grant in force
    /// is gone with none in its place (a renewal states only its new grant, so a window keeps it).
    #[test]
    fn the_statement_says_a_grant_its_renewal_and_its_end() {
        let bare = team();
        let mut issued = bare.clone();
        issued
            .apply(
                3,
                &TeamChange::GrantSet {
                    grant: grant(4, 0xab, &["give"]),
                },
            )
            .unwrap();
        let mut renewed = issued.clone();
        renewed
            .apply(
                4,
                &TeamChange::GrantSet {
                    grant: grant(5, 0xab, &["create", "give"]),
                },
            )
            .unwrap();
        let mut ended = renewed.clone();
        ended.apply(5, &TeamChange::GrantEnd).unwrap();
        let mut moved = renewed.clone();
        moved
            .apply(
                5,
                &TeamChange::SetRole {
                    identity: identity("n1", "a", 1),
                    role: None,
                    run: None,
                },
            )
            .unwrap();
        let mut elsewhere = renewed.clone();
        elsewhere
            .apply(
                5,
                &TeamChange::SetRole {
                    identity: identity("n2", "b", 2),
                    role: Some(Role::Developer),
                    run: None,
                },
            )
            .unwrap();
        let said = |before: &TeamState, after: &TeamState| {
            let d = delta("p", before, after);
            (d.grant.map(|g| g.team_version), d.grant_ended)
        };
        assert_eq!(said(&bare, &issued), (Some(4), false));
        assert_eq!(said(&issued, &renewed), (Some(5), false));
        assert_eq!(said(&renewed, &ended), (None, true));
        assert_eq!(said(&renewed, &moved), (None, true));
        assert_eq!(said(&renewed, &elsewhere), (None, false));
        assert_eq!(
            project_team("p", &renewed).grant.map(|g| g.team_version),
            Some(5)
        );
        assert_eq!(project_team("p", &ended).grant, None);
    }

    #[test]
    fn specialists_round_trip_and_reject_corruption() {
        use agora_core::team::specialists::{Change, Definition};
        let mut t = team();
        t.apply_specialist(
            t.version(),
            Change::Create(Definition {
                name: "UX".into(),
                icon: "palette".into(),
                base: agora_core::team::Role::Developer,
                instructions: "Test keyboard access".into(),
            }),
        )
        .unwrap();
        let mut stored = json!({"team":team_json(&t,None).unwrap()});
        assert_eq!(team_of(&stored).unwrap(), t);
        stored["team"]["specialists"] = json!("ff");
        assert!(team_of(&stored).is_none());
    }

    /// A team goes into the stored board and comes back as it was; a team at version 0 is not stored.
    #[test]
    fn a_team_comes_back_from_the_stored_board_as_it_was() {
        let stored = json!({"team": team_json(&team(), None).unwrap()});
        assert_eq!(team_of(&stored).unwrap(), team());
        assert!(team_json(&TeamState::default(), None).is_none());
        // A team whose every role was cleared keeps its version.
        let mut cleared = team();
        for (id, _) in team().members() {
            let v = cleared.version();
            cleared
                .apply(
                    v,
                    &TeamChange::SetRole {
                        identity: id.clone(),
                        role: None,
                        run: None,
                    },
                )
                .unwrap();
        }
        let stored = json!({"team": team_json(&cleared, None).unwrap()});
        assert_eq!(
            team_of(&stored).map(|t| (t.version(), t.members().count())),
            Some((5, 0))
        );
    }

    /// A damaged team is left out: a wrong run, an unknown role, two leaders, a qualified agent id, version 0.
    #[test]
    fn a_damaged_team_is_left_out() {
        let good = team_json(&team(), None).unwrap();
        let mut bad = Vec::new();
        for (path, value) in [
            (("members", 0, "first_run"), json!("ab")),
            (("members", 1, "role"), json!("boss")),
            (("members", 1, "role"), json!("leader")),
            (("members", 0, "agent"), json!("n1/a")),
            (("members", 0, "binding"), json!(7)),
            (("members", 0, "node"), json!("n\u{7}1")),
        ] {
            let mut t = good.clone();
            t[path.0][path.1][path.2] = value;
            bad.push(t);
        }
        let mut zero = good.clone();
        zero["version"] = json!(0);
        bad.push(zero);
        for t in bad {
            assert!(team_of(&json!({ "team": t })).is_none(), "{t}");
        }
        assert!(team_of(&json!({})).is_none());
    }

    /// Of several stored boards, the team at the highest version is kept; a damaged one does not count.
    #[test]
    fn a_merge_keeps_the_team_at_the_highest_version() {
        let three = team_json(&team(), None).unwrap();
        let mut seven = three.clone();
        seven["version"] = json!(7);
        let mut broken = three.clone();
        broken["version"] = json!(9);
        broken["members"][0]["role"] = json!("boss");
        let merged = merged_team(&[
            json!({"team": three}),
            json!({"team": broken}),
            json!({"team": seven.clone()}),
            json!({}),
        ]);
        assert_eq!(merged, (Some(seven), vec![3]));
        assert_eq!(merged_team(&[json!({})]), (None, Vec::new()));
    }
}
