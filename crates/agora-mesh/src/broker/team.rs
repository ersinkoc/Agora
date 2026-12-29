//! ADR-0155 slice 1 in the board's writer: a project's team next to its board, and review independence by provenance.
//!
//! The rules of a team's change are [`agora_core::team`]'s; this layer adds what only the writer knows. A run is bound only when the
//! writer's host proves it belongs to the identity (the node's authenticated record of the agent's first run), and a review task is
//! never taken by an agent that held the task it reviews: every claim, give and handoff of a task notes its holder here, and a
//! handoff does not wash the author out.

use std::collections::{BTreeMap, BTreeSet};

use agora_core::team::{
    AgentIdentity, Role, TeamApplied, TeamChange, TeamError, TeamMember, TeamState,
};
use agora_core::{AgentId, RunId, TaskId};

use super::{Mesh, MeshError, TaskRec};

/// ADR-0155 decision 6: the one notice an agent gets when its role or binding changes.
pub const TEAM_NOTICE: &str = "Your role in this project changed. Call team_role.";

/// Most agents a task remembers as having held it. A task past it refuses every reviewer: fail closed, never fewer refused.
pub const MAX_TASK_HOLDERS: usize = 64;

/// The agents that ever held a task (claimed it, were given it or had it handed over), as the board names them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Holders {
    agents: BTreeSet<AgentId>,
    overflow: bool,
}

impl Holders {
    pub fn new(agents: impl IntoIterator<Item = AgentId>, overflow: bool) -> Self {
        let mut held = Self {
            agents: BTreeSet::new(),
            overflow,
        };
        for agent in agents {
            held.note(&agent);
        }
        held
    }

    pub(super) fn note(&mut self, agent: &AgentId) {
        if self.agents.contains(agent) {
            return;
        }
        if self.agents.len() >= MAX_TASK_HOLDERS {
            self.overflow = true;
        } else {
            self.agents.insert(agent.clone());
        }
    }

    /// Whether `agent` may have held the task (always, past the bound).
    pub fn held(&self, agent: &AgentId) -> bool {
        self.overflow || self.agents.contains(agent)
    }

    pub fn agents(&self) -> impl Iterator<Item = &AgentId> {
        self.agents.iter()
    }

    pub fn overflow(&self) -> bool {
        self.overflow
    }
}

/// Why the writer refused a team statement. The team did not change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamRefusal {
    /// The statement itself, as [`TeamState::apply`] judged it.
    Team(TeamError),
    /// The run is not one the host could show to be this identity's (an unproven reattach, an old ledger, another agent that reuses the
    /// id): it is never bound.
    RunUnproven,
}

impl From<TeamError> for TeamRefusal {
    fn from(e: TeamError) -> Self {
        Self::Team(e)
    }
}

/// A run the writer's host vouches for: from the node's authenticated record, this run is `identity`'s. The host builds it only from
/// its own facts (the node's ledger, or the hub's view of the node's authenticated `AgentStarted`), never from a command's body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvenRun {
    pub identity: AgentIdentity,
    pub run: RunId,
}

/// The owner's `team_role_set` on `team`: give `identity` a role (bound to `run` when given), or clear it with `None`. A run must come
/// proven for that very identity. Applied at the next version, or not at all.
pub fn set_role(
    team: &mut TeamState,
    expected: u64,
    identity: &AgentIdentity,
    role: Option<Role>,
    run: Option<&ProvenRun>,
) -> Result<TeamApplied, TeamRefusal> {
    let run = match run {
        Some(proven) if proven.identity != *identity => return Err(TeamRefusal::RunUnproven),
        Some(proven) => Some(proven.run),
        None => None,
    };
    let change = TeamChange::SetRole {
        identity: identity.clone(),
        role,
        run,
    };
    Ok(team.apply(expected, &change)?)
}

