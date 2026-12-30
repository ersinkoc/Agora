//! ADR-0155 (t-2931 slice 3b): the hub writes the team of a project its shared board writes.
//!
//! The owner's `TeamRoleSet` and `TeamUnbind` for such a project are answered here instead of being forwarded to a machine (which
//! refuses a shared project). The hub proves what the machine's ledger and supervisor prove for a node-local board from its own
//! view: the named agent is the one its machine announced under that first run (`AgentStarted.first_run_id`, from that machine's
//! authenticated connection only) and works in the project, and a bound run is the agent's live run. The change follows the same
//! rules (`agora_mesh::broker::team`), is stored with the board and the hub's statement of it in one transaction, and only then
//! answered.
//!
//! ADR-0155 slice 2 (t-2128 S7a): so is the owner's `TeamGrantSet` for such a project. The hub takes a grant as a node's writer does
//! (`agora_protocol::team_grant::shape`, the exact next version, the leader as its machine announced it bound to its live run) and checks
//! the owner's signature with a device the owner registered on this hub and did not revoke. That check is the hub's own: every machine
//! still checks the grant with the owner devices it trusts before it acts on it (S8), and never leans on this one. The hub ends a grant
//! past its expiry by itself (`end_expired_grants`), as a statement with `grant_ended`.
//!
//! t-2128 S7b: the hub states a shared project's team, whole and with the grant in force, to each machine that agreed `team.leader_give.v1`
//! or (ADR-0175 decision 5, t-6332) `team.statement.v1` and has an agent or a checkout of the project in the hub's view
//! (`CommandRequest.team_statement`): at its Welcome, after each stored change, when a board is loaded or joined, and when such a machine
//! starts an agent or finds a checkout of the project. The machine keeps it with the versions it saw (C2) and checks the grant itself; its
//! answer changes nothing here (a machine of an older version answers a missing capability), but one that refuses it for keeping a newer
//! version is said in the log and the audit trail ([`StatementAnswers`]). A board the hub has only stored is not stated until it is loaded.

use agora_core::team::{
    AgentIdentity, LeaderGrant, Role, TeamApplied, TeamChange, TeamError, TeamState,
};
use agora_core::{AgentId, NodeId, RunId};
use agora_mesh::broker::team::{self as writer, ProvenRun, TeamRefusal};
use agora_protocol::v1::{self, command_request::Command as C, CommandRequest};
use agora_protocol::{Error, ErrorCode};

use super::*;

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

/// The refusal as the window words it: which field of the command was wrong (the table the node uses for a local board).
fn refusal(unbind: bool, refusal: TeamRefusal) -> Error {
    let error = match refusal {
        TeamRefusal::RunUnproven => return invalid("expected_run_id"),
        TeamRefusal::Team(e) => e,
    };
    match error {
        TeamError::StaleVersion { .. } | TeamError::VersionExhausted => invalid("team_version"),
        TeamError::LeaderNeedsRun | TeamError::RunBoundElsewhere => invalid("expected_run_id"),
        TeamError::NoRole | TeamError::NotBound if unbind => invalid("expected_bound_run_id"),
        TeamError::NoRole
        | TeamError::NotBound
        | TeamError::InvalidChange
        | TeamError::Unchanged
        | TeamError::Inconsistent => invalid("change"),
        // ADR-0155 slice 2: a grant that does not name the leader, its bound run or its own version; an end with no grant in force.
        TeamError::GrantMismatch => invalid("grant"),
        TeamError::NoGrant => invalid("change"),
        // ADR-0169 (t-6003): a flow statement that does not name the version it makes.
        TeamError::FlowMismatch => invalid("flow"),
        // ADR-0169 Amendment D (t-11088): a 9th flow beside 8 in force; a replacement of a flow not in force, or a flow already in force.
        TeamError::FlowTooMany => {
            Error::new(ErrorCode::FlowTooMany).with("limit", agora_core::team::MAX_FLOWS as i64)
        }
        TeamError::FlowNotInForce => Error::new(ErrorCode::FlowStaleVersion),
    }
}

fn role_of(value: i32) -> Option<Role> {
    match v1::TeamRole::try_from(value).ok()? {
        v1::TeamRole::Leader => Some(Role::Leader),
        v1::TeamRole::Developer => Some(Role::Developer),
        v1::TeamRole::Reviewer => Some(Role::Reviewer),
        v1::TeamRole::Communications => Some(Role::Communications),
        v1::TeamRole::BoardKeeper => Some(Role::BoardKeeper),
        v1::TeamRole::Unspecified => None,
    }
}

fn run_of(bytes: &[u8]) -> Option<RunId> {
    Some(RunId::new(bytes.try_into().ok()?))
}

/// What the owner asks, checked for its shape.
enum Ask {
    Set {
        role: Option<Role>,
        run: Option<RunId>,
    },
    Unbind {
        bound: RunId,
    },
    /// t-2128 S7a: issue or renew the leader's grant, checked for its shape and the owner's signature.
    Grant {
        grant: LeaderGrant,
    },
    /// t-2128 S7a: end the grant in force.
    GrantEnd,
}

/// t-2128 S7a: the owner's grant as the hub takes it before it looks at the team: the folded project, the exact next version, the shape
/// both writers hold it to, and the signature of a device `user` registered on this hub and did not revoke. A device the hub does not
/// know as `user`'s is refused as a bad signature, so the answer names no device.
fn grant_checked(
    store: &crate::store::SqliteStore,
    user: &str,
    project: &str,
    expected: u64,
    g: &v1::TeamGrant,
    now_ms: u64,
) -> Result<LeaderGrant, Error> {
    use agora_protocol::team_grant::{message_of, shape, GrantShape};
    let bad = || Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "team_grant");
    if g.project_id != project || expected.checked_add(1) != Some(g.team_version) {
        return Err(invalid("grant"));
    }
    match shape(g, now_ms) {
        Ok(()) => {}
        Err(GrantShape::Invalid) => return Err(invalid("grant")),
        Err(GrantShape::Expired) => {
            return Err(Error::new(ErrorCode::TeamGrantExpired).with("project_id", project))
        }
        Err(GrantShape::Signature) => return Err(bad()),
    }
    let grant = crate::board::teams::grant_from_statement(&prost::Message::encode_to_vec(g))
        .ok_or_else(|| invalid("grant"))?;
    let key = crate::devices::Devices::new(store)
        .trusted_key_of(user, &g.signer_device_id)
        .map_err(|_| bad())?;
    if !crate::devices::verifies(&key, &message_of(g), &g.signature) {
        return Err(bad());
    }
    Ok(grant)
}

