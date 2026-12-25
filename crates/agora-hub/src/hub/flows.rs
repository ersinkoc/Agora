//! ADR-0169 Amendment A (t-6269 S3d-1a): the owner's flow on a shared project, which the hub keeps as the writer of its board.
//!
//! The unscoped owner enables a flow with a statement signed by one of their devices registered on this hub, and stops it. The hub
//! takes the statement as a node's board takes one for its own project (`control/flow.rs`): the statement's shape, the flow read and
//! runnable on a board with To do and Blocked, every slot bound, each named agent a member of the team, the next team version, and the
//! signature. The flow is set on the team at that version and stored with the board (`board/teams.rs`), and `FlowChanged` is recorded
//! as the hub's own event, so the window's `Snapshot.flows` shows it. The machines are told of it after the team statement (S3d-1b).
//!
//! S3d-2b: the hub runs it ([`Hub::drive_shared_flows`], every [`FLOW_TICK`]) with the runner a node's board uses
//! ([`agora_mesh::flow_drive::decide`], with the team's agents on any machine): each step is stored with the card change it makes and
//! its `FLOW_STEP` history in one `store_board`, so a restart goes on from the last stored step; a failed store puts the board and the
//! run back together. Before each step the owner who enabled it must still have the signing device on this hub. A check pauses the run
//! until the machines run a shared project's checks (S3d-4). No `flow.v1` is offered for a shared project yet.
//!
//! S3d-3b: a give goes to the first agent bound to the step's slot that runs on a machine that agreed on `flow.shared.v1`, as a
//! `TaskDispatch` carrying `flow_give` and a reference bound to the run as stored and the run with the give in it
//! ([`crate::dispatch_ref::FlowBound`]). The machine checks it against the owner's statement it keeps and claims the card with that
//! reference; the claim goes on only while the run is still the one given from, and stores the run with the give, and the give's
//! history, in its own transaction ([`Hub::flow_claim`]). Until its machine answers, or its reference ends, the flow gives nothing more.
//! A refusal pauses the run, refused (written once); a machine that cannot take it yet (busy, gone, behind on the team) is tried again.
//! A hub restart forgets a give in flight: the runner gives again, and a card its machine claimed meanwhile is refused there.

use agora_core::team::{AgentIdentity, KeptFlow, TeamChange, TeamError};
use agora_core::{AgentId, NodeId, RunId};
use agora_mesh::flow_drive::{FlowRuntime, Notice, Reach, StepIn};
use agora_protocol::flow::Enables;
use agora_protocol::v1::{self, command_request::Command as C, CommandRequest, FlowState};
use agora_protocol::{Error, ErrorCode};

use super::*;
use std::collections::HashMap;

/// ADR-0185 step 14 (t-9230) turned this on, with the capability both writers advertise; `false` makes a pinned flow unreachable from
/// the wire again (refused as `protocol.capability_missing`), the switch kept for that.
pub(crate) const SPECIALISTS_ENABLED: bool = true;

fn invalid(field: &str) -> Error {
    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
}

fn flow_invalid() -> Error {
    invalid("flow")
}

fn signature_invalid() -> Error {
    Error::new(ErrorCode::ApprovalSignatureInvalid).with("approval_id", "flow")
}

fn not_enabled() -> Error {
    Error::new(ErrorCode::FlowNotEnabled)
}

/// How often the hub's runner looks at the shared flows with nothing to wake it: a wait's `seconds`, the expiry, a card that moved.
pub(crate) const FLOW_TICK: std::time::Duration = std::time::Duration::from_secs(1);
/// The most steps one pass takes for one flow, each under the hub's lock for one store; the next tick goes on.
const STEPS_PER_PASS: usize = 16;

/// How long the runner waits before it gives again after a machine could not take a give yet.
const GIVE_RETRY_MS: u64 = 5_000;

/// t-6571: how long after a leader's notice of a give waiting on plan limits that no post took it is tried again.
const SPENT_RETRY_MS: u64 = 60_000;

/// A give the runner sent: the run it gave from, its reference (`None`: none in flight, a retry waits) and until when it waits.
pub(crate) struct PendingGive {
    before: FlowRuntime,
    reference: Option<Vec<u8>>,
    until_ms: u64,
}

/// A routed give whose answer the serving loop waits for ([`Hub::take_flow_sends`], [`Hub::flow_give_answered`]).
pub(crate) struct FlowSend {
    pub(crate) project: String,
    pub(crate) reference: Vec<u8>,
    pub(crate) before: FlowRuntime,
    pub(crate) reply: tokio::sync::oneshot::Receiver<v1::CommandResponse>,
}

/// S3d-4b: how much longer than a check's own time the hub waits for its machine's answer, before it counts the answer lost.
const CHECK_MARGIN: std::time::Duration = std::time::Duration::from_secs(60);

/// The most of a check's output tail the hub keeps from a machine's answer (a node sends at most this, protocol.md "Flows").
const MAX_CHECK_TAIL: usize = 4096;

/// S3d-4b: a check routed to the holder's machine, its answer awaited outside the hub's lock for `wait`.
pub(crate) struct CheckSend {
    pub(crate) project: String,
    pub(crate) run_id: [u8; 16],
    pub(crate) wait: std::time::Duration,
    pub(crate) reply: tokio::sync::oneshot::Receiver<v1::CommandResponse>,
}

/// ADR-0191 (t-11005): a check the hub sent and has had no answer to: where it runs, so the hub can end it there once no run waits on
/// it (the run paused, was stopped or replaced, or the check was counted lost).
struct CheckAway {
    project: String,
    node: String,
    flow_sha256: Vec<u8>,
    /// When the hub stops waiting for its answer (its limit and the margin): until then, a check on a machine whose link is down is kept,
    /// to be ended once it is back.
    until_ms: u64,
}

/// A check decided and written as sent, to route once it is stored.
struct CheckOut {
    node: String,
    request: v1::FlowCheckRun,
    run_id: [u8; 16],
    wait: std::time::Duration,
}

/// S3d-4b: what a machine's answer to check `run_id` means for the run: the result of that check, a refusal (any error, or an answer
/// that is not that check's result), or lost (no answer in time, the link gone).
pub(crate) fn checked_of(
    resp: Option<&v1::CommandResponse>,
    run_id: &[u8; 16],
) -> agora_mesh::flow_drive::Checked {
    use agora_mesh::flow_drive::Checked;
    use v1::{command_ok, command_response};
    match resp.and_then(|r| r.result.as_ref()) {
        None => Checked::Lost,
        Some(command_response::Result::Ok(ok)) => match &ok.result {
            Some(command_ok::Result::FlowCheckResult(r)) if r.run_id.as_slice() == run_id => {
                let mut tail = r.output_tail.clone();
                tail.truncate(tail.floor_char_boundary(MAX_CHECK_TAIL));
                Checked::Ran {
                    outcome: r.outcome,
                    tail: (!tail.is_empty()).then_some(tail),
                }
            }
            _ => Checked::Refused(None),
        },
        // Only the words a card can say are taken from the machine's answer, never its text.
        Some(command_response::Result::Err(e)) => Checked::Refused(
            (e.code == agora_protocol::ErrorCode::FlowCheckRefused.as_str())
                .then(|| match e.params.get("reason")?.value.as_ref()? {
                    v1::param_value::Value::Str(s) => agora_mesh::flow_drive::CheckRefusal::of(s),
                    v1::param_value::Value::Int(_) => None,
                })
                .flatten(),
        ),
    }
}

/// The machine's own words for a refusal of a flow's check or give, for the hub's log: its code and its parameters (`policy`, `step`,
/// `field` ...), `None` when the answer was not a refusal. Only codes and parameter values are said (never text a person wrote).
pub(crate) fn refusal_text(resp: Option<&v1::CommandResponse>) -> Option<String> {
    use v1::command_response::Result as R;
    let Some(R::Err(info)) = resp.and_then(|r| r.result.as_ref()) else {
        return None;
    };
    let mut keys: Vec<_> = info.params.keys().collect();
    keys.sort();
    let mut text = info.code.clone();
    for key in keys {
        let value = match info.params[key].value.as_ref() {
            Some(v1::param_value::Value::Str(s)) => s.chars().take(60).collect::<String>(),
            Some(v1::param_value::Value::Int(i)) => i.to_string(),
            None => continue,
        };
        text.push_str(&format!(" {key}={value}"));
    }
    Some(text)
}

/// What a machine's answer to a flow's give means for the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GiveAnswer {
    /// Given: the claim stored the run.
    Done,
    /// Not taken yet, for a reason that may pass (the agent busy or gone, the machine behind on the team or the flow, no answer).
    Wait,
    /// Refused for good there: the run waits for the owner. The text is the machine's own reason (the `policy` parameter of its
    /// refusal: `off`, or `skip_permissions` for an agent that acts without asking when the flow was not enabled for those), empty
    /// when it gave none.
    Refused(ErrorCode, String),
}

impl GiveAnswer {
    /// The answer `resp` (`None`: none in time) to a routed give.
    pub(crate) fn of(resp: Option<&v1::CommandResponse>) -> Self {
        use v1::command_response::Result as R;
        match resp.and_then(|r| r.result.as_ref()) {
            Some(R::Ok(_)) => Self::Done,
            Some(R::Err(info)) => {
                let code = ErrorCode::parse(&info.code);
                match code {
                    ErrorCode::FlowStaleVersion
                    | ErrorCode::FlowNotEnabled
                    | ErrorCode::AgentNotFound
                    | ErrorCode::MeshRateLimited
                    | ErrorCode::NodeOffline
                    | ErrorCode::BoardUnavailable
                    | ErrorCode::BoardNotSaved
                    | ErrorCode::Internal => Self::Wait,
                    code => {
                        let why = match info.params.get("policy").and_then(|p| p.value.as_ref()) {
                            Some(v1::param_value::Value::Str(text)) => text.clone(),
                            _ => String::new(),
                        };
                        Self::Refused(code, why)
                    }
                }
            }
            None => Self::Wait,
        }
    }
}

