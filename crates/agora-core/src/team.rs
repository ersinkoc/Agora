//! A project's team (ADR-0155): which agents hold which role, the one leader, and the run each role is bound to.
//!
//! Plain data for the team's one writer (the hub for a shared project, the node's broker for a project on one machine). Every change is a
//! statement at the next team version, and a refused statement leaves the team exactly as it was. Who may make a change, signatures,
//! notices, storage and transport belong to the writer, not here. The leader's grant (ADR-0155 slice 2) is kept here as what it says (its
//! signature is the writer's to check): it holds only while its leader is the leader and bound to its run, so every change that moves or
//! unbinds the leader ends it in the same version.
//!
//! A role is keyed on an [`AgentIdentity`]: the node, its agent id and the run of the agent's first start. An agent id alone is a node's
//! counter and can come back (a recreated agent, another node folder), so the same id with another first run is another agent with no
//! role. A role outlives runs; its binding does not.

pub mod specialists;

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{AgentId, NodeId, RunId};

/// What an agent is for in its project. A role grants nothing (ADR-0155 decision 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    /// The one agent the others and the person look to. A project has at most one.
    Leader,
    Developer,
    Reviewer,
    Communications,
    BoardKeeper,
}

impl Role {
    pub const ALL: [Role; 5] = [
        Role::Leader,
        Role::Developer,
        Role::Reviewer,
        Role::Communications,
        Role::BoardKeeper,
    ];

    /// The role's stable word (an identifier, not display text).
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Leader => "leader",
            Role::Developer => "developer",
            Role::Reviewer => "reviewer",
            Role::Communications => "communications",
            Role::BoardKeeper => "board_keeper",
        }
    }

    /// The role a stable word names, exactly as [`Role::as_str`] writes it.
    pub fn parse(word: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|role| role.as_str() == word)
    }
}

/// The node's own record of an agent, from its authenticated events: the node, the agent id and the run of the agent's first start.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AgentIdentity {
    pub node: NodeId,
    pub agent: AgentId,
    pub first_run: RunId,
}

/// An action the leader's grant can carry (ADR-0155 decision 3). Nothing else is ever granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GrantAction {
    /// Create tasks on the project's board, marked as the leader's.
    Create,
    /// Give an open task of the project to an agent of the same project.
    Give,
    /// ADR-0156 decision 10: hand a claimed task on at its holder's reachable checkpoint, the holder holding no lease (never in the
    /// default actions).
    MoveOnQuota,
    /// Take back a claim ADR-0148 marks stale; never a live, working claim.
    TakeBackStale,
}

impl GrantAction {
    pub const ALL: [GrantAction; 4] = [
        GrantAction::Create,
        GrantAction::Give,
        GrantAction::MoveOnQuota,
        GrantAction::TakeBackStale,
    ];

    /// The stable word, as the signed grant carries it.
    pub fn as_str(self) -> &'static str {
        match self {
            GrantAction::Create => "create",
            GrantAction::Give => "give",
            GrantAction::MoveOnQuota => "move_on_quota",
            GrantAction::TakeBackStale => "take_back_stale",
        }
    }

    pub fn parse(word: &str) -> Option<GrantAction> {
        GrantAction::ALL.into_iter().find(|a| a.as_str() == word)
    }
}

/// The owner's grant to the project's leader, as the writer keeps it (what it says; the writer checked the owner's signature).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaderGrant {
    /// The leader it was given to.
    pub leader: AgentIdentity,
    /// The leader's bound run it is for; a new run of the same agent needs a new grant.
    pub bound_run: RunId,
    /// The team version its own statement made.
    pub version: u64,
    /// At least one.
    pub actions: BTreeSet<GrantAction>,
    /// The leader may also give to an agent that acts without asking.
    pub include_skip_permissions: bool,
    /// Milliseconds since the Unix epoch.
    pub expires_at_ms: u64,
    /// The owner's signed statement this grant was read from, as the writer received it, kept to carry it again; opaque here.
    pub statement: Vec<u8>,
}

/// ADR-0169 decision 5 (t-6003): the flow the owner enabled for the project, as the writer keeps it (what it says; the writer checked
/// the owner's signature and read the flow). Unlike the leader's grant it names no agent: choosing another leader does not end it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptFlow {
    /// The flow's version: the SHA-256 of its TOML bytes.
    pub sha256: [u8; 32],
    /// The team version its own statement made.
    pub version: u64,
    /// Milliseconds since the Unix epoch.
    pub expires_at_ms: u64,
    /// The owner's signed statement this flow was read from, as the writer received it, kept to carry it again; opaque here.
    pub statement: Vec<u8>,
}

/// Why the leader's grant does not cover a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantRefusal {
    /// No grant is in force, or the calling run is not its bound run (`team.not_leader`).
    NotLeader,
    /// The grant does not carry the action (`team.not_leader`: the leader was not given it).
    NotGranted,
    /// The grant passed its expiry (`team.grant_expired`).
    Expired,
}

/// One agent's place in the team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMember {
    pub role: Role,
    /// The run the role is bound to, if any. A run that ended, or a new run the owner has not bound yet, leaves this empty.
    pub binding: Option<RunId>,
}

/// A statement for the team's writer, made against the version it expects. Each one is applied at the next team version or not at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamChange {
    /// Give `identity` a role, or clear its role with `None`. `run` binds the role to that run in the same version; `None` keeps the
    /// binding the agent has. [`Role::Leader`] is single: the new leader must come with its run, and the old leader keeps no role.
    SetRole {
        identity: AgentIdentity,
        role: Option<Role>,
        run: Option<RunId>,
    },
    /// Bind the agent's role to `run` (the owner confirms a new run after a restart or resume).
    Bind { identity: AgentIdentity, run: RunId },
    /// The owner unbinds the agent's run. The role stays.
    Unbind { identity: AgentIdentity },
    /// The writer saw `run` end. The role stays; the binding is cleared only while it is still that run.
    RunEnded { identity: AgentIdentity, run: RunId },
    /// ADR-0155 slice 2: the owner issues or renews the leader's grant. It must name the current leader and its bound run, and the
    /// version this statement makes; it replaces a grant in force.
    GrantSet { grant: LeaderGrant },
    /// ADR-0155 slice 2: the owner ends the grant in force (Remove).
    GrantEnd,
    /// ADR-0169 decision 5 (t-6003): the owner enables a flow. It must name the version this statement makes; it replaces every flow
    /// in force (a new version of the same flow too): a statement signed under `agora-flow-enable-v1`.
    FlowSet { flow: KeptFlow },
    /// ADR-0169 Amendment D (t-11088): the owner adds a flow beside the flows in force (`agora-flow-enable-v2`, no replaced hash). The
    /// writer names in `ended` the flows in force it no longer runs (stopped, spent or expired: it keeps that with its board); they leave
    /// the team in this version, before the cap of [`MAX_FLOWS`] is counted. Refused if a flow of that hash is in force.
    FlowAdd {
        flow: KeptFlow,
        ended: Vec<[u8; 32]>,
    },
    /// ADR-0169 Amendment D: the owner replaces the flow in force of hash `replaces` (`agora-flow-enable-v2` with that hash); `ended` as
    /// for [`TeamChange::FlowAdd`]. Refused if no flow of that hash is in force, or if `flow`'s hash is another flow in force.
    FlowReplace {
        flow: KeptFlow,
        replaces: [u8; 32],
        ended: Vec<[u8; 32]>,
    },
}

