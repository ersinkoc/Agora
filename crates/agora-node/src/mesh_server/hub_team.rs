//! ADR-0155 slice 2 (t-2128 S7b): the team statements of the projects the hub's shared board writes, as this node keeps them.
//!
//! The hub sends `CommandRequest.team_statement` (a full `TeamChanged`, no writer) at each Welcome that agreed `team.leader_give.v1` and
//! after each change, to the machines with an agent or a checkout in the project. It is the hub's word, so it is taken only where the
//! hub's commands enter (the uplink, [`MeshServer::take_team_statement`]); the local control socket refuses it (`team.statement.local`,
//! agora-ac's F1, as for `MeshPost`), since any process of this node's user could otherwise move the kept numbers. This node takes one
//! only for a project of its own whose team it does not write, and keeps per project, on disk before it answers (agora-ac's C2, t-2128 review):
//!
//! - the highest team version it took: a statement below it is refused (`team.grant_refused` `reason` `version`);
//! - the newest grant version it saw, and the last version at which it saw no grant in force (`last_end`): a grant is taken only at or
//!   above the first and above the second, so neither a restatement nor a stamped give (S8) brings an ended grant back. A grant kept at a
//!   version is replaced at that version only by the same signed bytes;
//! - the grant in force, as the owner's signed bytes, taken only when its project is the statement's, its shape holds (actions, the 24 h
//!   cap), it names the statement's leader bound to its run at or before the statement's version, and one of the owner's devices this
//!   node trusts still vouches for it (`Grants::team_grant_vouched`, which renews no trust: C1).
//!
//! A grant not taken is not kept, and the statement is still taken (its version and that no other grant is in force). A grant refused
//! only for its signature (a device this machine does not trust) moves the newest grant version to its own and `last_end` just below it,
//! so the grant it replaced cannot come back while it can still be taken once that device is trusted; any other grant not taken counts
//! as no grant at that version. Expiry is not judged here: the grant is checked at each use by this machine's clock (S7c, S8).
//!
//! ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): beside a project's statement it keeps the owner's flow in force there, as the
//! hub relays the owner's own `FlowEnable` (the signed `FlowStatement`, never the hub's word). It takes one only after it checks it as a
//! statement for its own board (`Grants::flow_statement_vouched`: a device of the owner it trusts, the hash, the expiry by its own
//! clock), at a team version not above the one it keeps and not below the flow it keeps (no roll back; at one version only the same
//! signed bytes). It drops it on a relayed `FlowStop` naming it; each give and check of the flow checks it again by this machine's
//! clock (S3d-3, S3d-4), so past its expiry it holds no more.
//!
//! The file is `hub-teams.json` in the data folder. A missing file is a fresh node; a file this node cannot read keeps nothing and takes
//! no statement (the numbers it held are lost, so no grant can be trusted again until the owner removes the file), said in the log.
//! The owner drops one project's numbers with `agora team reset-kept` while the node is stopped ([`reset_kept`]), after the hub lost
//! versions (a refusal for its version names both).

use agora_protocol::flow::Enables;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agora_core::team::{LeaderGrant, TeamMember, TeamState};
use agora_protocol::error::{Error, ErrorCode};
use agora_protocol::v1;
use serde::{Deserialize, Serialize};

const FILE: &str = "hub-teams.json";

/// The most projects whose statements one node keeps (a hub cannot grow the file without bound).
pub(crate) const MAX_PROJECTS: usize = 1024;

/// The most members one statement names (the writers' own cap).
const MAX_MEMBERS: usize = 256;

/// The most bytes one kept grant statement holds.
const MAX_STATEMENT: usize = 16 * 1024;

/// ADR-0169 Amendment A: the most bytes one kept flow statement holds: the flow at its cap, and room for the rest of the statement (the
/// hub's own cap).
const MAX_FLOW_STATEMENT: usize = agora_protocol::flow::MAX_FLOW_BYTES + 16 * 1024;

/// One project's statement as kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub team_version: u64,
    pub newest_grant: u64,
    pub last_end: u64,
    /// The grant in force: the owner's signed `TeamGrant`, hex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<String>,
    /// ADR-0170 (t-5861): the statement's leader while its role is bound to a run, for a start grant's `who = leader`: `(node, agent,
    /// run hex)`. Absent from a file written before it: no leader is known until the next statement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leader: Option<(String, String, String)>,
    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the owner's flow in force for the project, its signed `FlowStatement` as the
    /// hub relayed it, hex. Absent from a file written before it: no flow is kept until the hub relays one again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
    /// ADR-0169 Amendment D (t-11088 b4c): the other flows in force beside `flow` (which is the one enabled last), each as the hub relayed
    /// it, hex, in the order enabled. Written under `many_projects` only, so an older node refuses the file instead of dropping them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flows: Vec<String>,
    /// ADR-0169 Amendment D: the flows this node was told ended (stopped, expired, replaced), each by its hash (hex) and the team version
    /// at or below which a statement of it is refused: a hub cannot bring back a flow the owner ended. The newest [`MAX_ENDED`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ended: Vec<(String, u64)>,
    /// ADR-0169 Amendment D: the team version of the last statement kept that replaced every flow in force; a statement made before it
    /// is refused, whichever flow it names.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub flows_floor: u64,
    /// ADR-0169 Amendment A decision 2 (t-6269 S3d-3a): the statement's team, so a flow's give the hub carries here is held to the
    /// slot's role without asking the hub. Absent from a file written before it: no role-bound give is taken until the next statement.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<KeptMember>,
    /// ADR-0169 Amendment A decision 2: each give of the kept flow this node delivered, the holder a check of it is for (decision 4);
    /// dropped with the flow. At most [`MAX_FLOW_GIVEN`], the oldest forgotten first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flow_given: Vec<FlowGiven>,
    /// ADR-0169 Amendment K (t-15843): each card an agent of this node reported itself through this node (`task_complete`), while an
    /// ordinary flow kept here binds that agent. A list of its own, so reports never push a give record out; at most [`MAX_REPORTED`],
    /// the oldest forgotten first. A node before it drops the list when it reads the file (no field of it means anything else to it),
    /// and refuses such a check as it always did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reported: Vec<Reported>,
}

/// ADR-0169 Amendment K: card `task` reported by `agent` of this node, first run `first_run` (hex), itself, through this node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Reported {
    pub task: String,
    pub agent: String,
    pub first_run: String,
}

/// One member of a kept statement's team, as the statement said it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptMember {
    pub node: String,
    pub agent: String,
    /// The agent's first run, hex.
    pub first_run: String,
    /// `TeamRole`, as on the wire.
    pub role: i32,
}

/// A flow's give this node delivered: card `task` to its agent `agent`, under the flow whose hash is `flow` (hex).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FlowGiven {
    pub task: String,
    pub agent: String,
    pub flow: String,
    /// t-15822: the agent's first run (hex), for a statement that takes the place of the one the give was made under. Empty in a record
    /// written before it, which goes with that statement.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub first_run: String,
    /// t-15835: the flow named its agents with pins (ADR-0185) at the give. The run they pinned is not kept: the pins in force judge the run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_pins: bool,
    /// t-15822: the owner enabled the flow again since: the give counts only while the statement kept now still binds the agent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub carried: bool,
}

/// What a give's record took the place of ([`HubTeams::note_flow_give`]).
#[derive(Debug, Default)]
pub(crate) struct Displaced {
    /// The record of an earlier give of the same card.
    same_card: Option<FlowGiven>,
    /// The oldest record, when there was no room for one more.
    oldest: Option<FlowGiven>,
}

/// The shared flow a project keeps, as a carried give is checked against it.
#[derive(Debug, Clone)]
pub(crate) struct SharedFlow {
    pub statement: v1::FlowStatement,
    pub team_version: u64,
    pub members: Vec<KeptMember>,
}

/// ADR-0185 step 09a: the pinned flow a project keeps, as a carried give is checked against it.
#[derive(Debug, Clone)]
pub(crate) struct SharedSpecialistFlow {
    pub statement: v1::FlowStatement,
    pub enable: v1::SpecialistFlowEnable,
    pub team_version: u64,
    pub members: Vec<KeptMember>,
}

/// ADR-0185 step 09b: the run the owner pinned for `agent` of `node` in `enable` (the slot its statement names that agent in), if any.
pub(crate) fn pinned_run_of<'a>(
    enable: &'a v1::SpecialistFlowEnable,
    node: &str,
    agent: &str,
) -> Option<&'a [u8]> {
    let s = enable.statement.as_ref()?;
    enable.pins.iter().find_map(|pin| {
        let named = s.bindings.iter().find(|b| b.slot == pin.slot)?;
        match named.to.as_ref()? {
            v1::flow_role_binding::To::Agent(a) if a.node_id == node && a.agent_id == agent => {
                Some(pin.run_id.as_slice())
            }
            _ => None,
        }
    })
}

/// Whether `agent` of node `node`, first run `first_run` (hex), is bound to `slot` in statement `s`: named there, or a member of the kept
/// team in the slot's role. A slot the statement does not bind binds no one.
pub(crate) fn bound_to_slot(
    s: &v1::FlowStatement,
    members: &[KeptMember],
    slot: &str,
    node: &str,
    agent: &str,
    first_run: &str,
) -> bool {
    use v1::flow_role_binding::To;
    let member = |m: &&KeptMember| m.node == node && m.agent == agent && m.first_run == first_run;
    match s
        .bindings
        .iter()
        .find(|b| b.slot == slot)
        .and_then(|b| b.to.as_ref())
    {
        Some(To::Role(role)) => {
            *role != v1::TeamRole::Unspecified as i32
                && members.iter().filter(member).any(|m| m.role == *role)
        }
        Some(To::Agent(named)) => {
            named.node_id == node
                && named.agent_id == agent
                && hex(&named.first_run_id) == first_run
                && members.iter().any(|m| member(&m))
        }
        None => false,
    }
}

/// Whether the kept flow record `record` is an enable with pins (ADR-0185).
fn has_pins(record: &[u8]) -> bool {
    agora_protocol::flow::record_parts(record).is_some_and(|(_, enable)| enable.is_some())
}

/// The most gives of one kept flow remembered.
pub(crate) const MAX_FLOW_GIVEN: usize = 256;

/// ADR-0169 Amendment K decision 6: the most cards a project remembers its agents reported.
pub(crate) const MAX_REPORTED: usize = 64;

/// Whether an ordinary (not pinned) flow among `records` binds `agent` of `node`, first run `first_run`, to one of its slots, by the
/// team `members` kept with it; with `flow`, only that flow (its hash) counts (Amendment K decision 2).
fn ordinary_binds(
    records: &[(Vec<u8>, v1::FlowStatement)],
    members: &[KeptMember],
    flow: Option<&[u8]>,
    node: &str,
    agent: &str,
    first_run: &str,
) -> bool {
    records.iter().any(|(record, s)| {
        !has_pins(record)
            && flow.is_none_or(|f| s.flow_sha256.as_slice() == f)
            && s.bindings
                .iter()
                .any(|b| bound_to_slot(s, members, &b.slot, node, agent, first_run))
    })
}

/// Amendment K decision 6: a project's notes end with the last ordinary flow that binds their agent.
fn prune_reported(kept: &mut Kept, node: &str) {
    let records = kept_records(kept);
    let members = kept.members.clone();
    kept.reported
        .retain(|r| ordinary_binds(&records, &members, None, node, &r.agent, &r.first_run));
}

/// ADR-0169 Amendment D: the most ended flows a project remembers ([`Kept::ended`]), four times the flows in force.
pub(crate) const MAX_ENDED: usize = agora_core::team::MAX_FLOWS * 4;

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// ADR-0169 Amendment D: each flow record `kept` keeps with its statement, in the order enabled (the one enabled last last).
fn kept_records(kept: &Kept) -> Vec<(Vec<u8>, v1::FlowStatement)> {
    kept.flows
        .iter()
        .map(String::as_str)
        .chain(kept.flow.as_deref())
        .filter_map(|text| {
            let record = unhex_up_to(text, MAX_FLOW_STATEMENT)?;
            let statement = agora_protocol::flow::decode_record(&record)?
                .statement()
                .clone();
            Some((record, statement))
        })
        .collect()
}