/// The gives the runner has in flight, and the routed ones the serving loop has not taken yet.
#[derive(Default)]
pub(crate) struct FlowGives {
    /// By project and flow (ADR-0169 Amendment D: one flow's give in flight never holds another flow back).
    pending: Mutex<HashMap<(String, [u8; 32]), PendingGive>>,
    sends: Mutex<Vec<FlowSend>>,
    /// S3d-4b: the checks routed since the drive last handed them on.
    checks: Mutex<Vec<CheckSend>>,
    /// ADR-0191 (t-11005): the checks sent and not answered, by run id; in memory only (after a restart, a check runs to its own end
    /// or limit there, as before ADR-0191).
    away: Mutex<HashMap<[u8; 16], CheckAway>>,
    /// The last reason a give or a check of a project's task waited, said once in the log (by project and task: a task is in one
    /// flow's run only).
    said: Mutex<HashMap<(String, String), &'static str>>,
    /// t-6571: the task whose give waits on plan limits each project's leader was told of, and when it may be told again (`u64::MAX`
    /// once a post went). One a project, as its run gives one task at a time.
    spent_told: Mutex<HashMap<(String, String), u64>>,
    /// ADR-0176: what the runner last told of each shared flow's use.
    use_told: Mutex<agora_mesh::flow_drive::UseTold>,
}

/// The `FLOW_STEP` history of the steps `taken` of `project`'s flow `name`, enabled by `by`, at `now_ms`.
pub(crate) fn flow_step_bodies(
    project: &str,
    name: &str,
    by: &str,
    taken: &[agora_mesh::flow_drive::Taken],
    now_ms: u64,
) -> Vec<Body> {
    taken
        .iter()
        .map(|t| {
            Body::TaskHistoryRecorded(v1::TaskHistoryRecorded {
                project_id: project.to_string(),
                task_id: t.task.clone(),
                entry: Some(v1::TaskHistoryEntry {
                    reason: 0,
                    kind: if t.why == "reopened" {
                        v1::TaskHistoryKind::Reopened as i32
                    } else {
                        v1::TaskHistoryKind::FlowStep as i32
                    },
                    at_ms: now_ms,
                    actor_user_id: by.to_string(),
                    actor_agent_id: format!("flow:{name}"),
                    assignee_agent_id: String::new(),
                    text: t.history_text(),
                }),
            })
        })
        .collect()
}

/// Whether `by`, who enabled the flow, still has the device that signed `s` on this hub, and its signature holds.
/// A pinned flow (`pinned`, ADR-0185) is vouched for by its signature in the specialist domain, never the ordinary one.
fn still_vouched(
    store: &crate::store::SqliteStore,
    by: &str,
    s: &v1::FlowStatement,
    pinned: Option<&v1::SpecialistFlowEnable>,
) -> bool {
    if by.is_empty() {
        return false;
    }
    let Ok(key) = crate::devices::Devices::new(store).trusted_key_of(by, &s.signer_device_id)
    else {
        return false;
    };
    let mut verifies = |message: &[u8]| crate::devices::verifies(&key, message, &s.signature);
    match pinned {
        // ADR-0169 Amendment D (t-11088 b3b): in the domain it was taken in, v1 or v2.
        None => agora_protocol::flow::enables(s, &mut verifies).is_some(),
        Some(e) => agora_protocol::flow::specialist_message(e, s.issued_at_ms)
            .is_ok_and(|message| verifies(&message)),
    }
}

/// The complete enable a pinned kept flow record holds (`None`: an ordinary record, or one that does not decode).
fn pinned_of(record: &[u8]) -> Option<v1::SpecialistFlowEnable> {
    match agora_protocol::flow::decode_record(record)? {
        agora_protocol::flow::StoredFlow::Specialist(e) => Some(e),
        agora_protocol::flow::StoredFlow::Ordinary(_) => None,
    }
}

/// The pins a kept flow record holds (none for an ordinary one): what a re-enabled flow is compared by, beside its digest.
fn pins_of(record: &[u8]) -> Vec<v1::SpecialistFlowBinding> {
    pinned_of(record).map(|e| e.pins).unwrap_or_default()
}

/// The statement a kept flow record carries, for display: an ordinary record is read exactly as it always was; a pinned one (ADR-0185,
/// starts with a zero byte) gives the statement inside its enable. It says nothing of which domain signed it.
fn stored_statement(record: &[u8]) -> Option<v1::FlowStatement> {
    agora_protocol::flow::record_parts(record).map(|(statement, _)| statement)
}

/// What a flow's `FlowInfo` says of the flow `kept` for `project` in `state` (the node's `flow_info`).
pub(crate) fn flow_info(project: &str, kept: &KeptFlow, state: FlowState) -> v1::FlowInfo {
    let name = stored_statement(&kept.statement)
        .map(|s| s.name)
        .unwrap_or_default();
    v1::FlowInfo {
        project_id: project.to_string(),
        name,
        flow_sha256: kept.sha256.to_vec(),
        team_version: kept.version,
        state: state as i32,
        expires_at_ms: kept.expires_at_ms,
    }
}

/// The hub's record of a flow's change on its shared board (the node's `flow_changed`): the statement and the signing device go with
/// `ENABLED` only, and the person who asked with every change the owner made (`actor`; empty for the hub's own).
fn flow_changed(project: &str, kept: &KeptFlow, state: FlowState, actor: &str) -> v1::FlowChanged {
    let record = agora_protocol::flow::decode_record(&kept.statement)
        .filter(|r| matches!(r, agora_protocol::flow::StoredFlow::Specialist(_)));
    let statement = stored_statement(&kept.statement).unwrap_or_default();
    // ADR-0185: a pinned flow says its pins beside the signed statement, with `ENABLED` only, like the statement.
    let enabled = state == FlowState::Enabled;
    let specialist_pins = match record {
        Some(agora_protocol::flow::StoredFlow::Specialist(e)) if enabled => e.pins,
        _ => Vec::new(),
    };
    v1::FlowChanged {
        specialist_pins,
        project_id: project.to_string(),
        name: statement.name.clone(),
        flow_sha256: kept.sha256.to_vec(),
        state: state as i32,
        team_version: kept.version,
        actor_person_id: actor.to_string(),
        actor_device_id: if enabled {
            statement.signer_device_id.clone()
        } else {
            String::new()
        },
        statement: enabled.then_some(statement),
    }
}

/// The owner's statement as the hub takes it before it looks at the team: the exact next version, the flow read (its name the
/// statement's), and every slot bound; then its shape, its hash and the signature of a device `user` registered on this hub and did not
/// revoke (a device the hub does not know as `user`'s is refused as a bad signature, so the answer names no device). The answers are the
/// node's for its own board.
///
/// ADR-0169 Amendment D (t-11088 b3b): also what it does to the flows in force, from the domain its signature holds in
/// ([`agora_protocol::flow::enables`]: a v1 signature replaces them all, a v2 one adds a flow beside them or replaces the one it names).
fn statement_checked(
    store: &crate::store::SqliteStore,
    user: &str,
    expected: u64,
    s: &v1::FlowStatement,
    now_ms: u64,
) -> Result<(KeptFlow, agora_core::flow::Flow, Enables), Error> {
    statement_checked_as(store, user, expected, s, now_ms, |verifies| {
        agora_protocol::flow::enables(s, verifies).ok_or(agora_protocol::flow::FlowShape::Signature)
    })
}

/// [`statement_checked`] with the statement's meaning given by `meaning`, from whether the owner's device's signature holds over the
/// bytes it is asked about (an ordinary enable: [`agora_protocol::flow::enables`]; a specialist enable signs its own domain, ADR-0185,
/// and replaces every flow in force), asked for only once the statement's shape holds.
fn statement_checked_as(
    store: &crate::store::SqliteStore,
    user: &str,
    expected: u64,
    s: &v1::FlowStatement,
    now_ms: u64,
    meaning: impl FnOnce(
        &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<Enables, agora_protocol::flow::FlowShape>,
) -> Result<(KeptFlow, agora_core::flow::Flow, Enables), Error> {
    use agora_protocol::flow::{shape, FlowShape};
    if expected.checked_add(1) != Some(s.team_version) {
        return Err(invalid("statement"));
    }
    let flow = agora_core::flow::parse(&s.flow).map_err(|_| flow_invalid())?;
    if flow.name != s.name {
        return Err(flow_invalid());
    }
    // Every slot bound, and only the flow's: the shape checks the bindings are sorted and without repeats.
    let mut slots = flow.slots.clone();
    slots.sort();
    if s.bindings.iter().map(|b| &b.slot).ne(slots.iter()) {
        return Err(flow_invalid());
    }
    match shape(s, now_ms) {
        Ok(()) => {}
        Err(FlowShape::Invalid) => return Err(flow_invalid()),
        Err(FlowShape::Expired) => return Err(not_enabled()),
        Err(FlowShape::Signature) => return Err(signature_invalid()),
    }
    let statement = prost::Message::encode_to_vec(s);
    let kept = crate::board::teams::flow_from_statement(&statement).ok_or_else(flow_invalid)?;
    let key = crate::devices::Devices::new(store)
        .trusted_key_of(user, &s.signer_device_id)
        .map_err(|_| signature_invalid())?;
    let meaning =
        meaning(&mut |message: &[u8]| crate::devices::verifies(&key, message, &s.signature))
            .map_err(|e| match e {
                FlowShape::Signature => signature_invalid(),
                FlowShape::Expired => not_enabled(),
                FlowShape::Invalid => flow_invalid(),
            })?;
    Ok((kept, flow, meaning))
}

/// The agent a binding names, as the team keeps its members (`None`: a first run not of 16 bytes).
fn bound_agent(agent: &v1::TeamAgentIdentity) -> Option<AgentIdentity> {
    Some(AgentIdentity {
        node: NodeId::new(agent.node_id.as_str()),
        agent: AgentId::new(agent.agent_id.as_str()),
        first_run: RunId::new(agent.first_run_id.as_slice().try_into().ok()?),
    })
}

impl Hub {
    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): what the hub relays of `project`'s flow to its machines after the team
    /// statement: the owner's own `FlowEnable` (the signed statement, at the version it made) while the flow is enabled, and the owner's
    /// `FlowStop` of it once stopped, expired or its budget spent (`flows.md`: the machines are told a spent budget as a stop; a stop only
    /// narrows, t-6451). `None` when the team keeps no flow.
    pub(super) fn flow_relay(&self, project: &str) -> Option<CommandRequest> {
        let (kept, flow) = self.boards.flow(project)?;
        relay_of(project, &kept, flow.run.state == FlowState::Enabled)
    }

    /// ADR-0169 Amendment D (t-11088 b4c): what the hub relays of `project`'s flows to a machine that agreed `flow.many.v1`: every flow
    /// in force, in the order enabled (the one enabled last last), each as the owner signed it. One enabled or paused at its budget goes
    /// as its enable (a paused one resumes by itself, and such a machine keeps a flow it is told stopped ended for good); one stopped or
    /// expired goes as its stop. The machine keeps the set from these alone: the flows that left the team are those it is not told.
    pub(super) fn flows_relay(&self, project: &str) -> Vec<CommandRequest> {
        self.boards
            .flows(project)
            .into_iter()
            .filter_map(|(kept, flow)| {
                let ended = matches!(flow.run.state, FlowState::Stopped | FlowState::Expired);
                relay_of(project, &kept, !ended)
            })
            .collect()
    }
}