/// ADR-0169 Amendment D (t-11088): the most flows a project keeps in force (as `agora_protocol::flow::MAX_FLOWS_IN_FORCE`).
pub const MAX_FLOWS: usize = 8;

/// Why a statement was refused. The team did not change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamError {
    /// The statement was made against another version than `current`: another change came first, or it names a later one.
    StaleVersion { current: u64 },
    /// The version counter is spent.
    VersionExhausted,
    /// A leader is chosen together with the run it is bound to.
    LeaderNeedsRun,
    /// A role is cleared without a run.
    InvalidChange,
    /// The agent has no role in this team.
    NoRole,
    /// The agent's role is not bound to that run (or to any).
    NotBound,
    /// The run is bound to another agent's role.
    RunBoundElsewhere,
    /// The statement would change nothing.
    Unchanged,
    /// [`TeamState::restore`] was given a team no writer produces: two leaders, one run bound twice, or members at version 0.
    Inconsistent,
    /// A grant that does not name the current leader and its bound run, the version its statement makes, or any action.
    GrantMismatch,
    /// There is no grant to end.
    NoGrant,
    /// A flow statement that does not name the version it makes.
    FlowMismatch,
    /// ADR-0169 Amendment D: an added flow would make more than [`MAX_FLOWS`] in force (`flow.too_many`).
    FlowTooMany,
    /// ADR-0169 Amendment D: the flow a replacement names is not in force, or the flow added or put in its place is already in force
    /// as another one (`flow.stale_version`: the owner's view of the flows is not the writer's).
    FlowNotInForce,
}

/// ADR-0169 Amendment D: the flows in force after `flow` is added (or put in the place of `replaces`) at version `next`, the `ended`
/// ones dropped first. Checked before anything changes.
fn flows_after(
    flows: &[KeptFlow],
    flow: &KeptFlow,
    replaces: Option<&[u8; 32]>,
    ended: &[[u8; 32]],
    next: u64,
) -> Result<Vec<KeptFlow>, TeamError> {
    if flow.version != next {
        return Err(TeamError::FlowMismatch);
    }
    if replaces.is_some_and(|r| !flows.iter().any(|f| &f.sha256 == r)) {
        return Err(TeamError::FlowNotInForce);
    }
    let mut out: Vec<KeptFlow> = flows
        .iter()
        .filter(|f| Some(&f.sha256) != replaces && !ended.contains(&f.sha256))
        .cloned()
        .collect();
    if out.iter().any(|f| f.sha256 == flow.sha256) {
        return Err(TeamError::FlowNotInForce);
    }
    if out.len() >= MAX_FLOWS {
        return Err(TeamError::FlowTooMany);
    }
    out.push(flow.clone());
    Ok(out)
}

/// What an applied statement did: the new version and the agents whose role or binding changed, in a fixed order (an old leader that
/// lost its role first, then the statement's own agent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamApplied {
    pub version: u64,
    pub changed: Vec<AgentIdentity>,
    /// ADR-0155 slice 2: the version of the grant this change ended, if it ended one (Remove, a renewal that replaced it, or a change that
    /// moved or unbound its leader). The writer states it (`grant_ended`) and a receiving node keeps it as the last end it saw.
    pub grant_ended: Option<u64>,
}

/// A project's team at one version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TeamState {
    specialists: specialists::Catalogue,
    version: u64,
    members: BTreeMap<AgentIdentity, TeamMember>,
    /// ADR-0155 slice 2: the leader's grant in force, if any.
    grant: Option<LeaderGrant>,
    /// ADR-0169: the flows the owner enabled (stopped, spent or expired or not: the writer keeps that with its board), at most
    /// [`MAX_FLOWS`], in the order of the versions that set them (Amendment D; before it, at most one).
    flows: Vec<KeptFlow>,
}

impl TeamState {
    /// An empty team at version 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// A team as the writer stored it, checked the way [`TeamState::apply`] keeps it.
    pub fn restore(
        version: u64,
        members: impl IntoIterator<Item = (AgentIdentity, TeamMember)>,
    ) -> Result<Self, TeamError> {
        let mut team = Self {
            version,
            members: BTreeMap::new(),
            specialists: specialists::Catalogue::default(),
            grant: None,
            flows: Vec::new(),
        };
        for (identity, member) in members {
            if team.members.insert(identity, member).is_some() {
                return Err(TeamError::Inconsistent);
            }
        }
        let leaders = team
            .members
            .values()
            .filter(|m| m.role == Role::Leader)
            .count();
        let mut runs: Vec<&RunId> = team
            .members
            .values()
            .filter_map(|m| m.binding.as_ref())
            .collect();
        let bound = runs.len();
        runs.sort();
        runs.dedup();
        if leaders > 1 || runs.len() != bound || (version == 0 && !team.members.is_empty()) {
            return Err(TeamError::Inconsistent);
        }
        Ok(team)
    }

    /// [`TeamState::restore`] with the grant the writer stored: it must hold (name the leader and its bound run, carry an action) and
    /// have been made at or before `version`.
    pub fn restore_with_grant(
        version: u64,
        members: impl IntoIterator<Item = (AgentIdentity, TeamMember)>,
        grant: Option<LeaderGrant>,
    ) -> Result<Self, TeamError> {
        let mut team = Self::restore(version, members)?;
        if let Some(g) = grant {
            if g.version == 0 || g.version > version || !team.holds(&g) {
                return Err(TeamError::Inconsistent);
            }
            team.grant = Some(g);
        }
        Ok(team)
    }