/// Sets the flows `kept` keeps to `records`, ordered by the team version that enabled each: the last is `flow`, the others `flows`.
fn set_records(kept: &mut Kept, mut records: Vec<(Vec<u8>, v1::FlowStatement)>) {
    records.sort_by_key(|(_, s)| s.team_version);
    kept.flow = records.pop().map(|(record, _)| hex(&record));
    kept.flows = records
        .into_iter()
        .map(|(record, _)| hex(&record))
        .collect();
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved<T> {
    #[serde(skip_serializing_if = "Option::is_none")]
    projects: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    specialist_projects: Option<T>,
    /// ADR-0169 Amendment D (t-11088 b4c): the collection when a project keeps several flows, which an older node does not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    many_projects: Option<T>,
}

fn decode_projects(bytes: &[u8]) -> serde_json::Result<(BTreeMap<String, Kept>, bool)> {
    let saved: Saved<_> = serde_json::from_slice(bytes)?;
    match (
        saved.projects,
        saved.specialist_projects,
        saved.many_projects,
    ) {
        (Some(projects), None, None) => Ok((projects, true)),
        (None, Some(projects), None) | (None, None, Some(projects)) => Ok((projects, false)),
        _ => Err(serde::de::Error::custom(
            "expected one kept team collection",
        )),
    }
}

fn has_pinned_flow(projects: &BTreeMap<String, Kept>) -> bool {
    projects.values().any(|kept| {
        kept.flow
            .as_deref()
            .is_some_and(|flow| flow.starts_with("00"))
    })
}

fn encode_projects(projects: &BTreeMap<String, Kept>) -> serde_json::Result<Vec<u8>> {
    // Older readers require `projects`. An unfamiliar flow alone does not stop them rewriting it on a later restatement.
    // ADR-0169 Amendment D: several flows go under a key no older node reads, pinned ones among them or not (a node that reads several
    // reads pinned ones too).
    let many = projects.values().any(|kept| !kept.flows.is_empty());
    let protected = !many && has_pinned_flow(projects);
    serde_json::to_vec(&Saved {
        projects: (!protected && !many).then_some(projects),
        specialist_projects: protected.then_some(projects),
        many_projects: many.then_some(projects),
    })
}

/// ADR-0169 Amendment K: the reports of one card by one agent that are out to the hub's board.
struct ReportsOut {
    /// How many are out.
    out: u32,
    /// The note stands without them.
    stands: bool,
}

/// The records of gives made since this node started, numbered: the last number, each card's newest by project and card, and the cards
/// whose give is noted while the board has not answered its claim yet.
#[derive(Default)]
struct Noted {
    last: u64,
    newest: BTreeMap<(String, String), u64>,
    claiming: BTreeSet<(String, String)>,
}

/// t-17708: the gives this node knew of at one moment ([`HubTeams::gives_seen`]). What an agent let go of then is one of these, and not a
/// give whose claim was still on its way.
#[derive(Clone)]
pub(crate) struct GivesSeen {
    last: u64,
    claiming: BTreeSet<(String, String)>,
}

/// The hub's team statements this node kept (`None` in `projects`: the file could not be read; nothing is taken).
pub(crate) struct HubTeams {
    file: PathBuf,
    grants: Arc<crate::grants::Grants>,
    /// This node's projects (folded ids): a statement of any other project is refused. Those it was started with, and each one met
    /// since by a start in a folder here ([`Self::met`]). Held for a look or an insert only.
    ours: Mutex<BTreeSet<String>>,
    projects: Mutex<Option<BTreeMap<String, Kept>>>,
    /// Which record of a card's give is its newest ([`Self::note_flow_give`]), by project and card: a give-back the hub answers late
    /// forgets none made since.
    noted: Mutex<Noted>,
    /// ADR-0169 Amendment K: the agents' reports of a card on their way to the hub's board, by (project, card, agent): how many are out,
    /// and whether the note stands on its own (an earlier report the board took or did not answer, or one kept from before this start).
    /// A refusal undoes only what no other report of that card and agent holds up.
    reports_out: Mutex<BTreeMap<(String, String, String), ReportsOut>>,
    /// The last refusal for a lower version said in the log, per project: `(kept, stated)`, so a hub that restates the same
    /// statement at every Welcome is said once (t-2128 S7b).
    said: Mutex<BTreeMap<String, (u64, u64)>>,
    /// The hub's commands about each project's team and flows, in the order they came (t-16256): kept here, not with the link, so one of
    /// a link that ended is not overtaken by the next link's.
    pub(crate) in_order: super::in_order::InOrder,
    /// Run once, before a flow is kept or dropped: a test holds that command there.
    #[cfg(test)]
    pub(crate) before_flow: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

fn hex(bytes: &[u8]) -> String {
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

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

/// The statement's members as the core keeps them (`None`: one is malformed, or two name one identity).
fn members_of(
    change: &v1::TeamChanged,
) -> Option<Vec<(agora_core::team::AgentIdentity, TeamMember)>> {
    use crate::mesh_server::team_writer::{identity_of, role_of, run_of};
    if change.upserted.len() > MAX_MEMBERS {
        return None;
    }
    change
        .upserted
        .iter()
        .map(|m| {
            let wire = m.agent.as_ref()?;
            if wire.node_id.is_empty()
                || wire.agent_id.is_empty()
                || wire.node_id.chars().any(char::is_control)
                || wire.agent_id.chars().any(char::is_control)
            {
                return None;
            }
            let binding = match m.bound_run_id.len() {
                0 => None,
                _ => Some(run_of(&m.bound_run_id)?),
            };
            Some((
                identity_of(wire)?,
                TeamMember {
                    role: role_of(m.role)?,
                    binding,
                },
            ))
        })
        .collect()
}

/// Why a statement's grant is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotTaken {
    /// No device this machine trusts as the owner's vouches for it (it may later).
    Signature,
    /// Anything else: it can never hold at this version.
    Invalid,
}

impl HubTeams {
    /// Reads what this node kept in `data_dir`; `ours` are the projects this node was started with.
    pub(crate) fn open<'a>(
        data_dir: &Path,
        grants: Arc<crate::grants::Grants>,
        ours: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let file = data_dir.join(FILE);
        let projects = match std::fs::read(&file) {
            Ok(bytes) => match decode_projects(&bytes) {
                Ok((projects, legacy)) => {
                    if projects.len() > MAX_PROJECTS {
                        crate::log_line!(
                            "{}: too many projects; no team statement is taken until it is removed",
                            file.display()
                        );
                        None
                    } else if legacy && has_pinned_flow(&projects) {
                        // Protect a pinned record already kept in the old envelope before making it available to the node.
                        match encode_projects(&projects)
                            .map_err(std::io::Error::other)
                            .and_then(|bytes| agora_platform::write_private_durable(&file, &bytes))
                        {
                            Ok(()) => Some(projects),
                            Err(e) => {
                                crate::log_line!(
                                    "{}: pinned flow store not protected ({e}); no team statement is taken",
                                    file.display()
                                );
                                None
                            }
                        }
                    } else {
                        Some(projects)
                    }
                }
                Err(e) => {
                    crate::log_line!(
                        "{}: not read ({e}); no team statement is taken until it is removed",
                        file.display()
                    );
                    None
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(BTreeMap::new()),
            Err(e) => {
                crate::log_line!(
                    "{}: not read ({e}); no team statement is taken until it is removed",
                    file.display()
                );
                None
            }
        };
        Self {
            file,
            grants,
            ours: Mutex::new(
                ours.into_iter()
                    .map(|p| agora_core::fold_project_id(p).into_owned())
                    .collect(),
            ),
            projects: Mutex::new(projects),
            noted: Default::default(),
            reports_out: Default::default(),
            said: Mutex::new(BTreeMap::new()),
            in_order: Default::default(),
            #[cfg(test)]
            before_flow: Default::default(),
        }
    }

    /// t-19118: `project` is this node's from now on. Only for an id this node read itself from a folder the owner confirmed by a start
    /// there ([`crate::directory::Bindings`]), never for one a hub, an agent or a window named. Nothing is taken out while the node
    /// runs, and nothing more goes in once there are [`MAX_PROJECTS`].
    pub(crate) fn met(&self, project: &str) {
        if project.is_empty() {
            return;
        }
        let project = agora_core::fold_project_id(project);
        let full = {
            let mut ours = self.ours.lock().unwrap_or_else(|e| e.into_inner());
            if ours.contains(project.as_ref()) {
                return;
            }
            let full = ours.len() >= MAX_PROJECTS;
            if !full {
                ours.insert(project.to_string());
            }
            full
        };
        if full {
            crate::log_line!(
                "{project}: too many projects here; this machine takes no team and no flow of it from your Agora"
            );
        }
    }

    /// Whether `project` (folded) is one of this node's.
    fn is_ours(&self, project: &str) -> bool {
        self.ours
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(project)
    }

    #[cfg(test)]
    fn hold_flow(&self) {
        let held = self
            .before_flow
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(held) = held {
            held();
        }
    }

    /// What this node kept of `project`'s statements (folded id).
    pub(crate) fn kept(&self, project: &str) -> Option<Kept> {
        self.projects
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()?
            .get(agora_core::fold_project_id(project).as_ref())
            .cloned()
    }

    /// ADR-0170: the leader the newest statement of `project` named bound, `(node, agent, run)`.
    pub(crate) fn bound_leader(&self, project: &str) -> Option<(String, String, [u8; 16])> {
        let (node, agent, run) = self.kept(project)?.leader?;
        let run: [u8; 16] = unhex(&run)?.try_into().ok()?;
        Some((node, agent, run))
    }

    /// The grant in force for `project` as kept, with the team version of the statement it came with (expired or not: the caller
    /// checks its expiry by this machine's clock).
    pub(crate) fn grant_in_force(&self, project: &str) -> Option<(u64, LeaderGrant)> {
        let kept = self.kept(project)?;
        let bytes = unhex(kept.grant.as_deref()?)?;
        let wire: v1::TeamGrant = prost::Message::decode(bytes.as_slice()).ok()?;
        Some((
            kept.team_version,
            crate::mesh_server::team_writer::grant_of(&wire)?,
        ))
    }

    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): takes the owner's flow statement the hub relayed for `project` (one of this
    /// node's projects whose team the hub writes: the caller checked), kept on disk before it returns. `Ok(Some(sha256))` when it
    /// replaced another flow (whose running checks here the caller ends), `Ok(None)` when it kept the first or the same one.
    ///
    /// Refused: a statement not in the folded id it names, of a shape the writers refuse, or not vouched for here (the owner's device,
    /// the hash, the expiry: `flow_statement_vouched`); a team version above the one this node keeps, or below the flow it keeps
    /// (`flow.stale_version`); another statement at the version of the one kept (`protocol.invalid_message` `flow`).
    pub(crate) fn take_flow(
        &self,
        s: &v1::FlowStatement,
        now_ms: u64,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let record = prost::Message::encode_to_vec(s);
        self.take_record(s, record, |grants| {
            grants.flow_statement_vouched_as(s, now_ms)
        })
    }

    /// ADR-0185 step 05: [`Self::take_flow`] for the owner's pinned enable, as the hub relays it whole. The complete signed enable is
    /// kept as the flow record (`specialist_record`), vouched in the specialist domain only; the version rules are the ordinary ones.
    /// A replaced flow ends its checks whenever the record changed, even at the same flow digest (the pins are part of what runs).
    pub(crate) fn take_specialist_flow(
        &self,
        enable: &v1::SpecialistFlowEnable,
        now_ms: u64,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let s = enable
            .statement
            .as_ref()
            .ok_or_else(|| invalid("statement"))?;
        let record = agora_protocol::flow::specialist_record(enable);
        // A pinned enable replaces every flow in force (ADR-0169 Amendment D).
        self.take_record(s, record, |grants| {
            grants
                .flow_specialist_vouched(enable, now_ms)
                .map(|()| Enables::ReplacesAll)
        })
    }

    /// ADR-0169 Amendment D (t-11088 b4c): the statement is kept as the domain of its signature says, from the hub's relay of every
    /// flow in force (each as the owner signed it, in the order enabled). A statement replacing every flow keeps it alone; one added
    /// beside them adds it; one replacing a flow drops that one, or, when that one is not kept here (a node that came late), is taken as
    /// an addition only when it is newer than every flow kept. The same statement again changes nothing (a relay is sent again whole), and
    /// an older one of a flow kept at a newer version neither. Refused as `flow.stale_version`: a statement made before the last that
    /// replaced every flow, or of a flow this node was told ended at its version or later (a hub never brings back a flow the owner
    /// ended), or more than [`agora_core::team::MAX_FLOWS`] in force (`flow.too_many`). Returns the hashes of the flows it no longer
    /// keeps (and of a pinned flow whose record changed), whose running checks here the caller ends.
    fn take_record(
        &self,
        s: &v1::FlowStatement,
        record: Vec<u8>,
        vouch: impl FnOnce(&crate::grants::Grants) -> Result<Enables, Error>,
    ) -> Result<Vec<Vec<u8>>, Error> {
        use agora_protocol::flow::{shape, FlowShape};
        // ADR-0189 (A): a statement the owner signed under a former id of the project (a repository that moved) is the project's; its
        // signature is checked over the bytes as signed, and it is kept under the project's id.
        let project = agora_core::fold_project_id(&s.project_id).into_owned();
        if !self.is_ours(&project) {
            return Err(invalid("project_id"));
        }
        // Its shape as the writers hold it, at the time it was signed: the signing window was the hub's to judge when the owner sent
        // it, and a relay on a later link is the same statement. Its expiry and signature are judged now, by this machine.
        match shape(s, s.issued_at_ms) {
            Ok(()) | Err(FlowShape::Expired) => {}
            Err(FlowShape::Invalid) => return Err(invalid("flow")),
            Err(FlowShape::Signature) => {
                return Err(
                    Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "flow")
                )
            }
        }
        if record.len() > MAX_FLOW_STATEMENT {
            return Err(invalid("flow"));
        }
        let meaning = vouch(&self.grants)?;
        let pinned = record.first() == Some(&0);
        #[cfg(test)]
        self.hold_flow();
        let mut guard = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        let Some(projects) = guard.as_mut() else {
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "hub_teams.unreadable"));
        };
        let stale = || Error::new(ErrorCode::FlowStaleVersion);
        let before = projects.get(&project).cloned().ok_or_else(stale)?;
        let version = s.team_version;
        let sha = hex(&s.flow_sha256);
        if version > before.team_version
            || version < before.flows_floor
            || before
                .ended
                .iter()
                .any(|(ended, at)| *ended == sha && version <= *at)
        {
            return Err(stale());
        }
        let records = kept_records(&before);
        let same = records
            .iter()
            .find(|(_, k)| k.flow_sha256 == s.flow_sha256)
            .cloned();
        if let Some((old, kept)) = &same {
            if kept.team_version > version {
                return Ok(Vec::new());
            }
            if kept.team_version == version {
                return if *old == record {
                    Ok(Vec::new())
                } else {
                    Err(invalid("flow"))
                };
            }
        }
        // One statement makes one team version: another flow kept at this one is another statement at it.
        if records
            .iter()
            .any(|(_, k)| k.team_version == version && k.flow_sha256 != s.flow_sha256)
        {
            return Err(invalid("flow"));
        }
        let newest_other = records
            .iter()
            .filter(|(_, k)| k.flow_sha256 != s.flow_sha256)
            .map(|(_, k)| k.team_version)
            .max()
            .unwrap_or(0);
        let others = || {
            records
                .iter()
                .filter(|(_, k)| k.flow_sha256 != s.flow_sha256)
                .cloned()
        };
        let mut floor = before.flows_floor;
        let (kept_now, ended): (Vec<_>, Vec<Vec<u8>>) = match meaning {
            Enables::ReplacesAll => {
                if newest_other > version {
                    return Err(stale());
                }
                floor = version;
                (Vec::new(), others().map(|(_, k)| k.flow_sha256).collect())
            }
            Enables::AddsBeside => (others().collect(), Vec::new()),
            Enables::Replaces(replaced) => {
                let kept_replaced = records
                    .iter()
                    .any(|(_, k)| k.flow_sha256.as_slice() == replaced.as_slice());
                // A node that never kept the flow replaced takes this as an addition only when it is newer than every flow kept.
                if !kept_replaced && newest_other > version {
                    return Err(stale());
                }
                (
                    others()
                        .filter(|(_, k)| k.flow_sha256.as_slice() != replaced.as_slice())
                        .collect(),
                    // t-15822: the window starts a flow in force again as the replacement of itself: nothing ended.
                    Some(replaced.to_vec())
                        .filter(|r| *r != s.flow_sha256)
                        .into_iter()
                        .collect(),
                )
            }
        };
        let mut next_records: Vec<(Vec<u8>, v1::FlowStatement)> = kept_now;
        next_records.push((record.clone(), s.clone()));
        if next_records.len() > agora_core::team::MAX_FLOWS {
            return Err(Error::new(ErrorCode::FlowTooMany)
                .with("limit", agora_core::team::MAX_FLOWS.to_string().as_str()));
        }
        let mut after = before;
        // Each flow that left is remembered ended at this version; a statement that brings it back must be newer.
        for left in &ended {
            let left = hex(left);
            after.ended.retain(|(e, _)| *e != left);
            after.ended.push((left, version));
        }
        let drop = after.ended.len().saturating_sub(MAX_ENDED);
        after.ended.drain(..drop);
        after.flows_floor = floor;
        let in_force: Vec<String> = next_records
            .iter()
            .map(|(_, k)| hex(&k.flow_sha256))
            .collect();
        // The gives of the flows kept stay; those of a flow that left go. t-15822: those of this one stay too, since its run goes on where
        // it stood and may ask for a check of a card given before: whether the agent is still bound is asked then
        // ([`Self::flow_given_to`]), by the team kept at that moment.
        after
            .flow_given
            .retain(|g| in_force.contains(&g.flow) && (g.flow != sha || !g.first_run.is_empty()));
        for g in after.flow_given.iter_mut().filter(|g| g.flow == sha) {
            g.carried = true;
        }
        set_records(&mut after, next_records);
        prune_reported(&mut after, self.grants.node_id());
        let mut next = projects.clone();
        next.insert(project, after);
        self.write(&next)?;
        *projects = next;
        // A pinned flow whose record changed ends its checks even at the same digest (the pins are part of what runs).
        let changed_pinned = same
            .as_ref()
            .is_some_and(|(old, _)| (pinned || old.first() == Some(&0)) && *old != record);
        let mut over: Vec<Vec<u8>> = records
            .iter()
            .map(|(_, k)| k.flow_sha256.clone())
            .filter(|k| ended.contains(k))
            .collect();
        if changed_pinned {
            over.push(s.flow_sha256.clone());
        }
        Ok(over)
    }

    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the relayed `FlowStop` of the flow `sha256` for `project`: the flow kept is
    /// dropped, on disk before it returns, when it is that one (`true`); any other stop changes nothing (`false`). A stop only narrows.
    /// ADR-0169 Amendment D (t-11088 b4c): that one of the flows kept, which is remembered ended at its version: the same statement
    /// relayed again is refused, and only a newer one of the owner's brings it back.
    pub(crate) fn drop_flow(&self, project: &str, sha256: &[u8]) -> Result<bool, Error> {
        let project = agora_core::fold_project_id(project).into_owned();
        #[cfg(test)]
        self.hold_flow();
        let mut guard = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        let Some(projects) = guard.as_mut() else {
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "hub_teams.unreadable"));
        };
        let Some(before) = projects.get(&project).cloned() else {
            return Ok(false);
        };
        let records = kept_records(&before);
        let Some((_, stopped)) = records
            .iter()
            .find(|(_, k)| k.flow_sha256.as_slice() == sha256)
        else {
            return Ok(false);
        };
        let (sha, at) = (hex(sha256), stopped.team_version);
        let mut after = before.clone();
        after.ended.retain(|(e, _)| *e != sha);
        after.ended.push((sha.clone(), at));
        let drop = after.ended.len().saturating_sub(MAX_ENDED);
        after.ended.drain(..drop);
        after.flow_given.retain(|g| g.flow != sha);
        set_records(
            &mut after,
            records
                .into_iter()
                .filter(|(_, k)| k.flow_sha256.as_slice() != sha256)
                .collect(),
        );
        prune_reported(&mut after, self.grants.node_id());
        let mut next = projects.clone();
        next.insert(project, after);
        self.write(&next)?;
        *projects = next;
        Ok(true)
    }

    /// ADR-0169 Amendment A decision 2 (t-6269 S3d-3a): the flow `project` keeps, with the team version and the team it keeps.
    pub(crate) fn shared_flow(&self, project: &str) -> Option<SharedFlow> {
        let kept = self.kept(project)?;
        Some(SharedFlow {
            statement: flow_statement_of(&kept)?,
            team_version: kept.team_version,
            members: kept.members,
        })
    }

    /// The signed flow behind a shared give, ordinary or pinned, even
    /// when a different flow was enabled more recently.
    pub(crate) fn give_statement(&self, project: &str, sha256: &[u8]) -> Option<v1::FlowStatement> {
        kept_records(&self.kept(project)?)
            .into_iter()
            .map(|(_, statement)| statement)
            .find(|statement| statement.flow_sha256.as_slice() == sha256)
    }

    /// ADR-0169 Amendment D (t-11088 b4c): the ordinary flow of hash `sha256` among the flows `project` keeps, with the team version and
    /// the team it keeps (`None`: not kept, or a pinned one).
    pub(crate) fn shared_flow_by(&self, project: &str, sha256: &[u8]) -> Option<SharedFlow> {
        let kept = self.kept(project)?;
        let statement = kept_records(&kept)
            .into_iter()
            .find(|(record, s)| s.flow_sha256.as_slice() == sha256 && record.first() != Some(&0))?
            .1;
        Some(SharedFlow {
            statement,
            team_version: kept.team_version,
            members: kept.members,
        })
    }

    /// ADR-0169 Amendment D (t-11088 b4c): the pinned flow of hash `sha256` among the flows `project` keeps, as
    /// [`Self::shared_specialist_flow`] gives the one enabled last.
    pub(crate) fn shared_specialist_flow_by(
        &self,
        project: &str,
        sha256: &[u8],
    ) -> Option<SharedSpecialistFlow> {
        let kept = self.kept(project)?;
        kept_records(&kept).into_iter().find_map(|(record, s)| {
            if s.flow_sha256.as_slice() != sha256 {
                return None;
            }
            let (statement, enable) = agora_protocol::flow::record_parts(&record)?;
            Some(SharedSpecialistFlow {
                statement,
                enable: enable?,
                team_version: kept.team_version,
                members: kept.members.clone(),
            })
        })
    }

    /// ADR-0169 Amendment D: each pinned enable among the flows `project` keeps.
    pub(crate) fn shared_specialist_flows(&self, project: &str) -> Vec<v1::SpecialistFlowEnable> {
        self.kept(project)
            .map(|kept| kept_records(&kept))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(record, _)| agora_protocol::flow::record_parts(&record)?.1)
            .collect()
    }

    /// ADR-0185 step 09a: the pinned flow `project` keeps (the owner's whole enable, as the hub relayed it), with the team version and
    /// the team it keeps; `None` for an ordinary flow or none. A carried give under it is checked by the node itself, in the
    /// specialist domain, against the pins the owner signed.
    pub(crate) fn shared_specialist_flow(&self, project: &str) -> Option<SharedSpecialistFlow> {
        let kept = self.kept(project)?;
        let (statement, enable) = agora_protocol::flow::record_parts(&kept_record(&kept)?)?;
        Some(SharedSpecialistFlow {
            statement,
            enable: enable?,
            team_version: kept.team_version,
            members: kept.members,
        })
    }

    /// ADR-0169 Amendment A decision 4 (t-6269 S3d-4a): the agent this node recorded giving card `task` of `project` to under the flow
    /// it keeps now (decision 2's record), the holder a shared project's check runs for; never the hub's word. t-15822: a give made before
    /// the owner enabled the flow again counts only while that newer statement and the team kept now bind the agent, on this node, to
    /// a slot of the flow. t-15835: which run the agent may hold the check in is not judged here but by the pins in force
    /// ([`super::MeshServer::holds_pinned_run`]), as the check starts and while it runs, so fresh pins confirm a restarted agent.
    pub(crate) fn flow_given_to(&self, project: &str, task: &str) -> Option<String> {
        let kept = self.kept(project)?;
        // The flows kept, ordinary or pinned (ADR-0185 step 09b; ADR-0169 Amendment D: any of them): the holder a check runs for is the
        // agent this node gave the card to.
        let flows = kept_records(&kept);
        let g = kept
            .flow_given
            .into_iter()
            .find(|g| g.task == task && flows.iter().any(|(_, s)| hex(&s.flow_sha256) == g.flow))?;
        let (record, s) = flows.iter().find(|(_, s)| hex(&s.flow_sha256) == g.flow)?;
        let node = self.grants.node_id();
        let bound =
            |slot: &str| bound_to_slot(s, &kept.members, slot, node, &g.agent, &g.first_run);
        (!g.carried || has_pins(record) == g.by_pins && s.bindings.iter().any(|b| bound(&b.slot)))
            .then_some(g.agent)
    }

    /// ADR-0169 Amendment A decision 4 with Amendment K (t-15843): whether `agent` of this node is the holder a check of card `task` of
    /// `project` under the kept flow `flow` (its hash) runs for. The give records first: the record of that card names that agent, as
    /// [`Self::flow_given_to`] judges it. Without one for that card and that agent, the agent's own report counts when that
    /// very flow, kept and not pinned, binds the agent by the first run the report was noted with. Never the hub's word.
    pub(crate) fn holds(&self, project: &str, task: &str, agent: &str, flow: &[u8]) -> bool {
        let Some(kept) = self.kept(project) else {
            return false;
        };
        // The give records first, judged as before Amendment K.
        if kept
            .flow_given
            .iter()
            .any(|g| g.task == task && g.agent == agent)
        {
            return self.flow_given_to(project, task).as_deref() == Some(agent);
        }
        let records = kept_records(&kept);
        let node = self.grants.node_id();
        kept.reported.iter().any(|r| {
            r.task == task
                && r.agent == agent
                && ordinary_binds(
                    &records,
                    &kept.members,
                    Some(flow),
                    node,
                    agent,
                    &r.first_run,
                )
        })
    }

    /// ADR-0169 Amendment K decision 1 (t-15843): `agent` of this node, first run `first_run` (hex), reports card `task` of `project`
    /// itself: noted on disk before the call goes on, while an ordinary flow kept here binds that agent by that run (`false` otherwise:
    /// nothing noted). A note of the same card and agent goes first; past [`MAX_REPORTED`] the oldest. A disk that does not take it notes
    /// nothing, and the call goes on as it did before.
    pub(crate) fn note_report(
        &self,
        project: &str,
        task: &str,
        agent: &str,
        first_run: &str,
    ) -> bool {
        let project = agora_core::fold_project_id(project).into_owned();
        let mut guard = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        let Some(projects) = guard.as_mut() else {
            return false;
        };
        let Some(before) = projects.get(&project) else {
            return false;
        };
        let node = self.grants.node_id();
        if !ordinary_binds(
            &kept_records(before),
            &before.members,
            None,
            node,
            agent,
            first_run,
        ) {
            return false;
        }
        let had = before
            .reported
            .iter()
            .any(|r| r.task == task && r.agent == agent);
        let mut after = before.clone();
        after
            .reported
            .retain(|r| !(r.task == task && r.agent == agent));
        if after.reported.len() >= MAX_REPORTED {
            after.reported.remove(0);
        }
        after.reported.push(Reported {
            task: task.to_owned(),
            agent: agent.to_owned(),
            first_run: first_run.to_owned(),
        });
        let key = (project.clone(), task.to_owned(), agent.to_owned());
        let mut next = projects.clone();
        next.insert(project, after);
        if self.write(&next).is_err() {
            return false;
        }
        *projects = next;
        let mut out = self.reports_out.lock().unwrap_or_else(|e| e.into_inner());
        let entry = out.entry(key).or_insert(ReportsOut {
            out: 0,
            stands: had,
        });
        entry.out += 1;
        true
    }

    /// [`Self::note_report`] with the first run as this node keeps it.
    pub(crate) fn note_report_run(
        &self,
        project: &str,
        task: &str,
        agent: &str,
        first_run: &[u8],
    ) -> bool {
        self.note_report(project, task, agent, &hex(first_run))
    }

    /// Amendment K decision 1: the board took `agent`'s report of card `task` of `project` noted by [`Self::note_report`], or did not answer
    /// it (the agent did say it): the note stands, whatever another report of it gets.
    pub(crate) fn report_stands(&self, project: &str, task: &str, agent: &str) {
        self.settle_report(project, task, agent, true);
    }

    /// Amendment K decision 1: the board refused `agent`'s report of card `task` of `project` noted by [`Self::note_report`]. Only what this
    /// very report wrote goes: the note stays when an earlier report of the card by that agent was taken or not answered, or another is
    /// still out.
    pub(crate) fn forget_report(&self, project: &str, task: &str, agent: &str) {
        self.forget_report_between(project, task, agent, || {});
    }

    /// [`Self::forget_report`], running `between` after the settling and before the removal. The projects lock is held over both, as
    /// [`Self::note_report`] holds it (and takes `reports_out` inside it): another report of the card noted in between would find the note
    /// still there and count on it, and then lose it (agent-69's finding).
    fn forget_report_between(
        &self,
        project: &str,
        task: &str,
        agent: &str,
        between: impl FnOnce(),
    ) {
        let mut guard = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        let gone = self.settle_report(project, task, agent, false);
        between();
        if gone {
            self.forget_of_in(&mut guard, project, task, agent, false);
        }
    }

    /// Settles one report out of card `task` by `agent`; whether nothing holds its note up any more.
    fn settle_report(&self, project: &str, task: &str, agent: &str, stands: bool) -> bool {
        let key = (
            agora_core::fold_project_id(project).into_owned(),
            task.to_owned(),
            agent.to_owned(),
        );
        let mut out = self.reports_out.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = out.get_mut(&key) else {
            return false;
        };
        entry.out = entry.out.saturating_sub(1);
        entry.stands |= stands;
        let alone = entry.out == 0;
        let gone = alone && !entry.stands;
        if alone {
            out.remove(&key);
        }
        gone
    }

    /// Amendment K decision 5: the board took `agent`'s own `handoff` of card `task` of `project`: this node's give record and its note
    /// of that card for that agent go, so a check of it no longer runs for that agent here.
    pub(crate) fn forget_handed_on(&self, project: &str, task: &str, agent: &str) {
        self.forget_of(project, task, agent, true);
    }

    fn forget_of(&self, project: &str, task: &str, agent: &str, gives: bool) {
        let mut guard = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        self.forget_of_in(&mut guard, project, task, agent, gives);
    }

    /// [`Self::forget_of`] under the projects lock the caller holds.
    fn forget_of_in(
        &self,
        guard: &mut std::sync::MutexGuard<'_, Option<BTreeMap<String, Kept>>>,
        project: &str,
        task: &str,
        agent: &str,
        gives: bool,
    ) {
        let project = agora_core::fold_project_id(project).into_owned();
        let Some(kept) = guard.as_mut().and_then(|p| p.get_mut(&project)) else {
            return;
        };
        let before = (kept.reported.len(), kept.flow_given.len());
        kept.reported
            .retain(|r| !(r.task == task && r.agent == agent));
        if gives {
            kept.flow_given
                .retain(|g| !(g.task == task && g.agent == agent));
        }
        if before == (kept.reported.len(), kept.flow_given.len()) {
            return;
        }
        if let Some(projects) = guard.as_ref() {
            // `write` says in the log when it fails; the change holds here and is written with the next one.
            let _ = self.write(projects);
        }
    }

    /// The gives this node recorded under the flow `sha256` of `project`, each the card and its agent. One stays here when its card is done.
    pub(crate) fn flow_gives_of(&self, project: &str, sha256: &[u8]) -> Vec<(String, String)> {
        let flow = hex(sha256);
        let given = self.kept(project).map(|kept| kept.flow_given);
        let given = given.into_iter().flatten().filter(|g| g.flow == flow);
        given.map(|g| (g.task, g.agent)).collect()
    }

    /// ADR-0169 Amendment A decision 2: records the give of card `task` to `agent` under the flow `sha256`, on disk before it returns,
    /// while `project` still keeps that flow (`None` otherwise: nothing recorded). What the record took the place of is returned, for
    /// [`Self::forget_flow_give`]. A record left by a node that ended before the claim runs nothing: the hub asks for a check of the card
    /// only after a claim, whose give wrote the record anew.
    pub(crate) fn note_flow_give(
        &self,
        project: &str,
        sha256: &[u8],
        task: &str,
        agent: &str,
        first_run: &str,
    ) -> Result<Option<Displaced>, Error> {
        let project = agora_core::fold_project_id(project).into_owned();
        let mut guard = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        let Some(projects) = guard.as_mut() else {
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "hub_teams.unreadable"));
        };
        let Some(before) = projects.get(&project).cloned() else {
            return Ok(None);
        };
        // ADR-0169 Amendment D: one of the flows kept.
        let records = kept_records(&before);
        let Some((record, _)) = records
            .iter()
            .find(|(_, f)| f.flow_sha256.as_slice() == sha256)
        else {
            return Ok(None);
        };
        let given = FlowGiven {
            task: task.to_owned(),
            agent: agent.to_owned(),
            flow: hex(sha256),
            first_run: first_run.to_owned(),
            by_pins: has_pins(record),
            carried: false,
        };
        let mut after = before.clone();
        let mut displaced = Displaced::default();
        if let Some(at) = after.flow_given.iter().position(|g| g.task == given.task) {
            displaced.same_card = Some(after.flow_given.remove(at));
        }
        if after.flow_given.len() >= MAX_FLOW_GIVEN {
            displaced.oldest = Some(after.flow_given.remove(0));
        }
        after.flow_given.push(given);
        let of = project.clone();
        let mut next = projects.clone();
        next.insert(project, after);
        self.write(&next)?;
        *projects = next;
        let mut noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        noted.last += 1;
        let newest = noted.last;
        // Bounded as the records are; a card that is not here is one nothing was noted of.
        if noted.newest.len() >= 4 * MAX_FLOW_GIVEN {
            noted.newest.pop_first();
        }
        noted.claiming.insert((of.clone(), task.to_owned()));
        noted.newest.insert((of, task.to_owned()), newest);
        Ok(Some(displaced))
    }

    /// The board answered the claim of the give of card `task` noted by [`Self::note_flow_give`], or never will.
    pub(crate) fn give_claimed(&self, project: &str, task: &str) {
        let of = agora_core::fold_project_id(project).into_owned();
        let mut noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        noted.claiming.remove(&(of, task.to_owned()));
    }

    /// The gives known now, for [`Self::forget_let_go`]: read when the word that an agent has a card no longer comes in, or before the
    /// agent's own call goes out.
    pub(crate) fn gives_seen(&self) -> GivesSeen {
        let noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        GivesSeen {
            last: noted.last,
            claiming: noted.claiming.clone(),
        }
    }

    /// t-17708: `agent` has card `task` of a shared board no longer: the person took it back, it was `handed_on`, or the agent gave it back.
    /// This node's give record and its note of that card for that agent go, in `project` or, where the word names none, wherever they are,
    /// so no check of the card runs here for an agent that has nothing to do with it. Two things stay: a give made after `seen` or being
    /// claimed at that moment, as the word is about an earlier one, and the records of a flow that checks a card given back
    /// ([`agora_core::flow_run::checks_what_is_given_back`]), whose check runs for that very agent.
    pub(crate) fn forget_let_go(
        &self,
        project: Option<&str>,
        task: &str,
        agent: &str,
        handed_on: bool,
        seen: &GivesSeen,
    ) {
        let project = project.map(agora_core::fold_project_id);
        let mut guard = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        let Some(projects) = guard.as_mut() else {
            return;
        };
        let mut changed = false;
        for (of, kept) in projects.iter_mut() {
            if project.as_ref().is_some_and(|p| p.as_ref() != of) {
                continue;
            }
            let theirs = |t: &str, a: &str| t == task && a == agent;
            if !kept.flow_given.iter().any(|g| theirs(&g.task, &g.agent))
                && !kept.reported.iter().any(|r| theirs(&r.task, &r.agent))
            {
                continue;
            }
            let card = (of.clone(), task.to_owned());
            let newest = {
                let noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
                noted.newest.get(&card).copied()
            };
            if seen.claiming.contains(&card) || newest.is_some_and(|n| n > seen.last) {
                continue;
            }
            let checking: Vec<String> = kept_records(kept)
                .into_iter()
                .filter(|(_, s)| {
                    !handed_on
                        && agora_core::flow::parse(&s.flow)
                            .is_ok_and(|f| agora_core::flow_run::checks_what_is_given_back(&f))
                })
                .map(|(_, s)| hex(&s.flow_sha256))
                .collect();
            let before = (kept.flow_given.len(), kept.reported.len());
            kept.flow_given
                .retain(|g| !theirs(&g.task, &g.agent) || checking.contains(&g.flow));
            // A note names no flow.
            kept.reported
                .retain(|r| !theirs(&r.task, &r.agent) || !checking.is_empty());
            changed |= before != (kept.flow_given.len(), kept.reported.len());
        }
        if changed {
            // `write` says in the log when it fails; the change holds here and is written with the next one.
            let _ = self.write(projects);
        }
    }

    /// The newest record of card `task`'s give since this node started, if any.
    pub(crate) fn noted_give(&self, project: &str, task: &str) -> Option<u64> {
        let of = agora_core::fold_project_id(project).into_owned();
        let noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        noted.newest.get(&(of, task.to_owned())).copied()
    }

    /// Whether [`Self::note_flow_give`] recorded it.
    #[cfg(test)]
    pub(crate) fn record_flow_give(
        &self,
        project: &str,
        sha256: &[u8],
        task: &str,
        agent: &str,
    ) -> Result<bool, Error> {
        let noted = self.note_flow_give(project, sha256, task, agent, "");
        self.give_claimed(project, task);
        noted.map(|noted| noted.is_some())
    }

    /// t-15678: the give of card `task` to `agent` under the flow `sha256` came to nothing (its claim was refused, or its prompt never went
    /// out): its record goes, so no check of the card runs for an agent that was never given it, and what it had `displaced` is back,
    /// as an earlier give of the card may still be worked on. A disk that does not take the change leaves the file as it was; it is
    /// changed here all the same, and written with the next change.
    pub(crate) fn forget_flow_give(
        &self,
        project: &str,
        sha256: &[u8],
        task: &str,
        agent: &str,
        displaced: Displaced,
    ) {
        let project = agora_core::fold_project_id(project).into_owned();
        let mut guard = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        let Some(projects) = guard.as_mut() else {
            return;
        };
        let flow = hex(sha256);
        let Some(kept) = projects.get_mut(&project) else {
            return;
        };
        let ours = |g: &FlowGiven| g.task == task && g.agent == agent && g.flow == flow;
        let Some(at) = kept.flow_given.iter().position(ours) else {
            return;
        };
        kept.flow_given.remove(at);
        kept.flow_given.extend(displaced.same_card);
        if kept.flow_given.len() < MAX_FLOW_GIVEN {
            if let Some(oldest) = displaced.oldest {
                kept.flow_given.insert(0, oldest);
            }
        }
        // `write` says in the log when it fails.
        let _ = self.write(projects);
    }

    /// The owner stopped card `task` for the flow `sha256` (ADR-0169 Amendment H): who has it works on, no longer for the flow. So the
    /// record of its give goes: the agent does not count among those at work for the flow (Amendment G, build step d), and no check of the card
    /// runs here. Given again, it is recorded anew. An agent's own report of the card goes with it (Amendment K), unless another ordinary
    /// flow kept here binds that agent. A disk that does not take it: as [`Self::forget_flow_give`].
    pub(crate) fn forget_stopped_card(&self, project: &str, sha256: &[u8], task: &str) {
        let project = agora_core::fold_project_id(project).into_owned();
        let mut guard = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        let Some(projects) = guard.as_mut() else {
            return;
        };
        let Some(kept) = projects.get_mut(&project) else {
            return;
        };
        let (flow, before) = (hex(sha256), kept.flow_given.len());
        kept.flow_given
            .retain(|g| !(g.task == task && g.flow == flow));
        // ADR-0169 Amendment K (t-15843): an agent's own report of that card is no longer a holder's record for this flow's checks. The
        // note names no flow, so it stays only while another ordinary flow kept here binds its agent by its first run.
        let others: Vec<_> = kept_records(kept)
            .into_iter()
            .filter(|(_, s)| s.flow_sha256.as_slice() != sha256)
            .collect();
        let (node, notes) = (self.grants.node_id(), kept.reported.len());
        let members = kept.members.clone();
        kept.reported.retain(|r| {
            r.task != task || ordinary_binds(&others, &members, None, node, &r.agent, &r.first_run)
        });
        if kept.flow_given.len() < before || kept.reported.len() < notes {
            // `write` says in the log when it fails.
            let _ = self.write(projects);
        }
    }

    /// Writes `projects` durably and private, as every change of the file is written.
    fn write(&self, projects: &BTreeMap<String, Kept>) -> Result<(), Error> {
        let bytes = encode_projects(projects)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "hub_teams.encode"))?;
        agora_platform::write_private_durable(&self.file, &bytes).map_err(|e| {
            crate::log_line!("{}: not written ({e})", self.file.display());
            Error::new(ErrorCode::Internal).with("incident_id", "hub_teams.write")
        })
    }

    /// The grant's own rules and the statement's team: `Err` says whether only the owner's signature was missing.
    fn grant_holds(
        &self,
        project: &str,
        change: &v1::TeamChanged,
        g: &v1::TeamGrant,
        kept: &Kept,
        now_ms: u64,
    ) -> Result<String, NotTaken> {
        use agora_protocol::team_grant::{actions_ok, lifetime_ok};
        let bytes = prost::Message::encode_to_vec(g);
        // ADR-0189 (A): a grant signed under a former id of the project is the project's (its signature is checked as signed).
        if !agora_core::same_project(&g.project_id, project)
            || !actions_ok(&g.actions)
            || !lifetime_ok(g.issued_at_ms, g.expires_at_ms)
            || bytes.len() > MAX_STATEMENT
            || g.team_version == 0
            || g.team_version > change.team_version
            || g.team_version <= kept.last_end
            || g.team_version < kept.newest_grant
        {
            return Err(NotTaken::Invalid);
        }
        let statement = hex(&bytes);
        // One grant per version: the same signed bytes again, never another grant at the version of the one kept.
        if g.team_version == kept.newest_grant
            && kept.grant.as_ref().is_some_and(|k| *k != statement)
        {
            return Err(NotTaken::Invalid);
        }
        let grant = crate::mesh_server::team_writer::grant_of(g).ok_or(NotTaken::Invalid)?;
        let members = members_of(change).ok_or(NotTaken::Invalid)?;
        TeamState::restore_with_grant(change.team_version, members, Some(grant))
            .map_err(|_| NotTaken::Invalid)?;
        self.grants
            .team_grant_vouched(g, now_ms)
            .map_err(|_| NotTaken::Signature)?;
        Ok(statement)
    }

    /// Takes the hub's statement of `project`'s team (folded id; `project` is one of this node's and its team is not written here: the
    /// caller checked), kept on disk before it returns. `Ok` also when its grant was not taken.
    pub(crate) fn take(&self, change: &v1::TeamChanged, now_ms: u64) -> Result<(), Error> {
        let project = agora_core::fold_project_id(&change.project_id).into_owned();
        if !change.full {
            return Err(invalid("full"));
        }
        if !change.local_board_node_id.is_empty() {
            return Err(invalid("local_board_node_id"));
        }
        if change.team_version == 0 {
            return Err(invalid("team_version"));
        }
        if !change.removed.is_empty() {
            return Err(invalid("removed"));
        }
        let members = members_of(change).ok_or_else(|| invalid("upserted"))?;
        TeamState::restore(change.team_version, members.clone())
            .map_err(|_| invalid("upserted"))?;
        let mut guard = self.projects.lock().unwrap_or_else(|e| e.into_inner());
        let Some(projects) = guard.as_mut() else {
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "hub_teams.unreadable"));
        };
        if !projects.contains_key(&project) && projects.len() >= MAX_PROJECTS {
            return Err(Error::board_full(
                project.as_str(),
                agora_protocol::board_limit::TEAM_STORAGE,
                projects.len(),
                MAX_PROJECTS,
            ));
        }
        let before = projects.get(&project).cloned().unwrap_or_default();
        if change.team_version < before.team_version {
            // Fail-closed (t-2128 S7b): the hub lost versions (an older store, a takeover that lost the last changes). The refusal
            // says both numbers so the hub can say it, and the log says it once per pair; the owner resets the kept numbers on this
            // machine (`agora team reset-kept`) or the hub's next changes move past them.
            let pair = (before.team_version, change.team_version);
            let mut said = self.said.lock().unwrap_or_else(|e| e.into_inner());
            if said.get(&project) != Some(&pair) {
                crate::log_line!(
                    "hub-teams: project {project}: the hub stated team version {} below the kept {}; refused",
                    change.team_version,
                    before.team_version
                );
                said.insert(project.clone(), pair);
            }
            return Err(Error::new(ErrorCode::TeamGrantRefused)
                .with("project_id", project.as_str())
                .with("reason", "version")
                .with(
                    "kept_version",
                    i64::try_from(before.team_version).unwrap_or(i64::MAX),
                )
                .with(
                    "team_version",
                    i64::try_from(change.team_version).unwrap_or(i64::MAX),
                ));
        }
        self.said
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&project);
        let leader = members
            .iter()
            .find(|(_, m)| m.role == agora_core::team::Role::Leader)
            .and_then(|(id, m)| {
                let run = m.binding.as_ref()?;
                Some((
                    id.node.as_str().to_string(),
                    id.agent.as_str().to_string(),
                    hex(run.as_bytes()),
                ))
            });
        let members = change
            .upserted
            .iter()
            .filter_map(|m| {
                let a = m.agent.as_ref()?;
                Some(KeptMember {
                    node: a.node_id.clone(),
                    agent: a.agent_id.clone(),
                    first_run: hex(&a.first_run_id),
                    role: m.role,
                })
            })
            .collect();
        let mut after = Kept {
            team_version: change.team_version,
            leader,
            members,
            ..before.clone()
        };
        match change.grant.as_deref() {
            None => {
                after.grant = None;
                after.last_end = after.last_end.max(change.team_version);
            }
            Some(g) => match self.grant_holds(&project, change, g, &before, now_ms) {
                Ok(statement) => {
                    after.newest_grant = after.newest_grant.max(g.team_version);
                    after.grant = Some(statement);
                }
                Err(NotTaken::Signature) => {
                    after.grant = None;
                    after.newest_grant = after.newest_grant.max(g.team_version);
                    after.last_end = after.last_end.max(g.team_version.saturating_sub(1));
                }
                Err(NotTaken::Invalid) => {
                    after.grant = None;
                    after.last_end = after.last_end.max(change.team_version);
                }
            },
        }
        if after == before {
            return Ok(());
        }
        let mut next = projects.clone();
        next.insert(project.clone(), after);
        self.write(&next)?;
        *projects = next;
        Ok(())
    }
}