/// The owner binds a role to a new run of the same agent (after a restart or resume). The run comes proven for the identity.
pub fn bind(
    team: &mut TeamState,
    expected: u64,
    run: &ProvenRun,
) -> Result<TeamApplied, TeamRefusal> {
    let change = TeamChange::Bind {
        identity: run.identity.clone(),
        run: run.run,
    };
    Ok(team.apply(expected, &change)?)
}

/// The owner's `team_unbind`: only while `bound` is still the role's run. The role stays.
pub fn unbind(
    team: &mut TeamState,
    expected: u64,
    identity: &AgentIdentity,
    bound: &RunId,
) -> Result<TeamApplied, TeamRefusal> {
    if team
        .member(identity)
        .is_some_and(|m| m.binding.as_ref() != Some(bound))
    {
        return Err(TeamRefusal::Team(TeamError::NotBound));
    }
    let change = TeamChange::Unbind {
        identity: identity.clone(),
    };
    Ok(team.apply(expected, &change)?)
}

/// The writer saw `run` of `identity` end: its binding is cleared at the next version if it is still that run. `None` when nothing was
/// bound to it (no version is spent).
pub fn run_ended(
    team: &mut TeamState,
    identity: &AgentIdentity,
    run: &RunId,
) -> Option<TeamApplied> {
    if team.member(identity)?.binding.as_ref() != Some(run) {
        return None;
    }
    let expected = team.version();
    let change = TeamChange::RunEnded {
        identity: identity.clone(),
        run: *run,
    };
    team.apply(expected, &change).ok()
}

impl Mesh {
    /// The project's team at its current version (an empty team at version 0 before its first change).
    pub fn team(&self, project: &str) -> TeamState {
        self.teams.get(project).cloned().unwrap_or_default()
    }

    /// Every team the board holds, for the writer's store.
    pub fn export_teams(&self) -> impl Iterator<Item = (&str, &TeamState)> {
        self.teams.iter().map(|(p, t)| (p.as_str(), t))
    }

    /// Puts in place a team its writer already made durable. A team keeps its positive version after every role is cleared, so a
    /// statement made against an older version stays refused.
    pub fn install_team(&mut self, project: &str, team: TeamState) {
        if team.version() == 0 {
            self.teams.remove(project);
        } else {
            self.teams.insert(project.to_string(), team);
        }
    }

    /// Restores a team the writer's store kept, checked as [`TeamState::restore`] checks it.
    pub fn import_team(
        &mut self,
        project: &str,
        version: u64,
        members: impl IntoIterator<Item = (AgentIdentity, TeamMember)>,
    ) -> Result<(), TeamError> {
        let team = TeamState::restore(version, members)?;
        self.install_team(project, team);
        Ok(())
    }

    /// [`set_role`] on this board's team of `project`.
    pub fn team_set_role(
        &mut self,
        project: &str,
        expected: u64,
        identity: &AgentIdentity,
        role: Option<Role>,
        run: Option<&ProvenRun>,
    ) -> Result<TeamApplied, TeamRefusal> {
        self.team_edit(project, |t| set_role(t, expected, identity, role, run))
    }

    /// [`bind`] on this board's team of `project`.
    pub fn team_bind(
        &mut self,
        project: &str,
        expected: u64,
        run: &ProvenRun,
    ) -> Result<TeamApplied, TeamRefusal> {
        self.team_edit(project, |t| bind(t, expected, run))
    }

    /// [`unbind`] on this board's team of `project`.
    pub fn team_unbind(
        &mut self,
        project: &str,
        expected: u64,
        identity: &AgentIdentity,
        bound: &RunId,
    ) -> Result<TeamApplied, TeamRefusal> {
        self.team_edit(project, |t| unbind(t, expected, identity, bound))
    }

    /// [`run_ended`] on this board's team of `project`.
    pub fn team_run_ended(
        &mut self,
        project: &str,
        identity: &AgentIdentity,
        run: &RunId,
    ) -> Option<TeamApplied> {
        self.team_edit(project, |t| run_ended(t, identity, run).ok_or(()))
            .ok()
    }

