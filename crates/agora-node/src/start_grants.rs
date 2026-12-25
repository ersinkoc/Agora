//! ADR-0170 (t-5861 step 2a): the start grants this machine keeps, and the check of an agent's start against one.
//!
//! The owner signs a grant on one of their devices for one machine and one project (`agora-start-grant-v1`, ADR-0020). This node keeps
//! at most one per project, in a private file beside its other state, and checks it again before every start: a device the owner no
//! longer trusts, or limited to some projects, ends the grant at its next use. A start the grant covers needs no card; one it does not
//! cover is refused with a stable code and never becomes a card (decision 3).
//!
//! The check, in this order (decision 5; each refusal names its limit):
//! 1. covered: the asker may start (`who`), the kind is listed, the folder is a listed one or below it, the grant has not ended
//!    (`agent.start_not_granted` `reason`);
//! 2. the machine's policy: a grant that skips permissions never widens `forbid` or `confined_only` (`agent.start_policy`);
//! 3. the plan: the kind's newest reading at or over the grant's percent, or a working kind silent for [`PLAN_UNKNOWN_MS`]
//!    (`agent.start_quota` `plan` / `plan_unknown`);
//! 4. the machine: [`v1::StartGrant::max_running`] agents running on it, every agent counted (`machine`);
//! 5. the project: [`v1::StartGrant::starts_per_hour`] granted starts in the last hour (`project_hour`);
//! 6. the rate: one start every [`RATE_MS`] per asking agent (`rate`).
//!
//! Pure state and two files (the grants, and their starts of the last hour): no clock of its own, no supervisor, no socket. The caller passes the time, what runs, the plan as the node
//! last saw it and the signature check (`Grants::owner_signed`).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agora_protocol::start_grant::{shape, GrantShape};
use agora_protocol::v1;
use agora_protocol::{Error, ErrorCode};
use prost::Message;

/// t-6456 (F2611): beside [`START_GRANTS_FILE`], the kept grants' starts of the last hour, one `<grant_id> <ms>` line each, so a node's
/// restart does not count a grant's hour again from zero. Private as the grants are; at most [`v1::StartGrant::starts_per_hour`] lines
/// for each kept grant.
pub const START_GRANT_STARTS_FILE: &str = "start-grants-starts";

/// The file the grants are kept in, under the node's data folder: each grant as a length-delimited `StartGrant`, nothing else.
pub const START_GRANTS_FILE: &str = "start-grants.bin";
/// At most one granted start every this long per asking agent.
pub const RATE_MS: u64 = 10_000;
/// A kind that runs here and sent no reading for this long has an unknown plan, which holds a granted start back.
pub const PLAN_UNKNOWN_MS: u64 = 10 * 60 * 1000;
/// The window of [`v1::StartGrant::starts_per_hour`].
pub const HOUR_MS: u64 = 60 * 60 * 1000;
/// The largest grants file read; more than [`agora_protocol::start_grant::MAX_FOLDERS`]-sized grants for every project a machine
/// plausibly has, and a bound on what a damaged file costs.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// Who asks for a start, and what.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    /// The asking agent (this machine's, or another's as the hub carries it).
    pub asker: &'a str,
    /// It is the project's bound leader run (ADR-0155).
    pub leader: bool,
    pub kind: &'a str,
    /// The folder the helper would start in, as asked (made canonical here before it is compared).
    pub folder: &'a Path,
}

/// The kind's plan as this node sees it (ADR-0156; decision 5 as agent-224 refined it, D1): the caller reads its own table of the
/// kind's readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// Nothing holds the start back: the kind has no plan route (a shell, a pay-per-token API), or none of it runs here and its last
    /// reading's windows have reset (or there never was one). Such a kind is bounded by the machine's and the project's limits.
    Clear,
    /// An agent of the kind runs here and no reading came for [`PLAN_UNKNOWN_MS`].
    Unknown,
    /// The highest share used over the windows that have not reset, and when that window resets (0 when unknown).
    Seen {
        used_percent: u32,
        resets_at_ms: u64,
    },
}

/// What the machine says about a start right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    /// Agents running on this machine, every agent counted (agent-224's note 2).
    pub running: u32,
    /// The kind has a launch option that skips permissions (ADR-0059).
    pub kind_skips: bool,
    /// The machine's policy for agents that skip permissions (ADR-0059) when it refuses this start skipping them: `forbid`, or
    /// `confined_only` for a helper that would not be confined. `None` when the policy allows it.
    pub skip_refused_by: Option<&'static str>,
}

/// A start the grant covers: start it without a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Granted {
    pub grant_id: String,
    /// Start the kind with its skip-permissions option. False when the grant says no, or the kind has none (it then starts without, and
    /// the asker is told `skips_permissions = false`; agent-224's note 3).
    pub skip_permissions: bool,
}

/// A grant dropped as the file was read, and why: written to the node's audit by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    /// The project, or empty when the whole file was dropped.
    pub project_id: String,
    pub reason: &'static str,
}

/// ADR-0189 (A): the key a project's grant is kept under: its folded id, so a grant the owner signed under a former id of the project
/// (a repository that moved) is the project's grant (its signature is checked over the bytes as signed).
fn key(project_id: &str) -> String {
    agora_core::fold_project_id(project_id).into_owned()
}

#[derive(Debug, Clone)]
struct Kept {
    grant: v1::StartGrant,
    deadline: crate::until::Until,
    /// Granted starts of the last hour, oldest first.
    starts: VecDeque<u64>,
    /// The last granted start of each asking agent.
    last: HashMap<String, u64>,
}

impl Kept {
    fn new(grant: v1::StartGrant, now_ms: u64) -> Self {
        Self {
            deadline: crate::until::Until::new(now_ms, grant.expires_at_ms),
            grant,
            starts: VecDeque::new(),
            last: HashMap::new(),
        }
    }

    fn forget_old(&mut self, now_ms: u64) {
        while self
            .starts
            .front()
            .is_some_and(|t| t.saturating_add(HOUR_MS) <= now_ms)
        {
            self.starts.pop_front();
        }
        self.last.retain(|_, t| t.saturating_add(RATE_MS) > now_ms);
    }
}

/// Checks the owner's signature on a grant (`Grants::owner_signed` over `agora_protocol::start_grant::message_of`): `Err(AuthForbidden)` for a device the owner
/// limited to some projects, any other code for a signature this machine does not take.
pub type Verify<'a> =
    &'a dyn Fn(&v1::StartGrant, u64) -> Result<(), crate::device_trust::OwnerRefusal>;

/// Spends a grant's id once (`Grants`' kept nonces, by its signer, until `issued_at_ms` + the issue window): false when it was spent.
pub type Spend<'a> = &'a dyn Fn(&v1::StartGrant, u64) -> bool;

/// The grants of this machine, one per project.
#[derive(Debug, Default)]
pub struct StartGrants {
    node_id: String,
    /// `None` keeps them in memory only (tests).
    file: Option<PathBuf>,
    by_project: BTreeMap<String, Kept>,
    /// Granted starts that passed [`StartGrants::decide`] and are launching: counted with the running agents, so two askers at once
    /// cannot both take the machine's last place (the advisor's review); [`StartGrants::launched`] gives the place back.
    inflight: u32,
    /// A failed disk write must not run again on every supervision look.
    retry_end_after: Option<Instant>,
}

fn not_granted(reason: &str) -> Error {
    Error::new(ErrorCode::AgentStartNotGranted).with("reason", reason)
}

fn quota(limit: &str, retry_in_ms: Option<u64>) -> Error {
    let e = Error::new(ErrorCode::AgentStartQuota).with("limit", limit);
    match retry_in_ms {
        // Whole seconds, rounded up: "in 0 s" would be wrong while it still holds.
        Some(ms) => e.with(
            "retry_in_s",
            i64::try_from(ms.div_ceil(1000)).unwrap_or(i64::MAX),
        ),
        None => e.with("retry_in_s", "unknown"),
    }
}

/// The checks a kept grant passes again, at load and before each start: its shape as it was signed (the issue window is held to the
/// moment it was signed, not to now: a grant set days ago is still the one the owner signed), this machine, not ended, still vouched for.
fn still_good(
    g: &v1::StartGrant,
    node_id: &str,
    now_ms: u64,
    verify: Verify<'_>,
) -> Result<(), &'static str> {
    match shape(g, g.issued_at_ms) {
        Ok(()) => {}
        Err(GrantShape::Expired) => return Err("ended"),
        Err(_) => return Err("shape"),
    }
    if g.node_id != node_id {
        return Err("node");
    }
    if g.expires_at_ms <= now_ms {
        return Err("ended");
    }
    verify(g, now_ms).map_err(|_| "signature")
}

