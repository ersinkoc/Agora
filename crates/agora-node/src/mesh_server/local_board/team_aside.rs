//! t-15500: one row of the store's team section that this node cannot read (a member's role a fork or a newer release wrote) is set aside,
//! never the whole board. The board opens without that row, so its agent has no role until it is given one; the store as it was read stays
//! beside it byte for byte, so a release that reads the row can be given it back by hand, and [`FILE`] says what was set aside for
//! `agora doctor`. What stands on a row that is gone goes with it: a leader's grant without its leader, a flow without what it has used.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use agora_core::team::{Role, TeamState};
use serde_json::{json, Value};

use super::teams::{self, StoredMember, StoredTeam, MAX_MEMBERS, MAX_TEAMS};
use super::{flows, rows_aside, Stored, MAX_BYTES, VERSION_6, VERSION_7, VERSION_8, VERSION_9};

/// The file beside the board's store that says which team rows were set aside. Owner-only; the node only adds to it.
pub(crate) const FILE: &str = "local-task-boards.team-aside.json";
/// Every field a stored team may have ([`StoredTeam`]).
const TEAM_FIELDS: [&str; 7] = [
    "project",
    "version",
    "members",
    "grant",
    "flow",
    "flows",
    "specialists",
];

/// One row set aside.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TeamAside {
    /// The project of its team; empty when the team did not say it.
    pub(crate) project: String,
    /// The agent id of the member it is; empty for a part of the team itself.
    pub(crate) member: String,
    /// The first field that cannot be read, as the store names it.
    pub(crate) field: String,
    /// The row as the store held it.
    was: Value,
}

/// The store in `bytes`, with the team rows this node cannot read set aside. The other rows are read exactly as they were; a store this
/// node reads whole sets nothing aside. `None` when it cannot be read for any other reason.
pub(super) fn read(bytes: &[u8]) -> Option<(Stored, Vec<TeamAside>)> {
    if let Ok(stored) = serde_json::from_slice::<Stored>(bytes) {
        let reads = stored
            .teams
            .iter()
            .all(|t| stored.projects.contains(&t.project))
            && teams::restore(stored.teams.clone())
                .and_then(|teams| flows::restore(stored.flows.clone(), &teams))
                .is_ok();
        if reads {
            return Some((stored, Vec::new()));
        }
    }
    let mut value: Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object_mut()?;
    let raw_teams = section(object.remove("teams"))?;
    let raw_flows = section(object.remove("flows"))?;
    let mut stored: Stored = serde_json::from_value(value).ok()?;
    if raw_teams.len() > MAX_TEAMS {
        return None;
    }
    let mut aside = Vec::new();
    let mut read = Vec::new();
    for raw in raw_teams {
        read.extend(team(raw, &stored.projects, &mut aside).map(|(team, raw)| (team, Some(raw))));
    }
    // Two teams of one project: neither is known to be the right one.
    let mut seen = BTreeMap::<String, usize>::new();
    for (team, _) in &read {
        *seen.entry(team.project.clone()).or_default() += 1;
    }
    read.retain_mut(|(team, raw)| {
        let one = seen.get(&team.project) == Some(&1);
        if !one {
            aside.push(TeamAside {
                project: team.project.clone(),
                member: String::new(),
                field: "project".into(),
                was: raw.take().unwrap_or_default(),
            });
        }
        one
    });
    stored.teams = read.into_iter().map(|(team, _)| team).collect();
    stored.flows = flow_runs(raw_flows, &mut stored.teams, &mut aside)?;
    if aside.is_empty() {
        return None;
    }
    // Three versions say that a part is there; without that part the store is at the version below them that asks for nothing.
    let teams = teams::restore(stored.teams.clone()).ok()?;
    let specialists = stored.teams.iter().any(|t| t.specialists.is_some());
    if stored.version == VERSION_9 && !stored.flows.iter().any(flows::StoredFlow::has_others) {
        stored.version = VERSION_8;
    }
    if stored.version == VERSION_8 && !teams::any_flows(&teams) {
        stored.version = VERSION_7;
    }
    if stored.version == VERSION_7 && !specialists {
        stored.version = VERSION_6;
    }
    Some((stored, aside))
}

/// A list of the store: absent is empty, anything but a list is not one.
fn section(value: Option<Value>) -> Option<Vec<Value>> {
    match value {
        None => Some(Vec::new()),
        Some(Value::Array(rows)) => Some(rows),
        Some(_) => None,
    }
}

fn reads(team: &StoredTeam) -> bool {
    teams::restore(vec![team.clone()]).is_ok()
}