    fn team_edit<E>(
        &mut self,
        project: &str,
        f: impl FnOnce(&mut TeamState) -> Result<TeamApplied, E>,
    ) -> Result<TeamApplied, E> {
        let mut team = self.team(project);
        let applied = f(&mut team)?;
        self.install_team(project, team);
        Ok(applied)
    }

    /// ADR-0155 decision 6: tells `to` that its role or binding changed, with the one fixed notice (never the role's instructions; the
    /// agent reads them with `team_role`). Kind `team`, from the agent itself as the broker knows it. Whether the inbox holds it: an
    /// agent that has not read its last team notice is not told again, so a burst of changes never pushes older messages out of its
    /// inbox (agora-ac on t-3156).
    pub fn team_notice(&mut self, to: &AgentId, now_ms: u64) -> bool {
        let Some(info) = self.agents.get(to).cloned() else {
            return false;
        };
        if self.unread_team_notice(&info.id).is_some() {
            return true;
        }
        if !self.message_ids_open() {
            return false;
        }
        let m = super::Message {
            id: self.id("m"),
            provenance: super::Provenance {
                from: info.id.clone(),
                kind: info.kind.clone(),
                node: info.node.clone(),
                project: info.project.clone(),
                name: String::new(),
            },
            to: info.id.as_str().to_string(),
            body: TEAM_NOTICE.to_string(),
            refs: Vec::new(),
            at_ms: now_ms,
            reply_to: None,
            kind: "team",
            task_acceptance: None,
            remote: None,
            post_id: None,
            broadcast: None,
        };
        self.inboxes.push(&info.id, m, self.limits.inbox_capacity);
        true
    }

    /// ADR-0169 (t-6003): a flow's `message` step: the owner-signed fixed `text` of flow `flow`, told to `to` as a notice of kind
    /// `flow`, from the agent itself as the broker knows it (as a team notice). Whether the inbox holds it.
    pub fn flow_notice(&mut self, to: &AgentId, flow: &str, text: &str, now_ms: u64) -> bool {
        let Some(info) = self.agents.get(to).cloned() else {
            return false;
        };
        if !self.message_ids_open() {
            return false;
        }
        let m = super::Message {
            id: self.id("m"),
            provenance: super::Provenance {
                from: info.id.clone(),
                kind: info.kind.clone(),
                node: info.node.clone(),
                project: info.project.clone(),
                name: String::new(),
            },
            to: info.id.as_str().to_string(),
            body: format!("[flow {flow}] {text}"),
            refs: Vec::new(),
            at_ms: now_ms,
            reply_to: None,
            kind: "flow",
            task_acceptance: None,
            remote: None,
            post_id: None,
            broadcast: None,
        };
        self.inboxes.push(&info.id, m, self.limits.inbox_capacity);
        true
    }

    /// t-17166: whether `to`'s ordinary inbox already holds this exact flow notice (`kind == "flow"`, same body and `at_ms`).
    pub fn has_flow_notice(&self, to: &AgentId, flow: &str, text: &str, at_ms: u64) -> bool {
        let body = format!("[flow {flow}] {text}");
        self.ordinary_after(to, 0)
            .iter()
            .any(|m| m.kind == "flow" && m.at_ms == at_ms && m.body == body)
    }

    /// t-17166: [`Self::flow_notice`], skipping the push when `to`'s inbox already holds the exact same notice (same `flow`, `text`,
    /// and `at_ms`). Returns `true` when the inbox holds it (newly pushed or already present).
    pub fn flow_notice_once(&mut self, to: &AgentId, flow: &str, text: &str, at_ms: u64) -> bool {
        if self.has_flow_notice(to, flow, text, at_ms) {
            return true;
        }
        self.flow_notice(to, flow, text, at_ms)
    }