/// t-2128 S7a: the grant in force on `team` ended at the next version once `now_ms` reached its expiry (the comparison
/// `TeamState::grant_for` makes), as `run_ended` does without an expected version: `None` when no grant is in force or it has not
/// expired (no version is spent).
fn grant_expired(team: &mut TeamState, now_ms: u64) -> Option<TeamApplied> {
    if now_ms < team.grant()?.expires_at_ms {
        return None;
    }
    let expected = team.version();
    team.apply(expected, &TeamChange::GrantEnd).ok()
}

/// t-2128 S7b: how many machines' answers to team statements the hub waits for at once, and how long for each.
const MAX_WAITING_ANSWERS: usize = 256;
const STATEMENT_ANSWER_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// t-2128 S7b: the machines' answers to the hub's team statements: how many it waits for, and per (project, machine) the refusal it
/// said last, `(kept, stated)`, so a statement restated at every Welcome is said once; a statement the machine takes clears it.
/// ADR-0174: per (folded project, machine), a refusal's `(kept, stated)` or a statement taken (`None`).
type Owed = std::collections::HashMap<(String, String), Option<(u64, u64)>>;

/// The number given last, and by (project, machine) that of its newest statement awaited.
type Newest = (u64, std::collections::HashMap<(String, String), u64>);

#[derive(Default)]
pub(crate) struct StatementAnswers {
    pub(super) waiting: std::sync::atomic::AtomicUsize,
    said: Mutex<std::collections::HashMap<(String, String), (u64, u64)>>,
    /// The version stated last, by (project, machine): two statements close together may reach the machine the other way round.
    sent: Mutex<std::collections::HashMap<(String, String), u64>>,
    /// t-15832: the number of the last statement made, and the last one's whose answer is waited for, by (project, machine): only that one
    /// sends its flows ([`Self::send_flows`]).
    newest: Mutex<Newest>,
    /// ADR-0174: per (folded project, machine), the last answer the window's record (`TeamStatementRefused`) still has to take: a
    /// refusal `Some((kept, stated))` or a statement taken `None`. Written by the serving hub's loop ([`Hub::write_team_refusals`]).
    owed: Mutex<Owed>,
    owed_ready: tokio::sync::Notify,
}

impl StatementAnswers {
    /// `node`'s answer to the statement of `project` at `stated`: a refusal for its version is said once per pair, in the log and as
    /// an audit row (`TeamStatement`, outcome `team.grant_refused`, the machine and the project); a statement taken clears it. Any
    /// other answer (an older machine's missing capability, a project it does not keep) changes nothing.
    pub(crate) fn answered(
        &self,
        audit: (&crate::store::SqliteStore, &super::AuditLoss),
        node: &str,
        project: &str,
        stated: u64,
        response: &v1::CommandResponse,
        now_ms: u64,
    ) {
        let (store, audit_loss) = audit;
        let key = (project.to_string(), node.to_string());
        let mut said = self.said.lock().unwrap_or_else(|e| e.into_inner());
        let err = match &response.result {
            Some(v1::command_response::Result::Ok(_)) => {
                said.remove(&key);
                drop(said);
                // ADR-0174: a refusal the window's record still holds (one said before this hub's start among them) is cleared.
                self.owe(project, node, None);
                return;
            }
            Some(v1::command_response::Result::Err(err)) => err,
            None => return,
        };
        let param = |name: &str| match err.params.get(name).and_then(|p| p.value.as_ref()) {
            Some(v1::param_value::Value::Str(s)) => s.parse::<u64>().ok(),
            Some(v1::param_value::Value::Int(n)) => u64::try_from(*n).ok(),
            None => None,
        };
        let version = err.params.get("reason").and_then(|p| p.value.as_ref())
            == Some(&v1::param_value::Value::Str("version".into()));
        if err.code != ErrorCode::TeamGrantRefused.as_str() || !version {
            return;
        }
        // A machine of an earlier build says no numbers: its kept version is unknown (0).
        let pair = (
            param("kept_version").unwrap_or(0),
            param("team_version").unwrap_or(stated),
        );
        // Overtaken on its way by the next one, which the machine has: the hub lost nothing, and that one's answer says how it stands.
        let last = self.sent.lock().unwrap_or_else(|e| e.into_inner());
        if last
            .get(&key)
            .is_some_and(|last| *last > stated && *last >= pair.0 && pair.0 > 0)
        {
            return;
        }
        drop(last);
        if said.get(&key) == Some(&pair) {
            return;
        }
        if said.len() >= MAX_SAID_REFUSALS && !said.contains_key(&key) {
            return;
        }
        said.insert(key, pair);
        drop(said);
        self.owe(project, node, Some(pair));
        crate::log_line!(
            "hub: machine {node} keeps team version {} of project {project}, newer than the hub's {}; it refuses the hub's team \
             until the hub's changes pass it or its owner runs `team reset-kept` there",
            pair.0,
            pair.1
        );
        if crate::audit::Audit::new(store)
            .record_target(
                "",
                now_ms,
                crate::ca::RESERVED_HUB_ID,
                "TeamStatement",
                ErrorCode::TeamGrantRefused.as_str(),
                &crate::audit::Target::of_agent(node, "", project),
            )
            .is_err()
        {
            audit_loss.note("TeamStatement", "row_missing");
        }
    }
}

/// t-2128 S7b: the most (project, machine) refusals the hub remembers having said.
const MAX_SAID_REFUSALS: usize = 4096;