/// The relay of the kept flow `kept` of `project`: the owner's enable as signed (`enabled`), or its stop.
fn relay_of(project: &str, kept: &KeptFlow, enabled: bool) -> Option<CommandRequest> {
    let command = if enabled {
        match agora_protocol::flow::decode_record(&kept.statement)? {
            // ADR-0185 step 05: a pinned flow goes as the complete enable the owner signed, never as an ordinary one.
            agora_protocol::flow::StoredFlow::Specialist(enable) => C::SpecialistFlowEnable(enable),
            agora_protocol::flow::StoredFlow::Ordinary(statement) => {
                C::FlowEnable(v1::FlowEnable {
                    expected_team_version: kept.version.saturating_sub(1),
                    statement: Some(statement),
                })
            }
        }
    } else {
        C::FlowStop(v1::FlowStop {
            project_id: project.to_string(),
            flow_sha256: kept.sha256.to_vec(),
            task_id: String::new(),
        })
    };
    Some(CommandRequest {
        command: Some(command),
        ..Default::default()
    })
}

impl Hub {
    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): whether `req` is a `FlowEnable` or `FlowStop` for a project the hub's shared
    /// board writes (loaded or stored). A client's that names a machine is refused (`target_node`): only the hub relays a shared
    /// project's flow to its machines, so a node never keeps one the hub did not take.
    pub(crate) fn names_a_shared_flow(&self, req: &CommandRequest) -> bool {
        let spelled = match req.command.as_ref() {
            Some(C::SpecialistFlowEnable(e)) => {
                e.statement.as_ref().map_or("", |s| s.project_id.as_str())
            }
            Some(C::FlowEnable(e)) => e.statement.as_ref().map_or("", |s| s.project_id.as_str()),
            Some(C::FlowStop(s)) => s.project_id.as_str(),
            _ => return false,
        };
        let project = agora_core::fold_project_id(spelled).into_owned();
        !project.is_empty()
            && (self.boards.has(&project)
                || self
                    .store
                    .setting(&format!("board.{project}"))
                    .ok()
                    .flatten()
                    .is_some())
    }

    /// ADR-0169 Amendment A (t-6269 S3d-1a): the unscoped owner's `FlowEnable` or `FlowStop` that names no machine, answered by the hub
    /// for a project its shared board writes. `None` for another command, or a project the hub's board does not write (the caller says
    /// `protocol.capability_missing` `flow.v1`, as before). The caller has checked the person is the unscoped owner (`dispatch::route`).
    pub(crate) fn shared_flow_command(
        &self,
        req: &CommandRequest,
        user: &str,
        now_ms: u64,
    ) -> Option<Result<v1::FlowInfo, Error>> {
        // ADR-0185: until the capability is advertised, a pinned enable is refused outright. Never reinterpret the differently signed
        // command as a plain enable. (The caller, `dispatch::route`, has already kept it from anyone but the unscoped owner.)
        if matches!(req.command, Some(C::SpecialistFlowEnable(_))) && !SPECIALISTS_ENABLED {
            return Some(Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::FLOW_SPECIALISTS_V1)));
        }
        let spelled = match req.command.as_ref()? {
            C::SpecialistFlowEnable(e) => {
                e.statement.as_ref().map_or("", |s| s.project_id.as_str())
            }
            C::FlowEnable(e) => e.statement.as_ref().map_or("", |s| s.project_id.as_str()),
            C::FlowStop(s) => s.project_id.as_str(),
            _ => return None,
        };
        let project = agora_core::fold_project_id(spelled).into_owned();
        if project.is_empty() {
            return None;
        }
        let mut g = self.lock();
        let stored = self
            .store
            .setting(&format!("board.{project}"))
            .ok()
            .flatten()
            .is_some();
        if !self.boards.has(&project) && !stored {
            return None;
        }
        Some(match req.command.as_ref()? {
            C::FlowEnable(enable) => {
                self.shared_flow_enable(&mut g, &project, enable, user, now_ms)
            }
            C::SpecialistFlowEnable(enable) => {
                self.shared_specialist_enable(&mut g, &project, enable, user, now_ms)
            }
            C::FlowStop(stop) => self.shared_flow_stop(&mut g, &project, stop, user, now_ms),
            _ => return None,
        })
    }

    fn shared_flow_enable(
        &self,
        g: &mut Inner,
        project: &str,
        enable: &v1::FlowEnable,
        user: &str,
        now_ms: u64,
    ) -> Result<v1::FlowInfo, Error> {
        self.install_shared_flow(
            g,
            project,
            enable.statement.as_ref(),
            enable.expected_team_version,
            None,
            user,
            now_ms,
        )
    }

    /// ADR-0185 step 03 (t-8400): the unscoped owner's pinned flow for a shared project. Not reachable from the wire until the capability
    /// is advertised ([`SPECIALISTS_ENABLED`]); the same checks as an ordinary enable, with the signature taken in the specialist domain
    /// and the pins checked against the team as it is before the install. The team, the hub's flow state and the store change together or
    /// not at all.
    pub(super) fn shared_specialist_enable(
        &self,
        g: &mut Inner,
        project: &str,
        enable: &v1::SpecialistFlowEnable,
        user: &str,
        now_ms: u64,
    ) -> Result<v1::FlowInfo, Error> {
        self.install_shared_flow(
            g,
            project,
            enable.statement.as_ref(),
            enable.expected_team_version,
            Some(enable),
            user,
            now_ms,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn install_shared_flow(
        &self,
        g: &mut Inner,
        project: &str,
        statement: Option<&v1::FlowStatement>,
        expected_team_version: u64,
        pinned: Option<&v1::SpecialistFlowEnable>,
        user: &str,
        now_ms: u64,
    ) -> Result<v1::FlowInfo, Error> {
        let s = statement.ok_or_else(|| invalid("statement"))?;
        // The statement names the project as the owner signed it: folded, as every writer keys it.
        if s.project_id != project {
            return Err(invalid("project_id"));
        }
        let (mut kept, flow, meaning) = match pinned {
            None => statement_checked(&self.store, user, expected_team_version, s, now_ms)?,
            Some(e) => statement_checked_as(
                &self.store,
                user,
                expected_team_version,
                s,
                now_ms,
                |verifies| {
                    // A pinned enable is signed in its own domain and replaces every flow in force (ADR-0169 Amendment D): a replaced
                    // hash beside it would be unsigned.
                    if !s.replaces_flow_sha256.is_empty() {
                        return Err(agora_protocol::flow::FlowShape::Invalid);
                    }
                    let message = agora_protocol::flow::specialist_message(e, now_ms)?;
                    if verifies(&message) {
                        Ok(Enables::ReplacesAll)
                    } else {
                        Err(agora_protocol::flow::FlowShape::Signature)
                    }
                },
            )?,
        };
        if let Some(e) = pinned {
            // Keep the complete verified enable, signature and pins, so a stripped statement can never run as an ordinary flow.
            let record = agora_protocol::flow::specialist_record(e);
            if record.len() > agora_protocol::flow::MAX_FLOW_BYTES + 16 * 1024 {
                return Err(flow_invalid());
            }
            kept.statement = record;
        }
        if self.superseded().is_some() {
            return Err(Error::new(ErrorCode::BoardUnavailable).with("project_id", project));
        }
        let (key, notices) = self.restore_board(g, project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        if self.boards.joining(project, now_ms) {
            return Err(Error::new(ErrorCode::TeamJoining).with("project_id", project));
        }
        // The hub's shared board has To do and Blocked: a flow runs there as `runnable` says, with Review as the project has it.
        let review_on = g.view.review_projects.contains(project);
        if agora_core::flow_run::runnable(&flow, review_on).is_err() {
            return Err(flow_invalid());
        }
        // A slot bound to one agent names a member of the team as the hub keeps it, on any machine.
        let team = self.boards.team(project);
        for binding in &s.bindings {
            if let Some(v1::flow_role_binding::To::Agent(agent)) = &binding.to {
                let identity = bound_agent(agent).ok_or_else(flow_invalid)?;
                if team.member(&identity).is_none() {
                    return Err(flow_invalid());
                }
            }
        }
        // The pins against the team as it is now, before anything changes. The hub has no process of its own to look at: a member's run
        // is live as far as the team says it is bound (`holds_specialist` requires the binding to be the pinned run).
        if let Some(e) = pinned {
            agora_mesh::specialists::pin_assignments(&team, s, &e.pins, |_, _| true)
                .map_err(|_| invalid("pins"))?;
        }
        // Every flow in force before, and what the statement does to them (ADR-0169 Amendment D, t-11088 b3b).
        let old = self.boards.flows(project);
        let change = match meaning {
            // A statement under today's domain replaces them all.
            Enables::ReplacesAll => TeamChange::FlowSet { flow: kept.clone() },
            Enables::AddsBeside | Enables::Replaces(_) => {
                self.many_flows_agreed(g, project)?;
                // The flows whose run ended (stopped or expired) leave the team in this version. One paused at its budget is not ended:
                // it resumes by itself the next hour.
                let ended: Vec<[u8; 32]> = old
                    .iter()
                    .filter(|(o, f)| {
                        Enables::Replaces(o.sha256) != meaning
                            && matches!(f.run.state, FlowState::Stopped | FlowState::Expired)
                    })
                    .map(|(o, _)| o.sha256)
                    .collect();
                // The new flow never competes for a card with a flow staying in force (the one it replaces and the ended ones go).
                let others: Vec<(String, agora_core::flow::Flow)> = old
                    .iter()
                    .filter(|(o, _)| {
                        // The same flow in force is no other: the team refuses it as a stale view of the flows.
                        Enables::Replaces(o.sha256) != meaning
                            && !ended.contains(&o.sha256)
                            && o.sha256 != kept.sha256
                    })
                    .filter_map(|(o, _)| {
                        let statement = stored_statement(&o.statement)?;
                        let flow = agora_core::flow::parse(&statement.flow).ok()?;
                        Some((statement.name, flow))
                    })
                    .collect();
                if let Some((other, step)) = agora_core::flow::overlap(
                    &flow,
                    others.iter().map(|(name, flow)| (name.as_str(), flow)),
                ) {
                    return Err(Error::new(ErrorCode::FlowOverlap)
                        .with("flow", other.as_str())
                        .with("step", step.as_str()));
                }
                match meaning {
                    Enables::Replaces(replaces) => TeamChange::FlowReplace {
                        flow: kept.clone(),
                        replaces,
                        ended,
                    },
                    _ => TeamChange::FlowAdd {
                        flow: kept.clone(),
                        ended,
                    },
                }
            }
        };
        let checkpoint = self.boards.checkpoint(project);
        let (before, after, _) = self
            .boards
            .change_team(project, |team| team.apply(expected_team_version, &change))
            .map_err(|e| match e {
                TeamError::StaleVersion { .. } | TeamError::VersionExhausted => {
                    invalid("team_version")
                }
                TeamError::FlowTooMany => Error::new(ErrorCode::FlowTooMany)
                    .with("limit", agora_core::team::MAX_FLOWS.to_string().as_str()),
                TeamError::FlowNotInForce => Error::new(ErrorCode::FlowStaleVersion),
                _ => flow_invalid(),
            })?;
        // The same flow enabled again goes on with what it did (its paused run resumes); another one starts afresh.
        let same = old
            .iter()
            .find(|(o, _)| {
                o.sha256 == kept.sha256 && pins_of(&o.statement) == pins_of(&kept.statement)
            })
            .map(|(_, f)| &f.run);
        self.boards.set_flow(
            project,
            Some(crate::board::teams::HubFlow {
                run: FlowRuntime::enabled_again(kept.sha256, same),
                by: user.to_string(),
            }),
        );
        // The runs of the flows it replaced (or that ended) are forgotten: the runner never steps a flow out of force.
        let in_force: Vec<[u8; 32]> = after.flows().iter().map(|f| f.sha256).collect();
        self.boards.retain_flows(project, &in_force);
        // So is a give one of them has on its way (agent-249's read): its claim is refused as any claim of a flow out of force is, and
        // a check one of them has out is ended by `end_unwaited_checks`, which finds no flow waiting on it.
        self.flow_gives
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(p, sha), _| p != project || in_force.contains(sha));
        // The team's new version is said as the hub's other team changes are; the flows' changes beside it: each that left, then the
        // new one.
        let mut bodies = vec![Body::TeamChanged(crate::board::teams::delta(
            project, &before, &after,
        ))];
        for (old, _) in old.iter().filter(|(o, _)| !in_force.contains(&o.sha256)) {
            bodies.push(Body::FlowChanged(flow_changed(
                project,
                old,
                FlowState::Replaced,
                user,
            )));
        }
        bodies.push(Body::FlowChanged(flow_changed(
            project,
            &kept,
            FlowState::Enabled,
            user,
        )));
        if let Err(e) = self.store_board(g, project, &key, bodies, (&[], None), now_ms) {
            self.boards.restore(project, checkpoint);
            crate::log_line!("flow: shared board {project} not stored: {e:?}");
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "board.store"));
        }
        self.carry_team_statement(g, project, None);
        Ok(flow_info(project, &kept, FlowState::Enabled))
    }

    /// The owner's Stop (ADR-0169 decision 7): `flow.not_enabled` when `flow_sha256` is not the flow kept for the project or it is not
    /// enabled; one task's run is the runner's to stop (S3d-2), so until then there is none.
    fn shared_flow_stop(
        &self,
        g: &mut Inner,
        project: &str,
        stop: &v1::FlowStop,
        user: &str,
        now_ms: u64,
    ) -> Result<v1::FlowInfo, Error> {
        // ADR-0169 Amendment D (t-11088 b3a, agent-249's read): a Stop names its flow by hash; one with no hash (an older window's) stops
        // every flow in force, which only narrows and is what that person meant. One task's run is always one flow's.
        let every = stop.flow_sha256.is_empty();
        let named = <[u8; 32]>::try_from(stop.flow_sha256.as_slice()).ok();
        if (!every && named.is_none()) || (every && !stop.task_id.is_empty()) {
            return Err(invalid("flow_sha256"));
        }
        if self.superseded().is_some() {
            return Err(Error::new(ErrorCode::BoardUnavailable).with("project_id", project));
        }
        let (key, notices) = self.restore_board(g, project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        let stopping: Vec<(KeptFlow, crate::board::teams::HubFlow)> = match named {
            Some(sha) => self.boards.flow_by(project, &sha).into_iter().collect(),
            None => self.boards.flows(project),
        }
        .into_iter()
        // A named flow is stopped while enabled, as before. Every flow (no hash) also ends one paused at its budget, which would come
        // back by itself the next hour: "stop" means it (agent-249's read).
        .filter(|(_, flow)| {
            flow.run.state == FlowState::Enabled
                || (every && flow.run.state == FlowState::BudgetSpent)
        })
        .collect();
        let Some((kept, mut flow)) = stopping.last().cloned() else {
            return Err(not_enabled());
        };
        let checkpoint = self.boards.checkpoint(project);
        if !stop.task_id.is_empty() {
            // t-6653 (ADR-0169 decision 7): one task's run ends; the flow goes on and its next take passes over the task. The machines
            // are not told: today's nodes read a relayed stop as the whole flow's (Amendment A decision 1). A check out for the task
            // is answered into a run that no longer waits for it, so its answer is dropped; a give already carried stays with its agent.
            let Some(ended) = flow.run.stop_task(&stop.task_id) else {
                return Err(not_enabled());
            };
            let step_id = stored_statement(&kept.statement)
                .and_then(|s| agora_core::flow::parse(&s.flow).ok())
                .and_then(|f| f.steps.get(ended.step).map(|s| s.id.clone()))
                .unwrap_or_default();
            let name = stored_statement(&kept.statement)
                .map(|s| s.name)
                .unwrap_or_default();
            let taken: Vec<agora_mesh::flow_drive::Taken> = std::iter::once(ended.task.clone())
                .chain(ended.review_task.clone())
                .map(|task| agora_mesh::flow_drive::Taken {
                    task,
                    step_id: step_id.clone(),
                    why: "stopped",
                    went_back: ended.went_back,
                })
                .collect();
            let bodies = flow_step_bodies(project, &name, &flow.by, &taken, now_ms);
            self.boards.set_flow(project, Some(flow));
            if let Err(e) = self.store_board(g, project, &key, bodies, (&[], None), now_ms) {
                self.boards.restore(project, checkpoint);
                crate::log_line!("flow: shared board {project} not stored: {e:?}");
                return Err(Error::new(ErrorCode::Internal).with("incident_id", "board.store"));
            }
            return Ok(flow_info(project, &kept, FlowState::Enabled));
        }
        // Its run waits where it stands; the same flow enabled again goes on with it (t-6003 Q4).
        let mut bodies = Vec::new();
        for (kept, mut flow) in stopping {
            flow.run.move_to(FlowState::Stopped);
            self.boards.set_flow(project, Some(flow));
            bodies.push(Body::FlowChanged(flow_changed(
                project,
                &kept,
                FlowState::Stopped,
                user,
            )));
        }
        if let Err(e) = self.store_board(g, project, &key, bodies, (&[], None), now_ms) {
            self.boards.restore(project, checkpoint);
            crate::log_line!("flow: shared board {project} not stored: {e:?}");
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "board.store"));
        }
        // The machines keep the flow from the owner's statement: they are told it is stopped (S3d-1b), after the team statement.
        self.carry_team_statement(g, project, None);
        Ok(flow_info(project, &kept, FlowState::Stopped))
    }

    /// t-6269 S3d-2b: one pass of the hub's runner over the shared flows that are enabled, at `now_ms`. Returns how many steps it stored.
    pub(crate) fn drive_shared_flows(&self, now_ms: u64) -> usize {
        let mut stored = 0;
        // ADR-0169 Amendment D (t-11088 b3a): each flow in force in turn, each its own steps a pass.
        for (project, sha256) in self.boards.enabled_flows() {
            for _ in 0..STEPS_PER_PASS {
                if !self.shared_flow_step(&project, &sha256, now_ms) {
                    break;
                }
                stored += 1;
            }
        }
        self.tell_flow_uses(now_ms);
        stored
    }

    /// t-6571 (t-6451's follow-up): the hub loads a shared board at its first use, and its runner walks only loaded boards, so after a
    /// restart (or a takeover) a flow enabled on a board no machine has called yet would wait for a call. The view, rebuilt from the log,
    /// keeps the hub's enabled flows: their boards are loaded here, as a call would load them, once when the runner starts (a board is
    /// never unloaded, and a flow enabled later is enabled through its loaded board). Returns how many it loaded.
    pub(crate) fn load_enabled_flow_boards(&self, now_ms: u64) -> usize {
        let mut g = self.lock();
        if self.superseded().is_some() {
            return 0;
        }
        // ADR-0169 Amendment D (t-11088 b3c): a board whose last flow ended still runs the ones beside it.
        let unloaded: Vec<String> = g
            .view
            .flows
            .iter()
            .filter(|((writer, project), change)| {
                writer.is_empty()
                    && (change.state() == v1::FlowState::Enabled
                        || g.view
                            .flows_beside
                            .get(&(String::new(), project.clone()))
                            .is_some_and(|beside| {
                                beside
                                    .iter()
                                    .any(|(c, _)| c.state() == v1::FlowState::Enabled)
                            }))
                    && !self.boards.has(project)
            })
            .map(|((_, project), _)| project.clone())
            .collect();
        let mut loaded = 0;
        for project in unloaded {
            match self.restore_board(&mut g, &project, now_ms) {
                Ok((_, notices)) => {
                    loaded += 1;
                    for notice in &notices {
                        crate::server::board_notice(self, notice);
                    }
                }
                Err(e) => crate::log_line!("flow: shared board {project} not loaded: {e:?}"),
            }
        }
        loaded
    }

    /// ADR-0176: each shared flow in force's use, as the hub's own `FlowUseChanged`, when it changed (at most every 5 s a flow, the
    /// last count always). A failed store tells it again on a later pass.
    fn tell_flow_uses(&self, now_ms: u64) {
        let uses = self.boards.flow_uses(now_ms);
        let due: Vec<v1::FlowUseChanged> = {
            let mut told = self
                .flow_gives
                .use_told
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            told.retain(|p| uses.iter().any(|(q, _, _)| q == p));
            uses.into_iter()
                .filter_map(|(project, sha256, used)| told.due(&project, sha256, used, now_ms))
                .collect()
        };
        if due.is_empty() {
            return;
        }
        let mut g = self.lock();
        if self.superseded().is_some() {
            return;
        }
        let projects: Vec<String> = due.iter().map(|c| c.project_id.clone()).collect();
        let bodies = due.into_iter().map(Body::FlowUseChanged).collect();
        if let Err(e) = self.store_hub_events(&mut g, bodies, &[], None, now_ms) {
            crate::log_line!("flow: a shared flow's use not stored: {e:?}");
            let mut told = self
                .flow_gives
                .use_told
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for project in &projects {
                told.forget(project);
            }
        }
    }

    /// One step of `project`'s flow of hash `sha256`, under the hub's lock: decided, made on the board, and stored with its history in
    /// one `store_board` (the board and the run put back on a failed store). `false` when the flow waits.
    fn shared_flow_step(&self, project: &str, sha256: &[u8; 32], now_ms: u64) -> bool {
        let mut g = self.lock();
        if self.superseded().is_some() {
            return false;
        }
        let Some((kept, before)) = self.boards.flow_by(project, sha256) else {
            return false;
        };
        if before.run.state != FlowState::Enabled {
            return false;
        }
        // ADR-0185 step 10: a pinned run whose pins went stale is paused at ANY step (a wait for the report included), not only at a
        // give or a check, by the same look ([`Self::pins_hold`]), and before a give in flight can hold the runner back: the owner
        // confirms by enabling the flow again with fresh signed pins. There is no grace for a pinned agent not running: the team drops
        // the assignment of a run that ended, so the look fails at once, and the hub's own view is as final as that.
        let pins_stale = match (
            pinned_of(&kept.statement),
            stored_statement(&kept.statement),
        ) {
            (Some(enable), Some(statement))
                if now_ms < kept.expires_at_ms
                    && before.run.run.as_ref().is_some_and(|r| r.paused.is_none()) =>
            {
                self.pins_hold(&g, project, &statement, &enable, now_ms)
                    .is_err()
            }
            _ => false,
        };
        // A give in flight, or one to try again later, while the run is still the one it gave from: nothing more until it is answered.
        {
            let mut pending = self
                .flow_gives
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let key = (project.to_string(), kept.sha256);
            match pending.get(&key) {
                // Stale pins bypass the wait, not the entry: it stays until the pause is stored (the run then differs from the one it
                // gave from, and a later pass removes it), so a failed store and recovered pins never dispatch a second give.
                Some(p) if p.before == before.run && now_ms < p.until_ms => {
                    if !pins_stale {
                        return false;
                    }
                }
                Some(_) => {
                    pending.remove(&key);
                }
                None => {}
            }
        }
        let Some(statement) = stored_statement(&kept.statement) else {
            return false;
        };
        let pinned = pinned_of(&kept.statement);
        let Ok(flow) = agora_core::flow::parse(&statement.flow) else {
            return false;
        };
        let Ok((key, notices)) = self.restore_board(&mut g, project, now_ms) else {
            return false;
        };
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        let name = statement.name.as_str();
        let checkpoint = self.boards.checkpoint(project);
        let mut log = Vec::new();
        // Before each step (as a node's driver): the device that signed the owner's statement still theirs here. Past its end the
        // runner itself expires the flow. A halt pauses the run in hand (refused); with none in hand the flow takes nothing.
        let stepped = if pins_stale {
            self.pause_pinned(project, name, &before, "its pins")
                .map(|done| crate::board::teams::Stepped::Wrote(Box::new(done)))
        } else if now_ms < kept.expires_at_ms
            && !still_vouched(&self.store, &before.by, &statement, pinned.as_ref())
        {
            let mut paused = before.clone();
            match paused.run.run.as_mut().filter(|r| r.paused.is_none()) {
                Some(run) => {
                    run.paused = Some(agora_core::flow_run::Pause::Refused);
                    log.push(format!("flow: {project} {name}: halted here (signature)"));
                    self.boards.set_flow(project, Some(paused.clone()));
                    Some(crate::board::teams::Stepped::Wrote(Box::new(
                        crate::board::teams::FlowStepped {
                            events: Vec::new(),
                            run: paused.run,
                            notices: Vec::new(),
                            taken: Vec::new(),
                            to_person: Vec::new(),
                        },
                    )))
                }
                None => None,
            }
        } else {
            let team = self.boards.team(project);
            let held_elsewhere = self.boards.held_by_other_flows(project, &kept.sha256);
            let step = StepIn {
                project,
                flow: &flow,
                statement: &statement,
                sha256: kept.sha256,
                expires_at_ms: kept.expires_at_ms,
                team: &team,
                review_on: g.view.review_projects.contains(project),
                reopen_reported: before.run.task.as_deref().is_some_and(|task| {
                    self.flow_report_is_current(&g.view, project, task, &before.run)
                }),
                reach: Reach::Anywhere,
                now_ms,
                held_elsewhere: &held_elsewhere,
            };
            self.boards.flow_step(project, &step, &before, &mut log)
        };
        for line in &log {
            crate::log_line!("{line}");
        }
        let Some(done) = stepped else {
            return false;
        };
        let mut out = None;
        let done = match done {
            // ADR-0185 step 08: a pinned give is made only to the agent the owner pinned, holding the pinned specialist revision and
            // running the pinned run now; any other state of the pins pauses the run for the owner, who confirms by enabling the flow
            // again with fresh pins. A slot the owner did not pin is given as for an ordinary flow.
            crate::board::teams::Stepped::Give(mut give) if pinned.is_some() => {
                let enable = pinned.as_ref().unwrap_or_else(|| unreachable!());
                match self.pinned_give(&g, project, &statement, enable, &mut give, now_ms) {
                    Ok(()) => {
                        self.flow_give(&g, project, &statement, &kept, &before, *give, now_ms);
                        return false;
                    }
                    Err(why) => match self.pause_pinned(project, name, &before, why) {
                        Some(done) => done,
                        None => return false,
                    },
                }
            }
            crate::board::teams::Stepped::Wrote(done) => *done,
            crate::board::teams::Stepped::Give(give) => {
                self.flow_give(&g, project, &statement, &kept, &before, *give, now_ms);
                return false;
            }
            // ADR-0185 step 09b: a pinned flow's check is made under the same pins as its give: they must hold now, and the machine
            // that runs it must have agreed `flow.specialists.v1`; otherwise the run waits for the owner.
            crate::board::teams::Stepped::Check(check) => {
                let refused = pinned.as_ref().and_then(|enable| {
                    self.pinned_check(&g, project, &statement, enable, &check, now_ms)
                        .err()
                });
                if let Some(why) = refused {
                    match self.pause_pinned(project, name, &before, why) {
                        Some(done) => done,
                        None => return false,
                    }
                } else {
                    match self.flow_check(project, name, &flow, &before, *check) {
                        Some((done, routed)) => {
                            out = routed;
                            done
                        }
                        None => return false,
                    }
                }
            }
        };
        let mut bodies = done.events;
        // The cards' own entries first, so the flow's step does not hide them (`board_history` notes a task once).
        let history = self.board_history(&g.view, project, &bodies, now_ms);
        bodies.extend(history);
        bodies.extend(flow_step_bodies(
            project,
            name,
            &before.by,
            &done.taken,
            now_ms,
        ));
        // A spent budget or the expiry is the flow's own change: recorded with no person.
        let moved = done.run.state != before.run.state;
        if moved {
            bodies.push(Body::FlowChanged(flow_changed(
                project,
                &kept,
                done.run.state,
                "",
            )));
        }
        // ADR-0169 Amendment B decision 4: a message step to the person is kept for the person whose device signed the statement in
        // force (`before.by`, checked before the step as `still_vouched`), in the step's own commit.
        let person_rows: Vec<(String, Vec<u8>)> = done
            .to_person
            .iter()
            .map(|m| {
                crate::project_notice::flow_message_row(
                    &before.by,
                    &crate::project_notice::FlowMessage {
                        writer: "",
                        project,
                        flow_sha256: &kept.sha256,
                        flow_name: name,
                        task: &m.task,
                        step: &m.step_id,
                        text: &m.text,
                        at_ms: now_ms,
                    },
                    now_ms,
                )
            })
            .collect();
        if let Err(e) = self.store_board(
            &mut g,
            project,
            &key,
            bodies,
            (person_rows.as_slice(), None),
            now_ms,
        ) {
            self.boards.restore(project, checkpoint);
            crate::log_line!("flow: shared board {project} not stored: {e:?}");
            return false;
        }
        if !person_rows.is_empty() {
            if let Err(e) = crate::project_notice::flow_messages_prune(
                self.store(),
                &before.by,
                self.notices_aged_ms(now_ms),
            ) {
                crate::log_line!("flow messages not pruned: {e:?}");
            }
            self.raise_personal_hint(&before.by);
        }
        // The machines keep the flow from the owner's statement: a flow that stopped running is told as stopped (S3d-1b).
        if moved {
            self.carry_team_statement(&g, project, None);
        }
        drop(g);
        for n in &done.notices {
            self.flow_notice(n);
        }
        if let Some(out) = out {
            self.send_check(project, name, out, now_ms);
        }
        true
    }

    /// S3d-4b: the check `check` decided for `project`'s flow `name`, to the agent the run gave its task to: the run with it recorded as
    /// sent set (stored by the caller with the steps it took), and the check to route once stored. A machine that did not agree on
    /// `flow.shared.v1` makes it wait (said once in the log); a run with no agent to aim it at pauses (refused). `None`: nothing to
    /// write now.
    fn flow_check(
        &self,
        project: &str,
        name: &str,
        flow: &agora_core::flow::Flow,
        before: &crate::board::teams::HubFlow,
        check: agora_mesh::flow_drive::Check,
    ) -> Option<(crate::board::teams::FlowStepped, Option<CheckOut>)> {
        let task = check.request.task_id.clone();
        let target = crate::projection::split_key(&check.request.agent_id)
            .filter(|(node, agent)| !node.is_empty() && crate::projection::plain_agent_id(agent))
            .map(|(node, agent)| (node.to_string(), agent.to_string()));
        let Some((node, agent)) = target else {
            crate::log_line!(
                "flow: {project} {name}: task {task}: the check has no agent to run for; the run waits for the owner"
            );
            let mut paused = before.run.clone();
            paused.run.as_mut().filter(|r| r.paused.is_none())?.paused =
                Some(agora_core::flow_run::Pause::Refused);
            return Some((self.flow_set(project, before, paused, Vec::new()), None));
        };
        if !self.runs_flow_there(&node, project, &before.run.sha256) {
            self.waits(project, name, &task, "check", "machine");
            return None;
        }
        self.flow_gives
            .said
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(project.to_string(), task.clone()));
        let limit = flow
            .check(&check.request.step_id)
            .map_or(0, |c| u64::from(c.timeout_s));
        let mut request = check.request;
        request.agent_id = agent;
        let out = CheckOut {
            node,
            request,
            run_id: check.run_id,
            wait: std::time::Duration::from_secs(limit) + CHECK_MARGIN,
        };
        Some((
            self.flow_set(project, before, check.after, check.taken),
            Some(out),
        ))
    }

    /// Sets `run` as `project`'s flow (enabled by `before`'s person), as a step that made no card change and took `taken`.
    fn flow_set(
        &self,
        project: &str,
        before: &crate::board::teams::HubFlow,
        run: FlowRuntime,
        taken: Vec<agora_mesh::flow_drive::Taken>,
    ) -> crate::board::teams::FlowStepped {
        self.boards.set_flow(
            project,
            Some(crate::board::teams::HubFlow {
                run: run.clone(),
                by: before.by.clone(),
            }),
        );
        crate::board::teams::FlowStepped {
            events: Vec::new(),
            run,
            notices: Vec::new(),
            taken,
            // A check is its own step: no message step rides with it.
            to_person: Vec::new(),
        }
    }

    /// S3d-4b: routes the check stored as sent; one that cannot leave is lost at once (the run pauses, never sent again by itself).
    fn send_check(&self, project: &str, name: &str, out: CheckOut, now_ms: u64) {
        let (task, step, agent) = (
            out.request.task_id.clone(),
            out.request.step_id.clone(),
            out.request.agent_id.clone(),
        );
        let flow_sha256 = out.request.flow_sha256.clone();
        let request = CommandRequest {
            command: Some(C::FlowCheckRun(out.request)),
            ..Default::default()
        };
        match self.router.send(&out.node, request) {
            Ok(reply) => {
                crate::log_line!(
                    "flow: {project} {name}: task {task} step {step}: check sent to {}/{agent}",
                    out.node
                );
                self.flow_gives
                    .away
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(
                        out.run_id,
                        CheckAway {
                            project: project.to_string(),
                            node: out.node.clone(),
                            flow_sha256,
                            until_ms: now_ms.saturating_add(
                                u64::try_from(out.wait.as_millis()).unwrap_or(u64::MAX),
                            ),
                        },
                    );
                self.flow_gives
                    .checks
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(CheckSend {
                        project: project.to_string(),
                        run_id: out.run_id,
                        wait: out.wait,
                        reply,
                    });
            }
            Err(e) => {
                crate::log_line!(
                    "flow: {project} {name}: task {task}: the check to {}/{agent} was not sent ({:?})",
                    out.node,
                    e.code
                );
                self.flow_check_answered(
                    project,
                    out.run_id,
                    agora_mesh::flow_drive::Checked::Lost,
                    now_ms,
                );
            }
        }
    }

    /// ADR-0191 (t-11005): the machine answered check `run_id` (whatever the answer): nothing runs there to end.
    pub(crate) fn check_came_back(&self, run_id: &[u8; 16]) {
        self.flow_gives
            .away
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(run_id);
    }

    /// ADR-0191 (t-11005): ends, on its machine, each check sent and not answered that no run waits on any more: its run paused (a pin
    /// cleared or edited, a refusal), was stopped or replaced, moved on, or counted the check lost. `FlowCheckEnd` goes only to a machine
    /// that agreed `flow.check_end.v1`; on any other the check runs to its end and its answer is dropped, as before. A machine whose link
    /// is down keeps its checks until the hub would have stopped waiting for them, so a check counted lost with its link is ended once
    /// the machine is back. Each is ended once. Called on the flow runner's tick, at `now_ms`; returns how many ends were sent.
    pub(crate) fn end_unwaited_checks(&self, now_ms: u64) -> usize {
        // Almost always empty: the hub's lock is not taken for nothing, every second (agent-249's read).
        if self
            .flow_gives
            .away
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        {
            return 0;
        }
        let unwaited: Vec<[u8; 16]> = {
            // Read under the hub's lock, as an answer is taken (`flow_check_answered`), so a step half written is never seen.
            let _g = self.lock();
            if self.superseded().is_some() {
                return 0;
            }
            let away = self
                .flow_gives
                .away
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            away.iter()
                .filter(|(run_id, a)| {
                    let sha256 = <[u8; 32]>::try_from(a.flow_sha256.as_slice()).ok();
                    !sha256.and_then(|sha| self.boards.flow_by(&a.project, &sha)).is_some_and(|(kept, flow)| {
                        flow.run.sha256 == kept.sha256
                            && agora_mesh::flow_drive::waits_on_check(&flow.run)
                            && flow.run.run.as_ref().is_some_and(|r| {
                                matches!(
                                    r.phase,
                                    agora_core::flow_run::Phase::CheckSent { run_id: out, .. } if out == **run_id
                                )
                            })
                    })
                })
                .map(|(run_id, _)| *run_id)
                .collect()
        };
        let mut sent = 0;
        for run_id in unwaited {
            let capable = {
                let mut away = self
                    .flow_gives
                    .away
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let Some(a) = away.get(&run_id) else {
                    continue;
                };
                let capable = self
                    .router
                    .has_capability(&a.node, agora_protocol::handshake::FLOW_CHECK_END_V1);
                if !capable && !self.router.is_connected(&a.node) && now_ms < a.until_ms {
                    continue;
                }
                away.remove(&run_id).filter(|_| capable)
            };
            let Some(gone) = capable else {
                continue;
            };
            let request = CommandRequest {
                command: Some(C::FlowCheckEnd(v1::FlowCheckEnd {
                    project_id: gone.project.clone(),
                    flow_sha256: gone.flow_sha256,
                    run_id: run_id.to_vec(),
                })),
                ..Default::default()
            };
            // Its answer is not waited for: an end only narrows, and no run waits on that check.
            match self.router.send(&gone.node, request) {
                Ok(_) => {
                    crate::log_line!(
                        "flow: {}: a check no run waits on was ended on {}",
                        gone.project,
                        gone.node
                    );
                    sent += 1;
                }
                Err(e) => crate::log_line!(
                    "flow: {}: a check no run waits on could not be ended on {} ({:?})",
                    gone.project,
                    gone.node,
                    e.code
                ),
            }
        }
        sent
    }

    /// S3d-4b: the checks routed since the last call, for their answers to be awaited outside the hub's lock.
    pub(crate) fn take_check_sends(&self) -> Vec<CheckSend> {
        std::mem::take(
            &mut *self
                .flow_gives
                .checks
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    /// S3d-4b: the answer to check `run_id` of `project`'s flow, at `now_ms`: taken by the run only while it waits on that check
    /// ([`agora_mesh::flow_drive::check_answered`]), and stored with the check's `FLOW_STEP` history; otherwise dropped.
    pub(crate) fn flow_check_answered(
        &self,
        project: &str,
        run_id: [u8; 16],
        answer: agora_mesh::flow_drive::Checked,
        now_ms: u64,
    ) {
        let mut g = self.lock();
        if self.superseded().is_some() {
            return;
        }
        // ADR-0169 Amendment D (t-11088 b3a): the flow whose run waits on this very check (with none, the one enabled last finds nothing
        // waiting and drops the answer, as before).
        let waiting = self.boards.flows(project).into_iter().find(|(_, f)| {
            f.run.run.as_ref().is_some_and(|r| {
                matches!(r.phase, agora_core::flow_run::Phase::CheckSent { run_id: out, .. } if out == run_id)
            })
        });
        let Some((kept, before)) = waiting.or_else(|| self.boards.flow(project)) else {
            return;
        };
        let Some(statement) = stored_statement(&kept.statement) else {
            return;
        };
        let Ok(flow) = agora_core::flow::parse(&statement.flow) else {
            return;
        };
        // ADR-0185 step 10: the answer of a pinned run whose pins went stale is taken as a refusal, so the run waiting on that very check
        // is paused (refused) in this transaction and cannot be left waiting for a result that was thrown away; another run's answer
        // finds nothing waiting and is dropped as ever.
        let stale = pinned_of(&kept.statement).is_some_and(|enable| {
            now_ms < kept.expires_at_ms
                && before.run.run.as_ref().is_some_and(|r| r.paused.is_none())
                && self
                    .pins_hold(&g, project, &statement, &enable, now_ms)
                    .is_err()
        });
        let answer = if stale {
            agora_mesh::flow_drive::Checked::Refused(None)
        } else {
            answer
        };
        let what = match &answer {
            agora_mesh::flow_drive::Checked::Ran { outcome: true, .. } => "passed",
            agora_mesh::flow_drive::Checked::Ran { .. } => "failed",
            agora_mesh::flow_drive::Checked::Refused(_) => "refused there",
            agora_mesh::flow_drive::Checked::Lost => "lost",
        };
        let mut run = before.run.clone();
        let Some(taken) = agora_mesh::flow_drive::check_answered(
            &mut run,
            &flow,
            &statement,
            kept.expires_at_ms,
            run_id,
            answer,
        ) else {
            crate::log_line!("flow: {project}: a check's answer no run waits on, dropped");
            return;
        };
        let Ok((key, notices)) = self.restore_board(&mut g, project, now_ms) else {
            return;
        };
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        let name = statement.name.as_str();
        crate::log_line!("flow: {project} {name}: check {what}");
        let checkpoint = self.boards.checkpoint(project);
        let done = self.flow_set(project, &before, run, taken);
        let bodies = flow_step_bodies(project, name, &before.by, &done.taken, now_ms);
        if let Err(e) = self.store_board(&mut g, project, &key, bodies, (&[], None), now_ms) {
            self.boards.restore(project, checkpoint);
            crate::log_line!("flow: shared board {project} not stored: {e:?}");
        }
    }

    /// A flow's message to an agent of its team, as the hub's other notices go: on its machine's link, from `flow`, best effort (a
    /// machine that is gone does not get it).
    fn flow_notice(&self, n: &Notice) -> bool {
        let post = CommandRequest {
            command: Some(C::MeshPost(v1::MeshPost {
                to: n.to.as_str().to_string(),
                body: format!("[flow {}] {}", n.flow, n.text),
                origin: crate::ca::RESERVED_HUB_ID.to_string(),
                from_agent: "flow".to_string(),
                ..Default::default()
            })),
            ..Default::default()
        };
        match self.router().send(n.node.as_str(), post) {
            Ok(_) => true,
            Err(e) => {
                crate::log_line!(
                    "flow: notice to {} not sent ({:?})",
                    n.node.as_str(),
                    e.code
                );
                false
            }
        }
    }

    /// S3d-3b-2: tells `project`'s leader that `task`'s give waits on plan limits, once for the task (t-6571): an agent that stops and
    /// starts again, so the give waits for an agent in between, does not tell it twice, and a later task that waits is told too. It is
    /// used up only when a post went; with none, it is tried again [`SPENT_RETRY_MS`] later. Its look and its mark take `spent_told`
    /// apart: only [`flow_give`](Self::flow_give) calls it, under the hub's lock, so no other call runs between them.
    fn tell_spent(&self, project: &str, statement: &v1::FlowStatement, task: &str, now_ms: u64) {
        let key = (project.to_string(), task.to_string());
        let told = |told: &HashMap<(String, String), u64>| {
            told.get(&key).is_some_and(|again| now_ms < *again)
        };
        if told(
            &self
                .flow_gives
                .spent_told
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        ) {
            return;
        }
        let team = self.boards.team(project);
        let mut went = false;
        for leader in agora_mesh::flow_drive::recipients(
            &team,
            statement,
            &agora_core::flow::MessageTo::Leader,
            Reach::Anywhere,
        ) {
            went |= self.flow_notice(&Notice {
                to: leader.agent,
                node: leader.node,
                flow: statement.name.clone(),
                text: agora_mesh::flow_drive::spent_notice(task),
            });
        }
        let again = if went {
            u64::MAX
        } else {
            now_ms.saturating_add(SPENT_RETRY_MS)
        };
        self.flow_gives
            .spent_told
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, again);
    }

    /// Says once in the log why `project`'s give waits (`why`), until it waits for another reason; `true` when it said it now.
    fn give_waits(&self, project: &str, name: &str, task: &str, why: &'static str) -> bool {
        self.waits(project, name, task, "give", why)
    }

    /// Says once in the log why `project`'s `what` (give, check) waits (`why`), until it waits for another reason; `true` when it said
    /// it now.
    fn waits(
        &self,
        project: &str,
        name: &str,
        task: &str,
        what: &'static str,
        why: &'static str,
    ) -> bool {
        let mut said = self
            .flow_gives
            .said
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let new = said.insert((project.to_string(), task.to_string()), why) != Some(why);
        if new {
            crate::log_line!("flow: {project} {name}: task {task}: the {what} waits ({why})");
        }
        new
    }

    /// S3d-3b-2 (ADR-0169 Amendment A, decision 7's plan limits): whether `agent` (of `node`) runs on a route whose plan limit is
    /// spent, as the project's plan-limit view decides it: the project shares its plan limits, the machine shares its readings, and the
    /// route's deciding reading is exhausted, or fresh and critical. Nothing known is not spent.
    fn route_spent(
        &self,
        g: &Inner,
        project: &str,
        node: &str,
        agent: &crate::projection::AgentView,
        now_ms: u64,
    ) -> bool {
        use crate::quota_view::State;
        let Ok(settings) = crate::project_quota::settings(self.store(), project) else {
            return false;
        };
        // The rows hold nothing of a project that does not share its plan limits, nor of a machine whose key is off.
        let share = |n: &str| self.quota_share_of(n);
        let words = |n: &str| self.quota_words_of(n);
        let rows =
            crate::quota_view::project_rows(&g.view, project, &settings, &words, &share, now_ms);
        let route = words(node)
            .group_of(&agent.kind, &agent.account_id)
            .map_or_else(|| format!("{node}/{}", agent.kind), str::to_string);
        crate::quota_view::combine(&rows.rows)
            .into_iter()
            .find(|s| s.route == route && s.kind == agent.kind)
            .is_some_and(|s| match s.from.state {
                State::Exhausted => true,
                State::Fresh => matches!(s.from.level.as_str(), "critical" | "exhausted"),
                _ => false,
            })
    }

    /// ADR-0185 step 08: pauses the run in hand, refused, for the owner (`what` is said in the log); `None` when none is in hand or it
    /// waits already.
    fn pause_pinned(
        &self,
        project: &str,
        name: &str,
        before: &crate::board::teams::HubFlow,
        what: &str,
    ) -> Option<crate::board::teams::FlowStepped> {
        let mut paused = before.run.clone();
        paused.run.as_mut().filter(|r| r.paused.is_none())?.paused =
            Some(agora_core::flow_run::Pause::Refused);
        crate::log_line!("flow: {project} {name}: a pinned flow waits at {what} for the owner");
        Some(self.flow_set(project, before, paused, Vec::new()))
    }

    /// ADR-0185 steps 08 and 09b: whether the owner's pins still hold, for a give and a check alike: the statement has not expired, the
    /// record in force is exactly this enable and every pinned member holds exactly that specialist revision for that run now
    /// (`check_pins`), and each pinned run runs in the hub's view (first run and run id).
    fn pins_hold(
        &self,
        g: &Inner,
        project: &str,
        statement: &v1::FlowStatement,
        enable: &v1::SpecialistFlowEnable,
        now_ms: u64,
    ) -> Result<(), &'static str> {
        if statement.expires_at_ms <= now_ms {
            return Err("an expired step");
        }
        let team = self.boards.team(project);
        let live = |id: &AgentIdentity, run: RunId| {
            g.view
                .agents
                .get(&crate::projection::qualified(
                    id.node.as_str(),
                    id.agent.as_str(),
                ))
                .is_some_and(|a| {
                    a.running
                        && !a.forgotten
                        && a.node_id == id.node.as_str()
                        && agora_core::same_project(&a.project_id, project)
                        && a.first_run == Some(*id.first_run.as_bytes())
                        && a.run_id == Some(*run.as_bytes())
                })
        };
        agora_mesh::specialists::check_pins(&team, enable, live)
            .map_err(|_| "a step with stale pins")
    }

    /// Whether machine `node` can take a give or run a check of `project`'s flow of hash `sha256`: it agreed `flow.shared.v1`, and,
    /// for any flow but the one enabled last, `flow.many.v1` (ADR-0169 Amendment D, t-11088 b3b, agent-249's read). An older machine
    /// knows only the flow enabled last, as the relay gives it, so another flow's give or check would fail there: it waits for a
    /// machine that knows the flow instead.
    fn runs_flow_there(&self, node: &str, project: &str, sha256: &[u8; 32]) -> bool {
        self.router
            .has_capability(node, agora_protocol::handshake::FLOW_SHARED_V1)
            && (self
                .boards
                .flow(project)
                .is_some_and(|(last, _)| &last.sha256 == sha256)
                || self
                    .router
                    .has_capability(node, agora_protocol::handshake::FLOW_MANY_V1))
    }

    /// The flows of `project` with a give on its way (tests only).
    #[cfg(test)]
    pub(crate) fn gives_on_the_way(&self, project: &str) -> Vec<[u8; 32]> {
        self.flow_gives
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .filter(|(p, _)| p == project)
            .map(|(_, sha)| *sha)
            .collect()
    }

    /// ADR-0169 Amendment D (t-11088 b3b, agent-249's read): a flow added beside the others or put in the place of one is run only
    /// where every machine online that runs one of `project`'s agents agreed `flow.many.v1`, and at least one does: an older machine
    /// would never give for it, and a board with none online would gain a flow no window shows. A machine offline cannot be known; its
    /// give or check for such a flow fails stale, which only narrows. Refused with `protocol.capability_missing` otherwise.
    fn many_flows_agreed(&self, g: &Inner, project: &str) -> Result<(), Error> {
        let machines: std::collections::BTreeSet<&str> = g
            .view
            .agents
            .values()
            .filter(|a| {
                a.running && !a.forgotten && agora_core::same_project(&a.project_id, project)
            })
            .map(|a| a.node_id.as_str())
            .filter(|node| self.router.is_connected(node))
            .collect();
        let agreed = !machines.is_empty()
            && machines.iter().all(|node| {
                self.router
                    .has_capability(node, agora_protocol::handshake::FLOW_MANY_V1)
            });
        if agreed {
            Ok(())
        } else {
            Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::FLOW_MANY_V1))
        }
    }

    /// ADR-0185 step 09b: the check of a pinned flow: the pins hold ([`Self::pins_hold`]) and the machine that runs it agreed
    /// `flow.specialists.v1`. `Err` names what stopped it, for the log.
    fn pinned_check(
        &self,
        g: &Inner,
        project: &str,
        statement: &v1::FlowStatement,
        enable: &v1::SpecialistFlowEnable,
        check: &agora_mesh::flow_drive::Check,
        now_ms: u64,
    ) -> Result<(), &'static str> {
        self.pins_hold(g, project, statement, enable, now_ms)?;
        let node = crate::projection::split_key(&check.request.agent_id)
            .map(|(node, _)| node.to_string())
            .filter(|n| !n.is_empty())
            .ok_or("a check with no machine")?;
        if !self
            .router
            .has_capability(&node, agora_protocol::handshake::FLOW_SPECIALISTS_V1)
        {
            return Err("a check on a machine without flow.specialists.v1");
        }
        Ok(())
    }

    /// ADR-0185 step 08, in this order, under the hub's lock, the first failure winning: the pins of the signed enable against the team
    /// as it is now (the record in force is exactly this enable, each pinned member holds exactly that specialist revision for that
    /// run: `check_pins`), each pinned run running now in the hub's view (its run id, not only its first run), and the pinned agent's
    /// machine agreed on `flow.specialists.v1`; then the give's candidates for a pinned slot are that agent alone (never another member
    /// by role). `Err` names what stopped it, for the log.
    fn pinned_give(
        &self,
        g: &Inner,
        project: &str,
        statement: &v1::FlowStatement,
        enable: &v1::SpecialistFlowEnable,
        give: &mut agora_mesh::flow_drive::Give,
        now_ms: u64,
    ) -> Result<(), &'static str> {
        self.pins_hold(g, project, statement, enable, now_ms)?;
        let Some(pin) = enable.pins.iter().find(|p| p.slot == give.slot) else {
            return Ok(());
        };
        let pinned = statement
            .bindings
            .iter()
            .find(|b| b.slot == pin.slot)
            .and_then(|b| match &b.to {
                Some(v1::flow_role_binding::To::Agent(a)) => bound_agent(a),
                _ => None,
            })
            .ok_or("a give to an unbound slot")?;
        if !self.router.has_capability(
            pinned.node.as_str(),
            agora_protocol::handshake::FLOW_SPECIALISTS_V1,
        ) {
            return Err("a give to a machine without flow.specialists.v1");
        }
        give.candidates.retain(|c| *c == pinned);
        if give.candidates.is_empty() {
            return Err("a give with the pinned agent out of reach");
        }
        Ok(())
    }

    /// S3d-3b: the give the step decided, under the hub's lock: to the first agent bound to its slot that runs now, under that very
    /// identity, on a machine that agreed on `flow.shared.v1`. Its reference is bound to the run as stored (`before`) and the run with the
    /// give in it; the routed dispatch's answer is waited for by the serving loop.
    #[allow(clippy::too_many_arguments)] // the step's parts, as the runner read them under the lock
    fn flow_give(
        &self,
        g: &Inner,
        project: &str,
        statement: &v1::FlowStatement,
        kept: &KeptFlow,
        before: &crate::board::teams::HubFlow,
        give: agora_mesh::flow_drive::Give,
        now_ms: u64,
    ) {
        let name = statement.name.as_str();
        let reachable: Vec<(&AgentIdentity, &crate::projection::AgentView)> = give
            .candidates
            .iter()
            .filter(|i| self.runs_flow_there(i.node.as_str(), project, &kept.sha256))
            .filter_map(|i| {
                let a = g.view.agents.get(&crate::projection::qualified(
                    i.node.as_str(),
                    i.agent.as_str(),
                ))?;
                (a.running
                    && !a.forgotten
                    && a.node_id == i.node.as_str()
                    && agora_core::same_project(&a.project_id, project)
                    && a.first_run == Some(*i.first_run.as_bytes()))
                .then_some((i, a))
            })
            .collect();
        // S3d-3b-2: an agent whose route's plan limit is spent is not given the task; with none other, the leader is told once.
        let target = reachable
            .iter()
            .find(|(i, a)| !self.route_spent(g, project, i.node.as_str(), a, now_ms))
            .map(|(i, _)| *i);
        let Some(target) = target else {
            if reachable.is_empty() {
                self.give_waits(project, name, &give.task, "agent");
            } else {
                self.give_waits(project, name, &give.task, "plan_limit");
                self.tell_spent(project, statement, &give.task, now_ms);
            }
            return;
        };
        let (node, agent) = (target.node.as_str(), target.agent.as_str());
        let mut after = give.after.clone();
        after.given_agent = Some(crate::projection::qualified(node, agent));
        let bound = crate::dispatch_ref::FlowBound {
            sha256: kept.sha256,
            before: before.run.clone(),
            after,
            taken: give.taken.clone(),
            reopen: give.reopen,
            note: give.note,
        };
        let Some(reference) = self.dispatch_refs.issue_flow(
            &before.by,
            project,
            &give.task,
            node,
            agent,
            bound,
            std::time::Instant::now(),
        ) else {
            self.give_waits(project, name, &give.task, "reference");
            return;
        };
        let request = CommandRequest {
            target_node: node.to_string(),
            command: Some(C::TaskDispatch(v1::TaskDispatch {
                project_id: project.to_string(),
                task_id: give.task.clone(),
                agent_id: agent.to_string(),
                by_user: format!("flow:{name}"),
                dispatch_ref: reference.clone(),
                flow_give: Some(v1::FlowGive {
                    flow_sha256: kept.sha256.to_vec(),
                    slot: give.slot.clone(),
                    team_version: self.boards.team(project).version(),
                }),
                ..Default::default()
            })),
            ..Default::default()
        };
        let reply = match self.router.send(node, request) {
            Ok(reply) => reply,
            Err(e) => {
                self.dispatch_answered(&reference, false);
                crate::log_line!(
                    "flow: {project} {name}: task {}: the give to {node}/{agent} was not sent ({:?})",
                    give.task,
                    e.code
                );
                self.flow_gives
                    .pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(
                        (project.to_string(), kept.sha256),
                        PendingGive {
                            before: before.run.clone(),
                            reference: None,
                            until_ms: now_ms + GIVE_RETRY_MS,
                        },
                    );
                return;
            }
        };
        let task_key = (project.to_string(), give.task.clone());
        self.flow_gives
            .said
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&task_key);
        self.flow_gives
            .spent_told
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&task_key);
        crate::log_line!(
            "flow: {project} {name}: task {}: given to {node}/{agent}, waiting for its claim",
            give.task
        );
        self.flow_gives
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                (project.to_string(), kept.sha256),
                PendingGive {
                    before: before.run.clone(),
                    reference: Some(reference.clone()),
                    until_ms: now_ms
                        + u64::try_from(crate::dispatch_ref::DispatchRefs::FLOW_FOR.as_millis())
                            .unwrap_or(u64::MAX),
                },
            );
        self.flow_gives
            .sends
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(FlowSend {
                project: project.to_string(),
                reference,
                before: before.run.clone(),
                reply,
            });
    }

    /// The routed gives the serving loop waits on, taken once.
    pub(crate) fn take_flow_sends(&self) -> Vec<FlowSend> {
        std::mem::take(
            &mut *self
                .flow_gives
                .sends
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    /// S3d-3b: the machine answered the give that carried `reference`, made from the run `before` of `project`'s flow, at `now_ms`. The
    /// reference is spent (its claim's provenance verified only on a done answer). A refusal pauses that run, refused, once, while it is
    /// still the run stored; a give that may go later is tried again after [`GIVE_RETRY_MS`].
    pub(crate) fn flow_give_answered(
        &self,
        project: &str,
        reference: &[u8],
        before: &FlowRuntime,
        answer: GiveAnswer,
        now_ms: u64,
    ) {
        self.dispatch_answered(reference, answer == GiveAnswer::Done);
        let mut g = self.lock();
        {
            let mut pending = self
                .flow_gives
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let key = (project.to_string(), before.sha256);
            if pending
                .get(&key)
                .is_some_and(|p| p.reference.as_deref() == Some(reference))
            {
                pending.remove(&key);
                if answer == GiveAnswer::Wait {
                    pending.insert(
                        key,
                        PendingGive {
                            before: before.clone(),
                            reference: None,
                            until_ms: now_ms + GIVE_RETRY_MS,
                        },
                    );
                }
            }
        }
        let GiveAnswer::Refused(code, why) = answer.clone() else {
            return;
        };
        if self.superseded().is_some() {
            return;
        }
        let Some((_, mut flow)) = self.boards.flow_by(project, &before.sha256) else {
            return;
        };
        if flow.run != *before {
            return;
        }
        let Some(run) = flow.run.run.as_mut().filter(|r| r.paused.is_none()) else {
            return;
        };
        run.paused = Some(agora_core::flow_run::Pause::Refused);
        let Ok((key, notices)) = self.restore_board(&mut g, project, now_ms) else {
            return;
        };
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        let checkpoint = self.boards.checkpoint(project);
        crate::log_line!(
            "flow: {project}: the give was refused there ({code:?}{}); the run waits for the owner",
            if why.is_empty() {
                String::new()
            } else {
                format!(", policy {why}")
            }
        );
        self.boards.set_flow(project, Some(flow));
        if let Err(e) = self.store_board(&mut g, project, &key, Vec::new(), (&[], None), now_ms) {
            self.boards.restore(project, checkpoint);
            crate::log_line!("flow: shared board {project} not stored: {e:?}");
        }
    }

    /// t-6269 S3b-3: whether `project`'s shared flow is about to give card `task`: enabled, its run unpaused and standing at a `give` step
    /// not made yet, with that card (or its review task) in hand. Such a card is claimed only with the give's reference.
    pub(super) fn flow_gives_next(&self, project: &str, task: &str) -> bool {
        // ADR-0169 Amendment D: any flow in force (a card is in one run only).
        self.boards
            .flows(project)
            .iter()
            .any(|(kept, flow)| Self::gives_next(kept, flow, task))
    }

    fn gives_next(kept: &KeptFlow, flow: &crate::board::teams::HubFlow, task: &str) -> bool {
        let rt = &flow.run;
        let Some(run) = rt
            .run
            .as_ref()
            .filter(|r| r.paused.is_none() && matches!(r.phase, agora_core::flow_run::Phase::At))
        else {
            return false;
        };
        if rt.state != FlowState::Enabled
            || (rt.task.as_deref() != Some(task) && rt.review_task.as_deref() != Some(task))
        {
            return false;
        }
        stored_statement(&kept.statement)
            .and_then(|s| agora_core::flow::parse(&s.flow).ok())
            .is_some_and(|f| {
                matches!(
                    f.steps.get(run.step).map(|s| &s.kind),
                    Some(agora_core::flow::Kind::Give { .. })
                )
            })
    }

    /// Reopen only a report that came from the task assignment recorded by this flow run.
    pub(super) fn flow_report_is_current(
        &self,
        view: &crate::projection::View,
        project: &str,
        task: &str,
        flow: &FlowRuntime,
    ) -> bool {
        !view.review_projects.contains(project)
            && flow
                .run
                .as_ref()
                .and_then(|run| run.task_claim_revision)
                .is_some_and(|revision| {
                    view.tasks
                        .get(&format!("{project}/{task}"))
                        .is_some_and(|row| row.done && row.assignment_revision == Some(revision))
                })
    }

    /// S3d-3b: whether a claim carrying a flow's give reference bound to `bound` may go on, under the hub's lock: the flow it gave under
    /// is still the one enabled on `project`, and its run is still the one it gave from (stopped, replaced or moved on: the claim is
    /// refused, `flow.not_enabled`, and nothing moves).
    ///
    /// ADR-0185 step 10: a pinned flow's give is claimed only while its pins hold now, as at the give: an assignment cleared while
    /// the give was in flight refuses the claim.
    pub(super) fn flow_claim_holds(
        &self,
        g: &Inner,
        project: &str,
        bound: &crate::dispatch_ref::FlowBound,
        now_ms: u64,
    ) -> bool {
        self.boards
            .flow_by(project, &bound.sha256)
            .is_some_and(|(kept, flow)| {
                kept.sha256 == bound.sha256
                    && flow.run.state == FlowState::Enabled
                    && flow.run == bound.before
                    && pinned_of(&kept.statement).is_none_or(|enable| {
                        stored_statement(&kept.statement).is_some_and(|statement| {
                            self.pins_hold(g, project, &statement, &enable, now_ms)
                                .is_ok()
                        })
                    })
            })
    }

    /// S3d-3b: the claim of a flow's give is made (at `claim_revision`, when the board numbered it): the run with the give in it is set,
    /// and the history of the steps it took is `project`'s to store with the claim (`by`: who enabled it).
    pub(super) fn flow_claimed(
        &self,
        project: &str,
        bound: &crate::dispatch_ref::FlowBound,
        claim_revision: Option<u64>,
        now_ms: u64,
    ) -> Vec<Body> {
        let Some((kept, flow)) = self.boards.flow_by(project, &bound.sha256) else {
            return Vec::new();
        };
        let name = stored_statement(&kept.statement)
            .map(|s| s.name)
            .unwrap_or_default();
        let mut run = bound.after.clone();
        if let (Some(run), Some(revision)) = (run.run.as_mut(), claim_revision) {
            run.record_claim_revision(revision);
        }
        self.boards.set_flow(
            project,
            Some(crate::board::teams::HubFlow {
                run,
                by: flow.by.clone(),
            }),
        );
        flow_step_bodies(project, &name, &flow.by, &bound.taken, now_ms)
    }
}