    /// ADR-0155 decision 5: `by` may take task `rec` only if it never held the task `rec` reviews.
    pub(super) fn may_review(
        &self,
        rec: &TaskRec,
        id: &str,
        by: &AgentId,
    ) -> Result<(), MeshError> {
        let Some(reviews) = &rec.reviews else {
            return Ok(());
        };
        let held_live = self
            .tasks
            .get(reviews)
            .is_some_and(|reviewed| reviewed.holders.held(by));
        if held_live || rec.authors.held(by) {
            return Err(MeshError::ReviewerIsAuthor {
                task: id.to_string(),
                reviews: reviews.as_str().to_string(),
            });
        }
        Ok(())
    }

    /// The task a new task of `project` reviews: one on the same board, visible, and not itself (checked by the caller's new id). Its
    /// holders so far go with the link, so they stay refused even once the reviewed task is gone.
    pub(super) fn review_link(
        &self,
        project: &str,
        reviews: &str,
    ) -> Result<(TaskId, Holders), MeshError> {
        let tid = TaskId::new(reviews);
        match self.tasks.get(&tid) {
            Some(t) if t.project == project && !t.is_archived() => Ok((tid, t.holders.clone())),
            _ => Err(MeshError::TaskUnknown(reviews.to_string())),
        }
    }
}