/// `requested` is one of `listed` or below it, both made canonical on this machine: a link inside a listed folder that leads out of it
/// leads out of the grant too (agent-224's Q5). A folder that cannot be made canonical (it does not exist) is covered by nothing.
pub fn folder_covered(listed: &[String], requested: &Path) -> bool {
    let Ok(requested) = std::fs::canonicalize(requested) else {
        return false;
    };
    listed
        .iter()
        .any(|f| std::fs::canonicalize(f).is_ok_and(|root| requested.starts_with(&root)))
}

impl StartGrants {
    /// No grants, kept in memory only.
    pub fn in_memory(node_id: &str) -> Self {
        Self {
            node_id: node_id.to_string(),
            file: None,
            by_project: BTreeMap::new(),
            inflight: 0,
            retry_end_after: None,
        }
    }

    /// The grants kept in `data_dir`, each checked again (fail-closed, agent-224's (b)): a file that cannot be read as this user's own,
    /// or does not parse, drops them all; a grant that no longer passes drops alone. What was dropped is returned for the audit.
    pub fn load(
        node_id: &str,
        data_dir: &Path,
        now_ms: u64,
        verify: Verify<'_>,
    ) -> (Self, Vec<Dropped>) {
        let file = data_dir.join(START_GRANTS_FILE);
        let mut me = Self {
            node_id: node_id.to_string(),
            file: Some(file.clone()),
            by_project: BTreeMap::new(),
            inflight: 0,
            retry_end_after: None,
        };
        let bytes = match read_private(&file) {
            Ok(Some(b)) => b,
            Ok(None) => return (me, Vec::new()),
            Err(_) => {
                return (
                    me,
                    vec![Dropped {
                        project_id: String::new(),
                        reason: "file",
                    }],
                )
            }
        };
        let Some(grants) = decode_all(&bytes) else {
            return (
                me,
                vec![Dropped {
                    project_id: String::new(),
                    reason: "file",
                }],
            );
        };
        let mut dropped = Vec::new();
        for g in grants {
            match still_good(&g, node_id, now_ms, verify) {
                Ok(()) => {
                    // Two kept for one project (signed under its id before and after the move): the newer is in force, as a newer
                    // grant replaces the one before it.
                    let k = key(&g.project_id);
                    match me.by_project.get(&k) {
                        Some(held) if held.grant.issued_at_ms >= g.issued_at_ms => {
                            dropped.push(Dropped {
                                project_id: g.project_id.clone(),
                                reason: "replaced",
                            })
                        }
                        _ => {
                            if let Some(older) = me.by_project.insert(k, Kept::new(g, now_ms)) {
                                dropped.push(Dropped {
                                    project_id: older.grant.project_id,
                                    reason: "replaced",
                                });
                            }
                        }
                    }
                }
                Err(reason) => dropped.push(Dropped {
                    project_id: g.project_id.clone(),
                    reason,
                }),
            }
        }
        if !dropped.is_empty() {
            // What is kept is what the file says from now on; a failure to write leaves the dropped ones to be dropped again.
            let _ = me.save();
        }
        // t-6456: each kept grant's starts of the last hour, by its own id (a grant set again under a new id counts from zero). A file that
        // cannot be read as this user's own, or does not parse, counts each grant's hour as full from now (fail-closed, as the grants file).
        let starts = match read_private(&file.with_file_name(START_GRANT_STARTS_FILE)) {
            Ok(None) => Some(Vec::new()),
            Ok(Some(b)) => decode_starts(&b),
            Err(_) => None,
        };
        match starts {
            Some(rows) => {
                for k in me.by_project.values_mut() {
                    let mut times: Vec<u64> = rows
                        .iter()
                        .filter(|(id, t)| {
                            *id == k.grant.grant_id && t.saturating_add(HOUR_MS) > now_ms
                        })
                        // A time ahead of now (the clock went back) holds a place for an hour from now at most.
                        .map(|(_, t)| (*t).min(now_ms))
                        .collect();
                    times.sort_unstable();
                    let cap = k.grant.starts_per_hour as usize;
                    k.starts = times.split_off(times.len().saturating_sub(cap)).into();
                }
            }
            None => {
                for k in me.by_project.values_mut() {
                    k.starts =
                        std::iter::repeat_n(now_ms, k.grant.starts_per_hour as usize).collect();
                }
                dropped.push(Dropped {
                    project_id: String::new(),
                    reason: "starts_file",
                });
            }
        }
        (me, dropped)
    }