/// One team with what this node can read of it, beside the team as the store held it; `None` when nothing of it can be kept.
fn team(
    raw: Value,
    projects: &BTreeSet<String>,
    aside: &mut Vec<TeamAside>,
) -> Option<(StoredTeam, Value)> {
    let project = raw["project"].as_str().unwrap_or_default().to_owned();
    let mut drop = |member: &str, field: &str, was: Value| {
        aside.push(TeamAside {
            project: project.clone(),
            member: member.to_owned(),
            field: field.to_owned(),
            was,
        });
    };
    if project.is_empty() || !projects.contains(&project) {
        drop("", "project", raw);
        return None;
    }
    let version = raw["version"].as_u64().unwrap_or_default();
    if version == 0 {
        drop("", "version", raw);
        return None;
    }
    let mut fields = raw.as_object()?.clone();
    fields.retain(|key, value| {
        let known = TEAM_FIELDS.contains(&key.as_str());
        if !known {
            drop("", key, value.take());
        }
        // A part that says nothing is absent, as the store's own reading has it.
        known && !value.is_null()
    });
    let mut team = StoredTeam {
        project: project.clone(),
        version,
        members: Vec::new(),
        grant: None,
        flow: None,
        flows: Vec::new(),
        specialists: None,
    };
    match fields.remove("members") {
        Some(Value::Array(rows)) if rows.len() <= MAX_MEMBERS => {
            team.members = members(rows, &mut drop);
        }
        was => drop("", "members", was.unwrap_or_default()),
    }
    if !reads(&team) {
        drop("", "members", raw["members"].clone());
        team.members.clear();
    }
    if let Some(was) = fields.remove("grant") {
        // It holds only while its leader is the leader, so it ends with a leader set aside.
        team.grant = was.as_str().map(str::to_owned);
        if team.grant.is_none() || !reads(&team) {
            team.grant = None;
            drop("", "grant", was);
        }
    }
    let others = match fields.remove("flows") {
        None => Vec::new(),
        Some(Value::Array(flows)) => flows,
        Some(was) => {
            drop("", "flows", was);
            Vec::new()
        }
    };
    let mut kept = Vec::new();
    for was in others.into_iter().chain(fields.remove("flow")) {
        match was.as_str().filter(|t| teams::stored_flow(t).is_some()) {
            Some(text) => kept.push(text.to_owned()),
            None => drop("", "flow", was),
        }
    }
    let whole = kept.clone();
    set_flows(&mut team, kept);
    if !reads(&team) {
        set_flows(&mut team, Vec::new());
        drop("", "flows", json!(whole));
    }
    if let Some(was) = fields.remove("specialists") {
        team.specialists = was.as_str().map(str::to_owned);
        if team.specialists.is_some() && !reads(&team) {
            // A specialist's assignment to a member set aside ends with that member; the specialists stay.
            team.specialists = team
                .specialists
                .as_deref()
                .and_then(|text| teams::specialists_of_members(text, &team.members));
        }
        if team.specialists.is_none() || !reads(&team) {
            team.specialists = None;
            drop("", "specialists", was);
        }
    }
    Some((team, raw))
}

/// The flows as a team stores them: the one enabled last apart, the others in the order they were enabled.
fn set_flows(team: &mut StoredTeam, mut flows: Vec<String>) {
    team.flow = flows.pop();
    team.flows = flows;
}

/// The members this node can read. Where two rows cannot both hold (one identity twice, two leaders, one run bound twice), neither is
/// known to be the right one, so both are set aside.
fn members(rows: Vec<Value>, drop: &mut impl FnMut(&str, &str, Value)) -> Vec<StoredMember> {
    let mut read = Vec::new();
    for was in rows {
        match member(&was) {
            Ok(member) => read.push((member, was)),
            Err(field) => {
                let agent = was["agent"].as_str().unwrap_or_default().to_owned();
                drop(&agent, &field, was);
            }
        }
    }
    let clash = |m: &StoredMember| {
        let twice =
            |same: &dyn Fn(&StoredMember) -> bool| read.iter().filter(|(o, _)| same(o)).count() > 1;
        if twice(&|o| (&o.node, &o.agent, &o.first_run) == (&m.node, &m.agent, &m.first_run)) {
            Some("agent")
        } else if m.role == Role::Leader.as_str() && twice(&|o| o.role == m.role) {
            Some("role")
        } else if m.binding.is_some() && twice(&|o| o.binding == m.binding) {
            Some("binding")
        } else {
            None
        }
    };
    let clashes: Vec<Option<&str>> = read.iter().map(|(m, _)| clash(m)).collect();
    let mut kept = Vec::new();
    for ((member, was), clash) in read.into_iter().zip(clashes) {
        match clash {
            Some(field) => drop(&member.agent, field, was),
            None => kept.push(member),
        }
    }
    kept
}

/// A stored member, or the first of its fields that cannot be read.
fn member(was: &Value) -> Result<StoredMember, String> {
    let no = |field: &str| Err(field.to_owned());
    let Some(row) = was.as_object() else {
        return no("members");
    };
    let text = |field: &str| row.get(field).and_then(Value::as_str);
    for id in ["node", "agent"] {
        if !text(id).is_some_and(teams::id_ok) {
            return no(id);
        }
    }
    if text("first_run").and_then(teams::run).is_none() {
        return no("first_run");
    }
    if text("role").and_then(Role::parse).is_none() {
        return no("role");
    }
    if row
        .get("binding")
        .is_some_and(|b| !b.is_null() && b.as_str().and_then(teams::run).is_none())
    {
        return no("binding");
    }
    // Everything it should have can be read, so what is wrong is a field this node does not know.
    serde_json::from_value(was.clone()).map_err(|_| {
        row.keys()
            .find(|k| !["node", "agent", "first_run", "role", "binding"].contains(&k.as_str()))
            .cloned()
            .unwrap_or_default()
    })
}