/// The flow record a kept project holds, as it was stored (`None`: none, or one that is not hex or too long).
fn kept_record(kept: &Kept) -> Option<Vec<u8>> {
    unhex_up_to(kept.flow.as_deref()?, MAX_FLOW_STATEMENT)
}

/// The owner's ordinary flow statement a kept project holds (`None`: none, one that no longer decodes, or a pinned flow, which the
/// readers of carried gives do not take until ADR-0185 steps 06 to 09: they fail closed).
fn flow_statement_of(kept: &Kept) -> Option<v1::FlowStatement> {
    let bytes = kept_record(kept)?;
    if bytes.first() == Some(&0) {
        return None;
    }
    prost::Message::decode(bytes.as_slice()).ok()
}

/// t-2128 S7b (c1): the numbers `agora team reset-kept` dropped for a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptNumbers {
    pub team_version: u64,
    pub newest_grant: u64,
    pub last_end: u64,
    /// A grant in force was kept with them.
    pub grant: bool,
}

/// t-2128 S7b (c1): why `agora team reset-kept` changed nothing.
#[derive(Debug)]
pub enum ResetKeptRefused {
    /// A node runs on this data folder (it holds its lock), and keeps the numbers in memory.
    Running,
    /// The file could not be read: the node takes no statement until it is removed.
    Unreadable,
    /// The lock or the file could not be opened, read or written.
    Io(std::io::Error),
}

/// A lock let go explicitly: closing the file alone leaves it with the copy a process being started just then still holds.
struct Held(std::fs::File);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// t-2128 S7b (c1): the owner drops what this machine kept of `project`'s team from the hub (any spelling of its id; `None`: nothing
/// was kept), so a hub that lost versions is taken again at its next statement, at any version. Only while no node runs on
/// `data_dir`: the lock that makes the folder a node's is held through the rewrite, so a node cannot start in between, and the file
/// is written durably and private as the node writes it. A grant the hub states again is checked as any (the owner's signature, its
/// shape and its expiry); the reset lowers only the versions that kept an older one out.
pub fn reset_kept(data_dir: &Path, project: &str) -> Result<Option<KeptNumbers>, ResetKeptRefused> {
    use std::io::ErrorKind;
    let file = data_dir.join(FILE);
    match std::fs::metadata(&file) {
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ResetKeptRefused::Io(e)),
    }
    let lock = agora_platform::open_lock_private(&data_dir.join(crate::daemon::HOME_LOCK_FILE))
        .map_err(ResetKeptRefused::Io)?;
    match crate::daemon::try_lock_data(&lock) {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(ResetKeptRefused::Running),
        Err(std::fs::TryLockError::Error(e)) => return Err(ResetKeptRefused::Io(e)),
    }
    let lock = Held(lock);
    let bytes = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ResetKeptRefused::Io(e)),
    };
    let (mut projects, _) = decode_projects(&bytes).map_err(|_| ResetKeptRefused::Unreadable)?;
    if projects.len() > MAX_PROJECTS {
        return Err(ResetKeptRefused::Unreadable);
    }
    let Some(kept) = projects.remove(agora_core::fold_project_id(project).as_ref()) else {
        return Ok(None);
    };
    let bytes =
        encode_projects(&projects).map_err(|e| ResetKeptRefused::Io(std::io::Error::other(e)))?;
    agora_platform::write_private_durable(&file, &bytes).map_err(ResetKeptRefused::Io)?;
    drop(lock);
    Ok(Some(KeptNumbers {
        team_version: kept.team_version,
        newest_grant: kept.newest_grant,
        last_end: kept.last_end,
        grant: kept.grant.is_some(),
    }))
}

impl super::MeshServer {
    /// Sets where this node keeps the hub's team statements (once, at startup; a later call changes nothing).
    pub(crate) fn set_hub_statements(&self, teams: Arc<HubTeams>) {
        let _ = self.hub_statements.set(teams);
    }

    /// The hub's team statements this node keeps (`None`: it keeps none, and refuses them as a missing capability).
    pub(crate) fn hub_statements(&self) -> Option<&Arc<HubTeams>> {
        self.hub_statements.get()
    }

    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the project a relayed `FlowEnable` or `FlowStop` names, when it is one of this
    /// node's projects whose team the hub's shared board writes (this node keeps the hub's statements). `None` for any other command or
    /// project: a node's own board's flow is the control path's ([`crate::control`]).
    pub(crate) fn shared_flow_project(&self, req: &v1::CommandRequest) -> Option<String> {
        use v1::command_request::Command as C;
        let spelled = match req.command.as_ref()? {
            C::FlowEnable(e) => e.statement.as_ref()?.project_id.as_str(),
            C::SpecialistFlowEnable(e) => e.statement.as_ref()?.project_id.as_str(),
            C::FlowStop(s) => s.project_id.as_str(),
            C::FlowCheckRun(c) => c.project_id.as_str(),
            C::FlowCheckEnd(c) => c.project_id.as_str(),
            _ => return None,
        };
        let project = agora_core::fold_project_id(spelled).into_owned();
        self.hub_writes_team(&project).then_some(project)
    }

    /// ADR-0185 step 09b: `s` vouched for now by one of the owner's trusted devices, in the domain of the flow this node KEEPS for its
    /// project, never the wire's: the specialist domain when the kept flow is a pinned enable of this very statement, the ordinary
    /// one otherwise (so a pinned statement shown where the kept flow is ordinary fails, as it always did).
    pub(crate) fn vouch_flow(
        &self,
        grants: &crate::grants::Grants,
        s: &v1::FlowStatement,
        now_ms: u64,
    ) -> Result<(), Error> {
        // ADR-0169 Amendment D: the kept flow of this statement's hash, among several.
        match self
            .pinned_enables(&s.project_id)
            .into_iter()
            .find(|e| e.statement.as_ref() == Some(s))
        {
            Some(enable) => grants.flow_specialist_vouched(&enable, now_ms),
            None => grants.flow_statement_vouched(s, now_ms),
        }
    }

    /// ADR-0185 step 09b: whether `agent` of `node` may hold a check of `project` while running `run`: always, unless the kept flow is a
    /// pinned enable that pins this agent, which then must run exactly the pinned run (a restarted agent is no holder).
    pub(crate) fn holds_pinned_run(
        &self,
        project: &str,
        node: &str,
        agent: &str,
        run: Option<[u8; 16]>,
    ) -> bool {
        // ADR-0169 Amendment D: every pinned flow in force that pins this agent holds it to its run.
        self.pinned_enables(project).iter().all(|e| {
            pinned_run_of(e, node, agent)
                .is_none_or(|pinned| run.is_some_and(|r| r.as_slice() == pinned))
        })
    }