    /// Takes the owner's grant for its project, replacing the one there was (`StartGrantSet`): its shape, this machine, signed within
    /// the issue window by a device the owner trusts and did not limit, and its id never taken before (`spend`: the node's kept nonces,
    /// until the issue window is over, across a restart), so a hub that replays a Set cannot bring back an ended grant, put an older one
    /// over a newer one or start its counts again. Kept on disk before this answers.
    pub fn set(
        &mut self,
        g: v1::StartGrant,
        now_ms: u64,
        verify: Verify<'_>,
        spend: Spend<'_>,
    ) -> Result<(), Error> {
        match shape(&g, now_ms) {
            Ok(()) => {}
            Err(GrantShape::Invalid) => {
                return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "grant"))
            }
            Err(GrantShape::Expired) => return Err(not_granted("ended")),
            Err(GrantShape::Signature) => {
                return Err(Error::new(ErrorCode::ApprovalSignatureInvalid)
                    .with("approval_id", "start_grant"))
            }
        }
        if g.node_id != self.node_id {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "node_id"));
        }
        verify(&g, now_ms).map_err(|r| {
            r.error(|code| {
                if code == ErrorCode::AuthForbidden {
                    Error::new(ErrorCode::AuthForbidden).with("action", "start_grant")
                } else {
                    Error::new(ErrorCode::ApprovalSignatureInvalid)
                        .with("approval_id", "start_grant")
                }
            })
        })?;
        if !spend(&g, now_ms) {
            return Err(
                Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "start_grant")
            );
        }
        let before = self
            .by_project
            .insert(key(&g.project_id), Kept::new(g.clone(), now_ms));
        if self.save().is_err() {
            // Not kept on disk: not in force either, so the answer and the machine agree.
            match before {
                Some(b) => self.by_project.insert(key(&g.project_id), b),
                None => self.by_project.remove(&key(&g.project_id)),
            };
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "start-grant-save"));
        }
        // The replaced grant's starts leave the file (a failure leaves them under an id no kept grant has: never read back).
        let _ = self.save_starts();
        Ok(())
    }

    /// Ends the project's grant (`StartGrantEnd`). Agents it started keep running. Returns whether there was one.
    pub fn end(&mut self, project_id: &str) -> Result<bool, Error> {
        let Some(before) = self.by_project.remove(&key(project_id)) else {
            return Ok(false);
        };
        if self.save().is_err() {
            self.by_project.insert(key(project_id), before);
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "start-grant-save"));
        }
        let _ = self.save_starts();
        Ok(true)
    }

    /// The project has a grant that has not ended: an agent's start there never raises a card (agent-224's note 1).
    pub fn in_force(&self, project_id: &str, now_ms: u64) -> bool {
        self.by_project
            .get(&key(project_id))
            .is_some_and(|k| !k.deadline.wall_passed(now_ms) && !k.deadline.steady_elapsed())
    }

    /// The node's supervision tick saves each steadily elapsed end once. A wall clock that jumped ahead only refuses starts while
    /// it says the grant is past its signed end; it cannot erase a seven-to-thirty-day grant from disk.
    pub fn expire_steady(&mut self) -> Result<usize, Error> {
        self.expire_steady_at(Instant::now())
    }

    fn expire_steady_at(&mut self, at: Instant) -> Result<usize, Error> {
        if self.retry_end_after.is_some_and(|next| at < next) {
            return Ok(0);
        }
        let ended: Vec<String> = self
            .by_project
            .iter()
            .filter(|(_, k)| k.deadline.steady_elapsed())
            .map(|(key, _)| key.clone())
            .collect();
        if ended.is_empty() {
            return Ok(0);
        }
        let removed: Vec<(String, Kept)> = ended
            .iter()
            .filter_map(|key| self.by_project.remove_entry(key))
            .collect();
        if self.save().is_err() {
            self.by_project.extend(removed);
            self.retry_end_after = at.checked_add(Duration::from_secs(60));
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "start-grant-save"));
        }
        self.retry_end_after = None;
        let _ = self.save_starts();
        Ok(ended.len())
    }

    /// Checks a start against the project's grant, in the order of the module's doc, and counts it when it passes. The signature is
    /// checked again first: a grant whose device the owner no longer trusts is dropped here and answers `ended`.
    pub fn decide(
        &mut self,
        project_id: &str,
        ask: &Ask<'_>,
        plan: Plan,
        machine: Machine,
        now_ms: u64,
        verify: Verify<'_>,
    ) -> Result<Granted, Error> {
        let Some(kept) = self.by_project.get(&key(project_id)) else {
            return Err(not_granted("ended"));
        };
        if kept.deadline.steady_elapsed() {
            let _ = self.end(project_id);
            return Err(not_granted("ended"));
        }
        if kept.deadline.wall_passed(now_ms) {
            return Err(not_granted("ended"));
        }
        if still_good(&kept.grant, &self.node_id, now_ms, verify).is_err() {
            let _ = self.end(project_id);
            return Err(not_granted("ended"));
        }
        let Some(kept) = self.by_project.get_mut(&key(project_id)) else {
            return Err(not_granted("ended"));
        };
        // Cloned: the counts below change `kept` (a start, not a hot path).
        let g = kept.grant.clone();
        // 1. Covered.
        let who_ok =
            g.who.iter().any(|w| w == "any") || (ask.leader && g.who.iter().any(|w| w == "leader"));
        if !who_ok {
            return Err(not_granted("who"));
        }
        if !g.kinds.iter().any(|k| k == ask.kind) {
            return Err(not_granted("kind"));
        }
        if !folder_covered(&g.folders, ask.folder) {
            return Err(not_granted("folder"));
        }
        // 2. The machine's policy is never widened (decision 4).
        let skip = g.skip_permissions && machine.kind_skips;
        if let Some(policy) = machine.skip_refused_by.filter(|_| skip) {
            return Err(Error::new(ErrorCode::AgentStartPolicy).with("policy", policy));
        }
        // 3. The plan.
        match plan {
            Plan::Clear => {}
            Plan::Unknown => return Err(quota("plan_unknown", None)),
            Plan::Seen {
                used_percent,
                resets_at_ms,
            } => {
                if used_percent >= g.quota_percent {
                    let retry = (resets_at_ms > now_ms).then(|| resets_at_ms - now_ms);
                    return Err(quota("plan", retry));
                }
            }
        }
        // 4. The machine.
        if machine.running.saturating_add(self.inflight) >= g.max_running {
            return Err(quota("machine", None));
        }
        // 5. The project's hour, then 6. the asker's rate.
        kept.forget_old(now_ms);
        if kept.starts.len() >= g.starts_per_hour as usize {
            let oldest = kept.starts.front().copied().unwrap_or(now_ms);
            return Err(quota(
                "project_hour",
                Some(oldest.saturating_add(HOUR_MS).saturating_sub(now_ms)),
            ));
        }
        if let Some(last) = kept.last.get(ask.asker) {
            return Err(quota(
                "rate",
                Some(last.saturating_add(RATE_MS).saturating_sub(now_ms)),
            ));
        }
        let grant_id = g.grant_id;
        kept.starts.push_back(now_ms);
        kept.last.insert(ask.asker.to_string(), now_ms);
        // t-6456: counted on disk before it is let through; not kept there, it is not let through (fail-closed, as `set`).
        if self.save_starts().is_err() {
            if let Some(kept) = self.by_project.get_mut(&key(project_id)) {
                kept.starts.pop_back();
                kept.last.remove(ask.asker);
            }
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "start-grant-save"));
        }
        self.inflight = self.inflight.saturating_add(1);
        Ok(Granted {
            grant_id,
            skip_permissions: skip,
        })
    }

    /// A start [`Self::decide`] let through has launched, or failed to: its place is counted by the running agents from now on.
    pub fn launched(&mut self) {
        self.inflight = self.inflight.saturating_sub(1);
    }

    /// The grants as `GrantList` shows them: each with the agents it started that still run (`running_of` the grant id) and its starts
    /// in the last hour.
    pub fn infos(&self, now_ms: u64, running_of: impl Fn(&str) -> u32) -> Vec<v1::StartGrantInfo> {
        self.by_project
            .values()
            .map(|k| v1::StartGrantInfo {
                grant: Some(k.grant.clone()),
                running: running_of(&k.grant.grant_id),
                starts_this_hour: k
                    .starts
                    .iter()
                    .filter(|t| t.saturating_add(HOUR_MS) > now_ms)
                    .count() as u32,
            })
            .collect()
    }

    /// Whether the project's grant starts helpers skipping permissions, while it is kept.
    pub fn skips(&self, project_id: &str) -> Option<bool> {
        self.by_project
            .get(&key(project_id))
            .map(|k| k.grant.skip_permissions)
    }

    /// The project's grant id, while it is kept.
    pub fn grant_id(&self, project_id: &str) -> Option<&str> {
        self.by_project
            .get(&key(project_id))
            .map(|k| k.grant.grant_id.as_str())
    }

    /// t-6456: writes the kept grants' starts of the last hour to [`START_GRANT_STARTS_FILE`] (the ones older are let go at each
    /// start, [`Kept::forget_old`]).
    fn save_starts(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut out = String::new();
        for k in self.by_project.values() {
            for t in &k.starts {
                out.push_str(&k.grant.grant_id);
                out.push(' ');
                out.push_str(&t.to_string());
                out.push('\n');
            }
        }
        // t-6472: durable, as it is written before the start it counts (a lost rename would let a start go uncounted).
        agora_platform::write_private_durable(
            &file.with_file_name(START_GRANT_STARTS_FILE),
            out.as_bytes(),
        )
    }

    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut out = Vec::new();
        for k in self.by_project.values() {
            k.grant
                .encode_length_delimited(&mut out)
                .map_err(io::Error::other)?;
        }
        agora_platform::write_private(file, &out)
    }
}

/// The newest plan reading of each kind and window this node saw (ADR-0156's readings, from the tools' files and status lines), for
/// [`Plan`]: kept here, not in the hub's route rows, so a start never waits on the hub (agent-224's Q1) and works whether or not the
/// machine shares its plan limits.
#[derive(Debug, Default)]
pub struct PlanReadings {
    /// `(kind, window)` → `(used_percent, resets_at_ms, observed_ms)`.
    rows: HashMap<(String, String), (u32, u64, u64)>,
    /// The kinds working here now (an agent of the kind in state `working`), each since it was first seen working without a break.
    working: HashMap<String, u64>,
}

/// At most this many `(kind, window)` rows; a new one past it replaces the one observed longest ago.
const MAX_PLAN_ROWS: usize = 256;

impl PlanReadings {
    /// The node's clock at the start of a readings tick. A backward correction must not leave the old future timestamp
    /// ahead of every fresh reading until the clock catches up. Keep the reading, but age it from this tick at most.
    pub fn clock(&mut self, now_ms: u64) {
        for row in self.rows.values_mut() {
            row.2 = row.2.min(now_ms);
        }
        for since in self.working.values_mut() {
            *since = (*since).min(now_ms);
        }
    }

    /// A raw plan reading of `kind` (a usage file's `[quota]` line or a status line), bounded as the hub is sent it (ADR-0156); its time
    /// is the line's own when it has one, never later than `now_ms`. One that does not bound is ignored.
    pub fn offer_raw(&mut self, kind: &str, raw: &agora_adapters::usage::QuotaRaw, now_ms: u64) {
        let Some(q) = raw.bound(now_ms) else {
            return;
        };
        let observed = raw.line_ms.map_or(now_ms, |t| t.min(now_ms));
        self.offer(kind, &q.window, q.used_percent, q.resets_at_ms, observed);
    }

    /// One reading of `kind`'s `window` observed at `observed_ms` (an older one than kept is ignored).
    pub fn offer(
        &mut self,
        kind: &str,
        window: &str,
        used_percent: u32,
        resets_at_ms: u64,
        observed_ms: u64,
    ) {
        let key = (kind.to_string(), window.to_string());
        if let Some(row) = self.rows.get_mut(&key) {
            if observed_ms >= row.2 {
                *row = (used_percent.min(100), resets_at_ms, observed_ms);
            }
            return;
        }
        if self.rows.len() >= MAX_PLAN_ROWS {
            if let Some(oldest) = self
                .rows
                .iter()
                .min_by_key(|(_, r)| r.2)
                .map(|(k, _)| k.clone())
            {
                self.rows.remove(&oldest);
            }
        }
        self.rows
            .insert(key, (used_percent.min(100), resets_at_ms, observed_ms));
    }