    /// ADR-0169: [`TeamState::restore_with_grant`] with the flow the writer stored: made at a version from 1 to `version`.
    pub fn with_flow(self, flow: Option<KeptFlow>) -> Result<Self, TeamError> {
        self.with_flows(flow.into_iter().collect())
    }

    /// ADR-0169 Amendment D: [`TeamState::restore_with_grant`] with the flows the writer stored: at most [`MAX_FLOWS`], each made at a
    /// version from 1 to `version`, no two of one version or one hash. Kept in the order of their versions.
    pub fn with_flows(mut self, mut flows: Vec<KeptFlow>) -> Result<Self, TeamError> {
        flows.sort_by_key(|f| f.version);
        let mut hashes: Vec<&[u8; 32]> = flows.iter().map(|f| &f.sha256).collect();
        hashes.sort();
        hashes.dedup();
        if flows.len() > MAX_FLOWS
            || hashes.len() != flows.len()
            || flows.windows(2).any(|w| w[0].version == w[1].version)
            || flows
                .iter()
                .any(|f| f.version == 0 || f.version > self.version)
        {
            return Err(TeamError::Inconsistent);
        }
        self.flows = flows;
        Ok(self)
    }

    /// ADR-0169: the flow the owner enabled last, if any (the one flow in force before Amendment D).
    pub fn flow(&self) -> Option<&KeptFlow> {
        self.flows.last()
    }

    /// ADR-0169 Amendment D: every flow the owner keeps enabled, in the order of the versions that set them.
    pub fn flows(&self) -> &[KeptFlow] {
        &self.flows
    }

    /// ADR-0169 Amendment D: the kept flow of hash `sha256`, if it is one of the flows in force.
    pub fn flow_of(&self, sha256: &[u8; 32]) -> Option<&KeptFlow> {
        self.flows.iter().find(|f| &f.sha256 == sha256)
    }

    /// The leader's grant in force, if any (expired or not: expiry is judged at the call, [`TeamState::grant_for`]).
    pub fn grant(&self) -> Option<&LeaderGrant> {
        self.grant.as_ref()
    }

    /// The grant covers `action` by the calling `run` at `now_ms`: it is in force, `run` is its bound run (so the caller is the leader),
    /// it carries the action, and it has not expired.
    pub fn grant_for(
        &self,
        run: &RunId,
        action: GrantAction,
        now_ms: u64,
    ) -> Result<&LeaderGrant, GrantRefusal> {
        let g = self
            .grant
            .as_ref()
            .filter(|g| g.bound_run == *run)
            .ok_or(GrantRefusal::NotLeader)?;
        if !g.actions.contains(&action) {
            return Err(GrantRefusal::NotGranted);
        }
        if now_ms >= g.expires_at_ms {
            return Err(GrantRefusal::Expired);
        }
        Ok(g)
    }