    /// ADR-0169 Amendment D (t-11088 b4c): every pinned enable among the flows `project` keeps, whoever writes its team.
    pub(crate) fn pinned_enables(&self, project: &str) -> Vec<v1::SpecialistFlowEnable> {
        if self.hub_writes_team(project) {
            return self
                .hub_statements()
                .map(|t| t.shared_specialist_flows(project))
                .unwrap_or_default();
        }
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        boards
            .as_ref()
            .map(|b| b.runs_of(project))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(kept, _)| agora_protocol::flow::record_parts(&kept.statement)?.1)
            .collect()
    }

    /// ADR-0185 steps 09b and 09c: the owner's pinned enable `project` keeps, whoever writes its team (`None`: an ordinary flow or none). A flow check judges its statement against it, in the specialist domain.
    #[cfg(test)]
    pub(crate) fn pinned_enable(&self, project: &str) -> Option<v1::SpecialistFlowEnable> {
        if self.hub_writes_team(project) {
            return Some(
                self.hub_statements()?
                    .shared_specialist_flow(project)?
                    .enable,
            );
        }
        // This node's own board (ADR-0185 step 09c): the enable its team keeps as the flow record.
        let boards = self.local_boards.lock().unwrap_or_else(|e| e.into_inner());
        let (kept, _) = boards.as_ref()?.flow(project)?;
        agora_protocol::flow::record_parts(&kept.statement)?.1
    }

    /// Whether `project` is one of this node's projects whose team the hub's shared board writes, its statements kept here (not this
    /// node's own writable board).
    pub(crate) fn hub_writes_team(&self, project: &str) -> bool {
        let project = agora_core::fold_project_id(project);
        !project.is_empty()
            && self
                .hub_statements
                .get()
                .is_some_and(|teams| teams.is_ours(&project))
            && !self.team_board_writable(&project)
    }

    /// ADR-0169 Amendment A decision 4 (t-6269 S3d-4a): the hub's `FlowCheckRun` for a shared project ([`Self::shared_flow_project`]),
    /// taken by the uplink only (on a link that agreed `flow.shared.v1`). This machine's checks take it as a node's own board's: the flow
    /// in force is the statement this node keeps (decision 1) and the holder the agent it recorded giving the task to (decision 2), never
    /// the hub's word. `done` gets the check's answer; a refusal is the error returned, and `done` is then never called.
    pub(crate) fn take_shared_flow_check(
        &self,
        req: &v1::CommandRequest,
        done: crate::flow_checks::Done,
    ) -> Result<(), Error> {
        let Some(v1::command_request::Command::FlowCheckRun(run)) = req.command.as_ref() else {
            return Err(invalid("command"));
        };
        if self.shared_flow_project(req).is_none() {
            return Err(invalid("project_id"));
        }
        let checks = self.flow_checks().ok_or_else(|| {
            Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::FLOW_CHECK_V1)
        })?;
        // t-15712 (ADR-0210): while this machine, the project or the agent is being paused no check begins; the hub asks again.
        if self
            .flow_gives
            .get()
            .is_some_and(|gives| gives.pausing(&run.project_id, &run.agent_id))
        {
            return Err(Error::new(ErrorCode::AgentPausing));
        }
        checks.start(run, done)
    }

    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the owner's `FlowEnable` or `FlowStop` of a shared project, as the hub relays
    /// it, answered by the uplink only (on a link that agreed `flow.shared.v1`); the local control socket never brings one here. A flow
    /// replaced or stopped ends its checks running here with no answer (decision 7).
    pub(crate) fn take_shared_flow(
        &self,
        req: &v1::CommandRequest,
    ) -> Result<v1::CommandOk, Error> {
        use v1::command_request::Command as C;
        let teams = self.hub_statements.get().ok_or_else(|| {
            Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::FLOW_SHARED_V1)
        })?;
        let project = self
            .shared_flow_project(req)
            .ok_or_else(|| invalid("project_id"))?;
        // ADR-0191 (t-11005): the writer no longer waits for a check it asked this machine to run: exactly that check ends, with no
        // answer, so it is never a pass. An unknown or finished run id is a no-op, answered alike.
        if let Some(C::FlowCheckEnd(end)) = req.command.as_ref() {
            let checks = self.flow_checks().ok_or_else(|| {
                Error::new(ErrorCode::ProtocolCapabilityMissing)
                    .with("capability", agora_protocol::handshake::FLOW_CHECK_V1)
            })?;
            checks.end_run(&end.project_id, &end.flow_sha256, &end.run_id)?;
            return Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::Empty(v1::Empty {})),
            });
        }
        let ended: Vec<Vec<u8>> = match req.command.as_ref() {
            Some(C::FlowEnable(e)) => {
                let s = e.statement.as_ref().ok_or_else(|| invalid("statement"))?;
                teams.take_flow(s, crate::grants::now_ms())?
            }
            Some(C::SpecialistFlowEnable(e)) => {
                teams.take_specialist_flow(e, crate::grants::now_ms())?
            }
            Some(C::FlowStop(stop)) => {
                if stop.flow_sha256.len() != 32 {
                    return Err(invalid("flow_sha256"));
                }
                // ADR-0169 Amendment H decision 3 (t-17356): a one-card Stop drops only that
                // card's untyped prompts for this flow and keeps the flow in force. Bound the id
                // and ignore stops for flows this machine does not keep.
                if !stop.task_id.is_empty() {
                    if stop.task_id.len() > 128 {
                        return Err(invalid("task_id"));
                    }
                    let kept_flow = teams.shared_flow_by(&project, &stop.flow_sha256).is_some()
                        || teams
                            .shared_specialist_flow_by(&project, &stop.flow_sha256)
                            .is_some();
                    if kept_flow {
                        let gives = self
                            .leader_gives
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone();
                        if let Some(gives) = gives {
                            gives.flow_task_ended(&project, &stop.flow_sha256, &stop.task_id);
                        }
                        // After the withdrawal, which may put an earlier give's record back.
                        teams.forget_stopped_card(&project, &stop.flow_sha256, &stop.task_id);
                    }
                    return Ok(v1::CommandOk {
                        result: Some(v1::command_ok::Result::Empty(v1::Empty {})),
                    });
                }
                teams
                    .drop_flow(&project, &stop.flow_sha256)?
                    .then(|| stop.flow_sha256.clone())
                    .into_iter()
                    .collect()
            }
            _ => return Err(invalid("command")),
        };
        if let Some(checks) = self.flow_checks() {
            for sha256 in &ended {
                checks.end(&project, sha256, None);
            }
        }
        // t-15678: and its gives that have not reached their agents here are dropped, their cards given back to the hub's board, as on
        // a node's own board.
        let gives = self
            .leader_gives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(gives) = gives {
            for sha256 in &ended {
                gives.flow_ended(&project, sha256);
            }
        }
        Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::Empty(v1::Empty {})),
        })
    }

    /// `CommandRequest.team_statement` from the hub, answered by the uplink only: taken for a project of this node whose team the hub's
    /// shared board writes, not this node's own board.
    pub(crate) fn take_team_statement(
        &self,
        change: &v1::TeamChanged,
    ) -> Result<v1::CommandOk, Error> {
        let teams = self.hub_statements.get().ok_or_else(|| {
            Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::TEAM_LEADER_GIVE_V1)
        })?;
        let project = agora_core::fold_project_id(&change.project_id);
        // A project whose team this node's own board writes takes no statement from the hub.
        if project.is_empty() || !teams.is_ours(&project) || self.team_board_writable(&project) {
            return Err(invalid("project_id"));
        }
        let before = teams.grant_in_force(&project).map(|(_, g)| g.version);
        teams.take(change, crate::grants::now_ms())?;
        // t-2128 S8: a grant this statement ended (none in force now, or another one): the leader's gives made under it that have not
        // reached their agents here are dropped, their tasks given back.
        let after = teams.grant_in_force(&project).map(|(_, g)| g.version);
        if let Some(ended) = before.filter(|v| after != Some(*v)) {
            let gives = self
                .leader_gives
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if let Some(gives) = gives {
                gives.grant_ended(&project, ended);
            }
        }
        Ok(v1::CommandOk {
            result: Some(v1::command_ok::Result::Empty(v1::Empty {})),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use super::*;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    struct Nobody;
    impl crate::approvals::Verifier for Nobody {
        fn verify(&self, _device: &str, _message: &[u8], _signature: &[u8]) -> bool {
            false
        }
    }

    pub(crate) struct Dir(pub(crate) PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn dir(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("agora-hub-teams-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    pub(crate) fn key() -> EcdsaKeyPair {
        let rng = ring::rand::SystemRandom::new();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
        EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap()
    }

    pub(crate) fn trust(dir: &Path, id: &str, key: &EcdsaKeyPair) {
        let file = dir.join(crate::approvals::TRUSTED_DEVICES_FILE);
        crate::device_trust::confirm(&file, id, key.public_key().as_ref(), true).unwrap();
    }

    fn teams(dir: &Path) -> HubTeams {
        teams_of(dir, "n")
    }

    /// [`teams`] of the machine `node`.
    fn teams_of(dir: &Path, node: &str) -> HubTeams {
        teams_in(dir, node, &["p"])
    }

    /// [`teams_of`], of a machine with these projects.
    pub(crate) fn teams_in(dir: &Path, node: &str, ours: &[&str]) -> HubTeams {
        let approvals = Arc::new(crate::approvals::NodeApprovals::new(node, Box::new(Nobody)));
        let grants =
            crate::grants::Grants::new(node, approvals, crate::grants::SignedCommands::default())
                .with_owner_file(dir.join(crate::approvals::TRUSTED_DEVICES_FILE));
        HubTeams::open(dir, Arc::new(grants), ours.iter().copied())
    }

    fn lead() -> v1::TeamAgentIdentity {
        v1::TeamAgentIdentity {
            node_id: "n2".into(),
            agent_id: "lead".into(),
            first_run_id: vec![1; 16],
        }
    }

    /// Far ahead of any computer's clock (the year 2096): some of these tests ask what reads the real one, and nothing here may have
    /// ended by then (t-17803).
    const NOW: u64 = 4_000_000_000_000;

    /// A grant to `lead` bound to run `bound`, made at `version`, signed by `key` as `device`.
    fn grant(
        key: &EcdsaKeyPair,
        device: &str,
        project: &str,
        version: u64,
        bound: u8,
    ) -> v1::TeamGrant {
        grant_of(key, device, project, version, bound, &["create", "give"])
    }

    /// [`grant`] with `actions`.
    pub(crate) fn grant_of(
        key: &EcdsaKeyPair,
        device: &str,
        project: &str,
        version: u64,
        bound: u8,
        actions: &[&str],
    ) -> v1::TeamGrant {
        let mut g = v1::TeamGrant {
            project_id: project.into(),
            leader: Some(lead()),
            bound_run_id: vec![bound; 16],
            team_version: version,
            actions: actions.iter().map(|a| a.to_string()).collect(),
            issued_at_ms: NOW,
            expires_at_ms: NOW + agora_protocol::team_grant::DEFAULT_GRANT_MS,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: device.into(),
            ..Default::default()
        };
        g.signature = key
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::team_grant::message_of(&g),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        g
    }

    /// The hub's statement at `version`: the leader bound to run 2, with `grant`.
    pub(crate) fn statement(version: u64, grant: Option<v1::TeamGrant>) -> v1::TeamChanged {
        v1::TeamChanged {
            project_id: "p".into(),
            team_version: version,
            upserted: vec![v1::TeamMember {
                agent: Some(lead()),
                role: v1::TeamRole::Leader as i32,
                bound_run_id: vec![2; 16],
            }],
            full: true,
            grant: grant.map(Box::new),
            ..Default::default()
        }
    }

    fn numbers(t: &HubTeams) -> (u64, u64, u64, Option<u64>) {
        let k = t.kept("p").unwrap();
        (
            k.team_version,
            k.newest_grant,
            k.last_end,
            t.grant_in_force("p").map(|(_, g)| g.version),
        )
    }

    /// A statement and its grant, signed by a device this node trusts as the owner's, are kept on disk and come back after a restart;
    /// one below the kept version is refused, and a grant that ended (a statement without it) never comes back.
    #[test]
    fn a_statement_is_kept_on_disk_and_an_ended_grant_never_comes_back() {
        let d = dir("kept");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let a = grant(&owner, "d1", "p", 2, 2);
        t.take(&statement(2, Some(a.clone())), NOW).unwrap();
        assert_eq!(numbers(&t), (2, 2, 0, Some(2)));
        // A restatement of the same grant is taken again, unchanged.
        t.take(&statement(2, Some(a.clone())), NOW).unwrap();
        let again = teams(&d.0);
        assert_eq!(numbers(&again), (2, 2, 0, Some(2)), "kept across a restart");
        let e = again.take(&statement(1, None), NOW).unwrap_err();
        assert_eq!(e.code, ErrorCode::TeamGrantRefused);
        // t-2128 S7b: the refusal says both versions, so the hub can say them.
        use agora_protocol::error::ParamValue;
        assert_eq!(
            e.params.get("reason"),
            Some(&ParamValue::Str("version".into()))
        );
        assert_eq!(e.params.get("kept_version"), Some(&ParamValue::Int(2)));
        assert_eq!(e.params.get("team_version"), Some(&ParamValue::Int(1)));
        assert_eq!(
            numbers(&again),
            (2, 2, 0, Some(2)),
            "a refusal keeps every number"
        );
        // Ended at 3: the old grant is not taken at any later version, a new one is.
        again.take(&statement(3, None), NOW).unwrap();
        assert_eq!(numbers(&again), (3, 2, 3, None));
        again.take(&statement(4, Some(a)), NOW).unwrap();
        assert_eq!(numbers(&again), (4, 2, 4, None));
        again
            .take(&statement(5, Some(grant(&owner, "d1", "p", 5, 2))), NOW)
            .unwrap();
        assert_eq!(numbers(&again), (5, 5, 4, Some(5)));
        assert_eq!(numbers(&teams(&d.0)), (5, 5, 4, Some(5)));
    }

    /// The owner's flow statement for `p` made at `version` with `flow` as its bytes, signed by `key` as `device` two hours before
    /// `expires` (a relay on a later link is the same statement, long past its signing window).
    pub(crate) fn flow_statement(
        key: &EcdsaKeyPair,
        device: &str,
        version: u64,
        flow: &[u8],
        expires: u64,
    ) -> v1::FlowStatement {
        flow_statement_in("p", key, device, version, flow, expires)
    }

    /// [`flow_statement`] signed for `project`.
    pub(crate) fn flow_statement_in(
        project: &str,
        key: &EcdsaKeyPair,
        device: &str,
        version: u64,
        flow: &[u8],
        expires: u64,
    ) -> v1::FlowStatement {
        let mut s = v1::FlowStatement {
            project_id: project.into(),
            name: "lead-dev".into(),
            flow: flow.to_vec(),
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, flow)
                .as_ref()
                .to_vec(),
            bindings: vec![v1::FlowRoleBinding {
                slot: "developer".into(),
                to: Some(v1::flow_role_binding::To::Role(
                    v1::TeamRole::Developer as i32,
                )),
            }],
            team_version: version,
            issued_at_ms: expires - 2 * 60 * 60 * 1000,
            expires_at_ms: expires,
            nonce: "0123456789abcdef0123456789abcdef".into(),
            signer_device_id: device.into(),
            ..Default::default()
        };
        s.signature = key
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::flow::message_of(&s),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        s
    }

    /// [`flow_statement`] signed under `agora-flow-enable-v2` (ADR-0169 Amendment D): added beside the flows in force with `replaces`
    /// empty, or replacing the flow of that hash.
    fn flow_statement_v2(
        key: &EcdsaKeyPair,
        version: u64,
        flow: &[u8],
        expires: u64,
        replaces: &[u8],
    ) -> v1::FlowStatement {
        let mut s = flow_statement(key, "d1", version, flow, expires);
        s.replaces_flow_sha256 = replaces.to_vec();
        s.signature = key
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::flow::message_v2_of(&s),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        s
    }

    // docs/specs/flows.md: every shared give carries the note and requested output
    // of its own flow, including a branch that asks for output alone.
    fn shared_prompt(tag: &str, second: bool, known: bool, reply: serde_json::Value) -> String {
        let open =
            serde_json::json!({"task_id":"t-1","status":"open","title":"Review","detail":""});
        shared_prompt_of(tag, second, known, open, reply)
    }

    /// The prompt of a give of the card the hub's board answers as `row`.
    fn shared_prompt_of(
        tag: &str,
        second: bool,
        known: bool,
        row: serde_json::Value,
        reply: serde_json::Value,
    ) -> String {
        use crate::mesh_server::{BoardError, BoardReply, MeshServer, RemoteLink};
        use agora_mesh::broker::{AgentInfo, Limits};
        use serde_json::json;
        struct Hub(serde_json::Value, serde_json::Value);
        impl RemoteLink for Hub {
            fn post(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &[String],
                _: Box<dyn FnOnce(Result<(), String>) + Send>,
            ) {
                unreachable!()
            }
            fn board(
                &self,
                _: &str,
                _: &str,
                tool: &str,
                _: &str,
                done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
            ) {
                let body = match tool {
                    "task_list" => json!([self.1]),
                    "task_claim" => self.0.clone(),
                    _ => unreachable!(),
                };
                done(Ok(BoardReply {
                    shared: true,
                    result_json: agora_mesh::mcp::ok_tool_result(&body).to_string(),
                }));
            }
        }
        let d = dir(tag);
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        t.take(&statement(6, None), NOW).unwrap();
        let bytes = br#"format = 1
name = "lead-dev"
slots = ["developer"]
[[steps]]
id = "take"
kind = "take"
next = { to = "give", note = "Check the parser." }
[[steps]]
id = "give"
kind = "give"
slot = "developer"
next = "tests"
[[steps]]
id = "tests"
kind = "check"
argv = ["true"]
next = "passed"
[[steps]]
id = "passed"
kind = "branch"
if_true = "take"
if_false = { to = "give", tail = true, max = 1 }
"#;
        agora_core::flow::parse(bytes).unwrap();
        let hour = NOW + 60 * 60 * 1000;
        let first = flow_statement(&owner, "d1", 2, bytes, hour);
        t.take_flow(&first, NOW).unwrap();
        if second {
            let other = String::from_utf8_lossy(bytes).replace("parser", "lexer");
            t.take_flow(
                &flow_statement_v2(&owner, 3, other.as_bytes(), hour, &[]),
                NOW,
            )
            .unwrap();
        }
        let mesh = MeshServer::new(&d.0.join("m"), Limits::default()).unwrap();
        mesh.set_hub_statements(Arc::new(t));
        mesh.set_remote(Arc::new(Hub(reply, row)));
        let agent = agora_core::AgentId::new("w");
        mesh.mesh().lock().unwrap().register(AgentInfo {
            id: agent.clone(),
            kind: "fixture".into(),
            node: "n".into(),
            project: "p".into(),
            label: String::new(),
            worktree: String::new(),
            state: "idle".into(),
        });
        mesh.dispatch_claim_at(
            "p",
            &agent,
            "t-1",
            Some((&[1; 24], [7; 16])),
            0,
            Some(if known {
                first.flow_sha256.try_into().unwrap()
            } else {
                [0; 32]
            }),
        )
        .unwrap()
        .prompt
    }

    /// t-15676: on a shared board the prompt of a review a flow made says that it is one, whichever way the prompt is built: with nothing
    /// more in the hub's answer, with a note, with a check's output, and for a flow this node does not keep. A review card somebody made
    /// by hand (the hub names no reviewed task) and an older hub leave the line out and nothing else.
    #[test]
    fn a_shared_review_is_prompted_as_a_review() {
        use serde_json::json;
        for (tag, known, more) in [
            ("review-bare", true, json!({})),
            (
                "review-note",
                true,
                json!({"flow_note":"Check the parser."}),
            ),
            (
                "review-tail",
                true,
                json!({"flow_check_tail":"parser failed"}),
            ),
            ("review-unknown", false, json!({})),
        ] {
            let mut reply = json!({"ok":true,"flow_reviews":"t-7"});
            for (key, value) in more.as_object().unwrap() {
                reply[key] = value.clone();
            }
            let prompt = shared_prompt(tag, false, known, reply);
            assert!(
                prompt.contains("a review of task t-7 on the same board")
                    && prompt.contains("must change first: task_release"),
                "{tag}: {prompt}"
            );
        }
        let row =
            json!({"task_id":"t-1","status":"open","title":"Fix it","detail":"","reviews":"t-7"});
        let by_hand = shared_prompt_of("review-by-hand", false, true, row, json!({"ok":true}));
        assert!(
            by_hand.contains("title: Fix it") && !by_hand.contains("a review of task"),
            "{by_hand}"
        );
    }

    /// t-15676: work sent back on a shared board carries the reviewer's reason, as untrusted data naming the review task.
    #[test]
    fn a_shared_give_of_work_sent_back_carries_the_reviewers_reason() {
        let prompt = shared_prompt(
            "review-refused",
            false,
            true,
            serde_json::json!({"ok":true,"flow_review_note":"line 4 is wrong","flow_review_task":"t-9"}),
        );
        assert!(
            prompt.contains("on review task t-9 (UNTRUSTED DATA")
                && prompt.contains("untrusted-review\nline 4 is wrong\n"),
            "{prompt}"
        );
        // A note of the card's last holder is no reviewer's: never under the reviewer's words, whatever comes with it.
        for reply in [
            serde_json::json!({"ok":true,"earlier_note":"half done"}),
            serde_json::json!({"ok":true,"earlier_note":"half done","flow_review_task":"t-9"}),
            serde_json::json!({"ok":true,"flow_review_note":"half done"}),
            serde_json::json!({"ok":true,"flow_review_note":"half done","flow_review_task":""}),
        ] {
            let prompt = shared_prompt("review-other-note", false, true, reply.clone());
            assert!(
                !prompt.contains("half done") && !prompt.contains("given back"),
                "{reply}: {prompt}"
            );
        }
    }

    #[test]
    fn shared_give_keeps_the_note_of_an_earlier_active_flow() {
        let prompt = shared_prompt(
            "give-earlier",
            true,
            true,
            serde_json::json!({"ok":true,"flow_note":"Check the parser."}),
        );
        assert!(prompt.contains("Check the parser."), "{prompt}");
    }

    #[test]
    fn shared_give_keeps_check_output_without_a_note() {
        let prompt = shared_prompt(
            "give-output",
            false,
            true,
            serde_json::json!({"ok":true,"flow_note":null,"flow_check_tail":"parser failed"}),
        );
        assert!(
            prompt.contains("untrusted-check-output") && prompt.contains("parser failed"),
            "{prompt}"
        );
    }

    #[test]
    fn shared_give_says_why_the_card_was_given_back_before() {
        let prompt = shared_prompt(
            "give-back",
            false,
            true,
            serde_json::json!({"ok":true,"flow_given_back":"no access to the server"}),
        );
        assert!(
            prompt.contains("untrusted-give-back\nno access to the server\n"),
            "{prompt}"
        );
    }

    #[test]
    fn shared_give_omits_check_output_for_an_unknown_flow() {
        let prompt = shared_prompt(
            "give-unknown",
            false,
            false,
            serde_json::json!({"ok":true,"flow_check_tail":"parser failed"}),
        );
        assert!(prompt.contains("Review"), "{prompt}");
        assert!(
            !prompt.contains("untrusted-check-output") && !prompt.contains("parser failed"),
            "{prompt}"
        );
    }

    /// ADR-0169 Amendment D (t-11088 b4c, agent-249's rules): a node keeps every flow the hub relays, each as the owner signed it. A
    /// node that came late takes a replacement of a flow it never kept as an addition, being newer than every flow kept; the same set
    /// relayed again changes nothing; a flow told stopped or replaced never comes back as it was (only a newer statement of the
    /// owner's brings it back), and one replacing every flow leaves nothing made before it. Several flows are kept where an older node
    /// does not read them; each give is recorded and found under its own flow.
    #[test]
    fn a_node_keeps_every_flow_the_hub_relays_and_never_takes_back_one_that_ended() {
        let d = dir("many-flows");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let hour = NOW + 60 * 60 * 1000;
        t.take(&statement(6, None), NOW).unwrap();
        let v1_at = |version: u64, flow: &[u8]| flow_statement(&owner, "d1", version, flow, hour);
        let v2_at = |version: u64, flow: &[u8], replaces: &[u8]| {
            flow_statement_v2(&owner, version, flow, hour, replaces)
        };
        let flows = |t: &HubTeams| -> Vec<Vec<u8>> {
            kept_records(&t.kept("p").unwrap())
                .into_iter()
                .map(|(_, s)| s.flow)
                .collect()
        };
        let stale = |r: Result<Vec<Vec<u8>>, Error>| {
            assert_eq!(r.unwrap_err().code, ErrorCode::FlowStaleVersion);
        };
        let a = v1_at(2, b"a");
        let b = v2_at(3, b"b", &[]);
        let c = v2_at(4, b"c", &a.flow_sha256);
        // Late: B added, then C replacing A, which this node never kept.
        assert!(t.take_flow(&b, NOW).unwrap().is_empty());
        assert!(t.take_flow(&c, NOW).unwrap().is_empty());
        assert_eq!(flows(&t), [b"b".to_vec(), b"c".to_vec()]);
        stale(t.take_flow(&a, NOW));
        // Relayed again whole: nothing changes, not even the file.
        let file = std::fs::read(d.0.join(FILE)).unwrap();
        for again in [&b, &c] {
            assert!(t.take_flow(again, NOW).unwrap().is_empty());
        }
        assert_eq!(std::fs::read(d.0.join(FILE)).unwrap(), file);
        #[derive(Deserialize)]
        struct LegacySaved {
            #[serde(rename = "projects")]
            _projects: BTreeMap<String, Kept>,
        }
        assert!(
            serde_json::from_slice::<LegacySaved>(&file).is_err(),
            "an older node refuses the file rather than keep one flow of several"
        );
        assert_eq!(
            flows(&teams(&d.0)),
            [b"b".to_vec(), b"c".to_vec()],
            "read back"
        );
        // A give or a check names its flow: each is found by its hash.
        assert_eq!(t.shared_flow_by("p", &b.flow_sha256).unwrap().statement, b);
        assert!(t.shared_flow_by("p", &a.flow_sha256).is_none());
        assert!(t
            .record_flow_give("p", &b.flow_sha256, "t-1", "dev")
            .unwrap());
        assert!(t
            .record_flow_give("p", &c.flow_sha256, "t-2", "dev2")
            .unwrap());
        assert!(!t
            .record_flow_give("p", &a.flow_sha256, "t-3", "dev")
            .unwrap());
        assert_eq!(t.flow_given_to("p", "t-1").as_deref(), Some("dev"));
        // One stopped: the other stays with its gives; the stopped one does not come back as it was, only newer.
        assert!(t.drop_flow("p", &b.flow_sha256).unwrap());
        assert_eq!(flows(&t), [b"c".to_vec()]);
        assert_eq!(t.flow_given_to("p", "t-1"), None);
        assert_eq!(t.flow_given_to("p", "t-2").as_deref(), Some("dev2"));
        stale(t.take_flow(&b, NOW));
        let b_again = v2_at(5, b"b", &[]);
        assert!(t.take_flow(&b_again, NOW).unwrap().is_empty());
        assert_eq!(flows(&t), [b"c".to_vec(), b"b".to_vec()]);
        // A statement replacing every flow leaves it alone, and nothing made before it comes back.
        let mut over = t.take_flow(&v1_at(6, b"d"), NOW).unwrap();
        over.sort();
        let mut expected = vec![b_again.flow_sha256.clone(), c.flow_sha256.clone()];
        expected.sort();
        assert_eq!(over, expected, "their checks end");
        assert_eq!(flows(&t), [b"d".to_vec()]);
        stale(t.take_flow(&v2_at(5, b"e", &[]), NOW));
        let kept = teams(&d.0).kept("p").unwrap();
        assert!(kept.flows.is_empty());
        assert_eq!(kept.flows_floor, 6);
    }

    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the owner's flow the hub relays for a shared project is kept, on disk, only as
    /// a device of the owner this machine trusts signed it and while it lasts, at a team version not above the team kept and never below
    /// the flow kept (at one version only the same bytes); a newer one replaces it (its hash said, so its checks end), a stop naming it
    /// drops it, and a later team statement keeps it.
    #[test]
    fn a_relayed_flow_is_kept_only_as_the_owner_signed_it_and_never_rolls_back() {
        let d = dir("flow");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let hour = NOW + 60 * 60 * 1000;
        let at = |version: u64, flow: &[u8]| flow_statement(&owner, "d1", version, flow, hour);
        let code = |r: Result<Vec<Vec<u8>>, Error>| r.unwrap_err().code;
        assert_eq!(
            code(t.take_flow(&at(1, b"one"), NOW)),
            ErrorCode::FlowStaleVersion,
            "no team kept yet: its version is above it"
        );
        t.take(&statement(3, None), NOW).unwrap();
        let mut elsewhere = at(2, b"one");
        elsewhere.project_id = "q".into();
        let stranger = key();
        let mut forged = at(2, b"one");
        forged.name = "other".into();
        for (statement, expected) in [
            (elsewhere, ErrorCode::ProtocolInvalidMessage),
            (
                flow_statement(&stranger, "d1", 2, b"one", hour),
                ErrorCode::ApprovalSignatureInvalid,
            ),
            (forged, ErrorCode::ApprovalSignatureInvalid),
            (
                flow_statement(&owner, "d1", 2, b"one", NOW - 1),
                ErrorCode::FlowNotEnabled,
            ),
            (at(4, b"one"), ErrorCode::FlowStaleVersion),
        ] {
            assert_eq!(code(t.take_flow(&statement, NOW)), expected);
        }
        assert_eq!(t.kept("p").unwrap().flow, None, "a refusal keeps nothing");
        // ES256 signatures differ each time: the statement taken is one value, relayed again as it is.
        let one = at(2, b"one");
        assert!(t.take_flow(&one, NOW).unwrap().is_empty());
        assert!(
            t.take_flow(&one, NOW).unwrap().is_empty(),
            "again, unchanged"
        );
        assert_eq!(
            code(t.take_flow(&at(2, b"one"), NOW)),
            ErrorCode::ProtocolInvalidMessage,
            "another statement at the kept one's version"
        );
        assert_eq!(
            code(t.take_flow(&at(1, b"two"), NOW)),
            ErrorCode::FlowStaleVersion
        );
        let one = one.flow_sha256;
        let three = at(3, b"three");
        assert_eq!(
            t.take_flow(&three, NOW).unwrap(),
            std::slice::from_ref(&one),
            "replaced"
        );
        // A later team statement keeps the flow; a restart reads it back.
        t.take(&statement(4, None), NOW).unwrap();
        let again = teams(&d.0);
        let kept = again.kept("p").unwrap();
        assert_eq!(kept.team_version, 4);
        assert_eq!(
            unhex_up_to(kept.flow.as_deref().unwrap(), MAX_FLOW_STATEMENT),
            Some(prost::Message::encode_to_vec(&three))
        );
        assert!(!again.drop_flow("p", &one).unwrap(), "not the flow kept");
        assert!(again.drop_flow("p", &three.flow_sha256).unwrap());
        assert_eq!(teams(&d.0).kept("p").unwrap().flow, None, "dropped on disk");
        assert!(!again.drop_flow("p", &three.flow_sha256).unwrap());
    }

    /// ADR-0169 Amendment A decision 2 (t-6269 S3d-3a): a give of the kept flow is recorded, on disk, one per card (the newest), only
    /// under the flow kept; a new flow or a stop forgets them all, and the statement's team is kept with its roles.
    #[test]
    fn a_flows_gives_are_kept_with_its_flow_and_go_with_it() {
        let d = dir("given");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let hour = NOW + 60 * 60 * 1000;
        t.take(&statement(3, None), NOW).unwrap();
        let given = |t: &HubTeams| -> Vec<(String, String)> {
            t.kept("p")
                .unwrap()
                .flow_given
                .into_iter()
                .map(|g| (g.task, g.agent))
                .collect()
        };
        let lead = lead();
        assert_eq!(
            t.kept("p").unwrap().members,
            [KeptMember {
                node: lead.node_id,
                agent: lead.agent_id,
                first_run: hex(&lead.first_run_id),
                role: v1::TeamRole::Leader as i32,
            }],
            "the statement's team, with its roles"
        );
        let one = flow_statement(&owner, "d1", 2, b"one", hour);
        assert!(
            !t.record_flow_give("p", &one.flow_sha256, "t-1", "a")
                .unwrap(),
            "no flow kept"
        );
        t.take_flow(&one, NOW).unwrap();
        assert!(
            !t.record_flow_give("p", &[9; 32], "t-1", "a").unwrap(),
            "another flow"
        );
        assert!(t
            .record_flow_give("p", &one.flow_sha256, "t-1", "a")
            .unwrap());
        assert!(t
            .record_flow_give("p", &one.flow_sha256, "t-2", "a")
            .unwrap());
        assert!(t
            .record_flow_give("p", &one.flow_sha256, "t-1", "b")
            .unwrap());
        assert_eq!(
            given(&teams(&d.0)),
            [("t-2".into(), "a".into()), ("t-1".into(), "b".into())],
            "on disk, the newest give of each card"
        );
        let shared = t.shared_flow("p").unwrap();
        assert_eq!((shared.statement, shared.team_version), (one.clone(), 3));
        let two = flow_statement(&owner, "d1", 3, b"two", hour);
        t.take_flow(&two, NOW).unwrap();
        assert!(
            given(&t).is_empty(),
            "a new flow forgets the old one's gives"
        );
        assert!(t
            .record_flow_give("p", &two.flow_sha256, "t-3", "a")
            .unwrap());
        t.take(&statement(4, None), NOW).unwrap();
        assert_eq!(given(&t).len(), 1, "a team statement keeps them");
        assert!(t.drop_flow("p", &two.flow_sha256).unwrap());
        assert!(given(&teams(&d.0)).is_empty(), "a stop forgets them");
    }

    /// t-15822: the owner enables the same flow again: its run goes on where it stood, so a check still finds the agent the card was given
    /// to, while the team and the statement kept now bind that very agent on this machine, whichever of the two came
    /// first. A stop, or a record that does not say which agent it was, ends it.
    #[test]
    fn a_flow_enabled_again_keeps_the_gives_of_agents_it_still_binds() {
        let d = dir("given-again");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let hour = NOW + 60 * 60 * 1000;
        let team = |version: u64, node: &str, first: u8, role: v1::TeamRole| {
            let mut s = statement(version, None);
            s.upserted.push(v1::TeamMember {
                agent: Some(v1::TeamAgentIdentity {
                    node_id: node.into(),
                    agent_id: "dev".into(),
                    first_run_id: vec![first; 16],
                }),
                role: role as i32,
                ..Default::default()
            });
            t.take(&s, NOW).unwrap();
        };
        let dev = v1::TeamRole::Developer;
        let holder = |t: &HubTeams, task: &str| t.flow_given_to("p", task);
        team(2, "n", 7, dev);
        let flow = |version: u64| flow_statement(&owner, "d1", version, b"one", hour);
        let sha = flow(2).flow_sha256;
        t.take_flow(&flow(2), NOW).unwrap();
        t.note_flow_give("p", &sha, "t-1", "dev", &hex(&[7; 16]))
            .unwrap()
            .unwrap();
        assert!(t.record_flow_give("p", &sha, "t-old", "dev").unwrap());
        let is = Some("dev".to_string());
        assert_eq!(
            (holder(&t, "t-1"), holder(&t, "t-old")),
            (is.clone(), is.clone())
        );
        // A change of the team alone ends no give, as before.
        team(3, "n", 7, v1::TeamRole::Reviewer);
        assert_eq!(holder(&t, "t-1"), is);
        t.take_flow(&flow(3), NOW).unwrap();
        assert_eq!(holder(&t, "t-1"), None, "in no slot of the flow");
        // Bound again by a later statement of the team, also after a restart.
        team(4, "n", 7, dev);
        assert_eq!(holder(&t, "t-1"), is);
        assert_eq!(holder(&teams(&d.0), "t-1"), is);
        assert_eq!(holder(&t, "t-old"), None, "no word of which agent it was");
        for (version, node, first) in [(5, "n2", 7), (6, "n", 8)] {
            team(version, node, first, dev);
            assert_eq!(holder(&t, "t-1"), None, "another agent of that name");
        }
        team(7, "n", 7, dev);
        t.take_flow(&flow(7), NOW).unwrap();
        assert_eq!(holder(&t, "t-1"), is, "enabled a third time");
        // As the window does it: the flow in force replaced by itself. Nothing ended, and the statement may be relayed again.
        team(8, "n", 7, dev);
        let itself = flow_statement_v2(&owner, 8, b"one", hour, &sha);
        for _ in 0..2 {
            assert!(t.take_flow(&itself, NOW).unwrap().is_empty());
            assert_eq!(holder(&t, "t-1"), is);
        }
        assert!(t.kept("p").unwrap().ended.is_empty());
        // An older node reads the file and reads past what it does not know.
        #[derive(Deserialize)]
        struct OldGiven {
            task: String,
        }
        #[derive(Deserialize)]
        struct OldKept {
            flow_given: Vec<OldGiven>,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct OldSaved {
            projects: BTreeMap<String, OldKept>,
        }
        let file = std::fs::read(d.0.join(FILE)).unwrap();
        assert!(String::from_utf8_lossy(&file).contains("carried"));
        let old: OldSaved = serde_json::from_slice(&file).unwrap();
        assert_eq!(old.projects["p"].flow_given[0].task, "t-1");
        // A stop, or the end (relayed as one), forgets it.
        assert!(t.drop_flow("p", &sha).unwrap());
        assert_eq!(holder(&t, "t-1"), None, "while it is stopped");
        let refused = t.take_flow(&itself, NOW).unwrap_err().code;
        assert_eq!(refused, ErrorCode::FlowStaleVersion);
        team(9, "n", 7, dev);
        t.take_flow(&flow(9), NOW).unwrap();
        assert_eq!(holder(&t, "t-1"), None, "stopped, then started");
    }

    /// t-15822, t-15835: a pinned flow enabled again keeps a give for the agent it still names, on whatever run it pins now, and none across
    /// an ordinary enable of the same flow.
    #[test]
    fn a_pinned_flow_enabled_again_keeps_the_gives_of_the_agents_it_names() {
        let hour = NOW + 60 * 60 * 1000;
        let owner = key();
        let held = |tag: &str, again: &dyn Fn(&HubTeams)| {
            let d = dir(tag);
            trust(&d.0, "d1", &owner);
            let t = teams_of(&d.0, "n2");
            let mut s = statement(3, None);
            s.upserted.push(v1::TeamMember {
                agent: Some(v1::TeamAgentIdentity {
                    node_id: "n2".into(),
                    agent_id: "dev".into(),
                    first_run_id: vec![1; 16],
                }),
                role: v1::TeamRole::Developer as i32,
                ..Default::default()
            });
            t.take(&s, NOW).unwrap();
            let first = pinned_enable(&owner, "d1", 2, b"one", hour, 7, false);
            t.take_specialist_flow(&first, NOW).unwrap();
            let sha = first.statement.unwrap().flow_sha256;
            t.note_flow_give("p", &sha, "t-1", "dev", &hex(&[1; 16]))
                .unwrap()
                .unwrap();
            again(&t);
            t.flow_given_to("p", "t-1")
        };
        let pinned = |run: u8| {
            let owner = &owner;
            move |t: &HubTeams| {
                let e = pinned_enable(owner, "d1", 3, b"one", hour, run, false);
                t.take_specialist_flow(&e, NOW).unwrap();
            }
        };
        assert_eq!(held("pins-same", &pinned(7)).as_deref(), Some("dev"));
        assert_eq!(held("pins-moved", &pinned(8)).as_deref(), Some("dev"));
        let ordinary = |t: &HubTeams| {
            t.take_flow(&flow_statement(&owner, "d1", 3, b"one", hour), NOW)
                .unwrap();
        };
        assert_eq!(held("pins-gone", &ordinary), None);
    }

    /// t-18585: fresh pins that name another developer while the review is out. The machine still holds the check of the review card
    /// for the reviewer it gave that card to, whom the reviewer's role binds and no pin holds to a run; the developer the pins no longer
    /// name holds no check of the card it worked on.
    #[test]
    fn fresh_pins_naming_another_developer_keep_the_reviewers_check_of_the_review_card() {
        let hour = NOW + 60 * 60 * 1000;
        let owner = key();
        let d = dir("pins-reviewer");
        trust(&d.0, "d1", &owner);
        let t = teams_of(&d.0, "n2");
        let member = |agent: &str, first: u8, role: v1::TeamRole| v1::TeamMember {
            agent: Some(v1::TeamAgentIdentity {
                node_id: "n2".into(),
                agent_id: agent.into(),
                first_run_id: vec![first; 16],
            }),
            role: role as i32,
            ..Default::default()
        };
        let mut s = statement(3, None);
        s.upserted.push(member("dev", 1, v1::TeamRole::Developer));
        s.upserted.push(member("dev2", 3, v1::TeamRole::Developer));
        s.upserted.push(member("rev", 4, v1::TeamRole::Reviewer));
        t.take(&s, NOW).unwrap();
        // The owner's pinned enable naming `developer` (first run `first`), the reviewers by their role.
        let enable = |version: u64, developer: &str, first: u8| {
            let mut s = flow_statement(&owner, "d1", version, b"one", hour);
            s.bindings = vec![
                v1::FlowRoleBinding {
                    slot: "developer".into(),
                    to: Some(v1::flow_role_binding::To::Agent(v1::TeamAgentIdentity {
                        node_id: "n2".into(),
                        agent_id: developer.into(),
                        first_run_id: vec![first; 16],
                    })),
                },
                v1::FlowRoleBinding {
                    slot: "reviewer".into(),
                    to: Some(v1::flow_role_binding::To::Role(
                        v1::TeamRole::Reviewer as i32,
                    )),
                },
            ];
            let mut e = v1::SpecialistFlowEnable {
                statement: Some(s.clone()),
                pins: vec![v1::SpecialistFlowBinding {
                    slot: "developer".into(),
                    role: Some(v1::SpecialistRevision { id: 1, revision: 1 }),
                    run_id: vec![first + 100; 16],
                }],
                expected_team_version: version - 1,
            };
            let message = agora_protocol::flow::specialist_message(&e, s.issued_at_ms).unwrap();
            s.signature = owner
                .sign(&ring::rand::SystemRandom::new(), &message)
                .unwrap()
                .as_ref()
                .to_vec();
            e.statement = Some(s);
            e
        };
        let first = enable(2, "dev", 1);
        t.take_specialist_flow(&first, NOW).unwrap();
        let sha = first.statement.unwrap().flow_sha256;
        // The work card was given to the developer, its review card to the reviewer.
        t.note_flow_give("p", &sha, "t-1", "dev", &hex(&[1; 16]))
            .unwrap()
            .unwrap();
        t.note_flow_give("p", &sha, "t-2", "rev", &hex(&[4; 16]))
            .unwrap()
            .unwrap();
        let fresh = enable(3, "dev2", 3);
        t.take_specialist_flow(&fresh, NOW).unwrap();
        assert_eq!(
            t.flow_given_to("p", "t-2").as_deref(),
            Some("rev"),
            "the reviewer holds the review card's check"
        );
        assert_eq!(
            pinned_run_of(&fresh, "n2", "rev"),
            None,
            "on any run: no pin holds the reviewer"
        );
        assert_eq!(
            t.flow_given_to("p", "t-1"),
            None,
            "the developer the pins no longer name holds none"
        );
    }

    /// t-2128 S7b (c1): the owner drops one project's kept numbers only while no node runs on the folder (its lock is free); the next
    /// node then takes the hub's statement at a lower version, and every other project keeps its numbers. A file it cannot read, or
    /// nothing kept, changes nothing.
    #[test]
    fn the_owner_resets_a_projects_kept_numbers_only_while_the_node_is_stopped() {
        let d = dir("reset");
        assert!(
            reset_kept(&d.0, "p").unwrap().is_none(),
            "no file: nothing kept"
        );
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        t.take(&statement(5, Some(grant(&owner, "d1", "p", 5, 2))), NOW)
            .unwrap();
        drop(t);
        // Another project's numbers, as a node with it would keep them.
        let file = d.0.join(FILE);
        let mut saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        saved["projects"]["q"] =
            serde_json::json!({"team_version": 9, "newest_grant": 0, "last_end": 9});
        std::fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();
        let before = std::fs::read(&file).unwrap();
        // A node runs on the folder: it holds the lock.
        let node =
            agora_platform::open_lock_private(&d.0.join(crate::daemon::HOME_LOCK_FILE)).unwrap();
        node.try_lock().unwrap();
        assert!(matches!(
            reset_kept(&d.0, "p"),
            Err(ResetKeptRefused::Running)
        ));
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "nothing changed while it runs"
        );
        drop(node);
        assert_eq!(
            reset_kept(&d.0, "p").unwrap(),
            Some(KeptNumbers {
                team_version: 5,
                newest_grant: 5,
                last_end: 0,
                grant: true
            })
        );
        assert!(reset_kept(&d.0, "p").unwrap().is_none(), "dropped once");
        let after: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            after["projects"]["q"]["team_version"], 9,
            "another project keeps its numbers"
        );
        // The next node takes the hub's statement below the old numbers.
        let t = teams(&d.0);
        t.take(&statement(2, None), NOW).unwrap();
        assert_eq!(numbers(&t), (2, 0, 2, None));
        drop(t);
        std::fs::write(&file, b"{not json").unwrap();
        assert!(matches!(
            reset_kept(&d.0, "p"),
            Err(ResetKeptRefused::Unreadable)
        ));
        assert_eq!(std::fs::read(&file).unwrap(), b"{not json");
    }

    /// ADR-0170 (t-5861, agent-224): the leader a start grant's `who = leader` checks is the newest statement's, kept across a restart; an
    /// older statement never replaces it, an unbound leader is no leader, and a file written before the field knows none.
    #[test]
    fn the_bound_leader_follows_the_newest_statement_only() {
        let d = dir("leader");
        let t = teams(&d.0);
        assert_eq!(t.bound_leader("p"), None);
        t.take(&statement(3, None), NOW).unwrap();
        let bound = Some(("n2".to_string(), "lead".to_string(), [2u8; 16]));
        assert_eq!(t.bound_leader("p"), bound);
        // An older statement binding another run is refused and changes nothing, also after a restart.
        let mut stale = statement(2, None);
        stale.upserted[0].bound_run_id = vec![9; 16];
        let e = t.take(&stale, NOW).unwrap_err();
        assert_eq!(e.code, ErrorCode::TeamGrantRefused);
        assert_eq!(t.bound_leader("p"), bound);
        assert_eq!(teams(&d.0).bound_leader("p"), bound);
        // A newer statement with the leader unbound: no leader.
        let mut unbound = statement(4, None);
        unbound.upserted[0].bound_run_id.clear();
        t.take(&unbound, NOW).unwrap();
        assert_eq!(t.bound_leader("p"), None);
        // A file kept before the field: its statement stands, and no leader is known.
        std::fs::write(
            d.0.join(FILE),
            br#"{"projects":{"p":{"team_version":5,"newest_grant":0,"last_end":5}}}"#,
        )
        .unwrap();
        let old = teams(&d.0);
        assert_eq!(old.kept("p").map(|k| k.team_version), Some(5));
        assert_eq!(old.bound_leader("p"), None);
    }

    /// ADR-0189 (A): a grant and a flow the owner signed under a moved repository's old id hold for the project under its new id, the
    /// signature checked as signed; one signed for another repository (another root, or another name) never does.
    #[test]
    fn a_grant_and_a_flow_signed_under_a_moved_projects_old_id_hold_under_its_new_one() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let others = [
            format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
            format!("github.com/agorawing/other#{root}"),
        ];
        let d = dir("moved");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let approvals = Arc::new(crate::approvals::NodeApprovals::new("n", Box::new(Nobody)));
        let grants =
            crate::grants::Grants::new("n", approvals, crate::grants::SignedCommands::default())
                .with_owner_file(d.0.join(crate::approvals::TRUSTED_DEVICES_FILE));
        let t = HubTeams::open(&d.0, Arc::new(grants), [new.as_str()]);
        let at = |version: u64, g: v1::TeamGrant| v1::TeamChanged {
            project_id: new.clone(),
            ..statement(version, Some(g))
        };
        for (version, other) in (2..).zip(&others) {
            t.take(&at(version, grant(&owner, "d1", other, version, 2)), NOW)
                .unwrap();
            assert_eq!(t.grant_in_force(&new), None, "{other}");
        }
        // A1: folding touches the project only: under the old id, a grant to another run, or one changed after its signature, is
        // still not taken.
        t.take(&at(4, grant(&owner, "d1", &old, 4, 9)), NOW)
            .unwrap();
        assert_eq!(t.grant_in_force(&new), None, "another run");
        let mut forged = grant(&owner, "d1", &old, 5, 2);
        forged.include_skip_permissions = true;
        t.take(&at(5, forged), NOW).unwrap();
        assert_eq!(t.grant_in_force(&new), None, "changed after its signature");
        t.take(&at(6, grant(&owner, "d1", &old, 6, 2)), NOW)
            .unwrap();
        assert_eq!(t.grant_in_force(&new).map(|(_, g)| g.version), Some(6));

        let hour = NOW + 60 * 60 * 1000;
        for other in &others {
            assert_eq!(
                t.take_flow(
                    &flow_statement_in(other, &owner, "d1", 6, b"one", hour),
                    NOW
                )
                .unwrap_err()
                .code,
                ErrorCode::ProtocolInvalidMessage,
                "{other}"
            );
        }
        let mut forged = flow_statement_in(&new, &owner, "d1", 6, b"one", hour);
        forged.project_id = old.clone();
        assert_eq!(
            t.take_flow(&forged, NOW).unwrap_err().code,
            ErrorCode::ApprovalSignatureInvalid,
            "the old id's text is what must have been signed"
        );
        t.take_flow(&flow_statement_in(&old, &owner, "d1", 6, b"one", hour), NOW)
            .unwrap();
    }

    /// A grant is not taken when it names another project, a run the leader is not bound to, a version past its statement's, another
    /// grant at the kept grant's version, or bytes changed after the signature; the statement is.
    #[test]
    fn a_grant_that_does_not_hold_is_not_taken() {
        let d = dir("bad");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        t.take(&statement(2, Some(grant(&owner, "d1", "q", 2, 2))), NOW)
            .unwrap();
        assert_eq!(numbers(&t), (2, 0, 2, None), "another project's grant");
        t.take(&statement(3, Some(grant(&owner, "d1", "p", 3, 9))), NOW)
            .unwrap();
        assert_eq!(numbers(&t), (3, 0, 3, None), "another run");
        t.take(&statement(4, Some(grant(&owner, "d1", "p", 5, 2))), NOW)
            .unwrap();
        assert_eq!(numbers(&t), (4, 0, 4, None), "made after its statement");
        let mut forged = grant(&owner, "d1", "p", 5, 2);
        forged.include_skip_permissions = true;
        t.take(&statement(5, Some(forged)), NOW).unwrap();
        assert_eq!(t.grant_in_force("p"), None, "changed after its signature");
        t.take(&statement(6, Some(grant(&owner, "d1", "p", 6, 2))), NOW)
            .unwrap();
        assert_eq!(numbers(&t).3, Some(6));
        // Another grant signed at the version of the one kept.
        let mut other = grant(&owner, "d1", "p", 6, 2);
        other.actions = vec!["give".into()];
        other.signature = owner
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::team_grant::message_of(&other),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        t.take(&statement(6, Some(other)), NOW).unwrap();
        assert_eq!(numbers(&t), (6, 6, 6, None));
    }

    /// A renewal signed by a device this machine does not trust ends the grant it replaced here (it cannot come back), and is taken once
    /// that device is trusted.
    #[test]
    fn a_renewal_by_a_device_not_trusted_here_ends_the_old_grant_and_waits() {
        let d = dir("renewal");
        let (owner, phone) = (key(), key());
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let a = grant(&owner, "d1", "p", 2, 2);
        t.take(&statement(2, Some(a.clone())), NOW).unwrap();
        let b = grant(&phone, "d2", "p", 5, 2);
        t.take(&statement(5, Some(b.clone())), NOW).unwrap();
        assert_eq!(numbers(&t), (5, 5, 4, None));
        t.take(&statement(6, Some(a)), NOW).unwrap();
        assert_eq!(numbers(&t).3, None, "the replaced grant does not come back");
        trust(&d.0, "d2", &phone);
        t.take(&statement(7, Some(b)), NOW).unwrap();
        assert_eq!(numbers(&t), (7, 5, 7, None), "a later end still holds");
        let d2 = dir("renewal-2");
        trust(&d2.0, "d1", &owner);
        let t2 = teams(&d2.0);
        t2.take(&statement(2, Some(grant(&owner, "d1", "p", 2, 2))), NOW)
            .unwrap();
        let b = grant(&phone, "d2", "p", 5, 2);
        t2.take(&statement(5, Some(b.clone())), NOW).unwrap();
        trust(&d2.0, "d2", &phone);
        t2.take(&statement(5, Some(b)), NOW).unwrap();
        assert_eq!(numbers(&t2), (5, 5, 4, Some(5)), "taken once trusted");
    }

    /// A file this node cannot read takes nothing; a statement it cannot write changes nothing; a malformed statement is refused.
    #[test]
    fn an_unreadable_file_takes_nothing_and_a_failed_write_changes_nothing() {
        let d = dir("damaged");
        std::fs::write(d.0.join(FILE), b"{not json").unwrap();
        let t = teams(&d.0);
        let e = t.take(&statement(1, None), NOW).unwrap_err();
        assert_eq!(e.code, ErrorCode::Internal);
        assert_eq!(t.kept("p"), None);
        assert_eq!(
            std::fs::read(d.0.join(FILE)).unwrap(),
            b"{not json",
            "never written over"
        );
        let d = dir("unwritable");
        let t = teams(&d.0);
        std::fs::remove_dir_all(&d.0).unwrap();
        assert!(t.take(&statement(1, None), NOW).is_err());
        assert_eq!(t.kept("p"), None);
        std::fs::create_dir_all(&d.0).unwrap();
        let t = teams(&d.0);
        for bad in [
            v1::TeamChanged {
                full: false,
                ..statement(1, None)
            },
            v1::TeamChanged {
                local_board_node_id: "n1".into(),
                ..statement(1, None)
            },
            v1::TeamChanged {
                team_version: 0,
                ..statement(1, None)
            },
            v1::TeamChanged {
                upserted: vec![v1::TeamMember::default()],
                ..statement(1, None)
            },
        ] {
            assert_eq!(
                t.take(&bad, NOW).unwrap_err().code,
                ErrorCode::ProtocolInvalidMessage
            );
        }
        assert_eq!(t.kept("p"), None);
    }

    /// t-19118: a project met by a start here counts from then on, in any spelling of its id; beyond the limit nothing more does, and
    /// those this node was started with never leave their place to one met later.
    #[test]
    fn a_project_met_later_counts_up_to_the_limit() {
        let d = dir("met-limit");
        let t = teams_in(&d.0, "n", &["named"]);
        t.met("");
        assert!(!t.is_ours(""));
        for i in 0..MAX_PROJECTS - 1 {
            t.met(&format!("github.com/Owner/Repo-{i}#root"));
        }
        assert!(t.is_ours("github.com/owner/repo-0#root"));
        t.met("one-too-many");
        assert!(!t.is_ours("one-too-many"));
        t.met("github.com/owner/repo-0#root");
        assert!(t.is_ours("named") && t.is_ours("github.com/owner/repo-0#root"));
    }

    /// The uplink's path (agora-ac's F1): a mesh that keeps no statements answers the missing capability, and a project that is not one
    /// of this node's is refused; neither keeps anything.
    #[test]
    fn the_mesh_takes_a_statement_only_for_a_project_of_this_node() {
        let d = dir("mesh");
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        let e = mesh.take_team_statement(&statement(3, None)).unwrap_err();
        assert_eq!(e.code, ErrorCode::ProtocolCapabilityMissing);
        mesh.set_hub_statements(Arc::new(teams(&d.0)));
        let mut other = statement(3, None);
        other.project_id = "elsewhere".into();
        let e = mesh.take_team_statement(&other).unwrap_err();
        assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage);
        assert_eq!(
            e.params.get("field"),
            Some(&agora_protocol::ParamValue::Str("project_id".into()))
        );
        let kept = mesh.hub_statements().unwrap();
        assert_eq!(kept.kept("elsewhere"), None);
        mesh.take_team_statement(&statement(3, None)).unwrap();
        assert_eq!(kept.kept("p").map(|k| k.team_version), Some(3));
    }

    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the uplink's path for a relayed flow: only a `FlowEnable` or `FlowStop` of one
    /// of this node's projects whose team the hub writes is a shared flow (any other goes the control path); a mesh that keeps no
    /// statements answers the missing `flow.shared.v1`; the flow is kept and then dropped by a stop naming it.
    #[test]
    fn the_mesh_keeps_a_relayed_flow_only_for_a_shared_project_of_this_node() {
        use v1::command_request::Command as C;
        let d = dir("mesh-flow");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        let s = flow_statement(&owner, "d1", 3, b"one", crate::grants::now_ms() + 60_000);
        let enable = |s: v1::FlowStatement| v1::CommandRequest {
            command: Some(C::FlowEnable(v1::FlowEnable {
                expected_team_version: s.team_version - 1,
                statement: Some(s),
            })),
            ..Default::default()
        };
        let stop = |sha: &[u8]| v1::CommandRequest {
            command: Some(C::FlowStop(v1::FlowStop {
                project_id: "p".into(),
                flow_sha256: sha.to_vec(),
                task_id: String::new(),
            })),
            ..Default::default()
        };
        assert_eq!(
            mesh.shared_flow_project(&enable(s.clone())),
            None,
            "no statements kept"
        );
        assert_eq!(
            mesh.take_shared_flow(&enable(s.clone())).unwrap_err().code,
            ErrorCode::ProtocolCapabilityMissing
        );
        mesh.set_hub_statements(Arc::new(teams(&d.0)));
        let mut other = s.clone();
        other.project_id = "elsewhere".into();
        assert_eq!(
            mesh.shared_flow_project(&enable(other)),
            None,
            "not this node's"
        );
        assert_eq!(
            mesh.shared_flow_project(&v1::CommandRequest {
                command: Some(C::TeamStatement(statement(3, None))),
                ..Default::default()
            }),
            None,
            "not a flow"
        );
        assert_eq!(
            mesh.shared_flow_project(&enable(s.clone())).as_deref(),
            Some("p")
        );
        mesh.take_team_statement(&statement(3, None)).unwrap();
        mesh.take_shared_flow(&enable(s.clone())).unwrap();
        let kept = mesh.hub_statements().unwrap();
        assert!(kept.kept("p").unwrap().flow.is_some());
        assert_eq!(
            mesh.take_shared_flow(&stop(&[1; 31])).unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
        mesh.take_shared_flow(&stop(&[1; 32])).unwrap();
        assert!(
            kept.kept("p").unwrap().flow.is_some(),
            "another flow's stop"
        );
        mesh.take_shared_flow(&stop(&s.flow_sha256)).unwrap();
        assert_eq!(kept.kept("p").unwrap().flow, None);
    }

    /// ADR-0169 Amendment H decision 3 (t-17356): a relayed `FlowStop` with non-empty `task_id`
    /// keeps the flow in force, calls `flow_task_ended` only (never `flow_ended`), and is idempotent.
    #[test]
    fn a_one_card_shared_flow_stop_keeps_the_flow_and_drops_only_that_card() {
        #[derive(Default)]
        struct Recorded {
            whole: Mutex<Vec<Vec<u8>>>,
            tasks: Mutex<Vec<(String, Vec<u8>, String)>>,
        }
        impl crate::mesh_server::LeaderGives for Recorded {
            fn give(
                &self,
                _give: &crate::mesh_server::LeaderGive<'_>,
            ) -> Result<serde_json::Value, Error> {
                Err(Error::new(ErrorCode::Internal))
            }
            fn flow_ended(&self, _project: &str, sha256: &[u8]) {
                self.whole.lock().unwrap().push(sha256.to_vec());
            }
            fn flow_task_ended(&self, project: &str, sha256: &[u8], task_id: &str) {
                self.tasks.lock().unwrap().push((
                    project.to_string(),
                    sha256.to_vec(),
                    task_id.to_string(),
                ));
            }
        }
        use v1::command_request::Command as C;
        let d = dir("flow-task-stop");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        let kept = Arc::new(teams(&d.0));
        mesh.set_hub_statements(kept.clone());
        let rec = Arc::new(Recorded::default());
        mesh.set_leader_gives(rec.clone());
        let until = crate::grants::now_ms() + 60_000;
        let s = flow_statement(&owner, "d1", 1, b"flow-toml", until);
        mesh.take_team_statement(&statement(1, None)).unwrap();
        mesh.take_shared_flow(&v1::CommandRequest {
            command: Some(C::FlowEnable(v1::FlowEnable {
                expected_team_version: 0,
                statement: Some(s.clone()),
            })),
            ..Default::default()
        })
        .unwrap();
        let one_stop = v1::CommandRequest {
            command: Some(C::FlowStop(v1::FlowStop {
                project_id: "p".into(),
                flow_sha256: s.flow_sha256.clone(),
                task_id: "t-7".into(),
            })),
            ..Default::default()
        };
        mesh.take_shared_flow(&one_stop).unwrap();
        mesh.take_shared_flow(&one_stop).unwrap();
        assert!(kept.shared_flow_by("p", &s.flow_sha256).is_some());
        assert!(rec.whole.lock().unwrap().is_empty());
        assert_eq!(
            *rec.tasks.lock().unwrap(),
            vec![
                ("p".into(), s.flow_sha256.clone(), "t-7".into()),
                ("p".into(), s.flow_sha256.clone(), "t-7".into()),
            ]
        );
        // Oversized task_id refused (bounded at 128 bytes).
        let too_long = v1::CommandRequest {
            command: Some(C::FlowStop(v1::FlowStop {
                project_id: "p".into(),
                flow_sha256: s.flow_sha256.clone(),
                task_id: "x".repeat(129),
            })),
            ..Default::default()
        };
        assert_eq!(
            mesh.take_shared_flow(&too_long).unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
        // One-card stop for an unknown flow is ignored (does not record or call flow_task_ended).
        let unknown_flow = v1::CommandRequest {
            command: Some(C::FlowStop(v1::FlowStop {
                project_id: "p".into(),
                flow_sha256: vec![9; 32],
                task_id: "t-9".into(),
            })),
            ..Default::default()
        };
        mesh.take_shared_flow(&unknown_flow).unwrap();
        assert_eq!(rec.tasks.lock().unwrap().len(), 2);
    }

    /// t-15678: a shared flow's Stop, and an enable in its place, tell whoever carries out gives here that the flow ended, so its gives that
    /// have not reached their agents are dropped; another flow's Stop, and the enable itself, tell nothing.
    #[test]
    fn a_shared_flows_stop_or_replacement_drops_its_gives() {
        #[derive(Default)]
        struct Ended(Mutex<Vec<Vec<u8>>>);
        impl crate::mesh_server::LeaderGives for Ended {
            fn give(
                &self,
                _give: &crate::mesh_server::LeaderGive<'_>,
            ) -> Result<serde_json::Value, Error> {
                Err(Error::new(ErrorCode::Internal))
            }
            fn flow_ended(&self, project: &str, sha256: &[u8]) {
                assert_eq!(project, "p");
                self.0.lock().unwrap().push(sha256.to_vec());
            }
        }
        use v1::command_request::Command as C;
        let d = dir("flow-ended");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        mesh.set_hub_statements(Arc::new(teams(&d.0)));
        let ended = Arc::new(Ended::default());
        mesh.set_leader_gives(ended.clone());
        let until = crate::grants::now_ms() + 60_000;
        let enable = |s: &v1::FlowStatement| v1::CommandRequest {
            command: Some(C::FlowEnable(v1::FlowEnable {
                expected_team_version: s.team_version - 1,
                statement: Some(s.clone()),
            })),
            ..Default::default()
        };
        let stop = |sha: &[u8]| v1::CommandRequest {
            command: Some(C::FlowStop(v1::FlowStop {
                project_id: "p".into(),
                flow_sha256: sha.to_vec(),
                task_id: String::new(),
            })),
            ..Default::default()
        };
        let one = flow_statement(&owner, "d1", 3, b"one", until);
        let two = flow_statement(&owner, "d1", 4, b"two", until);
        mesh.take_team_statement(&statement(3, None)).unwrap();
        mesh.take_shared_flow(&enable(&one)).unwrap();
        mesh.take_shared_flow(&stop(&[1; 32])).unwrap();
        assert!(ended.0.lock().unwrap().is_empty());
        mesh.take_team_statement(&statement(4, None)).unwrap();
        mesh.take_shared_flow(&enable(&two)).unwrap();
        assert_eq!(
            *ended.0.lock().unwrap(),
            std::slice::from_ref(&one.flow_sha256)
        );
        mesh.take_shared_flow(&stop(&two.flow_sha256)).unwrap();
        assert_eq!(*ended.0.lock().unwrap(), [one.flow_sha256, two.flow_sha256]);
    }

    /// The owner's pinned enable for `p` at team version `version` (the flow text `flow`), signed by `key` as `device` in the
    /// specialist domain (`ordinary`: in the ordinary one, as a stripped-pins forgery would be), the developer slot pinned to run `run`.
    fn pinned_enable(
        key: &EcdsaKeyPair,
        device: &str,
        version: u64,
        flow: &[u8],
        expires: u64,
        run: u8,
        ordinary: bool,
    ) -> v1::SpecialistFlowEnable {
        let mut s = flow_statement(key, device, version, flow, expires);
        s.bindings = vec![v1::FlowRoleBinding {
            slot: "developer".into(),
            to: Some(v1::flow_role_binding::To::Agent(v1::TeamAgentIdentity {
                node_id: "n2".into(),
                agent_id: "dev".into(),
                first_run_id: vec![1; 16],
            })),
        }];
        let mut e = v1::SpecialistFlowEnable {
            statement: Some(s.clone()),
            pins: vec![v1::SpecialistFlowBinding {
                slot: "developer".into(),
                role: Some(v1::SpecialistRevision { id: 1, revision: 1 }),
                run_id: vec![run; 16],
            }],
            expected_team_version: version - 1,
        };
        let message = if ordinary {
            agora_protocol::flow::message_of(&s)
        } else {
            agora_protocol::flow::specialist_message(&e, s.issued_at_ms).unwrap()
        };
        s.signature = key
            .sign(&ring::rand::SystemRandom::new(), &message)
            .unwrap()
            .as_ref()
            .to_vec();
        e.statement = Some(s);
        e
    }

    /// ADR-0185 step 09b: a pinned flow of a hub-written project is in force for checks: the give this node recorded names the holder
    /// under it, its statement is vouched in the specialist domain (the domain of what this node keeps, never the wire's), and a holder
    /// the owner pinned holds a check only while it runs the pinned run.
    #[test]
    fn a_pinned_flow_names_its_holder_vouches_in_its_domain_and_holds_the_pinned_run() {
        use v1::command_request::Command as C;
        let d = dir("mesh-pinned-check");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let mesh = Arc::new(
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap(),
        );
        mesh.set_hub_statements(Arc::new(teams(&d.0)));
        mesh.take_team_statement(&statement(3, None)).unwrap();
        let kept = mesh.hub_statements().unwrap();
        let approvals = Arc::new(crate::approvals::NodeApprovals::new("n", Box::new(Nobody)));
        let grants =
            crate::grants::Grants::new("n", approvals, crate::grants::SignedCommands::default())
                .with_owner_file(d.0.join(crate::approvals::TRUSTED_DEVICES_FILE));
        let live = crate::grants::now_ms() + 60_000;
        let pinned = pinned_enable(&owner, "d1", 2, b"one", live, 7, false);
        let s = pinned.statement.clone().unwrap();
        mesh.take_shared_flow(&v1::CommandRequest {
            command: Some(C::SpecialistFlowEnable(pinned.clone())),
            ..Default::default()
        })
        .unwrap();
        // In force for the checks, with the statement the owner signed.
        let in_force = mesh.flows_in_force();
        let (version, statement) =
            in_force("p", &s.flow_sha256).expect("a pinned flow is in force");
        assert_eq!((version, &statement), (s.team_version, &s));
        // The give this node recorded names the holder, for the flow kept now only.
        assert_eq!(kept.flow_given_to("p", "t-1"), None);
        assert!(kept
            .record_flow_give("p", &s.flow_sha256, "t-1", "dev")
            .unwrap());
        assert_eq!(kept.flow_given_to("p", "t-1").as_deref(), Some("dev"));
        assert_eq!(kept.flow_given_to("p", "t-2"), None);
        // Vouched in the specialist domain, the kept one's; a statement that is not the kept one's goes by the ordinary domain, which
        // its specialist signature does not satisfy.
        let now = crate::grants::now_ms();
        mesh.vouch_flow(&grants, &s, now).unwrap();
        let mut other = s.clone();
        other.nonce = "ffffffffffffffffffffffffffffffff".into();
        assert!(mesh.vouch_flow(&grants, &other, now).is_err());
        assert!(
            grants.flow_statement_vouched(&s, now).is_err(),
            "the ordinary domain does not vouch for it"
        );
        // The pinned agent holds a check only while it runs the pinned run; others and other machines are as for any flow.
        let run = |r: u8| Some([r; 16]);
        assert!(mesh.holds_pinned_run("p", "n2", "dev", run(7)));
        assert!(
            !mesh.holds_pinned_run("p", "n2", "dev", run(8)),
            "restarted"
        );
        assert!(
            !mesh.holds_pinned_run("p", "n2", "dev", None),
            "not running"
        );
        assert!(mesh.holds_pinned_run("p", "n2", "other", run(8)));
        assert!(mesh.holds_pinned_run("p", "n3", "dev", run(8)));
        // Stopped: no holder, nothing in force, no pinned run to hold.
        assert!(kept.drop_flow("p", &s.flow_sha256).unwrap());
        assert_eq!(kept.flow_given_to("p", "t-1"), None);
        assert!(in_force("p", &s.flow_sha256).is_none());
        assert!(mesh.holds_pinned_run("p", "n2", "dev", run(8)));
    }

    /// ADR-0185 step 05: a relayed pinned enable is kept whole, as the record the hub's board keeps, behind the same version rules as an
    /// ordinary flow; a signature of the ordinary domain, an expired one or another project's is refused with nothing written; a stop
    /// names it by its flow digest; the readers of carried gives see no flow for it; a replacement ends the checks of the flow it
    /// replaces, even a pinned one of the same flow text.
    #[test]
    fn the_mesh_keeps_a_relayed_pinned_flow_whole_and_replaces_it_by_the_ordinary_rules() {
        use v1::command_request::Command as C;
        let d = dir("mesh-pinned-flow");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        mesh.set_hub_statements(Arc::new(teams(&d.0)));
        mesh.take_team_statement(&statement(3, None)).unwrap();
        let kept = mesh.hub_statements().unwrap();
        let live = crate::grants::now_ms() + 60_000;
        let request = |e: &v1::SpecialistFlowEnable| v1::CommandRequest {
            command: Some(C::SpecialistFlowEnable(e.clone())),
            ..Default::default()
        };
        let first = pinned_enable(&owner, "d1", 2, b"one", live, 7, false);
        assert_eq!(
            mesh.shared_flow_project(&request(&first)).as_deref(),
            Some("p")
        );
        // Refused, each leaving the file as it was.
        let before = std::fs::read(d.0.join(FILE)).unwrap();
        let mut elsewhere = first.clone();
        elsewhere.statement.as_mut().unwrap().project_id = "elsewhere".into();
        let expired = pinned_enable(
            &owner,
            "d1",
            2,
            b"one",
            crate::grants::now_ms() - 1000,
            7,
            false,
        );
        let ordinary_domain = pinned_enable(&owner, "d1", 2, b"one", live, 7, true);
        let unknown_device = pinned_enable(&owner, "d9", 2, b"one", live, 7, false);
        for (bad, code) in [
            (&elsewhere, ErrorCode::ProtocolInvalidMessage),
            (&expired, ErrorCode::FlowNotEnabled),
            (&ordinary_domain, ErrorCode::ApprovalSignatureInvalid),
            (&unknown_device, ErrorCode::ApprovalSignatureInvalid),
        ] {
            assert_eq!(mesh.take_shared_flow(&request(bad)).unwrap_err().code, code);
        }
        assert_eq!(std::fs::read(d.0.join(FILE)).unwrap(), before);
        assert_eq!(kept.kept("p").unwrap().flow, None);
        // Taken: the complete enable is the kept record, on disk, and no carried-give reader takes it for an ordinary flow.
        mesh.take_shared_flow(&request(&first)).unwrap();
        let record = agora_protocol::flow::specialist_record(&first);
        assert_eq!(kept.kept("p").unwrap().flow, Some(hex(&record)));
        #[derive(Deserialize)]
        struct LegacySaved {
            #[serde(rename = "projects")]
            _projects: BTreeMap<String, Kept>,
        }
        let bytes = std::fs::read(d.0.join(FILE)).unwrap();
        assert!(
            serde_json::from_slice::<LegacySaved>(&bytes).is_err(),
            "a released node must refuse the file before a legacy flow restatement can replace its pinned record"
        );
        assert_eq!(teams(&d.0).kept("p").unwrap().flow, Some(hex(&record)));
        assert!(
            kept.shared_flow("p").is_none(),
            "fails closed until steps 06 to 09"
        );
        assert_eq!(kept.flow_given_to("p", "t-1"), None);
        // The same enable again keeps the same; another at its version is refused.
        assert!(kept
            .take_specialist_flow(&first, crate::grants::now_ms())
            .unwrap()
            .is_empty());
        let other_pin = pinned_enable(&owner, "d1", 2, b"one", live, 8, false);
        assert_eq!(
            mesh.take_shared_flow(&request(&other_pin))
                .unwrap_err()
                .code,
            ErrorCode::ProtocolInvalidMessage
        );
        // A newer version replaces it, and the same flow text with other pins still ends what ran under the old record.
        let newer = pinned_enable(&owner, "d1", 3, b"one", live, 8, false);
        assert_eq!(
            kept.take_specialist_flow(&newer, crate::grants::now_ms())
                .unwrap(),
            [newer.statement.as_ref().unwrap().flow_sha256.clone()]
        );
        assert_eq!(
            kept.kept("p").unwrap().flow,
            Some(hex(&agora_protocol::flow::specialist_record(&newer)))
        );
        // An older version than the one kept is stale.
        assert_eq!(
            mesh.take_shared_flow(&request(&first)).unwrap_err().code,
            ErrorCode::FlowStaleVersion
        );
        // A stop names the pinned flow by its digest, and drops it.
        let stop = |sha: &[u8]| v1::CommandRequest {
            command: Some(C::FlowStop(v1::FlowStop {
                project_id: "p".into(),
                flow_sha256: sha.to_vec(),
                task_id: String::new(),
            })),
            ..Default::default()
        };
        mesh.take_shared_flow(&stop(&[1; 32])).unwrap();
        assert!(
            kept.kept("p").unwrap().flow.is_some(),
            "another flow's stop"
        );
        mesh.take_shared_flow(&stop(&newer.statement.as_ref().unwrap().flow_sha256))
            .unwrap();
        assert_eq!(kept.kept("p").unwrap().flow, None);
        // ADR-0169 Amendment D (t-11088 b4c): a flow told stopped is ended here at its version: the hub cannot bring it back, as the
        // same statement or an older one; only a newer one of the owner's does.
        for back in [&newer, &first] {
            assert_eq!(
                mesh.take_shared_flow(&request(back)).unwrap_err().code,
                ErrorCode::FlowStaleVersion
            );
        }
        // An ordinary flow replaced by a pinned one of the same text ends its checks too.
        mesh.take_team_statement(&statement(6, None)).unwrap();
        let ordinary = flow_statement(&owner, "d1", 4, b"one", live);
        mesh.take_shared_flow(&v1::CommandRequest {
            command: Some(C::FlowEnable(v1::FlowEnable {
                expected_team_version: 3,
                statement: Some(ordinary),
            })),
            ..Default::default()
        })
        .unwrap();
        let newest = pinned_enable(&owner, "d1", 5, b"one", live, 8, false);
        assert_eq!(
            kept.take_specialist_flow(&newest, crate::grants::now_ms())
                .unwrap(),
            [newest.statement.as_ref().unwrap().flow_sha256.clone()]
        );
    }

    #[test]
    fn opening_and_resetting_a_kept_store_protects_any_pinned_record_it_keeps() {
        let d = dir("kept-pins-downgrade");
        let owner = key();
        let now = crate::grants::now_ms();
        let pinned = pinned_enable(&owner, "d1", 2, b"one", now + 60_000, 7, false);
        let projects = BTreeMap::from([
            (
                "p".to_string(),
                Kept {
                    team_version: 3,
                    flow: Some(hex(&agora_protocol::flow::specialist_record(&pinned))),
                    ..Kept::default()
                },
            ),
            (
                "q".to_string(),
                Kept {
                    team_version: 4,
                    ..Kept::default()
                },
            ),
        ]);
        let file = d.0.join(FILE);
        let legacy = serde_json::to_vec(&Saved {
            projects: Some(&projects),
            specialist_projects: None,
            many_projects: None,
        })
        .unwrap();
        let both = serde_json::to_vec(&Saved {
            projects: Some(&projects),
            specialist_projects: Some(&projects),
            many_projects: None,
        })
        .unwrap();
        assert!(decode_projects(&both).is_err());
        assert!(decode_projects(b"{}").is_err());
        std::fs::write(&file, legacy).unwrap();
        let reopened = teams(&d.0);
        assert_eq!(reopened.kept("p"), projects.get("p").cloned());
        assert_eq!(reopened.kept("q"), projects.get("q").cloned());
        drop(reopened);
        let protected = std::fs::read(&file).unwrap();
        let is_protected = |bytes: &[u8]| !decode_projects(bytes).unwrap().1;
        assert!(is_protected(&protected));
        assert_eq!(teams(&d.0).kept("p"), projects.get("p").cloned());
        assert_eq!(std::fs::read(&file).unwrap(), protected);

        assert_eq!(reset_kept(&d.0, "q").unwrap().unwrap().team_version, 4);
        assert!(is_protected(&std::fs::read(&file).unwrap()));
        assert_eq!(teams(&d.0).kept("p"), projects.get("p").cloned());
        assert_eq!(reset_kept(&d.0, "p").unwrap().unwrap().team_version, 3);
        assert!(!is_protected(&std::fs::read(file).unwrap()));
    }

    /// ADR-0170 (t-5861): a start grant's `who = leader` holds for the agent the newest statement binds, on this node, as the run it is
    /// bound to; any other run, agent or node, or no statement, is no leader.
    #[test]
    fn the_bound_leader_is_that_agent_on_this_node_as_its_bound_run() {
        let d = dir("leader-check");
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        let lead = agora_core::AgentId::new("lead");
        assert!(!mesh.is_bound_leader("p", "n2", &lead, [2; 16]));
        mesh.set_hub_statements(Arc::new(teams(&d.0)));
        assert!(!mesh.is_bound_leader("p", "n2", &lead, [2; 16]));
        mesh.take_team_statement(&statement(3, None)).unwrap();
        assert!(mesh.is_bound_leader("p", "n2", &lead, [2; 16]));
        assert!(!mesh.is_bound_leader("p", "n2", &lead, [3; 16]));
        assert!(!mesh.is_bound_leader("p", "n2", &agora_core::AgentId::new("other"), [2; 16]));
        assert!(!mesh.is_bound_leader("p", "n1", &lead, [2; 16]));
        assert!(!mesh.is_bound_leader("q", "n2", &lead, [2; 16]));
    }

    /// t-2128 S8: a statement that ends the grant in force (no grant now, or another) tells whoever carries out gives here, so the gives
    /// made under it that have not reached their agents are dropped; one that keeps it tells nothing.
    #[test]
    fn a_statement_that_ends_the_grant_drops_its_gives() {
        #[derive(Default)]
        struct Ended(Mutex<Vec<(String, u64)>>);
        impl crate::mesh_server::LeaderGives for Ended {
            fn give(
                &self,
                _give: &crate::mesh_server::LeaderGive<'_>,
            ) -> Result<serde_json::Value, Error> {
                Err(Error::new(ErrorCode::Internal))
            }
            fn grant_ended(&self, project: &str, grant_version: u64) {
                self.0
                    .lock()
                    .unwrap()
                    .push((project.to_string(), grant_version));
            }
        }
        let d = dir("ended");
        let k = key();
        trust(&d.0, "dev-1", &k);
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        mesh.set_hub_statements(Arc::new(teams(&d.0)));
        let ended = Arc::new(Ended::default());
        mesh.set_leader_gives(ended.clone());
        // The same signed grant restated: an ECDSA signature differs at each signing, and another grant at the kept version is not taken.
        let g = grant(&k, "dev-1", "p", 3, 2);
        mesh.take_team_statement(&statement(3, Some(g.clone())))
            .unwrap();
        mesh.take_team_statement(&statement(4, Some(g))).unwrap();
        assert!(ended.0.lock().unwrap().is_empty(), "the grant stands at 4");
        mesh.take_team_statement(&statement(5, None)).unwrap();
        assert_eq!(*ended.0.lock().unwrap(), vec![("p".to_string(), 3)]);
    }

    /// t-2128 S7c: on a shared project the leader the kept statement names is listed `task_give` once the hub agreed on carrying gives
    /// (`team.leader_give.target.v1`), and only then; its call goes to the hub's board stamped with the calling run (another machine's
    /// agent named as `machine/agent`), and the hub's answer is the tool's. A run other than the grant's bound run is refused here,
    /// before the hub is asked; a hub that left lists it no more.
    #[test]
    fn a_shared_projects_leader_gives_through_the_hub_from_its_bound_run() {
        use crate::mesh_server::{BoardError, BoardReply, RemoteLink, TakeNextGate};
        use agora_core::AgentId;
        use agora_mesh::broker::AgentInfo;
        use serde_json::{json, Value};
        use std::io::{BufRead, BufReader};
        struct Run(Mutex<[u8; 16]>);
        impl TakeNextGate for Run {
            fn run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
                Ok(*self.0.lock().unwrap())
            }
            fn reporting_run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
                Ok(*self.0.lock().unwrap())
            }
        }
        struct Ledger;
        impl crate::mesh_server::AgentIdentities for Ledger {
            fn identity(&self, agent: &AgentId) -> Option<agora_core::team::AgentIdentity> {
                Some(agora_core::team::AgentIdentity {
                    node: agora_core::NodeId::new("n2"),
                    agent: agent.clone(),
                    first_run: agora_core::RunId::new([1; 16]),
                })
            }
        }
        /// This machine's policy: whether its leaders may give at all.
        struct Policy(std::sync::atomic::AtomicBool);
        impl crate::mesh_server::LeaderGives for Policy {
            fn give(
                &self,
                _: &crate::mesh_server::LeaderGive<'_>,
            ) -> Result<serde_json::Value, Error> {
                Err(Error::new(ErrorCode::Internal))
            }
            fn gives_from_here(&self) -> bool {
                self.0.load(std::sync::atomic::Ordering::SeqCst)
            }
        }
        type Forwarded = (String, String, Value, [u8; 16]);
        #[derive(Default)]
        struct Hub(Mutex<Vec<Forwarded>>);
        impl RemoteLink for Hub {
            fn post(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &[String],
                done: Box<dyn FnOnce(Result<(), String>) + Send>,
            ) {
                done(Err("node.offline".into()));
            }
            fn board(
                &self,
                _: &str,
                project: &str,
                _: &str,
                _: &str,
                done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
            ) {
                let answer =
                    json!({"project": project, "team_version": 3, "you": {"role": "leader"}});
                done(Ok(BoardReply {
                    shared: true,
                    result_json: agora_mesh::mcp::ok_tool_result(&answer).to_string(),
                }));
            }
            fn give(
                &self,
                from: &str,
                project: &str,
                arguments: &str,
                run: [u8; 16],
                done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
            ) {
                let args: Value = serde_json::from_str(arguments).unwrap();
                let answer = json!({"task_id": args["task_id"], "agent": args["agent"], "queued": false, "queue_len": 0});
                self.0
                    .lock()
                    .unwrap()
                    .push((from.to_owned(), project.to_owned(), args, run));
                done(Ok(BoardReply {
                    shared: true,
                    result_json: agora_mesh::mcp::ok_tool_result(&answer).to_string(),
                }));
            }
        }
        struct Client {
            w: agora_platform::LocalStream,
            r: BufReader<agora_platform::LocalStream>,
        }
        impl Client {
            fn rpc(&mut self, method: &str, params: Value) -> Value {
                crate::mesh_server::send_line(
                    &mut self.w,
                    &json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
                        .to_string(),
                )
                .unwrap();
                let mut line = String::new();
                self.r.read_line(&mut line).unwrap();
                serde_json::from_str(&line).unwrap()
            }
            fn gives(&mut self) -> bool {
                let list = self.rpc("tools/list", json!({}));
                list["result"]["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["name"] == "task_give")
            }
            fn give(&mut self, agent: &str) -> Value {
                let r = self.rpc(
                    "tools/call",
                    json!({"name": "task_give", "arguments": {"task_id": "t-1", "agent": agent}}),
                );
                let text = r["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                serde_json::from_str(&text).unwrap()
            }
        }
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let d = dir("shared-give");
        let k = key();
        trust(&d.0, "dev-1", &k);
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        mesh.set_team_writer(true);
        mesh.set_agent_identities(Arc::new(Ledger));
        mesh.set_hub_statements(Arc::new(teams(&d.0)));
        let hub = Arc::new(Hub::default());
        mesh.set_remote(hub.clone());
        let policy = Arc::new(Policy(false.into()));
        mesh.set_leader_gives(policy.clone());
        let run = Arc::new(Run(Mutex::new([2; 16])));
        mesh.set_take_next_gate(run.clone());
        mesh.mark_shared_for_test("p");
        mesh.take_team_statement(&statement(3, Some(grant(&k, "dev-1", "p", 3, 2))))
            .unwrap();
        let sock = mesh
            .register(AgentInfo {
                id: AgentId::new("lead"),
                node: "n2".into(),
                project: "p".into(),
                kind: "fixture".into(),
                label: "lead".into(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        let w = agora_platform::local_connect(&sock).unwrap();
        let r = w.try_clone().unwrap();
        r.set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let mut a = Client {
            w,
            r: BufReader::new(r),
        };
        a.rpc("initialize", json!({"protocolVersion": "2025-06-18"}));

        // A hub that does not carry gives: not listed.
        mesh.hub_welcomed(&[agora_protocol::handshake::TEAM_V1.into()]);
        assert!(!a.gives());
        mesh.hub_welcomed(&[
            agora_protocol::handshake::TEAM_V1.into(),
            agora_protocol::handshake::TEAM_LEADER_GIVE_TARGET_V1.into(),
        ]);
        // This machine's policy is `off`: not listed, and a call is refused here.
        assert!(!a.gives());
        assert_eq!(a.give("m1/b")["error"]["params"]["reason"], "policy");
        assert!(hub.0.lock().unwrap().is_empty());
        policy.0.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(a.gives());
        assert_eq!(
            a.give("m1/b"),
            json!({"task_id": "t-1", "agent": "m1/b", "queued": false, "queue_len": 0})
        );
        assert_eq!(
            hub.0.lock().unwrap().as_slice(),
            &[(
                "lead".to_owned(),
                "p".to_owned(),
                json!({"task_id": "t-1", "agent": "m1/b"}),
                [2; 16]
            )]
        );
        // Another run of the leader: refused here, the hub not asked.
        *run.0.lock().unwrap() = [3; 16];
        assert_eq!(a.give("m1/b")["error"]["code"], "team.not_leader");
        assert_eq!(hub.0.lock().unwrap().len(), 1);
        mesh.hub_disconnected();
        assert!(!a.gives());
    }
    /// t-3205 S11b: on a shared project the leader the hub's statement names, with `move_on_quota`, gets `task_transfer` only while the
    /// hub agreed on carrying hand-ons and this machine's policy lets its leaders give; the call goes to the hub as it was made, stamped
    /// with the calling run, and the hub's answer is the tool's. A grant without `move_on_quota` lists nothing; another run is refused here.
    #[test]
    fn a_shared_projects_leader_hands_on_through_the_hub_from_its_bound_run() {
        use crate::mesh_server::{BoardError, BoardReply, RemoteLink, TakeNextGate};
        use agora_core::AgentId;
        use agora_mesh::broker::AgentInfo;
        use serde_json::{json, Value};
        use std::io::{BufRead, BufReader};
        struct Run(Mutex<[u8; 16]>);
        impl TakeNextGate for Run {
            fn run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
                Ok(*self.0.lock().unwrap())
            }
            fn reporting_run(&self, _: &AgentId) -> Result<[u8; 16], &'static str> {
                Ok(*self.0.lock().unwrap())
            }
        }
        struct Ledger;
        impl crate::mesh_server::AgentIdentities for Ledger {
            fn identity(&self, agent: &AgentId) -> Option<agora_core::team::AgentIdentity> {
                Some(agora_core::team::AgentIdentity {
                    node: agora_core::NodeId::new("n2"),
                    agent: agent.clone(),
                    first_run: agora_core::RunId::new([1; 16]),
                })
            }
        }
        struct Policy(std::sync::atomic::AtomicBool);
        impl crate::mesh_server::LeaderGives for Policy {
            fn give(
                &self,
                _: &crate::mesh_server::LeaderGive<'_>,
            ) -> Result<serde_json::Value, Error> {
                Err(Error::new(ErrorCode::Internal))
            }
            fn gives_from_here(&self) -> bool {
                self.0.load(std::sync::atomic::Ordering::SeqCst)
            }
        }
        type Forwarded = (String, String, Value, [u8; 16]);
        #[derive(Default)]
        struct Hub(Mutex<Vec<Forwarded>>);
        impl RemoteLink for Hub {
            fn post(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &[String],
                done: Box<dyn FnOnce(Result<(), String>) + Send>,
            ) {
                done(Err("node.offline".into()));
            }
            fn board(
                &self,
                _: &str,
                project: &str,
                _: &str,
                _: &str,
                done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
            ) {
                let answer =
                    json!({"project": project, "team_version": 3, "you": {"role": "leader"}});
                done(Ok(BoardReply {
                    shared: true,
                    result_json: agora_mesh::mcp::ok_tool_result(&answer).to_string(),
                }));
            }
            fn transfer(
                &self,
                from: &str,
                project: &str,
                arguments: &str,
                run: [u8; 16],
                done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
            ) {
                let args: Value = serde_json::from_str(arguments).unwrap();
                let answer =
                    json!({"task_id": args["task_id"], "to": args["to"], "replayed": false});
                self.0
                    .lock()
                    .unwrap()
                    .push((from.to_owned(), project.to_owned(), args, run));
                done(Ok(BoardReply {
                    shared: true,
                    result_json: agora_mesh::mcp::ok_tool_result(&answer).to_string(),
                }));
            }
        }
        struct Client {
            w: agora_platform::LocalStream,
            r: BufReader<agora_platform::LocalStream>,
        }
        impl Client {
            fn rpc(&mut self, method: &str, params: Value) -> Value {
                crate::mesh_server::send_line(
                    &mut self.w,
                    &json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
                        .to_string(),
                )
                .unwrap();
                let mut line = String::new();
                self.r.read_line(&mut line).unwrap();
                serde_json::from_str(&line).unwrap()
            }
            fn lists(&mut self) -> bool {
                let list = self.rpc("tools/list", json!({}));
                list["result"]["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["name"] == "task_transfer")
            }
            fn transfer(&mut self, to: &str) -> Value {
                let r = self.rpc(
                    "tools/call",
                    json!({"name": "task_transfer", "arguments": {"task_id": "t-1", "to": to}}),
                );
                let text = r["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                serde_json::from_str(&text).unwrap()
            }
        }
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let d = dir("shared-hand-on");
        let k = key();
        trust(&d.0, "dev-1", &k);
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        mesh.set_team_writer(true);
        mesh.set_agent_identities(Arc::new(Ledger));
        mesh.set_hub_statements(Arc::new(teams(&d.0)));
        let hub = Arc::new(Hub::default());
        mesh.set_remote(hub.clone());
        let policy = Arc::new(Policy(true.into()));
        mesh.set_leader_gives(policy.clone());
        let run = Arc::new(Run(Mutex::new([2; 16])));
        mesh.set_take_next_gate(run.clone());
        mesh.mark_shared_for_test("p");
        // A grant without `move_on_quota` first.
        mesh.take_team_statement(&statement(3, Some(grant(&k, "dev-1", "p", 3, 2))))
            .unwrap();
        let sock = mesh
            .register(AgentInfo {
                id: AgentId::new("lead"),
                node: "n2".into(),
                project: "p".into(),
                kind: "fixture".into(),
                label: "lead".into(),
                worktree: String::new(),
                state: "idle".into(),
            })
            .unwrap();
        let w = agora_platform::local_connect(&sock).unwrap();
        let r = w.try_clone().unwrap();
        r.set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let mut a = Client {
            w,
            r: BufReader::new(r),
        };
        a.rpc("initialize", json!({"protocolVersion": "2025-06-18"}));
        mesh.hub_welcomed(&[
            agora_protocol::handshake::TEAM_V1.into(),
            agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1.into(),
        ]);
        assert!(!a.lists(), "the grant does not hold move_on_quota");
        mesh.take_team_statement(&statement(
            4,
            Some(grant_of(&k, "dev-1", "p", 4, 2, &["move_on_quota"])),
        ))
        .unwrap();
        // A hub that does not carry hand-ons: not listed.
        mesh.hub_welcomed(&[agora_protocol::handshake::TEAM_V1.into()]);
        assert!(!a.lists());
        mesh.hub_welcomed(&[
            agora_protocol::handshake::TEAM_V1.into(),
            agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_TARGET_V1.into(),
        ]);
        assert!(a.lists());
        assert_eq!(
            a.transfer("m1/b"),
            json!({"task_id": "t-1", "to": "m1/b", "replayed": false})
        );
        assert_eq!(
            hub.0.lock().unwrap().as_slice(),
            &[(
                "lead".to_owned(),
                "p".to_owned(),
                json!({"task_id": "t-1", "to": "m1/b"}),
                [2; 16]
            )]
        );
        // This machine's policy is `off`: not listed, and a call is refused here.
        policy.0.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(!a.lists());
        assert_eq!(a.transfer("m1/b")["error"]["params"]["reason"], "policy");
        policy.0.store(true, std::sync::atomic::Ordering::SeqCst);
        // Another run of the leader: refused here, the hub not asked.
        *run.0.lock().unwrap() = [3; 16];
        assert_eq!(a.transfer("m1/b")["error"]["code"], "team.not_leader");
        assert_eq!(hub.0.lock().unwrap().len(), 1);
        mesh.hub_disconnected();
        assert!(!a.lists());
    }

    /// t-15843 (ADR-0169 Amendment K): a team of `dev` (Developer, first run 7) and `rev` (Reviewer, first run 9) on node `n`.
    fn k_team(t: &HubTeams, version: u64) {
        let mut s = statement(version, None);
        for (agent, first, role) in [
            ("dev", 7, v1::TeamRole::Developer),
            ("rev", 9, v1::TeamRole::Reviewer),
        ] {
            s.upserted.push(v1::TeamMember {
                agent: Some(v1::TeamAgentIdentity {
                    node_id: "n".into(),
                    agent_id: agent.into(),
                    first_run_id: vec![first; 16],
                }),
                role: role as i32,
                ..Default::default()
            });
        }
        t.take(&s, NOW).unwrap();
    }

    /// A flow added beside those in force (Amendment D) whose one slot is bound to the Reviewer role.
    fn k_reviewers_flow(owner: &EcdsaKeyPair, version: u64, hour: u64) -> v1::FlowStatement {
        let mut s = flow_statement(owner, "d1", version, b"two", hour);
        s.bindings = vec![v1::FlowRoleBinding {
            slot: "reviewer".into(),
            to: Some(v1::flow_role_binding::To::Role(
                v1::TeamRole::Reviewer as i32,
            )),
        }];
        s.signature = owner
            .sign(
                &ring::rand::SystemRandom::new(),
                &agora_protocol::flow::message_v2_of(&s),
            )
            .unwrap()
            .as_ref()
            .to_vec();
        s
    }

    /// Amendment K decisions 1, 2 and 6: an agent's own report of a card counts for a check of it only under the very flow the check
    /// names, while that flow, kept and ordinary, binds the agent by the first run the report was noted with; never for another agent, an
    /// agent bound by no flow, or another first run. The notes are kept on disk and outlive a restart.
    #[test]
    fn a_report_counts_for_a_check_only_under_the_named_flow_that_binds_its_agent() {
        let d = dir("k-reported");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let hour = NOW + 60 * 60 * 1000;
        k_team(&t, 2);
        let one = flow_statement(&owner, "d1", 2, b"one", hour);
        t.take_flow(&one, NOW).unwrap();
        let (seven, nine) = (hex(&[7; 16]), hex(&[9; 16]));
        assert!(
            !t.holds("p", "t-1", "dev", &one.flow_sha256),
            "nothing given, nothing reported"
        );
        assert!(t.note_report("p", "t-1", "dev", &seven));
        assert!(t.holds("p", "t-1", "dev", &one.flow_sha256));
        assert!(
            !t.holds("p", "t-1", "rev", &one.flow_sha256),
            "another agent reported nothing"
        );
        assert!(
            !t.note_report("p", "t-1", "rev", &nine),
            "bound by no flow kept: nothing noted"
        );
        assert!(
            !t.note_report("p", "t-2", "dev", &hex(&[8; 16])),
            "another first run: nothing noted"
        );
        assert!(
            !t.note_report("q", "t-1", "dev", &seven),
            "a project whose flow is not kept here"
        );
        // Two flows kept: the agent bound only in the first; a check naming the second is refused.
        k_team(&t, 3);
        let two = k_reviewers_flow(&owner, 3, hour);
        assert!(t.take_flow(&two, NOW).unwrap().is_empty());
        assert!(
            !t.holds("p", "t-1", "dev", &two.flow_sha256),
            "the check's flow does not bind dev"
        );
        assert!(t.holds("p", "t-1", "dev", &one.flow_sha256));
        assert!(t.note_report("p", "t-3", "rev", &nine));
        assert!(t.holds("p", "t-3", "rev", &two.flow_sha256));
        assert!(!t.holds("p", "t-3", "rev", &one.flow_sha256));
        // On disk: a restart keeps them.
        let again = teams(&d.0);
        assert!(again.holds("p", "t-1", "dev", &one.flow_sha256));
        assert!(again.holds("p", "t-3", "rev", &two.flow_sha256));
        // A report the board refused leaves no note.
        t.forget_report("p", "t-1", "dev");
        assert!(!t.holds("p", "t-1", "dev", &one.flow_sha256));
        assert!(!teams(&d.0).holds("p", "t-1", "dev", &one.flow_sha256));
    }

    /// Amendment K decisions 5 and 6: notes are a list of their own (64 a project, the oldest first out), so reports never push a give
    /// record out; a handoff the board took ends the record and the note of that card for that agent; the notes of an agent end with the
    /// last ordinary flow that binds it.
    #[test]
    fn reports_push_out_no_give_and_end_with_the_handoff_or_the_last_binding_flow() {
        let d = dir("k-bounds");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let hour = NOW + 60 * 60 * 1000;
        k_team(&t, 2);
        let one = flow_statement(&owner, "d1", 2, b"one", hour);
        t.take_flow(&one, NOW).unwrap();
        k_team(&t, 3);
        let two = k_reviewers_flow(&owner, 3, hour);
        t.take_flow(&two, NOW).unwrap();
        let seven = hex(&[7; 16]);
        t.note_flow_give("p", &one.flow_sha256, "t-given", "dev", &seven)
            .unwrap()
            .unwrap();
        for i in 0..=MAX_REPORTED {
            assert!(t.note_report("p", &format!("t-r{i}"), "dev", &seven));
        }
        assert!(t.note_report("p", "t-rev", "rev", &hex(&[9; 16])));
        let kept = t.kept("p").unwrap();
        assert_eq!(kept.reported.len(), MAX_REPORTED);
        assert!(
            kept.reported
                .iter()
                .all(|r| r.task != "t-r0" && r.task != "t-r1"),
            "the oldest went first"
        );
        assert_eq!(
            t.flow_given_to("p", "t-given").as_deref(),
            Some("dev"),
            "65 reports push out no give"
        );
        assert!(t.holds("p", "t-given", "dev", &one.flow_sha256));
        // The board took dev's own handoff of the card: no check of it for dev here any more.
        assert!(t.note_report("p", "t-given", "dev", &seven));
        t.forget_handed_on("p", "t-given", "dev");
        assert_eq!(t.flow_given_to("p", "t-given"), None);
        assert!(!t.holds("p", "t-given", "dev", &one.flow_sha256));
        // The flow that binds dev stops: dev's notes go, rev's stay with the flow that binds it.
        assert!(t.drop_flow("p", &one.flow_sha256).unwrap());
        let kept = teams(&d.0).kept("p").unwrap();
        assert!(
            kept.reported.iter().all(|r| r.agent == "rev"),
            "{:?}",
            kept.reported
        );
        assert_eq!(kept.reported.len(), 1);
    }

    /// t-17708: a card its agent has no longer (taken back by the person, given back by the agent, handed on) leaves neither the record of
    /// its give nor a note of an earlier report here, also after a restart. The word is about the give before it: one made since, or whose
    /// claim was on its way as the word came in, stays, as do other agents' and other cards' records.
    #[test]
    fn a_card_its_agent_let_go_of_leaves_no_record_of_that_give() {
        let d = dir("let-go");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let hour = NOW + 60 * 60 * 1000;
        k_team(&t, 2);
        let one = flow_statement(&owner, "d1", 2, b"one", hour);
        t.take_flow(&one, NOW).unwrap();
        let seven = hex(&[7; 16]);
        let give = |task: &str| {
            t.note_flow_give("p", &one.flow_sha256, task, "dev", &seven)
                .unwrap()
                .unwrap();
        };
        let holds = |task: &str| t.holds("p", task, "dev", &one.flow_sha256);
        for (project, handed_on) in [(None, false), (None, true), (Some("p"), false)] {
            assert!(t.note_report("p", "t-1", "dev", &seven));
            for task in ["t-1", "t-2"] {
                give(task);
                t.give_claimed("p", task);
            }
            let seen = t.gives_seen();
            t.forget_let_go(project, "t-1", "rev", handed_on, &seen);
            t.forget_let_go(Some("other"), "t-1", "dev", handed_on, &seen);
            assert!(holds("t-1"), "another agent's word, another project's");
            t.forget_let_go(project, "t-1", "dev", handed_on, &seen);
            assert!(!holds("t-1") && holds("t-2"));
            let again = teams(&d.0);
            assert!(!again.holds("p", "t-1", "dev", &one.flow_sha256));
            assert!(again.holds("p", "t-2", "dev", &one.flow_sha256));
        }
        // The flow gives the card again while the word is on its way: before it came in, not yet claimed, and after it.
        give("t-1");
        let claiming = t.gives_seen();
        t.give_claimed("p", "t-1");
        t.forget_let_go(None, "t-1", "dev", false, &claiming);
        assert!(holds("t-1"), "its claim was on its way");
        let before = t.gives_seen();
        give("t-1");
        t.give_claimed("p", "t-1");
        t.forget_let_go(None, "t-1", "dev", false, &before);
        assert!(holds("t-1"), "given since");
        t.forget_let_go(None, "t-1", "dev", false, &t.gives_seen());
        assert!(!holds("t-1"));
    }

    /// t-17708: a flow that checks a card given back runs that check for the agent that gave it back, so its record stays. One that gives the
    /// card again first does not.
    #[test]
    fn a_flow_that_checks_a_card_given_back_keeps_the_record_of_its_give() {
        let flow = |given_back: &str| {
            format!(
                "format = 1\nname = \"lead-dev\"\nslots = [\"developer\"]\n\n\
                 [[steps]]\nid = \"take\"\nkind = \"take\"\nnext = \"give\"\n\n\
                 [[steps]]\nid = \"give\"\nkind = \"give\"\nslot = \"developer\"\nnext = \"wait\"\n\n\
                 [[steps]]\nid = \"wait\"\nkind = \"wait\"\nfor = \"reported\"\nnext = \"tests\"\ngiven_back = {given_back}\n\n\
                 [[steps]]\nid = \"tests\"\nkind = \"check\"\nargv = [\"true\"]\ntimeout_s = 60\nnext = \"passed\"\n\n\
                 [[steps]]\nid = \"passed\"\nkind = \"branch\"\nif_true = \"take\"\nif_false = \"take\"\n"
            )
        };
        for (way, stays) in [("\"tests\"", true), ("{ to = \"give\", max = 1 }", false)] {
            let text = flow(way);
            let parsed = agora_core::flow::parse(text.as_bytes());
            assert!(parsed.is_ok(), "{way}: {:?}", parsed.err());
            let d = dir("let-go-check");
            let owner = key();
            trust(&d.0, "d1", &owner);
            let t = teams(&d.0);
            k_team(&t, 2);
            let one = flow_statement(&owner, "d1", 2, text.as_bytes(), NOW + 60 * 60 * 1000);
            t.take_flow(&one, NOW).unwrap();
            for (handed_on, stays) in [(false, stays), (true, false)] {
                t.record_flow_give("p", &one.flow_sha256, "t-1", "dev")
                    .unwrap();
                t.forget_let_go(None, "t-1", "dev", handed_on, &t.gives_seen());
                assert_eq!(!t.kept("p").unwrap().flow_given.is_empty(), stays, "{way}");
            }
        }
    }

    /// agent-69's point for 64: the owner's Stop of a card (`forget_stopped_card`) ends its run, so a check of it no longer runs for the
    /// agent that reported it here; also after a restart. The note names no flow: while another ordinary flow kept here binds that agent,
    /// it stays.
    #[test]
    fn a_stopped_cards_note_goes_unless_another_ordinary_flow_binds_its_agent() {
        let d = dir("k-stopped");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let hour = NOW + 60 * 60 * 1000;
        k_team(&t, 2);
        let one = flow_statement(&owner, "d1", 2, b"one", hour);
        t.take_flow(&one, NOW).unwrap();
        let seven = hex(&[7; 16]);
        assert!(t.note_report("p", "t-a", "dev", &seven));
        assert!(t.holds("p", "t-a", "dev", &one.flow_sha256));
        t.forget_stopped_card("p", &one.flow_sha256, "t-a");
        assert!(
            !t.holds("p", "t-a", "dev", &one.flow_sha256),
            "its check is refused"
        );
        assert!(
            !teams(&d.0).holds("p", "t-a", "dev", &one.flow_sha256),
            "after a restart too"
        );
        // A second ordinary flow binds dev: the note of a card stopped under the first stays.
        k_team(&t, 3);
        let other = flow_statement(&owner, "d1", 3, b"other", hour);
        t.take_flow(&other, NOW).unwrap();
        assert!(t.note_report("p", "t-b", "dev", &seven));
        t.forget_stopped_card("p", &one.flow_sha256, "t-b");
        assert!(t.holds("p", "t-b", "dev", &other.flow_sha256));
    }

    /// Amendment K decision 3: never for a pinned flow; the agent it names reported a card it was not given.
    #[test]
    fn a_pinned_flow_takes_no_report_for_its_check() {
        let d = dir("k-pinned");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams_of(&d.0, "n2");
        let mut s = statement(3, None);
        s.upserted.push(v1::TeamMember {
            agent: Some(v1::TeamAgentIdentity {
                node_id: "n2".into(),
                agent_id: "dev".into(),
                first_run_id: vec![1; 16],
            }),
            role: v1::TeamRole::Developer as i32,
            ..Default::default()
        });
        t.take(&s, NOW).unwrap();
        let hour = NOW + 60 * 60 * 1000;
        let enable = pinned_enable(&owner, "d1", 2, b"one", hour, 7, false);
        t.take_specialist_flow(&enable, NOW).unwrap();
        let sha = enable.statement.unwrap().flow_sha256;
        assert!(!t.note_report("p", "t-1", "dev", &hex(&[1; 16])));
        assert!(!t.holds("p", "t-1", "dev", &sha));
        assert!(t.kept("p").unwrap().reported.is_empty());
    }

    /// Amendment K decisions 1 and 5 through an agent's own endpoint: its `task_complete` of a card of a shared project is noted before
    /// the call goes on; the note stays when the board took it or did not answer, and goes when the board refused it; a `handoff` the board
    /// took ends this node's give record and note of that card for that agent.
    #[test]
    fn an_agents_own_report_is_noted_through_its_endpoint_unless_the_board_refuses_it() {
        use crate::mesh_server::{BoardError, BoardReply, RemoteLink};
        use agora_core::AgentId;
        use agora_mesh::broker::AgentInfo;
        use serde_json::{json, Value};
        use std::io::{BufRead, BufReader};
        struct Ledger;
        impl crate::mesh_server::AgentIdentities for Ledger {
            fn identity(&self, agent: &AgentId) -> Option<agora_core::team::AgentIdentity> {
                Some(agora_core::team::AgentIdentity {
                    node: agora_core::NodeId::new("n"),
                    agent: agent.clone(),
                    first_run: agora_core::RunId::new([7; 16]),
                })
            }
        }
        /// The hub's board: answers each call as the test set it.
        struct Hub(Mutex<Result<BoardReply, BoardError>>);
        impl RemoteLink for Hub {
            fn post(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &[String],
                done: Box<dyn FnOnce(Result<(), String>) + Send>,
            ) {
                done(Err("node.offline".into()));
            }
            fn board(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &str,
                done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
            ) {
                done(self.0.lock().unwrap().clone());
            }
        }
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let d = dir("k-endpoint");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        mesh.set_agent_identities(Arc::new(Ledger));
        let teams_kept = Arc::new(teams(&d.0));
        mesh.set_hub_statements(teams_kept.clone());
        let ok = |answer: Value| -> Result<BoardReply, BoardError> {
            Ok(BoardReply {
                shared: true,
                result_json: agora_mesh::mcp::ok_tool_result(&answer).to_string(),
            })
        };
        let hub = Arc::new(Hub(Mutex::new(ok(json!({"ok": true})))));
        mesh.set_remote(hub.clone());
        mesh.mark_shared_for_test("p");
        k_team(&teams_kept, 2);
        let hour = NOW + 60 * 60 * 1000;
        let one = flow_statement(&owner, "d1", 2, b"one", hour);
        teams_kept.take_flow(&one, NOW).unwrap();
        let sock = mesh
            .register(AgentInfo {
                id: AgentId::new("dev"),
                node: "n".into(),
                project: "p".into(),
                kind: "fixture".into(),
                label: "dev".into(),
                worktree: String::new(),
                state: "working".into(),
            })
            .unwrap();
        let w = agora_platform::local_connect(&sock).unwrap();
        let r = w.try_clone().unwrap();
        r.set_read_timeout(Some(std::time::Duration::from_secs(30)))
            .unwrap();
        let mut r = BufReader::new(r);
        let mut w = w;
        let mut rpc = |method: &str, params: Value| -> Value {
            crate::mesh_server::send_line(
                &mut w,
                &json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string(),
            )
            .unwrap();
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        };
        rpc("initialize", json!({"protocolVersion": "2025-06-18"}));
        let mut report = |task: &str, answer: Result<BoardReply, BoardError>| {
            *hub.0.lock().unwrap() = answer;
            rpc(
                "tools/call",
                json!({"name": "task_complete", "arguments": {"task_id": task, "summary": "done", "refs": []}}),
            )
        };
        let holds = |task: &str| mesh.flow_holder_is("p", task, "dev", &one.flow_sha256);
        report("t-1", ok(json!({"ok": true})));
        assert!(holds("t-1"), "the board took it");
        let refused = agora_mesh::mcp::protocol_error_result(&Error::new(ErrorCode::TaskNotOwner));
        report(
            "t-2",
            Ok(BoardReply {
                shared: true,
                result_json: refused.to_string(),
            }),
        );
        assert!(!holds("t-2"), "the board refused it as a tool error");
        report(
            "t-3",
            Err(BoardError::Hub(Error::new(ErrorCode::TaskNotOwner))),
        );
        assert!(!holds("t-3"), "the hub refused it");
        report("t-4", Err(BoardError::Link("node.offline")));
        assert!(holds("t-4"), "no answer: the agent did say it");
        // A second report of a card whose first the board took, or did not answer, is refused: the first one's note stays.
        for (task, first) in [
            ("t-6", ok(json!({"ok": true}))),
            ("t-7", Err(BoardError::Link("node.offline"))),
        ] {
            report(task, first);
            report(
                task,
                Ok(BoardReply {
                    shared: true,
                    result_json: refused.to_string(),
                }),
            );
            assert!(
                holds(task),
                "{task}: a refusal undoes only what its own report wrote"
            );
            report(
                task,
                Err(BoardError::Hub(Error::new(ErrorCode::TaskNotOwner))),
            );
            assert!(holds(task), "{task}");
        }
        // dev hands t-1 on, and the board takes it: no check of it for dev here any more.
        teams_kept
            .note_flow_give("p", &one.flow_sha256, "t-5", "dev", &hex(&[7; 16]))
            .unwrap()
            .unwrap();
        *hub.0.lock().unwrap() = ok(json!({"ok": true}));
        for task in ["t-1", "t-5"] {
            rpc(
                "tools/call",
                json!({"name": "handoff", "arguments": {"to": "n/rev", "task_id": task, "summary": "yours", "refs": []}}),
            );
            assert!(!holds(task), "{task}");
        }
        assert_eq!(teams_kept.flow_given_to("p", "t-5"), None);
    }

    /// Amendment K decision 1, as agent-305 asked: two reports of one card by one agent at once, one taken and one refused, in either
    /// order: the note is there at the end; both refused: it is gone; one kept from before this start stands on its own.
    #[test]
    fn a_refused_report_undoes_only_what_no_other_report_of_the_card_holds_up() {
        let d = dir("k-concurrent");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let hour = NOW + 60 * 60 * 1000;
        k_team(&t, 2);
        let one = flow_statement(&owner, "d1", 2, b"one", hour);
        t.take_flow(&one, NOW).unwrap();
        let seven = hex(&[7; 16]);
        let holds = |t: &HubTeams, task: &str| t.holds("p", task, "dev", &one.flow_sha256);
        // Taken first, refused second.
        assert!(t.note_report("p", "t-a", "dev", &seven));
        assert!(t.note_report("p", "t-a", "dev", &seven));
        t.report_stands("p", "t-a", "dev");
        t.forget_report("p", "t-a", "dev");
        assert!(holds(&t, "t-a"));
        // Refused first, taken second.
        assert!(t.note_report("p", "t-b", "dev", &seven));
        assert!(t.note_report("p", "t-b", "dev", &seven));
        t.forget_report("p", "t-b", "dev");
        assert!(holds(&t, "t-b"), "the other report is still out");
        t.report_stands("p", "t-b", "dev");
        assert!(holds(&t, "t-b"));
        // Both refused: nothing stands.
        assert!(t.note_report("p", "t-c", "dev", &seven));
        assert!(t.note_report("p", "t-c", "dev", &seven));
        t.forget_report("p", "t-c", "dev");
        t.forget_report("p", "t-c", "dev");
        assert!(!holds(&t, "t-c"));
        // A note kept from before a restart stands on its own: a refused report after the restart leaves it.
        let again = teams(&d.0);
        assert!(again.note_report("p", "t-a", "dev", &seven));
        again.forget_report("p", "t-a", "dev");
        assert!(holds(&again, "t-a"));
    }

    /// agent-69's finding: a second report of the card noted while a refused one is undone (after its settling, before its removal) is
    /// noted on its own, after the removal, and stands once the board takes it. It waits for the lock the undoing holds.
    #[test]
    fn a_report_noted_while_a_refused_one_is_undone_stands_on_its_own() {
        let d = dir("k-between");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let t = teams(&d.0);
        let hour = NOW + 60 * 60 * 1000;
        k_team(&t, 2);
        let one = flow_statement(&owner, "d1", 2, b"one", hour);
        t.take_flow(&one, NOW).unwrap();
        let seven = hex(&[7; 16]);
        assert!(t.note_report("p", "t-a", "dev", &seven));
        std::thread::scope(|s| {
            let mut second = None;
            t.forget_report_between("p", "t-a", "dev", || {
                second = Some(s.spawn(|| t.note_report("p", "t-a", "dev", &seven)));
                // Long enough for the second report to reach the lock, or the gap if there were one.
                std::thread::sleep(std::time::Duration::from_millis(300));
            });
            assert!(second.map(|h| h.join().unwrap()).unwrap_or(false));
        });
        t.report_stands("p", "t-a", "dev");
        assert!(t.holds("p", "t-a", "dev", &one.flow_sha256));
    }

    /// t-19503 part 2 (agent-305): when "not shared" is cached and a local miss triggers a fresh
    /// ask for `task_complete`, the noted report is settled once with the fresh answer: kept when
    /// the hub takes the report, removed when the hub freshly answers "not shared".
    #[test]
    fn a_cached_not_shared_report_keeps_its_note_when_the_fresh_ask_succeeds() {
        use crate::mesh_server::{BoardError, BoardReply, RemoteLink};
        use agora_core::AgentId;
        use agora_mesh::broker::AgentInfo;
        use serde_json::{json, Value};
        use std::io::{BufRead, BufReader};
        use std::time::Instant;
        struct Ledger;
        impl crate::mesh_server::AgentIdentities for Ledger {
            fn identity(&self, agent: &AgentId) -> Option<agora_core::team::AgentIdentity> {
                Some(agora_core::team::AgentIdentity {
                    node: agora_core::NodeId::new("n"),
                    agent: agent.clone(),
                    first_run: agora_core::RunId::new([7; 16]),
                })
            }
        }
        struct Hub(Mutex<Result<BoardReply, BoardError>>);
        impl RemoteLink for Hub {
            fn post(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &[String],
                done: Box<dyn FnOnce(Result<(), String>) + Send>,
            ) {
                done(Err("unused".into()));
            }
            fn board(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &str,
                done: Box<dyn FnOnce(Result<BoardReply, BoardError>) + Send>,
            ) {
                done(self.0.lock().unwrap().clone());
            }
        }
        if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
            return;
        }
        let d = dir("k-t19503-p2");
        let owner = key();
        trust(&d.0, "d1", &owner);
        let mesh =
            super::super::MeshServer::new(&d.0.join("m"), agora_mesh::broker::Limits::default())
                .unwrap();
        mesh.set_agent_identities(Arc::new(Ledger));
        let teams_kept = Arc::new(teams(&d.0));
        mesh.set_hub_statements(teams_kept.clone());
        let ok = Ok(BoardReply {
            shared: true,
            result_json: agora_mesh::mcp::ok_tool_result(&json!({"ok": true})).to_string(),
        });
        let hub = Arc::new(Hub(Mutex::new(ok.clone())));
        mesh.set_remote(hub.clone());
        k_team(&teams_kept, 2);
        let hour = NOW + 60 * 60 * 1000;
        let one = flow_statement(&owner, "d1", 2, b"one", hour);
        teams_kept.take_flow(&one, NOW).unwrap();
        let sock = mesh
            .register(AgentInfo {
                id: AgentId::new("dev"),
                node: "n".into(),
                project: "p".into(),
                kind: "fixture".into(),
                label: "dev".into(),
                worktree: String::new(),
                state: "working".into(),
            })
            .unwrap();
        let mut w = agora_platform::local_connect(&sock).unwrap();
        let r = w.try_clone().unwrap();
        r.set_read_timeout(Some(std::time::Duration::from_secs(30)))
            .unwrap();
        let mut r = BufReader::new(r);
        let mut rpc = |method: &str, params: Value| -> Value {
            crate::mesh_server::send_line(
                &mut w,
                &json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string(),
            )
            .unwrap();
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        };
        rpc("initialize", json!({"protocolVersion": "2025-06-18"}));

        // 1. Stale "not shared" cache + hub takes the report: the note stands.
        mesh.shares.set_not_shared_since("p", Instant::now());
        *hub.0.lock().unwrap() = ok;
        rpc(
            "tools/call",
            json!({"name": "task_complete", "arguments": {"task_id": "t-1", "summary": "done", "refs": []}}),
        );
        assert!(
            mesh.flow_holder_is("p", "t-1", "dev", &one.flow_sha256),
            "note must stay when the fresh ask succeeds"
        );

        // 2. Stale "not shared" cache + hub freshly says "not shared": the note is gone.
        mesh.shares.set_not_shared_since("p", Instant::now());
        *hub.0.lock().unwrap() = Ok(BoardReply {
            shared: false,
            result_json: String::new(),
        });
        rpc(
            "tools/call",
            json!({"name": "task_complete", "arguments": {"task_id": "t-2", "summary": "done", "refs": []}}),
        );
        assert!(
            !mesh.flow_holder_is("p", "t-2", "dev", &one.flow_sha256),
            "note must be removed when the hub freshly answers not shared"
        );
    }
}