impl StatementAnswers {
    /// The statement of `project` at `version` goes to `node`, after every one stated before it.
    fn stating(&self, project: &str, node: &str, version: u64) {
        let key = (project.to_string(), node.to_string());
        let mut sent = self.sent.lock().unwrap_or_else(|e| e.into_inner());
        if sent.len() < MAX_SAID_REFUSALS || sent.contains_key(&key) {
            sent.insert(key, version);
        }
    }

    /// t-15832: the number of a statement of `project` whose answer from `node` is waited for from now on. Beyond [`MAX_SAID_REFUSALS`]
    /// pairs it is 0, which always sends.
    fn await_flows(&self, project: &str, node: &str) -> u64 {
        let key = (project.to_string(), node.to_string());
        let mut newest = self.newest.lock().unwrap_or_else(|e| e.into_inner());
        let (last, by) = &mut *newest;
        if by.len() >= MAX_SAID_REFUSALS && !by.contains_key(&key) {
            return 0;
        }
        *last += 1;
        by.insert(key, *last);
        *last
    }

    /// t-15832: runs `send` (the flows that follow a statement, all the project has) only for the statement `node` was made last: a stop
    /// names no version, so an older statement's, sent after a newer one's enable, would end the flow just started.
    fn send_flows(&self, project: &str, node: &str, number: u64, send: impl FnOnce()) {
        let newest = self.newest.lock().unwrap_or_else(|e| e.into_inner());
        let key = (project.to_string(), node.to_string());
        if number == 0 || newest.1.get(&key) == Some(&number) {
            send();
        }
    }

    /// ADR-0174: `node`'s last answer about `project` (a refusal's pair, or `None` for a statement taken) is owed to the record; a later
    /// answer replaces one not written yet. At most [`MAX_SAID_REFUSALS`] are owed at once.
    fn owe(&self, project: &str, node: &str, refusal: Option<(u64, u64)>) {
        let key = (
            agora_core::fold_project_id(project).into_owned(),
            node.to_string(),
        );
        let mut owed = self.owed.lock().unwrap_or_else(|e| e.into_inner());
        if owed.len() >= MAX_SAID_REFUSALS && !owed.contains_key(&key) {
            return;
        }
        owed.insert(key, refusal);
        drop(owed);
        self.owed_ready.notify_one();
    }

    /// ADR-0174: a forgotten machine's refusals are neither said again nor owed (its record is cleared by the forget itself).
    pub(super) fn forget_node(&self, node: &str) {
        self.sent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(_, n), _| n != node);
        self.newest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .1
            .retain(|(_, n), _| n != node);
        self.said
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(_, n), _| n != node);
        self.owed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(_, n), _| n != node);
    }
}

impl Hub {
    /// ADR-0185. A targetless request names the shared writer only. Use its
    /// existing commit boundary, including the version-only team delta.
    pub(crate) fn shared_specialists(
        &self,
        c: &v1::SpecialistRequest,
        now: u64,
    ) -> Result<v1::SpecialistCatalogue, Error> {
        use agora_mesh::specialists::{catalogue, change};
        use v1::specialist_request::Action;
        let project = agora_core::fold_project_id(&c.project_id);
        let project = project.as_ref();
        let unavailable = || Error::new(ErrorCode::BoardUnavailable).with("project_id", project);
        if project.is_empty() || self.superseded().is_some() {
            return Err(unavailable());
        }
        let mut g = self.lock();
        if !self.boards.has(project)
            && self
                .store
                .setting(&format!("board.{project}"))
                .ok()
                .flatten()
                .is_none()
        {
            return Err(unavailable());
        }
        let (key, notices) = self.restore_board(&mut g, project, now)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        if self.boards.joining(project, now) {
            return Err(Error::new(ErrorCode::TeamJoining).with("project_id", project));
        }
        let action = c.action.clone().ok_or_else(|| invalid("change"))?;
        if matches!(action, Action::Read(true)) {
            return Ok(catalogue(&c.project_id, &self.boards.team(project)));
        }
        let change = change(action).map_err(|_| invalid("change"))?;
        if let agora_core::team::specialists::Change::Assign(id, a) = &change {
            let key = crate::projection::qualified(id.node.as_str(), id.agent.as_str());
            if !crate::projection::plain_agent_id(id.agent.as_str())
                || !g.view.agents.get(&key).is_some_and(|agent| {
                    agent.node_id == id.node.as_str()
                        && agora_core::same_project(&agent.project_id, project)
                        && agent.first_run == Some(*id.first_run.as_bytes())
                        && agent.running
                        && agent.run_id == Some(*a.run.as_bytes())
                })
            {
                return Err(invalid("expected_run_id"));
            }
        }
        let checkpoint = self.boards.checkpoint(project);
        let (before, after, applied) = self
            .boards
            .change_team(project, |t| {
                t.apply_specialist(c.expected_team_version, change)
            })
            .map_err(|e| refusal(false, e.into()))?;
        let delta = crate::board::teams::delta(project, &before, &after);
        if self
            .store_board(
                &mut g,
                project,
                &key,
                vec![Body::TeamChanged(delta)],
                (&[], None),
                now,
            )
            .is_err()
        {
            self.boards.restore(project, checkpoint);
            return Err(unavailable());
        }
        self.tell_team_changed(&g, &applied.changed);
        self.carry_team_statement(&g, project, None);
        Ok(catalogue(&c.project_id, &after))
    }