    /// The grant still holds in this team: its leader is the leader, bound to its run, and it carries an action.
    fn holds(&self, g: &LeaderGrant) -> bool {
        !g.actions.is_empty()
            && self
                .members
                .get(&g.leader)
                .is_some_and(|m| m.role == Role::Leader && m.binding == Some(g.bound_run))
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn member(&self, identity: &AgentIdentity) -> Option<&TeamMember> {
        self.members.get(identity)
    }

    /// Every member, in a fixed order.
    pub fn members(&self) -> impl Iterator<Item = (&AgentIdentity, &TeamMember)> {
        self.members.iter()
    }

    /// The project's leader, bound or not ("Leader not running" when its binding is empty).
    pub fn leader(&self) -> Option<(&AgentIdentity, &TeamMember)> {
        self.members.iter().find(|(_, m)| m.role == Role::Leader)
    }

    /// The member whose role is bound to `run`.
    pub fn bound_to(&self, run: &RunId) -> Option<(&AgentIdentity, &TeamMember)> {
        self.members
            .iter()
            .find(|(_, m)| m.binding.as_ref() == Some(run))
    }

    /// Apply `change`, a statement made against version `expected`, which must be the team's version now; the change is made at the
    /// next version. On any error the team is unchanged.
    pub fn apply(&mut self, expected: u64, change: &TeamChange) -> Result<TeamApplied, TeamError> {
        let next = self
            .version
            .checked_add(1)
            .ok_or(TeamError::VersionExhausted)?;
        if expected != self.version {
            return Err(TeamError::StaleVersion {
                current: self.version,
            });
        }
        // ADR-0185: a legacy command cannot rewrite an active specialist. Ending
        // the run invalidates its assignment while retaining the base role.
        if let TeamChange::SetRole { identity, .. }
        | TeamChange::Bind { identity, .. }
        | TeamChange::Unbind { identity } = change
        {
            if self.specialists.assignments.contains_key(identity) {
                return Err(TeamError::InvalidChange);
            }
        }
        // Every check runs before the first write, so a refusal changes nothing.
        let mut grant_ended = None;
        let changed = match change {
            TeamChange::SetRole {
                identity,
                role,
                run,
            } => self.set_role(identity, *role, run.as_ref())?,
            TeamChange::Bind { identity, run } => {
                let member = self.members.get(identity).ok_or(TeamError::NoRole)?;
                if member.binding.as_ref() == Some(run) {
                    return Err(TeamError::Unchanged);
                }
                self.check_run_free(run, identity)?;
                self.bind(identity, Some(*run));
                vec![identity.clone()]
            }
            TeamChange::Unbind { identity } => {
                let member = self.members.get(identity).ok_or(TeamError::NoRole)?;
                if member.binding.is_none() {
                    return Err(TeamError::NotBound);
                }
                self.bind(identity, None);
                vec![identity.clone()]
            }
            TeamChange::RunEnded { identity, run } => {
                let member = self.members.get(identity).ok_or(TeamError::NoRole)?;
                if member.binding.as_ref() != Some(run) {
                    return Err(TeamError::NotBound);
                }
                self.bind(identity, None);
                vec![identity.clone()]
            }
            TeamChange::GrantSet { grant } => {
                if grant.version != next || !self.holds(grant) {
                    return Err(TeamError::GrantMismatch);
                }
                // A renewal ends the grant it replaces.
                grant_ended = self.grant.replace(grant.clone()).map(|old| old.version);
                vec![grant.leader.clone()]
            }
            TeamChange::GrantEnd => {
                let ended = self.grant.take().ok_or(TeamError::NoGrant)?;
                grant_ended = Some(ended.version);
                vec![ended.leader]
            }
            TeamChange::FlowSet { flow } => {
                if flow.version != next {
                    return Err(TeamError::FlowMismatch);
                }
                self.flows = vec![flow.clone()];
                Vec::new()
            }
            TeamChange::FlowAdd { flow, ended } => {
                self.flows = flows_after(&self.flows, flow, None, ended, next)?;
                Vec::new()
            }
            TeamChange::FlowReplace {
                flow,
                replaces,
                ended,
            } => {
                self.flows = flows_after(&self.flows, flow, Some(replaces), ended, next)?;
                Vec::new()
            }
        };
        if let TeamChange::RunEnded { identity, .. } = change {
            self.specialists.assignments.remove(identity);
        }
        // A grant holds only while its leader leads, bound to its run: a change that moved or unbound the leader ends it in this version.
        if self.grant.as_ref().is_some_and(|g| !self.holds(g)) {
            grant_ended = self.grant.take().map(|old| old.version);
        }
        self.version = next;
        Ok(TeamApplied {
            version: next,
            changed,
            grant_ended,
        })
    }

    fn set_role(
        &mut self,
        identity: &AgentIdentity,
        role: Option<Role>,
        run: Option<&RunId>,
    ) -> Result<Vec<AgentIdentity>, TeamError> {
        let current = self.members.get(identity);
        let Some(role) = role else {
            if run.is_some() {
                return Err(TeamError::InvalidChange);
            }
            if current.is_none() {
                return Err(TeamError::NoRole);
            }
            self.members.remove(identity);
            return Ok(vec![identity.clone()]);
        };
        if role == Role::Leader && run.is_none() {
            return Err(TeamError::LeaderNeedsRun);
        }
        if let Some(run) = run {
            self.check_run_free(run, identity)?;
        }
        let binding = match run {
            Some(run) => Some(*run),
            None => current.and_then(|m| m.binding),
        };
        let member = TeamMember { role, binding };
        if current == Some(&member) {
            return Err(TeamError::Unchanged);
        }
        let mut changed = Vec::with_capacity(2);
        if role == Role::Leader {
            let old = self
                .leader()
                .map(|(old, _)| old.clone())
                .filter(|old| old != identity);
            if let Some(old) = old {
                // The old leader keeps no role (ADR-0155 decision 2).
                self.members.remove(&old);
                changed.push(old);
            }
        }
        self.members.insert(identity.clone(), member);
        changed.push(identity.clone());
        Ok(changed)
    }

    /// `run` is not bound to any agent other than `identity`.
    fn check_run_free(&self, run: &RunId, identity: &AgentIdentity) -> Result<(), TeamError> {
        match self.bound_to(run) {
            Some((holder, _)) if holder != identity => Err(TeamError::RunBoundElsewhere),
            _ => Ok(()),
        }
    }

    fn bind(&mut self, identity: &AgentIdentity, binding: Option<RunId>) {
        if let Some(member) = self.members.get_mut(identity) {
            member.binding = binding;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn agent(node: &str, agent: &str, first_run: u8) -> AgentIdentity {
        AgentIdentity {
            node: NodeId::new(node),
            agent: AgentId::new(agent),
            first_run: run(first_run),
        }
    }

    /// A run id whose 16 bytes are all `n`.
    fn run(n: u8) -> RunId {
        RunId::new([n; 16])
    }

    fn set(identity: &AgentIdentity, role: Option<Role>, bound: Option<u8>) -> TeamChange {
        TeamChange::SetRole {
            identity: identity.clone(),
            role,
            run: bound.map(run),
        }
    }

    /// Applies `change` against version `expected`, expects `error`, and checks the team did not change at all.
    fn refused(team: &mut TeamState, expected: u64, change: TeamChange, error: TeamError) {
        let before = team.clone();
        assert_eq!(team.apply(expected, &change), Err(error), "{change:?}");
        assert_eq!(team, &before, "a refused {change:?} changed the team");
    }

    fn next(team: &mut TeamState, change: TeamChange) -> TeamApplied {
        let expected = team.version();
        team.apply(expected, &change).unwrap()
    }

    #[test]
    fn role_words_round_trip() {
        for role in Role::ALL {
            assert_eq!(Role::parse(role.as_str()), Some(role));
        }
        assert_eq!(Role::parse("board_keeper"), Some(Role::BoardKeeper));
        for word in ["", "Leader", "board-keeper", "owner", " leader"] {
            assert_eq!(Role::parse(word), None, "{word:?}");
        }
    }

    #[test]
    fn choosing_the_leader_binds_its_run_at_the_next_version() {
        let mut team = TeamState::new();
        assert_eq!((team.version(), team.leader()), (0, None));
        let a = agent("n1", "agent-1", 1);
        let applied = next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        assert_eq!(
            applied,
            TeamApplied {
                version: 1,
                changed: vec![a.clone()],
                grant_ended: None,
            }
        );
        let (leader, member) = team.leader().unwrap();
        assert_eq!(leader, &a);
        assert_eq!(member.binding, Some(run(1)));
        assert_eq!(team.bound_to(&run(1)).map(|(id, _)| id), Some(&a));
    }

    #[test]
    fn a_statement_against_another_version_changes_nothing() {
        let mut team = TeamState::new();
        let (a, b) = (agent("n1", "agent-1", 1), agent("n1", "agent-2", 2));
        // A version the team has not reached.
        refused(
            &mut team,
            1,
            set(&a, Some(Role::Leader), Some(1)),
            TeamError::StaleVersion { current: 0 },
        );
        team.apply(0, &set(&a, Some(Role::Leader), Some(1)))
            .unwrap();
        // Two windows raced against version 1: the first wins, the second is stale and the first one's leader stands.
        team.apply(1, &set(&b, Some(Role::Reviewer), Some(2)))
            .unwrap();
        refused(
            &mut team,
            1,
            set(&b, Some(Role::Leader), Some(2)),
            TeamError::StaleVersion { current: 2 },
        );
        refused(
            &mut team,
            0,
            set(&b, Some(Role::Leader), Some(2)),
            TeamError::StaleVersion { current: 2 },
        );
        assert_eq!(team.leader().map(|(id, _)| id), Some(&a));
        assert_eq!(team.version(), 2);
    }

    #[test]
    fn replacing_the_leader_moves_the_one_role_in_one_version() {
        let mut team = TeamState::new();
        let (a, b, c) = (
            agent("n1", "agent-1", 1),
            agent("n2", "agent-2", 2),
            agent("n2", "agent-3", 3),
        );
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        next(&mut team, set(&b, Some(Role::Reviewer), Some(2)));
        next(&mut team, set(&c, Some(Role::Developer), None));
        let applied = next(&mut team, set(&b, Some(Role::Leader), Some(2)));
        assert_eq!(
            applied,
            TeamApplied {
                version: 4,
                changed: vec![a.clone(), b.clone()],
                grant_ended: None,
            }
        );
        // The old leader keeps no role, the new one's reviewer role became leader, and the others are untouched.
        assert_eq!(team.member(&a), None);
        assert_eq!(
            team.member(&b),
            Some(&TeamMember {
                role: Role::Leader,
                binding: Some(run(2))
            })
        );
        assert_eq!(team.member(&c).map(|m| m.role), Some(Role::Developer));
        let leaders = team
            .members()
            .filter(|(_, m)| m.role == Role::Leader)
            .count();
        assert_eq!(leaders, 1);
        // The same replacements in the same order give the same team on any writer.
        let mut again = TeamState::new();
        for change in [
            set(&a, Some(Role::Leader), Some(1)),
            set(&b, Some(Role::Reviewer), Some(2)),
            set(&c, Some(Role::Developer), None),
            set(&b, Some(Role::Leader), Some(2)),
        ] {
            next(&mut again, change);
        }
        assert_eq!(again, team);
        // Choosing the leader again with its new run rebinds it: one member changed, still one leader.
        let applied = next(&mut team, set(&b, Some(Role::Leader), Some(5)));
        assert_eq!(
            applied,
            TeamApplied {
                version: 5,
                changed: vec![b.clone()],
                grant_ended: None,
            }
        );
        assert_eq!(
            team.leader().map(|(id, m)| (id, m.binding)),
            Some((&b, Some(run(5))))
        );
        assert_eq!(team.members().count(), 2);
    }

    #[test]
    fn invalid_and_empty_statements_are_refused_without_a_version() {
        let mut team = TeamState::new();
        let (a, b) = (agent("n1", "agent-1", 1), agent("n1", "agent-2", 2));
        refused(
            &mut team,
            0,
            set(&a, Some(Role::Leader), None),
            TeamError::LeaderNeedsRun,
        );
        refused(&mut team, 0, set(&a, None, None), TeamError::NoRole);
        refused(
            &mut team,
            0,
            set(&a, None, Some(1)),
            TeamError::InvalidChange,
        );
        refused(
            &mut team,
            0,
            TeamChange::Bind {
                identity: a.clone(),
                run: run(1),
            },
            TeamError::NoRole,
        );
        refused(
            &mut team,
            0,
            TeamChange::Unbind {
                identity: a.clone(),
            },
            TeamError::NoRole,
        );
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        next(&mut team, set(&b, Some(Role::Developer), None));
        // The same role and binding again, and a re-bind to the bound run, change nothing.
        refused(
            &mut team,
            2,
            set(&a, Some(Role::Leader), Some(1)),
            TeamError::Unchanged,
        );
        refused(
            &mut team,
            2,
            set(&b, Some(Role::Developer), None),
            TeamError::Unchanged,
        );
        refused(
            &mut team,
            2,
            TeamChange::Bind {
                identity: a.clone(),
                run: run(1),
            },
            TeamError::Unchanged,
        );
        refused(
            &mut team,
            2,
            TeamChange::Unbind {
                identity: b.clone(),
            },
            TeamError::NotBound,
        );
        // One run is bound to one agent's role only, whatever the statement.
        refused(
            &mut team,
            2,
            TeamChange::Bind {
                identity: b.clone(),
                run: run(1),
            },
            TeamError::RunBoundElsewhere,
        );
        refused(
            &mut team,
            2,
            set(&b, Some(Role::Reviewer), Some(1)),
            TeamError::RunBoundElsewhere,
        );
        refused(
            &mut team,
            2,
            set(&b, Some(Role::Leader), Some(1)),
            TeamError::RunBoundElsewhere,
        );
        assert_eq!(team.version(), 2);
    }

    #[test]
    fn a_role_outlives_its_run_and_a_new_run_waits_to_be_bound() {
        let mut team = TeamState::new();
        let a = agent("n1", "agent-1", 1);
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        // An end of a run that is not the bound one (an older run, reported late) is stale.
        refused(
            &mut team,
            1,
            TeamChange::RunEnded {
                identity: a.clone(),
                run: run(0),
            },
            TeamError::NotBound,
        );
        let applied = next(
            &mut team,
            TeamChange::RunEnded {
                identity: a.clone(),
                run: run(1),
            },
        );
        assert_eq!(applied.changed, vec![a.clone()]);
        // "Leader not running": still the leader, with no binding and no run that acts as it.
        assert_eq!(
            team.leader(),
            Some((
                &a,
                &TeamMember {
                    role: Role::Leader,
                    binding: None
                }
            ))
        );
        assert_eq!(team.bound_to(&run(1)), None);
        refused(
            &mut team,
            2,
            TeamChange::RunEnded {
                identity: a.clone(),
                run: run(1),
            },
            TeamError::NotBound,
        );
        // The restarted agent's new run is bound only when the owner binds it.
        next(
            &mut team,
            TeamChange::Bind {
                identity: a.clone(),
                run: run(2),
            },
        );
        assert_eq!(team.member(&a).unwrap().binding, Some(run(2)));
        next(
            &mut team,
            TeamChange::Unbind {
                identity: a.clone(),
            },
        );
        assert_eq!(
            team.member(&a).map(|m| (m.role, m.binding)),
            Some((Role::Leader, None))
        );
        // A role changed without a run keeps the binding the agent has.
        next(
            &mut team,
            TeamChange::Bind {
                identity: a.clone(),
                run: run(3),
            },
        );
        next(&mut team, set(&a, Some(Role::Reviewer), None));
        assert_eq!(team.member(&a).unwrap().binding, Some(run(3)));
        assert_eq!(team.leader(), None);
    }

    #[test]
    fn a_reused_agent_id_does_not_inherit_the_role() {
        let mut team = TeamState::new();
        let first = agent("n1", "agent-2", 1);
        next(&mut team, set(&first, Some(Role::Leader), Some(1)));
        next(
            &mut team,
            TeamChange::RunEnded {
                identity: first.clone(),
                run: run(1),
            },
        );
        // The agent was forgotten and recreated: the node counts agent-2 again, with another first run. Another node's agent-2 also
        // differs.
        let recreated = agent("n1", "agent-2", 9);
        let other_node = agent("n2", "agent-2", 1);
        for stranger in [&recreated, &other_node] {
            assert_eq!(team.member(stranger), None);
            refused(
                &mut team,
                2,
                TeamChange::Bind {
                    identity: stranger.clone(),
                    run: run(9),
                },
                TeamError::NoRole,
            );
            refused(
                &mut team,
                2,
                TeamChange::RunEnded {
                    identity: stranger.clone(),
                    run: run(9),
                },
                TeamError::NoRole,
            );
            refused(
                &mut team,
                2,
                TeamChange::Unbind {
                    identity: stranger.clone(),
                },
                TeamError::NoRole,
            );
        }
        assert_eq!(team.leader().map(|(id, _)| id), Some(&first));
        // Choosing the recreated agent is a leader replacement like any other: the first agent-2 keeps no role.
        let applied = next(&mut team, set(&recreated, Some(Role::Leader), Some(9)));
        assert_eq!(applied.changed, vec![first.clone(), recreated.clone()]);
        assert_eq!(team.member(&first), None);
    }

    #[test]
    fn clearing_a_role_removes_only_that_agent() {
        let mut team = TeamState::new();
        let (a, b) = (agent("n1", "agent-1", 1), agent("n1", "agent-2", 2));
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        next(&mut team, set(&b, Some(Role::Reviewer), Some(2)));
        let applied = next(&mut team, set(&a, None, None));
        assert_eq!(
            applied,
            TeamApplied {
                version: 3,
                changed: vec![a.clone()],
                grant_ended: None,
            }
        );
        assert_eq!((team.leader(), team.member(&a)), (None, None));
        assert_eq!(team.member(&b).map(|m| m.role), Some(Role::Reviewer));
        // The cleared agent's run is free for another role.
        next(&mut team, set(&b, Some(Role::Leader), Some(2)));
        next(&mut team, set(&a, Some(Role::Developer), Some(1)));
        assert_eq!(team.bound_to(&run(1)).map(|(id, _)| id), Some(&a));
    }

    #[test]
    fn restore_accepts_only_a_team_a_writer_produces() {
        let mut team = TeamState::new();
        let (a, b) = (agent("n1", "agent-1", 1), agent("n1", "agent-2", 2));
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        next(&mut team, set(&b, Some(Role::Developer), None));
        let stored: Vec<_> = team
            .members()
            .map(|(id, m)| (id.clone(), m.clone()))
            .collect();
        assert_eq!(
            TeamState::restore(team.version(), stored.clone()),
            Ok(team.clone())
        );
        assert_eq!(TeamState::restore(0, []), Ok(TeamState::new()));

        let leader = |binding: Option<u8>| TeamMember {
            role: Role::Leader,
            binding: binding.map(run),
        };
        let developer = |binding: Option<u8>| TeamMember {
            role: Role::Developer,
            binding: binding.map(run),
        };
        for (version, members) in [
            (
                2,
                vec![(a.clone(), leader(Some(1))), (b.clone(), leader(None))],
            ),
            (
                2,
                vec![
                    (a.clone(), leader(Some(1))),
                    (b.clone(), developer(Some(1))),
                ],
            ),
            (
                2,
                vec![(a.clone(), leader(None)), (a.clone(), developer(None))],
            ),
            (0, vec![(a.clone(), developer(None))]),
        ] {
            assert_eq!(
                TeamState::restore(version, members.clone()),
                Err(TeamError::Inconsistent),
                "{members:?}"
            );
        }
    }

    #[test]
    fn the_last_version_refuses_further_statements() {
        let a = agent("n1", "agent-1", 1);
        let mut team = TeamState::restore(
            u64::MAX,
            [(
                a.clone(),
                TeamMember {
                    role: Role::Developer,
                    binding: None,
                },
            )],
        )
        .unwrap();
        refused(
            &mut team,
            u64::MAX,
            set(&a, None, None),
            TeamError::VersionExhausted,
        );
        refused(
            &mut team,
            0,
            set(&a, None, None),
            TeamError::VersionExhausted,
        );
    }

    /// A grant for the leader `a` bound to run `bound`, made at `version`.
    fn grant(a: &AgentIdentity, bound: u8, version: u64, actions: &[GrantAction]) -> LeaderGrant {
        LeaderGrant {
            leader: a.clone(),
            bound_run: run(bound),
            version,
            actions: actions.iter().copied().collect(),
            include_skip_permissions: false,
            expires_at_ms: 1_000,
            statement: Vec::new(),
        }
    }

    /// A team where `a` (first run 1) leads bound to run 11 and `b` (first run 2) develops bound to run 12, at version 2.
    fn led() -> (TeamState, AgentIdentity, AgentIdentity) {
        let (a, b) = (agent("n", "a", 1), agent("n", "b", 2));
        let mut team = TeamState::new();
        next(&mut team, set(&a, Some(Role::Leader), Some(11)));
        next(&mut team, set(&b, Some(Role::Developer), Some(12)));
        (team, a, b)
    }

    /// ADR-0155 slice 2: a grant names the current leader, its bound run and the version its own statement makes, and carries an action;
    /// anything else is refused and the team stays as it was.
    #[test]
    fn a_grant_must_name_the_leader_its_bound_run_and_its_own_version() {
        let (mut team, a, b) = led();
        let give = [GrantAction::Give];
        for wrong in [
            grant(&b, 12, 3, &give),
            grant(&a, 12, 3, &give),
            grant(&a, 11, 2, &give),
            grant(&a, 11, 4, &give),
            grant(&a, 11, 3, &[]),
        ] {
            refused(
                &mut team,
                2,
                TeamChange::GrantSet { grant: wrong },
                TeamError::GrantMismatch,
            );
        }
        refused(&mut team, 2, TeamChange::GrantEnd, TeamError::NoGrant);
        let applied = next(
            &mut team,
            TeamChange::GrantSet {
                grant: grant(&a, 11, 3, &give),
            },
        );
        assert_eq!(
            (applied.version, applied.changed, applied.grant_ended),
            (3, vec![a.clone()], None)
        );
        assert_eq!(team.grant(), Some(&grant(&a, 11, 3, &give)));
        // A renewal replaces it at its own version, and ends the grant it replaces.
        let renewed = next(
            &mut team,
            TeamChange::GrantSet {
                grant: grant(&a, 11, 4, &[GrantAction::Create, GrantAction::Give]),
            },
        );
        assert_eq!(team.grant().map(|g| g.version), Some(4));
        assert_eq!(renewed.grant_ended, Some(3));
        // An unbound leader cannot be granted anything.
        let mut unbound = team.clone();
        next(
            &mut unbound,
            TeamChange::Unbind {
                identity: a.clone(),
            },
        );
        refused(
            &mut unbound,
            5,
            TeamChange::GrantSet {
                grant: grant(&a, 11, 6, &give),
            },
            TeamError::GrantMismatch,
        );
    }

    /// The grant covers a call only from its bound run, for an action it carries, before its expiry.
    #[test]
    fn a_grant_covers_only_its_bound_run_its_actions_and_its_time() {
        let (mut team, a, _) = led();
        assert_eq!(
            team.grant_for(&run(11), GrantAction::Give, 0),
            Err(GrantRefusal::NotLeader)
        );
        next(
            &mut team,
            TeamChange::GrantSet {
                grant: grant(&a, 11, 3, &[GrantAction::Give]),
            },
        );
        assert!(team.grant_for(&run(11), GrantAction::Give, 999).is_ok());
        assert_eq!(
            team.grant_for(&run(12), GrantAction::Give, 0),
            Err(GrantRefusal::NotLeader)
        );
        assert_eq!(
            team.grant_for(&run(11), GrantAction::Create, 0),
            Err(GrantRefusal::NotGranted)
        );
        assert_eq!(
            team.grant_for(&run(11), GrantAction::Give, 1_000),
            Err(GrantRefusal::Expired)
        );
    }

    /// Every change that moves or unbinds the leader ends the grant in the same version; a change elsewhere in the team keeps it; Remove
    /// ends it.
    #[test]
    fn a_grant_ends_with_its_leader_or_its_bound_run() {
        let (base, a, b) = led();
        let c = agent("n", "c", 3);
        let granted = || {
            let mut t = base.clone();
            next(
                &mut t,
                TeamChange::GrantSet {
                    grant: grant(&a, 11, 3, &[GrantAction::Give]),
                },
            );
            t
        };
        for change in [
            set(&b, Some(Role::Leader), Some(12)),
            set(&a, None, None),
            set(&a, Some(Role::Developer), None),
            TeamChange::Unbind {
                identity: a.clone(),
            },
            TeamChange::RunEnded {
                identity: a.clone(),
                run: run(11),
            },
            TeamChange::Bind {
                identity: a.clone(),
                run: run(21),
            },
            TeamChange::GrantEnd,
        ] {
            let mut t = granted();
            let applied = next(&mut t, change.clone());
            assert_eq!(
                applied.grant_ended,
                Some(3),
                "{change:?} says it ended the grant"
            );
            assert_eq!((applied.version, t.grant()), (4, None), "{change:?}");
        }
        for change in [
            set(&c, Some(Role::Reviewer), None),
            set(&b, None, None),
            TeamChange::Unbind {
                identity: b.clone(),
            },
        ] {
            let mut t = granted();
            let applied = next(&mut t, change.clone());
            assert_eq!(applied.grant_ended, None, "{change:?}");
            assert_eq!(t.grant().map(|g| g.version), Some(3), "{change:?}");
        }
    }

    /// A stored grant is restored only if it still holds and was made at or before the team's version.
    #[test]
    fn a_stored_grant_is_restored_only_if_it_holds() {
        let (team, a, b) = led();
        let members: Vec<(AgentIdentity, TeamMember)> = team
            .members()
            .map(|(i, m)| (i.clone(), m.clone()))
            .collect();
        let give = [GrantAction::Give];
        let ok = TeamState::restore_with_grant(3, members.clone(), Some(grant(&a, 11, 3, &give)))
            .unwrap();
        assert_eq!(ok.grant().map(|g| g.version), Some(3));
        for wrong in [
            grant(&a, 11, 4, &give),
            grant(&a, 11, 0, &give),
            grant(&b, 12, 2, &give),
            grant(&a, 12, 2, &give),
            grant(&a, 11, 2, &[]),
        ] {
            assert_eq!(
                TeamState::restore_with_grant(3, members.clone(), Some(wrong.clone())),
                Err(TeamError::Inconsistent),
                "{wrong:?}"
            );
        }
        assert_eq!(
            TeamState::restore_with_grant(3, members, None)
                .unwrap()
                .grant(),
            None
        );
        assert_eq!(
            GrantAction::ALL.map(|a| GrantAction::parse(a.as_str())),
            GrantAction::ALL.map(Some)
        );
    }

    fn flow(version: u64, byte: u8) -> KeptFlow {
        KeptFlow {
            sha256: [byte; 32],
            version,
            expires_at_ms: 1_000,
            statement: vec![byte],
        }
    }

    /// ADR-0169 decision 5 (t-6003): the owner's flow is taken at the next team version and replaces the one in force; a statement for
    /// another version is refused and changes nothing; choosing another leader keeps it.
    #[test]
    fn a_flow_is_enabled_at_the_next_version_and_outlives_a_new_leader() {
        let mut team = TeamState::new();
        let a = agent("n1", "agent-1", 1);
        let b = agent("n1", "agent-2", 2);
        next(&mut team, set(&a, Some(Role::Leader), Some(1)));
        let before = team.clone();
        assert_eq!(
            team.apply(1, &TeamChange::FlowSet { flow: flow(3, 7) }),
            Err(TeamError::FlowMismatch)
        );
        assert_eq!(team, before, "a refused flow changed the team");
        let applied = next(&mut team, TeamChange::FlowSet { flow: flow(2, 7) });
        assert_eq!((applied.version, applied.changed.len()), (2, 0));
        assert_eq!(team.flow(), Some(&flow(2, 7)));
        let applied = next(&mut team, TeamChange::FlowSet { flow: flow(3, 9) });
        assert_eq!(applied.version, 3);
        assert_eq!(team.flow().map(|f| f.sha256), Some([9; 32]));
        next(&mut team, set(&b, Some(Role::Leader), Some(2)));
        assert_eq!(team.flow().map(|f| f.version), Some(3));
    }

    /// ADR-0169: a stored flow is read back only when its version is one the team reached.
    #[test]
    fn a_stored_flow_must_be_made_at_a_version_the_team_reached() {
        let restored = |version, kept| {
            TeamState::restore(version, Vec::new()).and_then(|t| t.with_flow(Some(kept)))
        };
        assert_eq!(restored(2, flow(2, 1)).unwrap().flow(), Some(&flow(2, 1)));
        assert_eq!(restored(2, flow(3, 1)), Err(TeamError::Inconsistent));
        assert_eq!(restored(2, flow(0, 1)), Err(TeamError::Inconsistent));
    }

    fn hashes(team: &TeamState) -> Vec<u8> {
        team.flows().iter().map(|f| f.sha256[0]).collect()
    }

    /// ADR-0169 Amendment D (t-11088): up to 8 flows in force. An addition keeps the others, a replacement keeps all but the one it
    /// names, a v1 statement (`FlowSet`) still replaces them all; the ended flows the writer names leave first, so a stopped flow frees
    /// its place; every refusal leaves the team as it was.
    #[test]
    fn a_project_keeps_up_to_eight_flows_each_added_or_replaced_on_its_own() {
        let mut team = TeamState::new();
        let add = |f: KeptFlow| TeamChange::FlowAdd {
            flow: f,
            ended: Vec::new(),
        };
        next(&mut team, add(flow(1, 1)));
        next(&mut team, add(flow(2, 2)));
        assert_eq!(hashes(&team), [1, 2]);
        assert_eq!(
            team.flow().map(|f| f.sha256[0]),
            Some(2),
            "the last enabled"
        );
        assert_eq!(team.flow_of(&[1; 32]).map(|f| f.version), Some(1));
        // Replace flow 1 with flow 3: flow 2 stays.
        next(
            &mut team,
            TeamChange::FlowReplace {
                flow: flow(3, 3),
                replaces: [1; 32],
                ended: Vec::new(),
            },
        );
        assert_eq!(hashes(&team), [2, 3]);
        for byte in 4..=9 {
            let v = team.version() + 1;
            next(&mut team, add(flow(v, byte)));
        }
        assert_eq!(team.flows().len(), MAX_FLOWS);
        let before = team.clone();
        let v = team.version() + 1;
        assert_eq!(
            team.apply(v - 1, &add(flow(v, 10))),
            Err(TeamError::FlowTooMany)
        );
        // Replacing one at the cap is fine; so is adding once the writer names a stopped one as ended.
        assert_eq!(team, before, "a refused flow changed the team");
        next(
            &mut team,
            TeamChange::FlowReplace {
                flow: flow(v, 10),
                replaces: [2; 32],
                ended: Vec::new(),
            },
        );
        let v = team.version() + 1;
        next(
            &mut team,
            TeamChange::FlowAdd {
                flow: flow(v, 11),
                ended: vec![[3; 32]],
            },
        );
        assert_eq!(hashes(&team), [4, 5, 6, 7, 8, 9, 10, 11]);
        // A v1 statement replaces them all.
        let v = team.version() + 1;
        next(&mut team, TeamChange::FlowSet { flow: flow(v, 12) });
        assert_eq!(hashes(&team), [12]);
    }

    /// ADR-0169 Amendment D: a replacement of a flow not in force, an addition of a flow already in force, a replacement that puts in
    /// another flow in force, or a statement for another version is refused and changes nothing.
    #[test]
    fn a_flow_change_that_does_not_match_the_flows_in_force_is_refused() {
        let mut team = TeamState::new();
        next(
            &mut team,
            TeamChange::FlowAdd {
                flow: flow(1, 1),
                ended: Vec::new(),
            },
        );
        next(
            &mut team,
            TeamChange::FlowAdd {
                flow: flow(2, 2),
                ended: Vec::new(),
            },
        );
        let before = team.clone();
        let refused = [
            (
                TeamChange::FlowReplace {
                    flow: flow(3, 3),
                    replaces: [9; 32],
                    ended: Vec::new(),
                },
                TeamError::FlowNotInForce,
            ),
            (
                TeamChange::FlowAdd {
                    flow: flow(3, 2),
                    ended: Vec::new(),
                },
                TeamError::FlowNotInForce,
            ),
            (
                TeamChange::FlowReplace {
                    flow: flow(3, 2),
                    replaces: [1; 32],
                    ended: Vec::new(),
                },
                TeamError::FlowNotInForce,
            ),
            (
                TeamChange::FlowAdd {
                    flow: flow(4, 3),
                    ended: Vec::new(),
                },
                TeamError::FlowMismatch,
            ),
            (
                TeamChange::FlowReplace {
                    flow: flow(2, 3),
                    replaces: [1; 32],
                    ended: Vec::new(),
                },
                TeamError::FlowMismatch,
            ),
        ];
        for (change, err) in refused {
            assert_eq!(team.apply(2, &change), Err(err), "{change:?}");
            assert_eq!(team, before, "{change:?} changed the team");
        }
        // The same flow again in its own place starts it afresh (a re-enable), as `FlowSet` did for the one flow.
        next(
            &mut team,
            TeamChange::FlowReplace {
                flow: flow(3, 2),
                replaces: [2; 32],
                ended: Vec::new(),
            },
        );
        assert_eq!(hashes(&team), [1, 2]);
        assert_eq!(team.flow_of(&[2; 32]).map(|f| f.version), Some(3));
    }

    /// ADR-0169 Amendment D: stored flows are read back only as a writer keeps them: at most 8, at versions the team reached, no two of
    /// one version or hash; the one-flow restore is the same rule.
    #[test]
    fn stored_flows_are_read_back_only_as_a_writer_keeps_them() {
        let restored = |version, kept: Vec<KeptFlow>| {
            TeamState::restore(version, Vec::new()).and_then(|t| t.with_flows(kept))
        };
        let team = restored(5, vec![flow(4, 2), flow(2, 1)]).unwrap();
        assert_eq!(hashes(&team), [1, 2], "kept in version order");
        assert_eq!(
            restored(5, vec![flow(2, 1), flow(2, 2)]),
            Err(TeamError::Inconsistent)
        );
        assert_eq!(
            restored(5, vec![flow(2, 1), flow(3, 1)]),
            Err(TeamError::Inconsistent)
        );
        assert_eq!(restored(5, vec![flow(6, 1)]), Err(TeamError::Inconsistent));
        let nine: Vec<KeptFlow> = (1..=9).map(|v| flow(v, v as u8)).collect();
        assert_eq!(restored(9, nine.clone()), Err(TeamError::Inconsistent));
        assert_eq!(restored(9, nine[..8].to_vec()).unwrap().flows().len(), 8);
    }
}