    /// The kinds working here at `now_ms` (the supervision tick, every round): a kind seen working for the first time starts its count,
    /// one no longer working ends it.
    pub fn working_now<'a>(&mut self, kinds: impl IntoIterator<Item = &'a str>, now_ms: u64) {
        let now: std::collections::HashSet<&str> = kinds.into_iter().collect();
        self.working.retain(|k, _| now.contains(k.as_str()));
        for k in now {
            self.working.entry(k.to_string()).or_insert(now_ms);
        }
    }

    /// The kind's plan now (D1, agent-224's refinement): `has_route` when its manifest reads a plan. A kind working here with no reading
    /// for [`PLAN_UNKNOWN_MS`] (counted from its newest reading, or from when it started working) is unknown: an idle agent writes no
    /// readings, so only working time makes a reading stale. Otherwise the highest share over the windows that have not reset counts; a
    /// reading without a reset time counts only while it is that fresh. Nothing left: clear.
    pub fn plan(&self, kind: &str, has_route: bool, now_ms: u64) -> Plan {
        let working_since = self.working.get(kind).copied();
        if !has_route {
            return Plan::Clear;
        }
        let rows: Vec<&(u32, u64, u64)> = self
            .rows
            .iter()
            .filter(|((k, _), _)| k == kind)
            .map(|(_, r)| r)
            .collect();
        if let Some(since) = working_since {
            let newest = rows.iter().map(|r| r.2).max().unwrap_or(0).max(since);
            if now_ms.saturating_sub(newest) > PLAN_UNKNOWN_MS {
                return Plan::Unknown;
            }
        }
        rows.iter()
            .filter(|(_, resets, observed)| {
                if *resets == 0 {
                    now_ms.saturating_sub(*observed) <= PLAN_UNKNOWN_MS
                } else {
                    *resets > now_ms
                }
            })
            .max_by_key(|(used, _, _)| *used)
            .map_or(Plan::Clear, |(used, resets, _)| Plan::Seen {
                used_percent: *used,
                resets_at_ms: *resets,
            })
    }
}