    /// `req`'s answer when it is a team command for a project this hub's shared board writes (one loaded, or stored), `None`
    /// otherwise (it goes to the agent's machine, `dispatch::team_target`).
    /// `user`: the session's person, whose registered devices may sign a grant (t-2128 S7a; dispatch let only the unscoped owner
    /// send a team command).
    pub(crate) fn shared_team_command(
        &self,
        req: &CommandRequest,
        user: &str,
        now_ms: u64,
    ) -> Option<Result<v1::ProjectTeam, Error>> {
        use v1::team_grant_set::Change as GrantChange;
        let (project_id, expected, agent) = match req.command.as_ref()? {
            C::TeamRoleSet(c) => (&c.project_id, c.expected_team_version, c.agent.as_ref()),
            C::TeamUnbind(c) => (&c.project_id, c.expected_team_version, c.agent.as_ref()),
            C::TeamGrantSet(c) => (
                &c.project_id,
                c.expected_team_version,
                match &c.change {
                    Some(GrantChange::Grant(g)) => g.leader.as_ref(),
                    _ => None,
                },
            ),
            _ => return None,
        };
        let project = agora_core::fold_project_id(project_id).into_owned();
        if project.is_empty() {
            return None;
        }
        let mut g = self.lock();
        // t-6375 (RM-66): a machine that still writes this project's board as its own writes its team, which is what the window shows
        // and the version it asks at: the change goes to that machine (`dispatch::team_target`), never to the hub's copy, which nobody
        // would see. The machine is the one the request names, else the named agent's; a grant's end names neither, so any.
        let named = if req.target_node.is_empty() {
            agent.map_or("", |a| a.node_id.as_str())
        } else {
            req.target_node.as_str()
        };
        if crate::projection::teams::kept_by_a_machine(&g.view, named, &project) {
            return None;
        }
        let stored = self
            .store
            .setting(&format!("board.{project}"))
            .ok()
            .flatten()
            .is_some();
        if !self.boards.has(&project) && !stored {
            return None;
        }
        let ask = match req.command.as_ref()? {
            C::TeamRoleSet(c) => {
                use v1::team_role_set::Change;
                let run = match c.expected_run_id.len() {
                    0 => None,
                    _ => match run_of(&c.expected_run_id) {
                        Some(run) => Some(run),
                        None => return Some(Err(invalid("expected_run_id"))),
                    },
                };
                match c.change {
                    Some(Change::Role(r)) => match role_of(r) {
                        Some(role) => Ask::Set {
                            role: Some(role),
                            run,
                        },
                        None => return Some(Err(invalid("change"))),
                    },
                    Some(Change::Clear(true)) if run.is_none() => Ask::Set {
                        role: None,
                        run: None,
                    },
                    Some(Change::Clear(true)) => return Some(Err(invalid("expected_run_id"))),
                    _ => return Some(Err(invalid("change"))),
                }
            }
            C::TeamUnbind(c) => match run_of(&c.expected_bound_run_id) {
                Some(bound) => Ask::Unbind { bound },
                None => return Some(Err(invalid("expected_bound_run_id"))),
            },
            C::TeamGrantSet(c) => match &c.change {
                Some(GrantChange::Grant(g)) => {
                    match grant_checked(&self.store, user, &project, expected, g, now_ms) {
                        Ok(grant) => Ask::Grant { grant },
                        Err(e) => return Some(Err(e)),
                    }
                }
                Some(GrantChange::End(true)) => Ask::GrantEnd,
                _ => return Some(Err(invalid("change"))),
            },
            _ => return None,
        };
        Some(self.shared_team_locked(
            &mut g, &project, project_id, expected, agent, ask, user, now_ms,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn shared_team_locked(
        &self,
        g: &mut Inner,
        project: &str,
        spelled: &str,
        expected: u64,
        agent: Option<&v1::TeamAgentIdentity>,
        ask: Ask,
        user: &str,
        now_ms: u64,
    ) -> Result<v1::ProjectTeam, Error> {
        let unavailable = || Error::new(ErrorCode::BoardUnavailable).with("project_id", project);
        if self.superseded().is_some() {
            return Err(unavailable());
        }
        // t-2128 S7a: an end names no agent (it ends the grant in force, whoever it names); a grant's leader is proven as a role's agent
        // is, every failure said as `grant` (the node's words).
        let granting = matches!(ask, Ask::Grant { .. });
        let field = |name: &str| invalid(if granting { "grant" } else { name });
        let mut proven = None;
        let identity = match (&ask, agent) {
            (Ask::GrantEnd, _) => None,
            (_, None) => return Err(field("agent")),
            (_, Some(wire)) => {
                if wire.node_id.is_empty()
                    || wire.agent_id.is_empty()
                    || !crate::projection::plain_agent_id(&wire.agent_id)
                {
                    return Err(field("agent"));
                }
                let first = run_of(&wire.first_run_id).ok_or_else(|| field("first_run_id"))?;
                // The agent as its own machine announced it: the view's key names the machine, never the command's word alone.
                let key = crate::projection::qualified(&wire.node_id, &wire.agent_id);
                let (first_run, running, live_run) = g
                    .view
                    .agents
                    .get(&key)
                    .filter(|a| {
                        a.node_id == wire.node_id
                            && agora_core::same_project(&a.project_id, project)
                    })
                    .map(|a| (a.first_run, a.running, a.run_id))
                    .ok_or_else(|| field("agent"))?;
                if first_run != Some(*first.as_bytes()) {
                    return Err(field("first_run_id"));
                }
                let identity = AgentIdentity {
                    node: NodeId::new(wire.node_id.as_str()),
                    agent: AgentId::new(wire.agent_id.as_str()),
                    first_run: first,
                };
                // A run binds only as the agent's live run; a grant is only for the leader's live run.
                let live = |run: RunId| running && live_run == Some(*run.as_bytes());
                match &ask {
                    Ask::Set { run: Some(run), .. } if !live(*run) => {
                        return Err(invalid("expected_run_id"))
                    }
                    Ask::Set { run: Some(run), .. } => {
                        proven = Some(ProvenRun {
                            identity: identity.clone(),
                            run: *run,
                        });
                    }
                    Ask::Grant { grant } if !live(grant.bound_run) => return Err(invalid("grant")),
                    _ => {}
                }
                Some(identity)
            }
        };
        let (key, notices) = self.restore_board(g, project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        if self.boards.joining(project, now_ms) {
            return Err(Error::new(ErrorCode::TeamJoining).with("project_id", project));
        }
        let unbind = matches!(ask, Ask::Unbind { .. });
        let checkpoint = self.boards.checkpoint(project);
        let (before, after, applied) = self
            .boards
            .change_team(project, |team| match (&ask, &identity) {
                (Ask::Set { role, .. }, Some(identity)) => {
                    writer::set_role(team, expected, identity, *role, proven.as_ref())
                }
                (Ask::Unbind { bound }, Some(identity)) => {
                    writer::unbind(team, expected, identity, bound)
                }
                // The core holds the grant to the team: it names the leader bound to its run, at this very version.
                (Ask::Grant { grant }, _) => Ok(team.apply(
                    expected,
                    &TeamChange::GrantSet {
                        grant: grant.clone(),
                    },
                )?),
                (Ask::GrantEnd, _) => Ok(team.apply(expected, &TeamChange::GrantEnd)?),
                // Not reached: a role change and an unbind proved their identity above.
                (Ask::Set { .. } | Ask::Unbind { .. }, None) => Err(TeamRefusal::RunUnproven),
            })
            .map_err(|e| refusal(unbind, e))?;
        let mut statement = crate::board::teams::delta(project, &before, &after);
        // t-3205 S11b (agora-ac's Q3): the person whose device signed the grant this change set, on the hub's own statement and kept
        // with the team, so a leader's hand-on under that grant names whom it acted for; never another change's person.
        let granted_before = self.boards.granted_by(project);
        if let Some(grant) = after.grant().filter(|g| before.grant() != Some(*g)) {
            statement.actor_person_id = user.to_owned();
            self.boards
                .set_granted_by(project, Some((grant.version, user.to_owned())));
        }
        if let Err(e) = self.store_board(
            g,
            project,
            &key,
            vec![Body::TeamChanged(statement)],
            (&[], None),
            now_ms,
        ) {
            self.boards.restore(project, checkpoint);
            self.boards.set_granted_by(project, granted_before);
            crate::log_line!("team: shared board {project} not stored: {e:?}");
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "board.store"));
        }
        self.tell_team_changed(g, &applied.changed);
        self.carry_team_statement(g, project, None);
        Ok(crate::board::teams::project_team(spelled, &after))
    }

    /// t-2128 S7b: `project`'s team as the hub states it to a machine: whole (`full`), at its current version, with the grant in force.
    /// `None` for a board not loaded here, or a team at version 0.
    fn team_statement_of(&self, project: &str) -> Option<v1::TeamChanged> {
        if !self.boards.has(project) {
            return None;
        }
        let team = self.boards.team(project);
        if team.version() == 0 {
            return None;
        }
        let whole = crate::board::teams::project_team(project, &team);
        Some(v1::TeamChanged {
            project_id: project.to_string(),
            local_board_node_id: String::new(),
            team_version: whole.team_version,
            upserted: whole.members,
            full: true,
            grant: whole.grant,
            ..Default::default()
        })
    }

    /// t-2128 S7b: sends `project`'s statement to each machine that keeps it (`only`: to that machine alone, if it is one): an agent or
    /// a checkout of the project in the view, and `team.leader_give.v1` or (ADR-0175 decision 5) `team.statement.v1` agreed on its
    /// connection. Nothing waits for the answers.
    pub(super) fn carry_team_statement(&self, g: &Inner, project: &str, only: Option<&str>) {
        let Some(statement) = self.team_statement_of(project) else {
            return;
        };
        let mut nodes = std::collections::BTreeSet::new();
        for (node, checkout_project, _) in g.view.checkouts.values() {
            if agora_core::same_project(checkout_project, project) {
                nodes.insert(node.as_str());
            }
        }
        for agent in g.view.agents.values() {
            if agora_core::same_project(&agent.project_id, project) {
                nodes.insert(agent.node_id.as_str());
            }
        }
        // ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the owner's flow kept with the team follows the statement, to a machine that
        // agreed `flow.shared.v1`, once that machine answered the statement (so it keeps the team version the flow is checked against).
        let flow = self.flow_relay(project);
        // ADR-0169 Amendment D (t-11088 b4c): a machine that agreed `flow.many.v1` is told every flow in force, an older one the flow
        // enabled last only (it knows that one only).
        let flows = self.flows_relay(project);
        for node in nodes {
            // ADR-0175 decision 5 (t-6332): a machine that only keeps statements (`team.statement.v1`) is stated to as a writer is.
            let keeps = |word| self.router().has_capability(node, word);
            if only.is_some_and(|o| o != node)
                || !(keeps(agora_protocol::handshake::TEAM_LEADER_GIVE_V1)
                    || keeps(agora_protocol::handshake::TEAM_STATEMENT_V1))
            {
                continue;
            }
            let request = CommandRequest {
                command: Some(C::TeamStatement(statement.clone())),
                ..Default::default()
            };
            let (shared, specialists) = (
                self.router()
                    .has_capability(node, agora_protocol::handshake::FLOW_SHARED_V1),
                self.router()
                    .has_capability(node, agora_protocol::handshake::FLOW_SPECIALISTS_V1),
            );
            let mut then: Vec<CommandRequest> = if self
                .router()
                .has_capability(node, agora_protocol::handshake::FLOW_MANY_V1)
            {
                flows
                    .iter()
                    .filter_map(|f| flow_for_machine(Some(f.clone()), shared, specialists))
                    .collect()
            } else {
                flow_for_machine(flow.clone(), shared, specialists)
                    .into_iter()
                    .collect()
            };
            let stopped_epochs = self.boards.stopped_card_epochs();
            let replays = self.flow_stopped_tasks_relay(g, project, node);
            let mut stopped_seen = std::collections::BTreeMap::new();
            for req in &replays {
                if let Some(C::FlowStop(s)) = req.command.as_ref() {
                    stopped_seen.insert(
                        s.task_id.clone(),
                        self.boards.stopped_card_epoch(project, &s.task_id),
                    );
                }
            }
            then.extend(replays);
            if let Ok(answer) = self.router().send(node, request) {
                self.await_statement_answer_with_stops(
                    node,
                    project,
                    statement.team_version,
                    answer,
                    then,
                    (stopped_epochs, stopped_seen),
                );
            }
        }
    }

    /// ADR-0174: waits until a machine's answer to a team statement is owed to the record ([`Self::write_team_refusals`]).
    pub(crate) async fn team_refusals_owed(&self) {
        self.statement_answers.owed_ready.notified().await;
    }

    /// ADR-0174: writes the owed answers as the hub's `TeamStatementRefused`, each against what the record holds for that project and
    /// machine: a refusal it does not hold at those versions is recorded, a statement taken clears a refusal it holds, and anything
    /// else (a refusal said again after this hub's start, a take with nothing to clear) writes nothing. Run by the serving hub's loop,
    /// off the runtime's threads; a standby writes none. A failed write is said in the log and not retried (the next answer is).
    pub(crate) fn write_team_refusals(&self, now_ms: u64) {
        let owed = std::mem::take(
            &mut *self
                .statement_answers
                .owed
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        if owed.is_empty() {
            return;
        }
        let mut g = self.lock();
        for ((project, node), answer) in owed {
            let held = g
                .view
                .team_refusals
                .get(&project)
                .and_then(|nodes| nodes.get(&node))
                .map(|r| (r.kept_version, r.hub_version));
            let (pair, cleared) = match (answer, held) {
                (Some(pair), held) if held != Some(pair) => (pair, false),
                (None, Some(pair)) => (pair, true),
                _ => continue,
            };
            let body = Body::TeamStatementRefused(v1::TeamStatementRefused {
                project_id: project.clone(),
                node_id: node.clone(),
                kept_version: pair.0,
                hub_version: pair.1,
                cleared,
            });
            if let Err(e) = self.emit(&mut g, body, now_ms) {
                // Operational log, not UI text.
                crate::log_line!(
                    "hub: machine {node}'s answer about the team of {project} not recorded: {}",
                    e.0
                );
            }
        }
    }

    /// ADR-0174: a forgotten machine refuses no team any more: each refusal the record holds for it is cleared, under the forget's lock.
    pub(super) fn clear_forgotten_refusals(&self, g: &mut Inner, node: &str, now_ms: u64) {
        self.statement_answers.forget_node(node);
        let held: Vec<(String, (u64, u64))> = g
            .view
            .team_refusals
            .iter()
            .filter_map(|(project, nodes)| {
                nodes
                    .get(node)
                    .map(|r| (project.clone(), (r.kept_version, r.hub_version)))
            })
            .collect();
        for (project, pair) in held {
            let body = Body::TeamStatementRefused(v1::TeamStatementRefused {
                project_id: project.clone(),
                node_id: node.to_string(),
                kept_version: pair.0,
                hub_version: pair.1,
                cleared: true,
            });
            if let Err(e) = self.emit(g, body, now_ms) {
                // Operational log, not UI text.
                crate::log_line!(
                    "hub: forgotten machine {node}'s refusal of {project}'s team not cleared: {}",
                    e.0
                );
            }
        }
    }

    /// t-2128 S7b: waits, off every lock and the router, for `node`'s answer to the statement of `project` at `stated`, so a machine
    /// that refuses it for keeping a newer team version is said in the log and the audit trail once (the hub lost versions: an older
    /// store, a takeover that lost the last changes). At most [`MAX_WAITING_ANSWERS`] wait at once, each at most
    /// [`STATEMENT_ANSWER_WAIT`]; past that, or with no runtime (a test), the answer is left unread as before. The machine stays
    /// fail-closed: nothing here changes what it keeps.
    #[cfg(test)]
    pub(super) fn await_statement_answer(
        &self,
        node: &str,
        project: &str,
        stated: u64,
        answer: tokio::sync::oneshot::Receiver<v1::CommandResponse>,
        then: Vec<CommandRequest>,
    ) {
        let epochs = self.boards.stopped_card_epochs();
        self.await_statement_answer_with_stops(
            node,
            project,
            stated,
            answer,
            then,
            (epochs, std::collections::BTreeMap::new()),
        );
    }

    pub(super) fn await_statement_answer_with_stops(
        &self,
        node: &str,
        project: &str,
        stated: u64,
        answer: tokio::sync::oneshot::Receiver<v1::CommandResponse>,
        then: Vec<CommandRequest>,
        stopped: (
            crate::board::StoppedCardEpochs,
            std::collections::BTreeMap<String, (u64, u64)>,
        ),
    ) {
        use std::sync::atomic::Ordering;
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let answers = Arc::clone(&self.statement_answers);
        answers.stating(project, node, stated);
        if answers.waiting.fetch_add(1, Ordering::AcqRel) >= MAX_WAITING_ANSWERS {
            answers.waiting.fetch_sub(1, Ordering::AcqRel);
            return;
        }
        let number = answers.await_flows(project, node);
        let store = Arc::clone(&self.store);
        let audit_loss = self.audit_loss();
        let router = Arc::clone(self.router());
        let (node, project) = (node.to_string(), project.to_string());
        runtime.spawn(async move {
            let got = tokio::time::timeout(STATEMENT_ANSWER_WAIT, answer).await;
            answers.waiting.fetch_sub(1, Ordering::AcqRel);
            // ADR-0169 Amendment A (t-6269 S3d-1b): the flow's relay, once the statement was answered (taken or not: the machine
            // judges the flow against what it keeps). Nothing waits for its answer; the next change or link relays it again.
            // ADR-0169 Amendment D: each flow in force, in the order enabled.
            if let Ok(Ok(_)) = got.as_ref() {
                answers.send_flows(&project, &node, number, || {
                    let (epochs, seen) = &stopped;
                    let epochs = epochs.lock().unwrap_or_else(|e| e.into_inner());
                    for request in filter_fresh_stop_replays(then, &project, &epochs, seen) {
                        let _ = router.send_shared_flow(&node, request);
                    }
                });
            }
            if let Ok(Ok(response)) = got {
                answers.answered(
                    (&store, &audit_loss),
                    &node,
                    &project,
                    stated,
                    &response,
                    crate::server::now_ms(),
                );
            }
        });
    }

    /// t-2128 S7b: at `node`'s Welcome, the statement of each loaded shared board's team it keeps.
    pub(crate) fn give_team_statements(&self, node: &str) {
        let g = self.lock();
        for project in self.boards.loaded_projects() {
            self.carry_team_statement(&g, &project, Some(node));
        }
    }

    /// ADR-0155 decision 6 (t-3156): after a stored change to a shared board's team, each identity whose role or binding changed is told
    /// with the fixed team notice, through its machine, while the hub's view still shows that agent there under its first run and
    /// running (as a node tells only an agent its ledger and supervisor still show). A machine not connected now is not told later:
    /// `team_status` says the same.
    fn tell_team_changed(&self, g: &Inner, changed: &[AgentIdentity]) {
        for identity in changed {
            let key = crate::projection::qualified(identity.node.as_str(), identity.agent.as_str());
            let current = g.view.agents.get(&key).is_some_and(|a| {
                a.node_id == identity.node.as_str()
                    && a.first_run == Some(*identity.first_run.as_bytes())
                    && a.running
            });
            if current {
                crate::server::team_notice(self, identity.node.as_str(), identity.agent.as_str());
            }
        }
    }

    /// ADR-0155 (t-2931 slice 3c): after a live fact of `node` (an agent's start, exit or interruption, or the machine starting again,
    /// `agent` `None`), each binding on a shared board's team of that machine (and agent) whose run is no longer its live run is
    /// cleared at the next version, stored with the hub's statement of it. Only on a live fact: a rebuild or a standby's replay
    /// folds the statements already in the log and makes none. `run_ended` applies only while the binding still names that run.
    pub(super) fn sweep_shared_runs(
        &self,
        g: &mut Inner,
        node: &str,
        agent: Option<&str>,
        now_ms: u64,
    ) {
        let projects = self.boards.loaded_projects();
        self.sweep_teams(
            g,
            projects,
            |identity| {
                identity.node.as_str() == node && agent.is_none_or(|a| a == identity.agent.as_str())
            },
            true,
            now_ms,
        );
    }

    /// t-2931 slice 3d-2 (agora-ac's P2): right after a joined team is installed, each binding of it to a run this hub does not see
    /// live is unbound, as its own version after the installed one (an agent that ended during the freeze).
    pub(super) fn sweep_joined_team(&self, g: &mut Inner, project: &str, now_ms: u64) {
        self.sweep_teams(g, vec![project.to_string()], |_| true, false, now_ms);
        // t-2128 S7b: the machines learn the team the hub now writes.
        self.carry_team_statement(g, project, None);
    }

    /// t-3156 (t-2931 slice 3c's follow-up): a board this hub only stored saw no live facts; when it is loaded, each binding of its team
    /// to a run the view does not show live is unbound, as after any live fact. Not under a join: that join decides the team.
    pub(super) fn sweep_restored_team(&self, g: &mut Inner, project: &str, now_ms: u64) {
        self.sweep_teams(g, vec![project.to_string()], |_| true, true, now_ms);
        // t-2128 S7b: a board stated to no machine while it was only stored is stated now.
        self.carry_team_statement(g, project, None);
    }

    /// ADR-0155 slice 2 (t-2128 S7a, agora-ac's answer 2): each loaded shared board whose leader grant reached its expiry at `now_ms`
    /// ends it at the next version, stored with the hub's statement (`grant_ended`), and the leader is told as for any team change.
    /// Time-driven, so only a hub that serves writes it: one that stepped down writes nothing, and a board being joined is left to its
    /// join (a skipped grant is ended at a later sweep; the hub refuses a leader action under it anyway, S7c). The boards are looked at
    /// before the hub's lock is taken.
    pub(crate) fn end_expired_grants(&self, now_ms: u64) {
        let due: Vec<String> = self
            .boards
            .loaded_projects()
            .into_iter()
            .filter(|p| {
                self.boards
                    .team(p)
                    .grant()
                    .is_some_and(|g| now_ms >= g.expires_at_ms)
            })
            .collect();
        if due.is_empty() {
            return;
        }
        let mut g = self.lock();
        if self.superseded().is_some() {
            return;
        }
        for project in due {
            if self.boards.joining(&project, now_ms) {
                continue;
            }
            let checkpoint = self.boards.checkpoint(&project);
            let grant_version = self
                .boards
                .team(&project)
                .grant()
                .map_or(0, |grant| grant.version);
            let Ok((before, after, applied)) = self
                .boards
                .change_team(&project, |team| grant_expired(team, now_ms).ok_or(()))
            else {
                continue;
            };
            let statement = crate::board::teams::delta(&project, &before, &after);
            if let Err(e) = self.store_board(
                &mut g,
                &project,
                &format!("board.{project}"),
                vec![Body::TeamChanged(statement)],
                (&[], None),
                now_ms,
            ) {
                self.boards.restore(&project, checkpoint);
                // Said once per grant until its end is stored, not at every sweep while the store refuses (agora-ac's N1 on S7a):
                // a later grant of the project that the store also refuses to end is said again.
                if g.grant_end_unstored.insert(project.clone(), grant_version)
                    != Some(grant_version)
                {
                    #[cfg(test)]
                    {
                        g.grant_end_logs += 1;
                    }
                    crate::log_line!(
                        "team: shared board {project} not stored after its grant expired: {e:?}"
                    );
                }
                continue;
            }
            g.grant_end_unstored.remove(&project);
            self.tell_team_changed(&g, &applied.changed);
            self.carry_team_statement(&g, &project, None);
        }
    }

    /// t-2931 slice 3d-2: whether machine `writer` handed its board of `project` to this hub; its own team statements of that
    /// project are then not shown.
    pub(crate) fn team_handed_over(&self, writer: &str, project: &str) -> bool {
        crate::projection::teams::handed_over(&self.lock().view, writer, project)
    }

    fn sweep_teams(
        &self,
        g: &mut Inner,
        projects: Vec<String>,
        wanted: impl Fn(&AgentIdentity) -> bool,
        skip_joining: bool,
        now_ms: u64,
    ) {
        // A hub that stepped down writes no board (as the other board writers); a skipped binding is unbound at a later fact.
        if self.superseded().is_some() {
            return;
        }
        let mut ended = Vec::new();
        for project in projects {
            // A board being joined takes its team at the join's version: nothing is written under it now.
            if skip_joining && self.boards.joining(&project, now_ms) {
                continue;
            }
            for (identity, member) in self.boards.team(&project).members() {
                let Some(run) = member.binding else { continue };
                if !wanted(identity) {
                    continue;
                }
                let key =
                    crate::projection::qualified(identity.node.as_str(), identity.agent.as_str());
                // A run the machine kept through its own restart (named in its `NodeOnline`, its `AgentStarted` still to come)
                // counts as live: that start, or the agent's exit, decides it.
                let live = g.view.agents.get(&key).is_some_and(|a| {
                    a.run_id == Some(*run.as_bytes()) && (a.running || a.awaiting_restart_start)
                });
                if !live {
                    ended.push((project.clone(), identity.clone(), run));
                }
            }
        }
        for (project, identity, run) in ended {
            let checkpoint = self.boards.checkpoint(&project);
            let Ok((before, after, applied)) = self.boards.change_team(&project, |team| {
                writer::run_ended(team, &identity, &run).ok_or(())
            }) else {
                continue;
            };
            let statement = crate::board::teams::delta(&project, &before, &after);
            if let Err(e) = self.store_board(
                g,
                &project,
                &format!("board.{project}"),
                vec![Body::TeamChanged(statement)],
                (&[], None),
                now_ms,
            ) {
                self.boards.restore(&project, checkpoint);
                crate::log_line!(
                    "team: shared board {project} not stored after a run ended: {e:?}"
                );
                continue;
            }
            // An agent whose old run's binding went is told only if it runs again under the same identity.
            self.tell_team_changed(g, &applied.changed);
            self.carry_team_statement(g, &project, None);
        }
    }
}

/// ADR-0169 Amendment H: decide per card right before replaying. If a person moved THIS card
/// back to To do while the statement answer was in flight, skip only THIS card's stale
/// one-card `FlowStop`; every other stopped card's stop still goes.
fn filter_fresh_stop_replays(
    then: Vec<CommandRequest>,
    project: &str,
    epochs: &(u64, std::collections::BTreeMap<(String, String), u64>),
    seen: &std::collections::BTreeMap<String, (u64, u64)>,
) -> Vec<CommandRequest> {
    then.into_iter()
        .filter(|request| {
            let Some(C::FlowStop(s)) = request.command.as_ref() else {
                return true;
            };
            if s.task_id.is_empty() {
                return true;
            }
            let now = (
                epochs.0,
                epochs
                    .1
                    .get(&(project.to_owned(), s.task_id.clone()))
                    .copied()
                    .unwrap_or_default(),
            );
            seen.get(&s.task_id).is_none_or(|&was| now == was)
        })
        .collect()
}

/// ADR-0185 step 05: the flow relayed to a machine after the team statement. An ordinary flow or a stop needs `flow.shared.v1`; a pinned
/// one needs `flow.specialists.v1` as well, and a machine without it gets no flow at all (never a stripped, ordinary one).
fn flow_for_machine(
    flow: Option<CommandRequest>,
    shared: bool,
    specialists: bool,
) -> Option<CommandRequest> {
    flow.filter(|f| {
        shared && (specialists || !matches!(f.command, Some(C::SpecialistFlowEnable(_))))
    })
}

#[cfg(test)]
mod flow_for_machine_tests {
    use super::*;

    #[test]
    fn moving_one_card_to_do_drops_only_that_cards_stale_stop_replay() {
        let mk_stop = |task: &str| CommandRequest {
            command: Some(C::FlowStop(v1::FlowStop {
                project_id: "p".into(),
                flow_sha256: vec![1; 32],
                task_id: task.into(),
            })),
            ..Default::default()
        };
        let mut seen = std::collections::BTreeMap::new();
        seen.insert("t-1".to_string(), (0, 0));
        seen.insert("t-2".to_string(), (0, 0));
        let mut map = std::collections::BTreeMap::new();
        // t-1 was moved back to To do while the statement answer was in flight; t-2 was not.
        map.insert(("p".to_string(), "t-1".to_string()), 1);
        let epochs = (0, map);
        let out =
            filter_fresh_stop_replays(vec![mk_stop("t-1"), mk_stop("t-2")], "p", &epochs, &seen);
        assert_eq!(out.len(), 1);
        match out[0].command.as_ref() {
            Some(C::FlowStop(s)) => assert_eq!(s.task_id, "t-2"),
            other => panic!("expected t-2 FlowStop, got {other:?}"),
        }
    }

    #[test]
    fn a_pinned_flow_goes_only_to_a_machine_that_agreed_both_words() {
        let request = |c| {
            Some(CommandRequest {
                command: Some(c),
                ..Default::default()
            })
        };
        let pinned = || request(C::SpecialistFlowEnable(v1::SpecialistFlowEnable::default()));
        let ordinary = || request(C::FlowEnable(v1::FlowEnable::default()));
        let stop = || request(C::FlowStop(v1::FlowStop::default()));
        for (shared, specialists, pinned_goes) in [
            (true, true, true),
            (true, false, false),
            (false, true, false),
            (false, false, false),
        ] {
            assert_eq!(
                flow_for_machine(pinned(), shared, specialists).is_some(),
                pinned_goes,
                "pinned: shared {shared}, specialists {specialists}"
            );
            // The ordinary flow and a stop keep their one condition, whatever the other word says.
            assert_eq!(
                flow_for_machine(ordinary(), shared, specialists).is_some(),
                shared
            );
            assert_eq!(
                flow_for_machine(stop(), shared, specialists).is_some(),
                shared
            );
        }
        assert!(flow_for_machine(None, true, true).is_none());
    }
}