/// What the kept flows have done, for the flows `teams` still hold. A flow whose run cannot be read is set aside with it: started anew,
/// it would have its whole budget again.
fn flow_runs(
    raw: Vec<Value>,
    teams: &mut [StoredTeam],
    aside: &mut Vec<TeamAside>,
) -> Option<Vec<flows::StoredFlow>> {
    let restored = teams::restore(teams.to_vec()).ok()?;
    let mut kept: Vec<flows::StoredFlow> = Vec::new();
    let mut with_run = BTreeSet::new();
    // Two runs of one flow: neither is known to say what it has used.
    let of = |was: &Value| (was["project"].clone(), was["sha256"].clone());
    let twice: Vec<bool> = raw
        .iter()
        .map(|was| raw.iter().filter(|other| of(other) == of(was)).count() > 1)
        .collect();
    for (was, twice) in raw.into_iter().zip(twice) {
        let project = was["project"].as_str().unwrap_or_default().to_owned();
        let run = serde_json::from_value::<flows::StoredFlow>(was.clone())
            .ok()
            .filter(|_| !twice)
            .and_then(|run| {
                let sha256 = run.sha256()?;
                let team = restored.get(run.project())?;
                let alone = TeamState::restore(team.version(), [])
                    .and_then(|t| t.with_flow(team.flow_of(&sha256).cloned()))
                    .ok()?;
                let alone = BTreeMap::from([(run.project().to_owned(), alone)]);
                flows::restore(vec![run.clone()], &alone).ok()?;
                with_run.insert((run.project().to_owned(), sha256));
                Some(run)
            });
        match run {
            Some(run) => kept.push(run),
            None => aside.push(TeamAside {
                project,
                member: String::new(),
                field: "flows".into(),
                was,
            }),
        }
    }
    for team in teams.iter_mut() {
        let mut flows = std::mem::take(&mut team.flows);
        flows.extend(team.flow.take());
        flows.retain(|text| {
            let has_run = teams::stored_flow(text)
                .is_some_and(|f| with_run.contains(&(team.project.clone(), f.sha256)));
            if !has_run {
                aside.push(TeamAside {
                    project: team.project.clone(),
                    member: String::new(),
                    field: "flow".into(),
                    was: json!(text),
                });
            }
            has_run
        });
        set_flows(team, flows);
    }
    Some(kept)
}

/// Keeps the store as it was read (`bytes`, at `revision`) and what was set aside of it, before a commit writes the store without those
/// rows. Opening the same store twice (a crash in between) keeps one copy. Returns the copy's name. An error when either cannot be kept:
/// then the store may not be rewritten.
pub(super) fn keep(
    dir: &Path,
    revision: u64,
    at_ms: u64,
    bytes: &[u8],
    aside: &[TeamAside],
) -> io::Result<String> {
    let copy = keep_store(dir, revision, bytes)?;
    let rows: Vec<(Value, &'static str)> = aside
        .iter()
        .map(|a| {
            let row = json!({
                "project": a.project, "member": a.member, "field": a.field, "was": a.was, "store": copy,
            });
            (row, "team")
        })
        .collect();
    rows_aside::keep_at(&dir.join(FILE), revision, at_ms, &rows, MAX_BYTES)?;
    Ok(copy)
}

fn keep_store(dir: &Path, revision: u64, bytes: &[u8]) -> io::Result<String> {
    // Another store can come to the same revision (a copy put back by hand): it gets a name of its own, and no copy is ever replaced.
    for n in 1..=64 {
        let mut name = format!("{}.before-team-{revision}", super::FILE);
        if n > 1 {
            name.push_str(&format!("-{n}"));
        }
        let path = dir.join(&name);
        match agora_platform::read_small_regular_file_no_follow(&path, MAX_BYTES) {
            Ok(held) if held == bytes => return Ok(name),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                agora_platform::write_private_durable(&path, bytes)?;
                return Ok(name);
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// A row [`FILE`] in `dir` says was set aside, with the name of the store's copy that holds it.
pub(crate) fn kept(dir: &Path) -> io::Result<Vec<(TeamAside, String)>> {
    let rows = rows_aside::rows_at(&dir.join(FILE), MAX_BYTES)?;
    Ok(rows
        .into_iter()
        .map(|mut row| {
            let text = |field: &str| row[field].as_str().unwrap_or_default().to_owned();
            let (project, member, field, store) = (
                text("project"),
                text("member"),
                text("field"),
                text("store"),
            );
            let aside = TeamAside {
                project,
                member,
                field,
                was: row["was"].take(),
            };
            (aside, store)
        })
        .collect())
}

/// `text` of a store (an id or a field's name, whatever wrote it) as one short line may show it.
pub(crate) fn shown(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(80).collect()
}