/// The file's bytes when it is a regular file of this user's own that others can neither read nor write (opened without following a
/// link); `Ok(None)` when there is none.
fn read_private(path: &Path) -> io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let file = match agora_platform::open_read_no_follow(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let meta = file.metadata()?;
    if !meta.is_file()
        || agora_platform::others_can_write(&meta)
        || agora_platform::others_can_read(&meta)
        || meta.len() > MAX_FILE
    {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

/// t-6456: every `(grant_id, ms)` of [`START_GRANT_STARTS_FILE`], or `None` when any line is not one.
fn decode_starts(bytes: &[u8]) -> Option<Vec<(String, u64)>> {
    std::str::from_utf8(bytes)
        .ok()?
        .lines()
        .map(|line| {
            let (id, t) = line.split_once(' ')?;
            (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))
                .then(|| Some((id.to_string(), t.parse().ok()?)))?
        })
        .collect()
}

/// Every grant in the file, or `None` when any part of it is not one.
fn decode_all(mut bytes: &[u8]) -> Option<Vec<v1::StartGrant>> {
    let mut out = Vec::new();
    while !bytes.is_empty() {
        out.push(v1::StartGrant::decode_length_delimited(&mut bytes).ok()?);
    }
    Some(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_protocol::start_grant::message_of;
    use std::ffi::OsStr;
    use std::ops::Deref;

    const NODE: &str = "node-a";
    const NOW: u64 = 1_800_000_000_000;

    struct TestDir(PathBuf);

    impl Deref for TestDir {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl AsRef<Path> for TestDir {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl AsRef<OsStr> for TestDir {
        fn as_ref(&self) -> &OsStr {
            self.0.as_os_str()
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dir(name: &str) -> TestDir {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d =
            std::env::temp_dir().join(format!("agora-sg-{name}-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&d).unwrap();
        TestDir(d)
    }

    fn grant(project: &str, folder: &Path) -> v1::StartGrant {
        v1::StartGrant {
            node_id: NODE.into(),
            project_id: project.into(),
            grant_id: "0123456789abcdef0123456789abcdef".into(),
            who: vec!["any".into(), "leader".into()],
            kinds: vec!["claude-code".into(), "codex".into()],
            folders: vec![folder.to_string_lossy().into_owned()],
            skip_permissions: true,
            max_running: 6,
            starts_per_hour: 20,
            quota_percent: 80,
            issued_at_ms: NOW,
            expires_at_ms: NOW + 7 * 24 * HOUR_MS,
            signer_device_id: "web-1".into(),
            signature: vec![7; 64],
        }
    }

    fn ok(_: &v1::StartGrant, _: u64) -> Result<(), crate::device_trust::OwnerRefusal> {
        Ok(())
    }

    /// Every id is new (the tests that are not about replays).
    fn fresh(_: &v1::StartGrant, _: u64) -> bool {
        true
    }

    fn machine() -> Machine {
        Machine {
            running: 1,
            kind_skips: true,
            skip_refused_by: None,
        }
    }

    fn ask<'a>(asker: &'a str, folder: &'a Path) -> Ask<'a> {
        Ask {
            asker,
            leader: false,
            kind: "claude-code",
            folder,
        }
    }

    fn code(e: &Error) -> (ErrorCode, String) {
        let p = |n: &str| match e.params.get(n) {
            Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
            Some(agora_protocol::ParamValue::Int(i)) => i.to_string(),
            None => String::new(),
        };
        let first = [
            "reason",
            "limit",
            "policy",
            "field",
            "approval_id",
            "action",
        ]
        .iter()
        .map(|n| p(n))
        .find(|v| !v.is_empty())
        .unwrap_or_default();
        (e.code.clone(), first)
    }

    fn retry(e: &Error) -> String {
        match e.params.get("retry_in_s") {
            Some(agora_protocol::ParamValue::Str(s)) => s.clone(),
            Some(agora_protocol::ParamValue::Int(i)) => i.to_string(),
            None => String::new(),
        }
    }

    #[test]
    fn a_grant_is_taken_only_as_signed_for_this_machine_and_in_shape() {
        let d = dir("set");
        let mut s = StartGrants::in_memory(NODE);
        let mut g = grant("p-1", &d);
        g.node_id = "node-b".into();
        assert_eq!(
            code(&s.set(g, NOW, &ok, &fresh).unwrap_err()),
            (ErrorCode::ProtocolInvalidMessage, "node_id".into())
        );
        let mut g = grant("p-1", &d);
        g.kinds = vec!["codex".into(), "claude-code".into()];
        assert_eq!(
            code(&s.set(g, NOW, &ok, &fresh).unwrap_err()),
            (ErrorCode::ProtocolInvalidMessage, "grant".into())
        );
        // Signed outside the issue window of now.
        let g = grant("p-1", &d);
        assert_eq!(
            code(&s.set(g, NOW + HOUR_MS, &ok, &fresh).unwrap_err()),
            (ErrorCode::ApprovalSignatureInvalid, "start_grant".into())
        );
        let limited = |_: &v1::StartGrant, _: u64| {
            Err(crate::device_trust::OwnerRefusal::Code(
                ErrorCode::AuthForbidden,
            ))
        };
        assert_eq!(
            code(&s.set(grant("p-1", &d), NOW, &limited, &fresh).unwrap_err()),
            (ErrorCode::AuthForbidden, "start_grant".into())
        );
        let untrusted = |_: &v1::StartGrant, _: u64| {
            Err(crate::device_trust::OwnerRefusal::Code(
                ErrorCode::ApprovalSignatureInvalid,
            ))
        };
        assert_eq!(
            code(
                &s.set(grant("p-1", &d), NOW, &untrusted, &fresh)
                    .unwrap_err()
            ),
            (ErrorCode::ApprovalSignatureInvalid, "start_grant".into())
        );
        assert!(!s.in_force("p-1", NOW));
        s.set(grant("p-1", &d), NOW, &ok, &fresh).unwrap();
        assert!(s.in_force("p-1", NOW));
        assert!(!s.in_force("p-2", NOW));
        assert!(!s.in_force("p-1", NOW + 7 * 24 * HOUR_MS));
    }

    #[test]
    fn a_start_is_covered_only_for_who_the_kinds_and_the_folders_listed() {
        let d = dir("cover");
        let inside = d.join("sub");
        std::fs::create_dir_all(&inside).unwrap();
        let outside = dir("cover-out");
        let mut s = StartGrants::in_memory(NODE);
        let mut g = grant("p-1", &d);
        g.who = vec!["leader".into()];
        s.set(g, NOW, &ok, &fresh).unwrap();
        let e = s
            .decide("p-1", &ask("agent-2", &d), Plan::Clear, machine(), NOW, &ok)
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartNotGranted, "who".into()));
        let mut leader = ask("agent-1", &inside);
        leader.leader = true;
        assert!(s
            .decide("p-1", &leader, Plan::Clear, machine(), NOW, &ok)
            .is_ok());
        let mut a = ask("agent-3", &d);
        a.leader = true;
        a.kind = "gemini";
        let e = s
            .decide("p-1", &a, Plan::Clear, machine(), NOW, &ok)
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartNotGranted, "kind".into()));
        let mut a = ask("agent-3", &outside);
        a.leader = true;
        let e = s
            .decide("p-1", &a, Plan::Clear, machine(), NOW, &ok)
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartNotGranted, "folder".into()));
        // A folder that does not exist is covered by nothing.
        let missing = d.join("missing");
        let mut a = ask("agent-3", &missing);
        a.leader = true;
        let e = s
            .decide("p-1", &a, Plan::Clear, machine(), NOW, &ok)
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartNotGranted, "folder".into()));
        // No grant for the project.
        let e = s
            .decide("p-2", &ask("agent-2", &d), Plan::Clear, machine(), NOW, &ok)
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartNotGranted, "ended".into()));
    }

    /// agent-224's Q5: a link inside a covered folder that leads out of it is not covered.
    #[cfg(unix)]
    #[test]
    fn a_link_inside_a_covered_folder_that_leads_out_is_not_covered() {
        let d = dir("link");
        let outside = dir("link-out");
        let link = d.join("out");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert!(!folder_covered(&[d.to_string_lossy().into_owned()], &link));
        assert!(!folder_covered(
            &[d.to_string_lossy().into_owned()],
            &link.join(".")
        ));
        // And a listed folder reached through a link is the folder it leads to.
        let via = outside.join("back");
        std::os::unix::fs::symlink(&d, &via).unwrap();
        assert!(folder_covered(&[via.to_string_lossy().into_owned()], &d));
        assert!(folder_covered(&[d.to_string_lossy().into_owned()], &d));
    }

    #[test]
    fn the_grant_ends_when_its_device_no_longer_vouches_for_it_or_its_time_is_up() {
        let d = dir("revoke");
        let mut s = StartGrants::in_memory(NODE);
        s.set(grant("p-1", &d), NOW, &ok, &fresh).unwrap();
        let revoked = |_: &v1::StartGrant, _: u64| {
            Err(crate::device_trust::OwnerRefusal::Code(
                ErrorCode::ApprovalSignatureInvalid,
            ))
        };
        let e = s
            .decide(
                "p-1",
                &ask("agent-2", &d),
                Plan::Clear,
                machine(),
                NOW,
                &revoked,
            )
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartNotGranted, "ended".into()));
        assert!(!s.in_force("p-1", NOW), "a revoked grant is dropped");
        s.set(grant("p-1", &d), NOW, &ok, &fresh).unwrap();
        let later = NOW + 7 * 24 * HOUR_MS;
        let e = s
            .decide(
                "p-1",
                &ask("agent-2", &d),
                Plan::Clear,
                machine(),
                later,
                &ok,
            )
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartNotGranted, "ended".into()));
    }

    #[test]
    fn a_start_grant_view_recovers_after_a_wall_clock_correction() {
        let d = dir("clock-rollback");
        let mut s = StartGrants::in_memory(NODE);
        let g = grant("p-1", &d);
        let end = g.expires_at_ms;
        s.set(g, NOW, &ok, &fresh).unwrap();
        assert!(s.in_force("p-1", end - 1));
        assert!(!s.in_force("p-1", end));
        assert!(
            s.in_force("p-1", end - 1),
            "a corrected wall clock restores the view"
        );
        let decision = s.decide(
            "p-1",
            &ask("agent-2", &d),
            Plan::Clear,
            machine(),
            end - 1,
            &ok,
        );
        assert!(decision.is_ok());
    }

    #[test]
    fn a_start_grant_ends_after_steady_time_even_when_wall_time_stalls() {
        let d = dir("steady-end");
        let mut s = StartGrants::in_memory(NODE);
        let mut g = grant("p-1", &d);
        g.expires_at_ms = NOW + 5;
        s.set(g, NOW, &ok, &fresh).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let decision = s.decide("p-1", &ask("agent-2", &d), Plan::Clear, machine(), NOW, &ok);
        assert_eq!(
            code(&decision.unwrap_err()),
            (ErrorCode::AgentStartNotGranted, "ended".into())
        );
    }

    #[test]
    fn the_tick_saves_a_steady_end_once_even_after_a_wall_rollback() {
        let data = dir("steady-tick-data");
        let work = dir("steady-tick-work");
        let (mut s, _) = StartGrants::load(NODE, &data, NOW, &ok);
        let mut g = grant("p-1", &work);
        g.expires_at_ms = NOW + 5;
        s.set(g, NOW, &ok, &fresh).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(s.expire_steady().unwrap(), 1);
        assert_eq!(s.expire_steady().unwrap(), 0, "written once");
        let (s, dropped) = StartGrants::load(NODE, &data, NOW, &ok);
        assert!(dropped.is_empty());
        assert!(!s.in_force("p-1", NOW));
    }

    #[test]
    fn a_failed_tick_write_waits_before_retrying_and_saves_all_ended_grants_together() {
        let data = dir("steady-write-data");
        let work = dir("steady-write-work");
        let (mut s, _) = StartGrants::load(NODE, &data, NOW, &ok);
        let mut first = grant("p-1", &work);
        first.expires_at_ms = NOW + 5;
        s.set(first, NOW, &ok, &fresh).unwrap();
        let mut second = grant("p-2", &work);
        second.grant_id = "fedcba9876543210fedcba9876543210".into();
        second.expires_at_ms = NOW + 5;
        s.set(second, NOW, &ok, &fresh).unwrap();
        let file = data.join(START_GRANTS_FILE);
        let saved = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        let at = Instant::now();
        assert!(s.expire_steady_at(at).is_err());
        assert_eq!(s.by_project.len(), 2, "failed save restores both entries");
        std::fs::remove_dir(&file).unwrap();
        agora_platform::write_private(&file, &saved).unwrap();
        assert_eq!(s.expire_steady_at(at + Duration::from_secs(1)).unwrap(), 0);
        assert_eq!(
            std::fs::read(&file).unwrap(),
            saved,
            "no immediate second write"
        );
        assert_eq!(s.expire_steady_at(at + Duration::from_secs(61)).unwrap(), 2);
        assert!(
            std::fs::read(&file).unwrap().is_empty(),
            "one save removed both"
        );
        let (restarted, dropped) = StartGrants::load(NODE, &data, NOW, &ok);
        assert!(dropped.is_empty());
        assert!(!restarted.in_force("p-1", NOW) && !restarted.in_force("p-2", NOW));
    }

    #[test]
    fn a_wall_jump_refuses_a_start_without_ending_the_saved_grant() {
        let d = dir("wall-jump-data");
        let work = dir("wall-jump-work");
        let (mut s, _) = StartGrants::load(NODE, &d, NOW, &ok);
        let g = grant("p-1", &work);
        let end = g.expires_at_ms;
        s.set(g, NOW, &ok, &fresh).unwrap();
        let a = ask("agent-2", &work);
        assert_eq!(
            code(
                &s.decide("p-1", &a, Plan::Clear, machine(), end + 1, &ok)
                    .unwrap_err()
            ),
            (ErrorCode::AgentStartNotGranted, "ended".into()),
        );
        assert!(
            s.in_force("p-1", NOW),
            "the corrected clock restores the live grant"
        );
        let (mut restarted, dropped) = StartGrants::load(NODE, &d, NOW, &ok);
        assert!(dropped.is_empty());
        assert!(
            restarted
                .decide("p-1", &a, Plan::Clear, machine(), NOW, &ok)
                .is_ok(),
            "also after restart"
        );
    }

    #[test]
    fn a_grant_never_widens_the_machines_policy_and_a_kind_without_the_option_starts_without() {
        let d = dir("policy");
        let mut s = StartGrants::in_memory(NODE);
        s.set(grant("p-1", &d), NOW, &ok, &fresh).unwrap();
        let strict = Machine {
            skip_refused_by: Some("forbid"),
            ..machine()
        };
        let e = s
            .decide("p-1", &ask("agent-2", &d), Plan::Clear, strict, NOW, &ok)
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartPolicy, "forbid".into()));
        // The kind has no skip option: it starts without one, under any policy.
        let plain = Machine {
            kind_skips: false,
            skip_refused_by: Some("forbid"),
            ..machine()
        };
        let g = s
            .decide("p-1", &ask("agent-2", &d), Plan::Clear, plain, NOW, &ok)
            .unwrap();
        assert!(!g.skip_permissions);
        // A grant that does not skip starts the kind without it, under any policy.
        let mut no_skip = grant("p-2", &d);
        no_skip.skip_permissions = false;
        s.set(no_skip, NOW, &ok, &fresh).unwrap();
        let g = s
            .decide("p-2", &ask("agent-2", &d), Plan::Clear, strict, NOW, &ok)
            .unwrap();
        assert!(!g.skip_permissions);
        let g = s
            .decide("p-1", &ask("agent-4", &d), Plan::Clear, machine(), NOW, &ok)
            .unwrap();
        assert!(g.skip_permissions);
        assert_eq!(g.grant_id, "0123456789abcdef0123456789abcdef");
    }

    #[test]
    fn the_plan_holds_a_start_back_at_its_percent_or_when_its_level_is_unknown() {
        let d = dir("plan");
        let mut s = StartGrants::in_memory(NODE);
        s.set(grant("p-1", &d), NOW, &ok, &fresh).unwrap();
        let a = ask("agent-2", &d);
        let e = s
            .decide("p-1", &a, Plan::Unknown, machine(), NOW, &ok)
            .unwrap_err();
        assert_eq!(
            code(&e),
            (ErrorCode::AgentStartQuota, "plan_unknown".into())
        );
        assert_eq!(retry(&e), "unknown");
        let full = Plan::Seen {
            used_percent: 80,
            resets_at_ms: NOW + 90_500,
        };
        let e = s.decide("p-1", &a, full, machine(), NOW, &ok).unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartQuota, "plan".into()));
        assert_eq!(retry(&e), "91");
        let no_reset = Plan::Seen {
            used_percent: 95,
            resets_at_ms: 0,
        };
        assert_eq!(
            retry(
                &s.decide("p-1", &a, no_reset, machine(), NOW, &ok)
                    .unwrap_err()
            ),
            "unknown"
        );
        let below = Plan::Seen {
            used_percent: 79,
            resets_at_ms: NOW + 1000,
        };
        assert!(s.decide("p-1", &a, below, machine(), NOW, &ok).is_ok());
    }

    #[test]
    fn the_machine_the_projects_hour_and_the_askers_rate_each_hold_a_start_back() {
        let d = dir("limits");
        let mut s = StartGrants::in_memory(NODE);
        let mut g = grant("p-1", &d);
        g.max_running = 3;
        g.starts_per_hour = 2;
        s.set(g, NOW, &ok, &fresh).unwrap();
        let busy = Machine {
            running: 3,
            ..machine()
        };
        let e = s
            .decide("p-1", &ask("agent-2", &d), Plan::Clear, busy, NOW, &ok)
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartQuota, "machine".into()));
        assert_eq!(retry(&e), "unknown");
        // A refusal is not counted. Each start below has launched before the next is asked (`launched`).
        s.decide("p-1", &ask("agent-2", &d), Plan::Clear, machine(), NOW, &ok)
            .unwrap();
        s.launched();
        let e = s
            .decide(
                "p-1",
                &ask("agent-2", &d),
                Plan::Clear,
                machine(),
                NOW + 2_500,
                &ok,
            )
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartQuota, "rate".into()));
        assert_eq!(retry(&e), "8");
        s.decide(
            "p-1",
            &ask("agent-3", &d),
            Plan::Clear,
            machine(),
            NOW + 3_000,
            &ok,
        )
        .unwrap();
        s.launched();
        let e = s
            .decide(
                "p-1",
                &ask("agent-4", &d),
                Plan::Clear,
                machine(),
                NOW + 60_000,
                &ok,
            )
            .unwrap_err();
        assert_eq!(
            code(&e),
            (ErrorCode::AgentStartQuota, "project_hour".into())
        );
        assert_eq!(retry(&e), (HOUR_MS / 1000 - 60).to_string());
        assert_eq!(s.infos(NOW + 60_000, |_| 2)[0].starts_this_hour, 2);
        assert_eq!(s.infos(NOW + 60_000, |_| 2)[0].running, 2);
        // An hour after the first start, one frees.
        assert!(s
            .decide(
                "p-1",
                &ask("agent-4", &d),
                Plan::Clear,
                machine(),
                NOW + HOUR_MS,
                &ok
            )
            .is_ok());
    }

    #[test]
    fn the_checks_come_in_order_covered_policy_plan_machine_hour_rate() {
        let d = dir("order");
        let mut s = StartGrants::in_memory(NODE);
        let mut g = grant("p-1", &d);
        g.max_running = 1;
        s.set(g, NOW, &ok, &fresh).unwrap();
        let all_bad = Machine {
            running: 5,
            kind_skips: true,
            skip_refused_by: Some("forbid"),
        };
        let mut a = ask("agent-2", &d);
        a.kind = "gemini";
        let code_of = |s: &mut StartGrants, a: &Ask<'_>, m: Machine| {
            code(&s.decide("p-1", a, Plan::Unknown, m, NOW, &ok).unwrap_err())
        };
        assert_eq!(code_of(&mut s, &a, all_bad).1, "kind");
        a.kind = "codex";
        assert_eq!(code_of(&mut s, &a, all_bad).1, "forbid");
        let m = Machine {
            skip_refused_by: None,
            ..all_bad
        };
        assert_eq!(code_of(&mut s, &a, m).1, "plan_unknown");
        let e = s.decide("p-1", &a, Plan::Clear, m, NOW, &ok).unwrap_err();
        assert_eq!(code(&e).1, "machine");
    }

    #[test]
    fn grants_are_kept_in_a_private_file_and_read_back_checked_again() {
        let d = dir("file");
        let work = dir("file-work");
        let (mut s, dropped) = StartGrants::load(NODE, &d, NOW, &ok);
        assert!(dropped.is_empty());
        s.set(grant("p-1", &work), NOW, &ok, &fresh).unwrap();
        let mut g2 = grant("p-2", &work);
        g2.grant_id = "fedcba9876543210fedcba9876543210".into();
        s.set(g2, NOW, &ok, &fresh).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(d.join(START_GRANTS_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // Days later: both are still the ones the owner signed.
        let later = NOW + 3 * 24 * HOUR_MS;
        let (s, dropped) = StartGrants::load(NODE, &d, later, &ok);
        assert!(dropped.is_empty());
        assert!(s.in_force("p-1", later) && s.in_force("p-2", later));
        // One the device no longer vouches for drops alone, and the file then holds only the other.
        let only_p1 = |g: &v1::StartGrant, _: u64| {
            if g.project_id == "p-1" {
                Ok(())
            } else {
                Err(crate::device_trust::OwnerRefusal::Code(
                    ErrorCode::ApprovalSignatureInvalid,
                ))
            }
        };
        let (s, dropped) = StartGrants::load(NODE, &d, later, &only_p1);
        assert_eq!(
            dropped,
            vec![Dropped {
                project_id: "p-2".into(),
                reason: "signature"
            }]
        );
        assert!(s.in_force("p-1", later) && !s.in_force("p-2", later));
        let (s, _) = StartGrants::load(NODE, &d, later, &ok);
        assert!(!s.in_force("p-2", later));
        // Ended by now: dropped.
        let (s, dropped) = StartGrants::load(NODE, &d, NOW + 8 * 24 * HOUR_MS, &ok);
        assert_eq!(dropped[0].reason, "ended");
        assert!(!s.in_force("p-1", NOW + 8 * 24 * HOUR_MS));
    }

    /// ADR-0189 (A): a grant the owner signed under a moved repository's old id is the project's grant under the new id: in force,
    /// ended and read back under it; never another repository's. Two kept for the project (old and new id): the newer is in force.
    #[test]
    fn a_grant_signed_under_a_moved_projects_old_id_is_the_projects_under_the_new_one() {
        let root = "0123456789abcdef0123456789abcdef01234567";
        let (old, new) = (
            format!("github.com/ersinkoc/agora#{root}"),
            format!("github.com/agorawing/agora#{root}"),
        );
        let d = dir("moved");
        let work = d.join("work");
        let (mut s, _) = StartGrants::load(NODE, &d, NOW, &ok);
        s.set(grant(&old, &work), NOW, &ok, &fresh).unwrap();
        assert!(s.in_force(&new, NOW) && s.in_force(&old, NOW));
        assert_eq!(s.grant_id(&new), Some("0123456789abcdef0123456789abcdef"));
        for other in [
            format!("github.com/ersinkoc/agora#{}", "1".repeat(40)),
            format!("github.com/agorawing/other#{root}"),
        ] {
            assert!(!s.in_force(&other, NOW), "{other}");
        }
        let (mut s, dropped) = StartGrants::load(NODE, &d, NOW, &ok);
        assert!(dropped.is_empty());
        assert!(s.in_force(&new, NOW));
        // A newer grant signed under the new id replaces it.
        let mut newer = grant(&new, &work);
        newer.grant_id = "fedcba9876543210fedcba9876543210".into();
        newer.issued_at_ms = NOW + 1;
        s.set(newer, NOW, &ok, &fresh).unwrap();
        assert_eq!(s.grant_id(&old), Some("fedcba9876543210fedcba9876543210"));
        assert!(s.end(&old).unwrap());
        assert!(!s.in_force(&new, NOW));
        // A file holding both (an older node kept its grant beside the newer one): the newer is in force, the other said replaced.
        let both = [grant(&old, &work), {
            let mut g = grant(&new, &work);
            g.grant_id = "fedcba9876543210fedcba9876543210".into();
            g.issued_at_ms = NOW + 1;
            g
        }];
        for order in [[0, 1], [1, 0]] {
            let (mut s, _) = StartGrants::load(NODE, &d, NOW, &ok);
            for i in order {
                s.by_project
                    .insert(format!("{i}"), Kept::new(both[i].clone(), NOW));
            }
            s.save().unwrap();
            let (s, dropped) = StartGrants::load(NODE, &d, NOW, &ok);
            assert_eq!(
                s.grant_id(&new),
                Some("fedcba9876543210fedcba9876543210"),
                "{order:?}"
            );
            assert_eq!(
                dropped,
                vec![Dropped {
                    project_id: old.clone(),
                    reason: "replaced"
                }],
                "{order:?}"
            );
            let (mut s, _) = StartGrants::load(NODE, &d, NOW, &ok);
            let _ = s.end(&new);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-6456 (F2611): a grant's starts of the last hour are kept beside it, so a node's restart within the hour does not count them
    /// again from zero: the next start is refused at the bound, until an hour after the first.
    #[test]
    fn a_grants_hour_is_still_counted_after_a_restart() {
        let d = dir("hour");
        let work = dir("hour-work");
        let (mut s, _) = StartGrants::load(NODE, &d, NOW, &ok);
        let mut g = grant("p-1", &work);
        g.starts_per_hour = 2;
        s.set(g, NOW, &ok, &fresh).unwrap();
        for (asker, at) in [("agent-2", NOW), ("agent-3", NOW + 60_000)] {
            s.decide("p-1", &ask(asker, &work), Plan::Clear, machine(), at, &ok)
                .unwrap();
            s.launched();
        }
        // The node restarts ten minutes in.
        let at = NOW + 10 * 60_000;
        let (mut s, dropped) = StartGrants::load(NODE, &d, at, &ok);
        assert!(dropped.is_empty());
        let e = s
            .decide(
                "p-1",
                &ask("agent-4", &work),
                Plan::Clear,
                machine(),
                at,
                &ok,
            )
            .unwrap_err();
        assert_eq!(
            code(&e),
            (ErrorCode::AgentStartQuota, "project_hour".into())
        );
        assert_eq!(retry(&e), (50 * 60).to_string());
        assert_eq!(s.infos(at, |_| 0)[0].starts_this_hour, 2);
        // An hour after the first, one place is free again.
        s.decide(
            "p-1",
            &ask("agent-4", &work),
            Plan::Clear,
            machine(),
            NOW + HOUR_MS,
            &ok,
        )
        .unwrap();
        s.launched();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(d.join(START_GRANT_STARTS_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // The grant set again under a new id counts from zero.
        let mut again = grant("p-1", &work);
        again.grant_id = "fedcba9876543210fedcba9876543210".into();
        again.starts_per_hour = 2;
        again.issued_at_ms = NOW + HOUR_MS;
        s.set(again, NOW + HOUR_MS, &ok, &fresh).unwrap();
        let (s, _) = StartGrants::load(NODE, &d, NOW + HOUR_MS, &ok);
        assert_eq!(s.infos(NOW + HOUR_MS, |_| 0)[0].starts_this_hour, 0);
    }

    /// t-6456: a starts file that cannot be read back counts each grant's hour as full from the load (fail-closed); one that cannot be
    /// written refuses the start, which is then not counted.
    #[test]
    fn a_damaged_or_unwritable_starts_file_holds_starts_back() {
        let d = dir("hour-bad");
        let work = dir("hour-bad-work");
        let (mut s, _) = StartGrants::load(NODE, &d, NOW, &ok);
        let mut g = grant("p-1", &work);
        g.starts_per_hour = 2;
        s.set(g, NOW, &ok, &fresh).unwrap();
        let file = d.join(START_GRANT_STARTS_FILE);
        agora_platform::write_private(&file, b"not a start\n").unwrap();
        let (mut s, dropped) = StartGrants::load(NODE, &d, NOW, &ok);
        assert_eq!(
            dropped,
            vec![Dropped {
                project_id: String::new(),
                reason: "starts_file"
            }]
        );
        assert!(s.in_force("p-1", NOW), "the grant itself is kept");
        let e = s
            .decide(
                "p-1",
                &ask("agent-2", &work),
                Plan::Clear,
                machine(),
                NOW,
                &ok,
            )
            .unwrap_err();
        assert_eq!(
            code(&e),
            (ErrorCode::AgentStartQuota, "project_hour".into())
        );
        assert_eq!(retry(&e), (60 * 60).to_string());
        // Not writable: refused, and not counted.
        std::fs::remove_file(&file).unwrap();
        let (mut s, _) = StartGrants::load(NODE, &d, NOW + HOUR_MS, &ok);
        std::fs::create_dir(&file).unwrap();
        let later = NOW + HOUR_MS;
        let e = s
            .decide(
                "p-1",
                &ask("agent-2", &work),
                Plan::Clear,
                machine(),
                later,
                &ok,
            )
            .unwrap_err();
        assert_eq!(code(&e).0, ErrorCode::Internal);
        assert_eq!(s.infos(later, |_| 0)[0].starts_this_hour, 0);
        std::fs::remove_dir(&file).unwrap();
        s.decide(
            "p-1",
            &ask("agent-2", &work),
            Plan::Clear,
            machine(),
            later,
            &ok,
        )
        .unwrap();
    }

    #[test]
    fn a_damaged_or_foreign_grants_file_drops_every_grant() {
        let d = dir("damaged");
        let work = dir("damaged-work");
        let (mut s, _) = StartGrants::load(NODE, &d, NOW, &ok);
        s.set(grant("p-1", &work), NOW, &ok, &fresh).unwrap();
        let file = d.join(START_GRANTS_FILE);
        let mut bytes = std::fs::read(&file).unwrap();
        bytes.push(0xff);
        agora_platform::write_private(&file, &bytes).unwrap();
        let (s, dropped) = StartGrants::load(NODE, &d, NOW, &ok);
        assert_eq!(
            dropped,
            vec![Dropped {
                project_id: String::new(),
                reason: "file"
            }]
        );
        assert!(!s.in_force("p-1", NOW));
        // Another machine's grant in the file is dropped too.
        let mut other = grant("p-1", &work);
        other.node_id = "node-b".into();
        let mut out = Vec::new();
        other.encode_length_delimited(&mut out).unwrap();
        agora_platform::write_private(&file, &out).unwrap();
        let (_, dropped) = StartGrants::load(NODE, &d, NOW, &ok);
        assert_eq!(dropped[0].reason, "node");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            agora_platform::write_private(&file, &[]).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
            let (_, dropped) = StartGrants::load(NODE, &d, NOW, &ok);
            assert_eq!(
                dropped[0].reason, "file",
                "a file others can read is not taken"
            );
        }
    }

    /// ADR-0079 Amendment A: whether a grant holds is said by the grants' own file. An agent known only from the ledger's second copy still
    /// names the grant it started under, and a grant withdrawn since stays withdrawn.
    #[test]
    fn a_withdrawn_grant_stays_withdrawn_when_the_ledger_is_read_from_its_copy() {
        use crate::ledger::{Ledger, LEDGER_DIR, LEDGER_FILE};
        let d = dir("end-copy");
        let work = dir("end-copy-work");
        let (mut s, _) = StartGrants::load(NODE, &d, NOW, &ok);
        s.set(grant("p-1", &work), NOW, &ok, &fresh).unwrap();
        let l = Ledger::open(&d, NOW).unwrap();
        l.observe(
            &v1::event::Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                kind: "codex".into(),
                project_id: "p-1".into(),
                start_grant_id: s.grant_id("p-1").unwrap().into(),
                ..Default::default()
            }),
            NOW,
        );
        drop(l);
        assert!(s.end("p-1").unwrap());
        std::fs::remove_file(d.join(LEDGER_DIR).join(LEDGER_FILE)).unwrap();
        let e = Ledger::open(&d, NOW).unwrap().get("agent-1").unwrap();
        assert!(e.from_copy && !e.start_grant_id.is_empty());
        let (s, _) = StartGrants::load(NODE, &d, NOW, &ok);
        assert!(!s.in_force("p-1", NOW) && s.grant_id("p-1").is_none());
    }

    #[test]
    fn ending_a_grant_keeps_it_off_disk_and_the_other_projects_grant_on() {
        let d = dir("end");
        let work = dir("end-work");
        let (mut s, _) = StartGrants::load(NODE, &d, NOW, &ok);
        s.set(grant("p-1", &work), NOW, &ok, &fresh).unwrap();
        s.set(grant("p-2", &work), NOW, &ok, &fresh).unwrap();
        assert!(s.end("p-1").unwrap());
        assert!(!s.end("p-1").unwrap());
        let (s, _) = StartGrants::load(NODE, &d, NOW, &ok);
        assert!(!s.in_force("p-1", NOW) && s.in_force("p-2", NOW));
        assert_eq!(s.grant_id("p-2"), Some("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn the_signed_bytes_checked_are_the_grants_own() {
        let d = dir("bytes");
        let g = grant("p-1", &d);
        let seen = std::cell::RefCell::new(Vec::new());
        let record = |g: &v1::StartGrant, _: u64| {
            seen.borrow_mut().push(message_of(g));
            Ok(())
        };
        let mut s = StartGrants::in_memory(NODE);
        s.set(g.clone(), NOW, &record, &fresh).unwrap();
        assert_eq!(seen.borrow()[0], message_of(&g));
    }

    /// The advisor's review of 2a: a hub that replays a Set inside its issue window cannot bring back an ended grant, put an older
    /// grant back over a newer one, or start a grant's counts again.
    #[test]
    fn a_replayed_set_is_refused() {
        let d = dir("replay");
        let spent = std::cell::RefCell::new(std::collections::HashSet::new());
        let spend = |g: &v1::StartGrant, _: u64| spent.borrow_mut().insert(g.grant_id.clone());
        let mut s = StartGrants::in_memory(NODE);
        let older = grant("p-1", &d);
        s.set(older.clone(), NOW, &ok, &spend).unwrap();
        s.decide("p-1", &ask("agent-2", &d), Plan::Clear, machine(), NOW, &ok)
            .unwrap();
        // The same Set again: refused, and the counts it would have zeroed stay.
        let e = s.set(older.clone(), NOW + 1, &ok, &spend).unwrap_err();
        assert_eq!(
            code(&e),
            (ErrorCode::ApprovalSignatureInvalid, "start_grant".into())
        );
        assert_eq!(s.infos(NOW + 1, |_| 0)[0].starts_this_hour, 1);
        // A newer, narrower grant; the older one replayed over it is refused.
        let mut newer = grant("p-1", &d);
        newer.grant_id = "11111111111111111111111111111111".into();
        newer.kinds = vec!["codex".into()];
        s.set(newer, NOW + 2, &ok, &spend).unwrap();
        assert!(s.set(older.clone(), NOW + 3, &ok, &spend).is_err());
        let mut a = ask("agent-3", &d);
        a.kind = "claude-code";
        let e = s
            .decide("p-1", &a, Plan::Clear, machine(), NOW + 3, &ok)
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartNotGranted, "kind".into()));
        // Ended, then replayed: still ended.
        assert!(s.end("p-1").unwrap());
        assert!(s.set(older, NOW + 4, &ok, &spend).is_err());
        assert!(!s.in_force("p-1", NOW + 4));
    }
    #[test]
    fn the_plan_table_follows_d1() {
        let mut p = PlanReadings::default();
        // No plan route: clear, even working and silent.
        p.working_now(["shell"], NOW - HOUR_MS);
        assert_eq!(p.plan("shell", false, NOW), Plan::Clear);
        // Never seen and not working here: clear (bounded by the machine's and the project's limits).
        assert_eq!(p.plan("codex", true, NOW), Plan::Clear);
        // Working for 11 minutes without a reading: unknown; for 5 minutes: not yet.
        p.working_now(["codex"], NOW - 11 * 60_000);
        p.working_now(["codex"], NOW - 60_000);
        assert_eq!(p.plan("codex", true, NOW), Plan::Unknown);
        p.working_now([], NOW);
        p.working_now(["codex"], NOW - 5 * 60_000);
        assert_eq!(p.plan("codex", true, NOW), Plan::Clear);
        p.working_now(["codex"], NOW - 11 * 60_000);
        p.offer("codex", "five_hour", 40, NOW + HOUR_MS, NOW - 60_000);
        p.offer("codex", "seven_day", 85, NOW + 48 * HOUR_MS, NOW - 60_000);
        // An older reading of a window does not replace a newer one.
        p.offer("codex", "seven_day", 10, NOW + 48 * HOUR_MS, NOW - 120_000);
        let highest = Plan::Seen {
            used_percent: 85,
            resets_at_ms: NOW + 48 * HOUR_MS,
        };
        assert_eq!(p.plan("codex", true, NOW), highest);
        // Working and silent for more than 10 minutes since the newest reading: unknown again.
        assert_eq!(p.plan("codex", true, NOW + 10 * 60_000), Plan::Unknown);
        // Not working (idle, or none runs): the newest reading counts while its window has not reset.
        p.working_now([], NOW);
        assert_eq!(p.plan("codex", true, NOW + 47 * HOUR_MS), highest);
        assert_eq!(p.plan("codex", true, NOW + 49 * HOUR_MS), Plan::Clear);
        // A reading without a reset time counts only while fresh.
        p.offer("gemini", "minutes:60", 99, 0, NOW);
        assert!(matches!(
            p.plan("gemini", true, NOW + 60_000),
            Plan::Seen {
                used_percent: 99,
                ..
            }
        ));
        assert_eq!(p.plan("gemini", true, NOW + 11 * 60_000), Plan::Clear);
    }

    #[test]
    fn a_plan_reading_after_clock_rollback_ages_again_and_accepts_new_readings() {
        let mut p = PlanReadings::default();
        p.working_now(["codex"], NOW);
        p.offer("codex", "five_hour", 20, NOW + HOUR_MS, NOW);
        assert!(matches!(p.plan("codex", true, NOW), Plan::Seen { .. }));
        // The node's tick sees a three-hour wall correction. The old reading is retained with a bounded fresh age.
        let back = NOW - 3 * HOUR_MS;
        p.clock(back);
        assert!(matches!(p.plan("codex", true, back), Plan::Seen { .. }));
        assert_eq!(
            p.plan("codex", true, back + PLAN_UNKNOWN_MS + 1),
            Plan::Unknown,
            "the old low reading cannot stay fresh until the old wall time returns"
        );
        // A new high reading from the corrected time replaces the clamped low one at once.
        p.offer("codex", "five_hour", 95, NOW + HOUR_MS, back + 1);
        assert!(matches!(
            p.plan("codex", true, back + 1),
            Plan::Seen {
                used_percent: 95,
                ..
            }
        ));
    }

    #[test]
    fn an_idle_kinds_reading_survives_a_clock_correction_and_a_small_tick_race() {
        let mut p = PlanReadings::default();
        p.offer("codex", "five_hour", 95, NOW + HOUR_MS, NOW);
        // An idle kind writes no new reading; the reset time still bounds this one.
        let back = NOW - 3 * HOUR_MS;
        p.clock(back);
        assert!(matches!(
            p.plan("codex", true, back),
            Plan::Seen {
                used_percent: 95,
                ..
            }
        ));
        // The start read its wall time just before the tick offered a reading 5 ms later.
        p.offer("codex", "five_hour", 96, NOW + HOUR_MS, back + 5);
        assert!(matches!(
            p.plan("codex", true, back),
            Plan::Seen {
                used_percent: 96,
                ..
            }
        ));
    }

    #[test]
    fn a_granted_start_holds_its_place_on_the_machine_until_it_launched() {
        let d = dir("inflight");
        let mut s = StartGrants::in_memory(NODE);
        let mut g = grant("p-1", &d);
        g.max_running = 2;
        s.set(g, NOW, &ok, &fresh).unwrap();
        let one = Machine {
            running: 1,
            ..machine()
        };
        s.decide("p-1", &ask("agent-2", &d), Plan::Clear, one, NOW, &ok)
            .unwrap();
        // The first is still launching: the machine's last place is taken.
        let e = s
            .decide("p-1", &ask("agent-3", &d), Plan::Clear, one, NOW, &ok)
            .unwrap_err();
        assert_eq!(code(&e), (ErrorCode::AgentStartQuota, "machine".into()));
        s.launched();
        assert!(s
            .decide("p-1", &ask("agent-3", &d), Plan::Clear, one, NOW, &ok)
            .is_ok());
    }
}