/// Teams of a board, by project.
pub(super) type Teams = BTreeMap<String, TeamState>;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::{AgentInfo, Limits, TaskStatus};
    use super::*;
    use agora_core::NodeId;

    fn agent(id: &str, project: &str) -> AgentInfo {
        AgentInfo {
            id: AgentId::new(id),
            kind: "claude-code".into(),
            node: "laptop".into(),
            project: project.into(),
            label: id.into(),
            worktree: "/wt".into(),
            state: "idle".into(),
        }
    }

    fn mesh() -> Mesh {
        let mut m = Mesh::new(Limits::default());
        for (id, project) in [("a", "p"), ("b", "p"), ("c", "p"), ("x", "other")] {
            m.register(agent(id, project));
        }
        m
    }

    fn id(s: &str) -> AgentId {
        AgentId::new(s)
    }

    fn author_err(task: &TaskId, reviews: &TaskId) -> MeshError {
        MeshError::ReviewerIsAuthor {
            task: task.as_str().into(),
            reviews: reviews.as_str().into(),
        }
    }

    /// `a` claims and finishes `work`; `c` creates a task reviewing it.
    fn reviewed() -> (Mesh, TaskId, TaskId) {
        let mut m = mesh();
        let work = m.task_create(&id("c"), "work", "", &[]).unwrap();
        m.task_claim(&id("a"), work.as_str()).unwrap();
        m.task_complete(&id("a"), work.as_str(), "done").unwrap();
        let review = m
            .task_create_reviewing(&id("c"), "review", "", &[], work.as_str())
            .unwrap();
        (m, work, review)
    }

    #[test]
    fn the_author_cannot_claim_or_be_given_the_review_and_nothing_moves() {
        let (mut m, work, review) = reviewed();
        assert_eq!(
            m.task_claim(&id("a"), review.as_str()),
            Err(author_err(&review, &work))
        );
        assert_eq!(
            m.dispatch("p", &id("a"), review.as_str()).unwrap_err(),
            author_err(&review, &work)
        );
        let row = m
            .export_tasks()
            .1
            .into_iter()
            .find(|t| t.id == review)
            .unwrap();
        assert_eq!((row.status, row.owner), (TaskStatus::Open, None));
        assert_eq!(row.reviews, Some(work.clone()));
        // Anyone else may take it, and the error maps to the stable code with both tasks.
        m.task_claim(&id("b"), review.as_str()).unwrap();
        let e = author_err(&review, &work).to_error(&Limits::default());
        assert_eq!(e.code.as_str(), "task.reviewer_is_author");
    }

    #[test]
    fn a_handoff_does_not_wash_the_author_out() {
        let mut m = mesh();
        let work = m.task_create(&id("c"), "work", "", &[]).unwrap();
        m.task_claim(&id("a"), work.as_str()).unwrap();
        m.handoff(&id("a"), "b", Some(work.as_str()), "yours", &[], 1)
            .unwrap();
        let review = m
            .task_create_reviewing(&id("c"), "review", "", &[], work.as_str())
            .unwrap();
        for author in ["a", "b"] {
            assert_eq!(
                m.task_claim(&id(author), review.as_str()),
                Err(author_err(&review, &work)),
                "{author}"
            );
        }
        // A review task is never handed to an author either: the handoff is refused before its message goes out.
        m.task_claim(&id("c"), review.as_str()).unwrap();
        assert_eq!(
            m.handoff(&id("c"), "a", Some(review.as_str()), "please", &[], 2),
            Err(author_err(&review, &work))
        );
        assert!(m.inbox(&id("a"), None, 50).unwrap_or_default().is_empty());
        let row = m
            .export_tasks()
            .1
            .into_iter()
            .find(|t| t.id == review)
            .unwrap();
        assert_eq!(row.owner, Some(id("c")));
    }

    #[test]
    fn a_holder_after_the_link_is_refused_and_the_link_outlives_the_reviewed_task() {
        let (m, work, review) = reviewed();
        // Returned to the board and taken by `b` after the review task was made: `b` is an author now too.
        let mut rows = m.export_tasks().1;
        for row in &mut rows {
            if row.id == work {
                row.status = TaskStatus::Open;
                row.owner = None;
            }
        }
        let mut again = mesh();
        again.import_tasks(m.export_tasks().0, &rows);
        again.task_claim(&id("b"), work.as_str()).unwrap();
        assert_eq!(
            again.task_claim(&id("b"), review.as_str()),
            Err(author_err(&review, &work))
        );
        assert_eq!(
            again.task_claim(&id("a"), review.as_str()),
            Err(author_err(&review, &work))
        );
        // A store without the reviewed task still refuses who held it when the link was made.
        let without: Vec<_> = rows.into_iter().filter(|t| t.id != work).collect();
        let mut gone = mesh();
        gone.import_tasks(m.export_tasks().0, &without);
        assert_eq!(
            gone.task_claim(&id("a"), review.as_str()),
            Err(author_err(&review, &work))
        );
        gone.task_claim(&id("b"), review.as_str()).unwrap();
    }

    #[test]
    fn a_restored_owner_counts_as_a_holder_even_from_an_older_store() {
        let (m, work, review) = reviewed();
        let mut rows = m.export_tasks().1;
        for row in &mut rows {
            row.holders = Holders::default();
            row.authors = Holders::default();
        }
        let mut again = mesh();
        again.import_tasks(m.export_tasks().0, &rows);
        assert_eq!(
            again.task_claim(&id("a"), review.as_str()),
            Err(author_err(&review, &work))
        );
    }

    #[test]
    fn a_review_link_names_a_visible_task_of_the_same_board() {
        let mut m = mesh();
        let elsewhere = m.task_create(&id("x"), "other board", "", &[]).unwrap();
        assert_eq!(
            m.task_create_reviewing(&id("c"), "r", "", &[], elsewhere.as_str()),
            Err(MeshError::TaskUnknown(elsewhere.as_str().into()))
        );
        assert_eq!(
            m.task_create_reviewing(&id("c"), "r", "", &[], "t-999"),
            Err(MeshError::TaskUnknown("t-999".into()))
        );
    }

    #[test]
    fn past_the_holder_bound_every_reviewer_is_refused() {
        let mut held = Holders::default();
        for n in 0..MAX_TASK_HOLDERS {
            held.note(&id(&format!("h{n}")));
        }
        assert!(!held.overflow() && !held.held(&id("someone")));
        held.note(&id("one-more"));
        assert!(held.overflow() && held.held(&id("someone")));
        assert_eq!(held.agents().count(), MAX_TASK_HOLDERS);
    }

    fn who(agent: &str, first: u8) -> AgentIdentity {
        AgentIdentity {
            node: NodeId::new("laptop"),
            agent: AgentId::new(agent),
            first_run: RunId::new([first; 16]),
        }
    }

    fn proven(identity: &AgentIdentity, run: u8) -> ProvenRun {
        ProvenRun {
            identity: identity.clone(),
            run: RunId::new([run; 16]),
        }
    }

    #[test]
    fn a_run_proven_for_another_identity_is_never_bound() {
        let mut m = mesh();
        let (a, reused) = (who("a", 1), who("a", 9));
        assert_eq!(
            m.team_set_role("p", 0, &a, Some(Role::Leader), Some(&proven(&reused, 9))),
            Err(TeamRefusal::RunUnproven)
        );
        assert_eq!(m.team("p").version(), 0);
        let applied = m
            .team_set_role("p", 0, &a, Some(Role::Leader), Some(&proven(&a, 1)))
            .unwrap();
        assert_eq!(applied.version, 1);
        assert_eq!(m.team("p").leader().map(|(i, _)| i.clone()), Some(a));
        // Another project's team is its own.
        assert_eq!(m.team("other").version(), 0);
    }

    #[test]
    fn a_role_outlives_its_run_and_only_that_run_ending_unbinds_it() {
        let mut m = mesh();
        let a = who("a", 1);
        m.team_set_role("p", 0, &a, Some(Role::Leader), Some(&proven(&a, 1)))
            .unwrap();
        // A run that is not the bound one ending spends no version.
        assert_eq!(m.team_run_ended("p", &a, &RunId::new([2; 16])), None);
        assert_eq!(m.team("p").version(), 1);
        let ended = m.team_run_ended("p", &a, &RunId::new([1; 16])).unwrap();
        assert_eq!(ended.version, 2);
        let team = m.team("p");
        let (leader, member) = team.leader().unwrap();
        assert_eq!((leader, member.binding), (&a, None));
        // The owner binds the new run of the same agent.
        m.team_bind("p", 2, &proven(&a, 3)).unwrap();
        assert_eq!(
            m.team("p").member(&a).unwrap().binding,
            Some(RunId::new([3; 16]))
        );
    }

    #[test]
    fn unbind_names_the_bound_run_and_keeps_the_role() {
        let mut m = mesh();
        let b = who("b", 2);
        m.team_set_role("p", 0, &b, Some(Role::Reviewer), Some(&proven(&b, 2)))
            .unwrap();
        assert_eq!(
            m.team_unbind("p", 1, &b, &RunId::new([7; 16])),
            Err(TeamRefusal::Team(TeamError::NotBound))
        );
        assert_eq!(
            m.team_unbind("p", 0, &b, &RunId::new([2; 16])),
            Err(TeamRefusal::Team(TeamError::StaleVersion { current: 1 }))
        );
        m.team_unbind("p", 1, &b, &RunId::new([2; 16])).unwrap();
        let team = m.team("p");
        let member = team.member(&b).unwrap();
        assert_eq!((member.role, member.binding), (Role::Reviewer, None));
    }

    #[test]
    fn teams_round_trip_through_the_store_and_a_bad_one_is_refused() {
        let mut m = mesh();
        let (a, b) = (who("a", 1), who("b", 2));
        m.team_set_role("p", 0, &a, Some(Role::Leader), Some(&proven(&a, 1)))
            .unwrap();
        m.team_set_role("p", 1, &b, Some(Role::Developer), None)
            .unwrap();
        let mut again = mesh();
        for (project, team) in m.export_teams() {
            let members: Vec<_> = team
                .members()
                .map(|(i, t)| (i.clone(), t.clone()))
                .collect();
            again.import_team(project, team.version(), members).unwrap();
        }
        assert_eq!(again.team("p"), m.team("p"));
        let two_leaders = [
            (
                a.clone(),
                TeamMember {
                    role: Role::Leader,
                    binding: None,
                },
            ),
            (
                b.clone(),
                TeamMember {
                    role: Role::Leader,
                    binding: None,
                },
            ),
        ];
        assert_eq!(
            again.import_team("p", 5, two_leaders),
            Err(TeamError::Inconsistent)
        );
        assert_eq!(again.team("p"), m.team("p"));
    }
}
