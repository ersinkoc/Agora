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
use agora_mesh::flow_drive::{CheckRefusal, FlowRuntime, Notice, Reach, StepIn};
use agora_mesh::flow_runs::FlowRuns;
use agora_mesh::flow_word::StepWord;
use agora_protocol::flow::Enables;
use agora_protocol::v1::{self, command_request::Command as C, CommandRequest, FlowState};
use agora_protocol::{Error, ErrorCode};

use super::*;
use crate::board::teams::HubRuns;
use std::collections::HashMap;
use std::sync::Arc;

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

/// How long the runner waits before it gives again after a machine could not take a give yet; each time the same agent is put off it is
/// twice as long, up to [`GIVE_RETRY_MAX_MS`] (t-15684).
const GIVE_RETRY_MS: u64 = 5_000;
const GIVE_RETRY_MAX_MS: u64 = 60_000;

/// t-15712: how long the runner waits before it sends a check again that its machine could not begin.
const CHECK_AGAIN_MS: u64 = 30_000;

/// t-15684: how long the runner waits before it loads a board of an enabled flow again that could not be loaded.
const LOAD_RETRY_MS: u64 = 30_000;

/// t-15779: how long a machine's link has been up here before what this hub knows of its agents says that one ended: a machine that links
/// again (after a hub's start, a takeover or its own) first sends what the hub missed, and no word marks the end of that.
const LINK_SETTLED_MS: u64 = 30_000;

/// t-6571: how long after a leader's notice of a give waiting on plan limits that no post took it is tried again.
const SPENT_RETRY_MS: u64 = 60_000;

/// A give the runner sent: the run it gave from, its reference (`None`: none in flight, a retry waits) and until when it waits.
pub(crate) struct PendingGive {
    before: FlowRuntime,
    reference: Option<Vec<u8>>,
    at_ms: u64,
    until_ms: u64,
}

impl PendingGive {
    /// Whether the runner still waits on it at `now_ms`. A retry noted later than `now_ms` (the clock was set back) is due: it is
    /// never held for as long as the clock went back. A give in flight is settled by its answer, or by none in time.
    fn holds(&self, now_ms: u64) -> bool {
        now_ms < self.until_ms && (self.reference.is_some() || now_ms >= self.at_ms)
    }
}

/// t-15684: the agents (`<node>/<agent>`) a run's give was put to while the run stands at that give. A machine that refuses it, or
/// cannot take it yet, does not keep it from another agent of the slot. In memory: after a restart each is asked afresh.
struct Asked {
    before: FlowRuntime,
    /// The team version the owner's statement made: started again, the flow asks each one afresh.
    enabled: u64,
    /// The note the give carries.
    note: Option<agora_core::flow_run::Note>,
    /// The run with that give in it, as it is stored with the claim ([`agora_mesh::flow_drive::Give::after`]).
    after: Option<agora_core::flow_run::RunState>,
    /// The agents of the slot that ran when the give was last sent, and the one it went to.
    candidates: Vec<String>,
    /// Those of them whose plan limit was not spent then: only they are asked.
    askable: Vec<String>,
    last: String,
    refused: std::collections::BTreeSet<String>,
    /// How often each one's machine could not take it yet: the least often goes first.
    put_off: std::collections::BTreeMap<String, u32>,
    /// t-15962: those of the askable ones in a turn, or waiting for the person, when the give was last sent.
    in_a_turn: std::collections::BTreeSet<String>,
}

/// t-16122: a give that went out ([`Hub::gave_from`]).
struct Gave {
    /// The run it was made from, with what the flow used since.
    before: FlowRuntime,
    /// That run with the give in it.
    after: agora_core::flow_run::RunState,
    note: Option<agora_core::flow_run::Note>,
}

impl Asked {
    fn new(before: &FlowRuntime, enabled: u64) -> Self {
        Self {
            enabled,
            before: before.clone(),
            note: None,
            after: None,
            candidates: Vec::new(),
            askable: Vec::new(),
            last: String::new(),
            refused: std::collections::BTreeSet::new(),
            put_off: std::collections::BTreeMap::new(),
            in_a_turn: std::collections::BTreeSet::new(),
        }
    }

    /// Whom of the slot the give goes to first, the lowest: the one put off least often. t-15962: one in a turn stands as if it had been
    /// put off once more, and after a free one that stands equal: the card would wait behind that turn, so a free one whose machine was
    /// not ready for a moment is asked once more before it.
    fn rank(&self, agent: &str) -> (u32, bool) {
        let busy = self.in_a_turn.contains(agent);
        let put_off = self.put_off.get(agent).copied().unwrap_or(0);
        (put_off.saturating_add(u32::from(busy)), busy)
    }

    /// The machine asked last could not take the give yet. How long the runner waits before it asks again: not at all when another agent
    /// of the slot was asked less often.
    fn note_put_off(&mut self) -> u64 {
        let times = self.put_off.entry(self.last.clone()).or_default();
        *times = times.saturating_add(1);
        let times = *times;
        let last = self.rank(&self.last).0;
        let other = |c: &String| !self.refused.contains(c) && self.rank(c).0 < last;
        if self.askable.iter().any(other) {
            return 0;
        }
        GIVE_RETRY_MS
            .saturating_mul(1 << (times - 1).min(8))
            .min(GIVE_RETRY_MAX_MS)
    }

    /// The machine asked last refused the give. `true` when another agent of the slot has not: it is asked at once.
    fn note_refused(&mut self) -> bool {
        self.refused.insert(self.last.clone());
        self.candidates.iter().any(|c| !self.refused.contains(c))
    }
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
        // t-15677: it began there and has no outcome (its agent let the task go): lost, as with a link that went away.
        Some(command_response::Result::Err(e))
            if e.code == ErrorCode::FlowCheckRefused.as_str()
                && matches!(
                    e.params.get("reason").and_then(|p| p.value.as_ref()),
                    Some(v1::param_value::Value::Str(s)) if s == "lost"
                ) =>
        {
            Checked::Lost
        }
        // Only the words a card can say are taken from the machine's answer, never its text.
        // t-15712: the agent, or everything there, is being paused (ADR-0210).
        Some(command_response::Result::Err(e))
            if e.code == agora_protocol::ErrorCode::AgentPausing.as_str() =>
        {
            Checked::NotNow
        }
        // t-15829: the machine still keeps the statement before this one, or none; the flow is on its way to it.
        Some(command_response::Result::Err(e))
            if e.code == ErrorCode::FlowStaleVersion.as_str()
                || e.code == ErrorCode::FlowNotEnabled.as_str() =>
        {
            Checked::NotTaken
        }
        Some(command_response::Result::Err(e))
            if e.code == ErrorCode::FlowCheckTimeout.as_str() =>
        {
            Checked::Refused(Some(CheckRefusal::Timeout))
        }
        Some(command_response::Result::Err(e)) => Checked::refused(
            (e.code == agora_protocol::ErrorCode::FlowCheckRefused.as_str())
                .then(|| match e.params.get("reason")?.value.as_ref()? {
                    v1::param_value::Value::Str(s) => Some(s.as_str()),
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
    /// t-18337: put off, as the machine got no answer to its claim: it typed nothing, though the claim may be stored here.
    Unclaimed,
    /// Refused for good there: the run waits for the owner. The text is the machine's own reason (the `policy` parameter of its
    /// refusal: `off`, or `skip_permissions` for an agent that acts without asking when the flow was not enabled for those), empty
    /// when it gave none.
    Refused(ErrorCode, String),
}

impl GiveAnswer {
    /// Whether the give is made again later, by this agent or another.
    pub(crate) fn may_go_later(&self) -> bool {
        matches!(self, Self::Wait | Self::Unclaimed)
    }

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
                    // t-15684: that agent cannot take it now (its queue full, about to be paused, just gone); another one may.
                    | ErrorCode::AgentQueueFull
                    | ErrorCode::AgentPausing
                    | ErrorCode::MeshRecipientUnknown
                    | ErrorCode::MeshRateLimited
                    | ErrorCode::NodeOffline
                    | ErrorCode::BoardNotSaved
                    | ErrorCode::Internal => Self::Wait,
                    ErrorCode::BoardUnavailable => Self::Unclaimed,
                    code => {
                        let why = match info.params.get("policy").and_then(|p| p.value.as_ref()) {
                            Some(v1::param_value::Value::Str(text)) => text.clone(),
                            _ => String::new(),
                        };
                        Self::Refused(code, why)
                    }
                }
            }
            // Never `Unclaimed`: the prompt may have gone out.
            None => Self::Wait,
        }
    }
}

fn digest_of(reference: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(reference).into()
}

/// A kept flow, read: its record as it was, its statement and its steps.
struct ReadFlow {
    record: Vec<u8>,
    statement: v1::FlowStatement,
    flow: agora_core::flow::Flow,
}

/// The flows read, each by its project and hash.
type ReadFlows = HashMap<(String, [u8; 32]), Arc<ReadFlow>>;

/// A run of a project's flow: the project, the flow's hash and the run's task, empty for the flow with no card in hand (ADR-0169
/// Amendment G: each card of a flow gives, checks and waits for itself).
type RunKey = (String, [u8; 32], String);

/// The key of the run `rt` in `project`.
fn run_key(project: &str, rt: &FlowRuntime) -> RunKey {
    let task = rt.task.clone().unwrap_or_default();
    (project.to_string(), rt.sha256, task)
}

/// t-15842: how long the runner waits before it sends a notice again that its machine had no room for: one sender may post thirty times
/// a minute to one machine's agents, and the hub's flows are one sender there.
const NOTICE_AGAIN_MS: u64 = 60_000;
/// How long it waits when the machine cannot be reached.
const NOTICE_RETRY_MS: u64 = 10_000;

/// t-15842: a notice routed to its agent's machine, its answer awaited outside the hub's lock.
pub(crate) struct NoticeSend {
    /// What the post says (t-16565: several notices of one agent go together).
    pub(crate) owed: Vec<agora_mesh::flow_stand::Owed>,
    pub(crate) reply: tokio::sync::oneshot::Receiver<v1::CommandResponse>,
}

/// The gives the runner has in flight, and the routed ones the serving loop has not taken yet.
///
/// Lock order: the hub's lock, the boards, `pending`, `asked`. With `pending` or `asked` held neither of the first two is taken.
#[derive(Default)]
pub(crate) struct FlowGives {
    /// By run (ADR-0169 Amendments D and G: one card's give in flight never holds another one back).
    pending: Mutex<HashMap<RunKey, PendingGive>>,
    /// t-15779: by machine, its link of now (the generation) and when a pass first saw it up ([`Hub::note_links`]).
    links: std::sync::Mutex<HashMap<String, (u64, u64)>>,
    asked: Mutex<HashMap<RunKey, Asked>>,
    sends: Mutex<Vec<FlowSend>>,
    /// S3d-4b: the checks routed since the drive last handed them on.
    checks: Mutex<Vec<CheckSend>>,
    /// t-15842: the notices routed since the drive last handed them on.
    notices: Mutex<Vec<NoticeSend>>,
    /// ADR-0191 (t-11005): the checks sent and not answered, by run id; in memory only (after a restart, a check runs to its own end
    /// or limit there, as before ADR-0191).
    away: Mutex<HashMap<[u8; 16], CheckAway>>,
    /// t-15684: the answers to checks the store refused to take, by run id and with their project, taken again at each pass until they
    /// are stored or no run waits on them. A run has one check out at a time and an answer's tail is bounded ([`MAX_CHECK_TAIL`]), so
    /// they are as many as the cards in hand at most. In memory: after a restart the run says that its check was lost.
    answers: Mutex<HashMap<[u8; 16], (String, agora_mesh::flow_drive::Checked)>>,
    /// t-15684: when a board of an enabled flow could last not be loaded (`None`: all are).
    load_again: Mutex<Option<u64>>,
    /// The last reason a give or a check of a project's task waited, said once in the log (by project and task: a task is in one
    /// flow's run only).
    said: Mutex<HashMap<(String, String), &'static str>>,
    /// t-6571, t-16032: the task whose give waits on plan limits each project's flow's leader was told of, and when it may be told again
    /// (`u64::MAX` once a post went). Cleared when its give goes out, when its flow stops or is started again, or when its run stops.
    spent_told: Mutex<HashMap<RunKey, u64>>,
    /// ADR-0176: what the runner last told of each shared flow's use.
    use_told: Mutex<agora_mesh::flow_drive::UseTold>,
    /// t-15681: which shared flows stand still, what each leader was told of it, and the notices still owed.
    standing: Mutex<agora_mesh::flow_stand::Standing>,
    /// t-17238: persisted owed notices mirroring `flow.owed_notices` in the hub's `settings` table.
    /// Serializes snapshot -> `store_board` / `save` -> mirror updates so ACK cleanup cannot overwrite a newer commit.
    persisted_owed: Mutex<super::flow_owed::OwedMirror>,
    /// t-15712: the reviews that wait before they go to the agent that left them again.
    spaced: Mutex<agora_mesh::flow_stand::Spaced>,
    /// t-15829: the flows whose check's machine does not have them yet.
    untaken: Mutex<agora_mesh::flow_stand::Untaken>,
    /// How long the machine of the reviewer a run waits for could not be reached (t-15895).
    review_away: Mutex<agora_mesh::flow_stand::Away>,
    /// t-15681: the flows in force as [`Hub::flow_read`] read them.
    read: Mutex<ReadFlows>,
    /// t-15681: the last thing a flow could not do, so a full disk is said once, not each second; forgotten when it takes a step.
    unwritten: Mutex<HashMap<RunKey, String>>,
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
                    kind: if t.why == StepWord::Reopened {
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

/// What a leader is told when the hub stops a flow because its signature does not hold any more (t-15684).
const UNVOUCHED_NOTICE: &str =
    "The flow has stopped, because the device it was set up from is not trusted any more. Its owner can set it up again from another device.";

/// What a leader is told when the hub's log knows more of the board than the board itself (t-15684).
const BEHIND_NOTICE: &str =
    "The flow has stopped, because the hub was taken over and the last changes of this board were lost. Look at the tasks in hand; its owner can then set it up again.";

/// t-18379: what follows [`BEHIND_NOTICE`] when the log alone knows who holds or reported some cards: what frees them, then their ids.
const BEHIND_CARDS_NOTICE: &str =
    "Only the log knows who holds or reported these tasks, so nobody is given them and their agents cannot report them until a person decides each one with one press in the window (Take back, Mark done, Archive or moving it to To do, or Accept or Return to Backlog in Review):";

/// What [`vouched`] says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vouched {
    Yes,
    No,
    /// The store did not answer.
    Unknown,
}

/// What the hub's log says of a project's stored board, beside that board ([`Hub::logged_flows`]).
pub(super) struct LoggedFlows {
    /// The stored board says which of the hub's events it was stored with, and the log reaches that far: only then can the two be
    /// compared. A log that ends before its board is cut short, and says nothing against it.
    pub(super) comparable: bool,
    /// The hub's last event about the board's cards or flows is a later one: the board is an older copy.
    pub(super) later: bool,
    /// The cards the log last showed in a flow's run.
    runs: std::collections::BTreeMap<String, v1::TaskFlowRun>,
}

/// What [`Hub::judge_loaded_flows`] put right on a board just loaded, to be stored and told.
pub(super) struct Settled {
    pub(super) bodies: Vec<Body>,
    notices: Vec<Notice>,
    /// The board in memory says otherwise than the stored one, or the log shows its cards' runs otherwise than it does.
    changed: bool,
    /// Its flows' statement goes to the machines again.
    told: bool,
}

impl Settled {
    /// t-18379: the board holds cards behind the log, so it is stored again at once: a stored board then says that it has all of the log,
    /// and the cards held are found again from it at the next load.
    pub(super) fn store_again(&mut self) {
        self.changed = true;
    }
}

impl FlowGives {
    /// Whether the answer of the check `run_id` is here, still to be stored.
    fn holds_answer(&self, run_id: &[u8; 16]) -> bool {
        self.answers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(run_id)
    }

    /// The flows some agent was asked for a give of.
    #[cfg(test)]
    pub(super) fn asked_for(&self) -> Vec<[u8; 32]> {
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        asked.keys().map(|(_, sha256, _)| *sha256).collect()
    }
}

/// t-16148: whether `now` did nothing since the give that made it `after`: it stands at that give, or at the wait right behind it for the
/// first time. Further on (a wait's time ran out, a message went out), putting the run back whole would do that again and forget its counts.
fn just_gave(
    flow: &agora_core::flow::Flow,
    after: &agora_core::flow_run::RunState,
    now: &agora_core::flow_run::RunState,
) -> bool {
    use agora_core::{flow::Kind, flow_run::Phase};
    let (step, entered) = match (&now.phase, flow.steps.get(after.step).map(|s| &s.kind)) {
        (Phase::Given { .. }, _) => (after.step, after.steps_used),
        (_, Some(Kind::Give { next, .. })) => (next.to, after.steps_used.saturating_add(1)),
        _ => return false,
    };
    (now.step, now.steps_used, now.loop_count) == (step, entered, after.loop_count)
        && now.loops == after.loops
}

/// t-15962: whether an agent the hub shows in `state` is in a turn or waits for the person, by the rule a machine's own board goes by
/// ([`agora_core::AgentState::in_a_turn`]). A state this hub does not know says neither.
fn in_a_turn(state: v1::AgentState) -> bool {
    use agora_core::AgentState;
    match state {
        v1::AgentState::Working => AgentState::Working,
        v1::AgentState::Blocked => AgentState::Blocked,
        v1::AgentState::Idle => AgentState::Idle,
        v1::AgentState::Done => AgentState::Done,
        v1::AgentState::Unspecified => AgentState::Unknown,
    }
    .in_a_turn()
}

/// Whether `rt` stands at the check `run_id`, sent and not answered.
fn waits_on(rt: &FlowRuntime, run_id: &[u8; 16]) -> bool {
    rt.run.as_ref().is_some_and(|r| {
        matches!(&r.phase, agora_core::flow_run::Phase::CheckSent { run_id: out, .. } if out == run_id)
    })
}

/// Whether a run at this step waits for a person's Review.
fn needs_review(step: &agora_core::flow::Kind) -> bool {
    use agora_core::flow::{AskFor, Kind, WaitFor};
    matches!(
        step,
        Kind::Ask {
            on: AskFor::Review,
            ..
        } | Kind::Wait {
            on: WaitFor::ReviewDecided,
            ..
        }
    )
}

/// Whether `by`, who enabled the flow, still has the device that signed `s` on this hub, and its signature holds.
/// A pinned flow (`pinned`, ADR-0185) is vouched for by its signature in the specialist domain, never the ordinary one.
fn vouched(
    store: &crate::store::SqliteStore,
    by: &str,
    s: &v1::FlowStatement,
    pinned: Option<&v1::SpecialistFlowEnable>,
) -> Vouched {
    if by.is_empty() {
        return Vouched::No;
    }
    let key = match crate::devices::Devices::new(store).trusted_key_of(by, &s.signer_device_id) {
        Ok(key) => key,
        Err(e) if e.code == ErrorCode::DeviceUnknown => return Vouched::No,
        Err(_) => return Vouched::Unknown,
    };
    let mut verifies = |message: &[u8]| crate::devices::verifies(&key, message, &s.signature);
    let holds = match pinned {
        // ADR-0169 Amendment D (t-11088 b3b): in the domain it was taken in, v1 or v2.
        None => agora_protocol::flow::enables(s, &mut verifies).is_some(),
        Some(e) => agora_protocol::flow::specialist_message(e, s.issued_at_ms)
            .is_ok_and(|message| verifies(&message)),
    };
    if holds {
        Vouched::Yes
    } else {
        Vouched::No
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

/// The history of the run that `ended` before its flow's way did, `why`: a line for its task and one for its review task.
fn run_ended_bodies(
    project: &str,
    kept: &KeptFlow,
    by: &str,
    ended: &agora_mesh::flow_drive::StoppedRun,
    why: StepWord,
    now_ms: u64,
) -> Vec<Body> {
    let statement = stored_statement(&kept.statement).unwrap_or_default();
    let step_id = agora_core::flow::parse(&statement.flow)
        .ok()
        .and_then(|f| f.steps.get(ended.step).map(|s| s.id.clone()))
        .unwrap_or_default();
    let taken: Vec<agora_mesh::flow_drive::Taken> = std::iter::once(ended.task.clone())
        .chain(ended.review_task.clone())
        .map(|task| agora_mesh::flow_drive::Taken {
            task,
            step_id: step_id.clone(),
            why,
            went_back: ended.went_back,
        })
        .collect();
    flow_step_bodies(project, &statement.name, by, &taken, now_ms)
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
    /// as its enable (the owner may enable it again, and such a machine keeps a flow it is told stopped ended for good); one stopped or
    /// expired goes as its stop. The machine keeps the set from these alone: the flows that left the team are those it is not told.
    pub(super) fn flows_relay(&self, project: &str) -> Vec<CommandRequest> {
        self.boards
            .runs_of(project)
            .into_iter()
            .filter_map(|(kept, flow)| {
                let ended = matches!(flow.runs.state(), FlowState::Stopped | FlowState::Expired);
                relay_of(project, &kept, !ended)
            })
            .collect()
    }

    /// ADR-0169 Amendment H decision 5 (t-17356): on reconnect after team statement and flows,
    /// replay each stopped task whose card is still claimed on `node` for a flow still in force.
    /// `FlowRuntime::stop_task` pushes both the task in hand and its `review_task` into `stopped()`,
    /// so review cards waiting on a disconnected machine are replayed too.
    /// Older nodes without `flow.stop_task.v1` receive nothing.
    pub(super) fn flow_stopped_tasks_relay(
        &self,
        g: &Inner,
        project: &str,
        node: &str,
    ) -> Vec<CommandRequest> {
        if !self
            .router
            .has_capability(node, agora_protocol::handshake::FLOW_STOP_TASK_V1)
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (kept, flow) in self.boards.runs_of(project) {
            if !matches!(
                flow.runs.state(),
                FlowState::Enabled | FlowState::BudgetSpent
            ) {
                continue;
            }
            for task_id in flow.runs.stopped() {
                let claimed_on_node = self
                    .boards
                    .board_task(project, task_id)
                    .ok()
                    .filter(|t| t.status == agora_mesh::broker::TaskStatus::Claimed)
                    .and_then(|t| t.owner)
                    .and_then(|owner| g.view.agents.get(owner.as_str()))
                    .is_some_and(|a| a.node_id == node);
                if claimed_on_node {
                    out.push(CommandRequest {
                        command: Some(C::FlowStop(v1::FlowStop {
                            project_id: project.to_string(),
                            flow_sha256: kept.sha256.to_vec(),
                            task_id: task_id.clone(),
                        })),
                        ..Default::default()
                    });
                }
            }
        }
        out
    }

    /// ADR-0169 Amendment H decisions 1-2 (t-17356): relay a one-card `FlowStop` to the machine
    /// holding each given task (and its review task, if any), only if that machine agreed
    /// `flow.stop_task.v1`. Best-effort; never releases the claim itself.
    fn relay_flow_stop_tasks(
        &self,
        g: &Inner,
        project: &str,
        flow_sha256: &[u8; 32],
        task_ids: &[String],
    ) {
        let mut sent = std::collections::BTreeSet::new();
        for task_id in task_ids {
            let Some(node) = self
                .boards
                .board_task(project, task_id)
                .ok()
                .filter(|t| t.status == agora_mesh::broker::TaskStatus::Claimed)
                .and_then(|t| t.owner)
                .and_then(|owner| g.view.agents.get(owner.as_str()))
                .map(|a| a.node_id.clone())
            else {
                continue;
            };
            if !self
                .router
                .has_capability(&node, agora_protocol::handshake::FLOW_STOP_TASK_V1)
            {
                continue;
            }
            if !sent.insert((node.clone(), task_id.clone())) {
                continue;
            }
            let req = CommandRequest {
                command: Some(C::FlowStop(v1::FlowStop {
                    project_id: project.to_string(),
                    flow_sha256: flow_sha256.to_vec(),
                    task_id: task_id.clone(),
                })),
                ..Default::default()
            };
            if let Err(e) = self.router.send_shared_flow(&node, req) {
                crate::log_line!(
                    "flow: {project}: one-card stop for {task_id} not relayed to {node}: {e:?}"
                );
            }
        }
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
        // With Review as the project has it. t-15684: a card is Doing here too only by a give, so a `move` to `doing` is refused as on a
        // machine's own board: it would take the card from the agent that works on it.
        let review_on = g.view.review_projects.contains(project);
        if agora_core::flow_run::runnable_on_node_board(&flow, review_on).is_err() {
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
        let old = self.boards.runs_of(project);
        let change = match meaning {
            // A statement under today's domain replaces them all.
            Enables::ReplacesAll => TeamChange::FlowSet { flow: kept.clone() },
            Enables::AddsBeside | Enables::Replaces(_) => {
                self.many_flows_agreed(g, project)?;
                // The flows whose run ended (stopped or expired) leave the team in this version. One paused at its budget is not ended:
                // enabling it again goes on with it.
                let ended: Vec<[u8; 32]> = old
                    .iter()
                    .filter(|(o, f)| {
                        Enables::Replaces(o.sha256) != meaning
                            && matches!(f.runs.state(), FlowState::Stopped | FlowState::Expired)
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
        // t-17238: finish any first-load pruning against the committed board before mutating it in memory.
        let owed_loaded_before = self.ensure_owed_flow_notices_loaded(now_ms);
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
        // The same flow enabled again goes on with what it did (its paused run resumes); another one starts afresh. Fresh pins confirm the
        // same flow (t-15713): the run goes on only for an agent they still name, and otherwise ends here, its card left where it is.
        let mut same = old
            .iter()
            .find(|(o, _)| {
                o.sha256 == kept.sha256
                    && agora_protocol::flow::same_flow(&o.statement, &kept.statement)
            })
            .map(|(o, f)| (o, f.runs.clone(), f.deliveries.clone()));
        let mut unconfirmed = Vec::new();
        if let Some((o, runs, _)) = same
            .as_mut()
            .filter(|(o, _, _)| pins_of(&o.statement) != pins_of(&kept.statement))
        {
            let before = stored_statement(&o.statement);
            let goes_on = |rt: &FlowRuntime| {
                before
                    .as_ref()
                    .is_some_and(|before| self.boards.run_confirmed(project, rt, before, s))
            };
            let ending: Vec<String> = runs
                .rows()
                .into_iter()
                .filter(|rt| !goes_on(rt))
                .filter_map(|rt| rt.task)
                .collect();
            for task in &ending {
                unconfirmed.extend(runs.stop_task(task));
            }
            // The machine of each run that goes on ends what ran under the old pins.
            runs.each_run(|rt| {
                if let Some(run) = rt.run.as_mut() {
                    run.check_ended();
                }
            });
        }
        let mut runs = FlowRuns::enabled_again(kept.sha256, same.as_ref().map(|(_, runs, _)| runs));
        runs.each_run(|rt| self.boards.give_again(project, &flow, rt));
        self.boards.set_runs(
            project,
            HubRuns {
                deliveries: same
                    .map(|(_, _, deliveries)| deliveries)
                    .unwrap_or_default(),
                runs,
                by: user.to_string(),
            },
        );
        // The runs of the flows it replaced (or that ended) are forgotten: the runner never steps a flow out of force.
        let in_force: Vec<[u8; 32]> = after.flows().iter().map(|f| f.sha256).collect();
        self.boards.retain_flows(project, &in_force);
        // So is a give one of them has on its way (agent-249's read): its claim is refused as any claim of a flow out of force is, and
        // a check one of them has out is ended by `end_unwaited_checks`, which finds no flow waiting on it. A give under this flow's
        // earlier statement is forgotten too: its claim is refused (t-15866), and the run gives anew under the new one.
        self.flow_gives
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(p, sha, _), _| {
                p != project || (in_force.contains(sha) && *sha != kept.sha256)
            });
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
        for ended in &unconfirmed {
            let why = StepWord::AgentNotConfirmed;
            bodies.extend(run_ended_bodies(project, &kept, user, ended, why, now_ms));
        }
        let unconfirmed_notices: Vec<_> = unconfirmed
            .iter()
            .flat_map(|ended| {
                agora_mesh::flow_drive::not_confirmed_notices(
                    &self.boards.team(project),
                    s,
                    Reach::Anywhere,
                    &ended.task,
                )
            })
            .collect();
        let (mut owed_guard, to_owe_loaded, prepared_owed) = match unconfirmed_notices.as_slice() {
            [] => (None, Vec::new(), None),
            ns => {
                if !owed_loaded_before {
                    self.boards.restore(project, checkpoint);
                    return Err(Error::new(ErrorCode::Internal).with("incident_id", "board.store"));
                }
                let (mirror, loaded) = self.lock_owed_loaded(now_ms);
                if !mirror.loaded {
                    drop(mirror);
                    self.boards.restore(project, checkpoint);
                    return Err(Error::new(ErrorCode::Internal).with("incident_id", "board.store"));
                }
                let prep = mirror.prepare_commit(
                    project,
                    kept.sha256,
                    ns,
                    |n| self.is_team_leader(project, n),
                    now_ms,
                );
                (Some(mirror), loaded, prep)
            }
        };
        let extra_settings: Vec<(String, Vec<u8>)> = prepared_owed
            .as_ref()
            .map(|p| p.setting.clone())
            .into_iter()
            .collect();
        if let Err(e) = self.store_board(
            g,
            project,
            &key,
            bodies,
            (extra_settings.as_slice(), None),
            now_ms,
        ) {
            self.boards.restore(project, checkpoint);
            drop(owed_guard);
            for owed in to_owe_loaded {
                self.owe_notice(owed, now_ms, 0);
            }
            crate::log_line!("flow: shared board {project} not stored: {e:?}");
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "board.store"));
        }
        let added_owed = if let (Some(mirror), Some(prep)) = (owed_guard.as_mut(), prepared_owed) {
            let added = prep.added.clone();
            mirror.apply_commit(prep);
            added
        } else {
            Vec::new()
        };
        drop(owed_guard);
        for owed in to_owe_loaded {
            self.owe_notice(owed, now_ms, 0);
        }
        // t-16032: a flow started again (or any flow it replaced; `in_force` is `after`, with replaced flows already out) begins a fresh wait.
        self.flow_gives
            .spent_told
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(p, sha, _), _| {
                p != project || (*sha != kept.sha256 && in_force.contains(sha))
            });
        if !added_owed.is_empty() {
            for s in added_owed {
                self.owe_notice(s.to_owed(), now_ms, 0);
            }
            self.send_notices(now_ms);
        } else if !unconfirmed_notices.is_empty() {
            crate::log_line!(
                "flow: {project}: owed notices could not be persisted; sending from memory"
            );
            for n in &unconfirmed_notices {
                self.notice_or_owe(project, n, now_ms);
            }
        }
        self.carry_team_statement(g, project, None);
        Ok(flow_info(project, &kept, FlowState::Enabled))
    }

    /// The owner's Stop (ADR-0169 decision 7): `flow.not_enabled` when `flow_sha256` is not the flow kept for the project or it is neither
    /// enabled nor paused at its budget; one task's run is the runner's to stop (S3d-2), so until then there is none.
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
        let stopping: Vec<(KeptFlow, HubRuns)> = self
            .boards
            .runs_of(project)
            .into_iter()
            .filter(|(kept, _)| named.is_none_or(|sha| kept.sha256 == sha))
            // t-15684: one paused at its budget is stopped as an enabled one is, by its name too: it still keeps its label from other flows.
            .filter(|(_, flow)| {
                matches!(
                    flow.runs.state(),
                    FlowState::Enabled | FlowState::BudgetSpent
                )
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
            let Some(ended) = flow.runs.stop_task(&stop.task_id) else {
                return Err(not_enabled());
            };
            let bodies =
                run_ended_bodies(project, &kept, &flow.by, &ended, StepWord::Stopped, now_ms);
            let state = flow.runs.state();
            self.boards.set_runs(project, flow);
            if let Err(e) = self.store_board(g, project, &key, bodies, (&[], None), now_ms) {
                self.boards.restore(project, checkpoint);
                crate::log_line!("flow: shared board {project} not stored: {e:?}");
                return Err(Error::new(ErrorCode::Internal).with("incident_id", "board.store"));
            }
            self.flow_gives
                .spent_told
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&(project.to_string(), kept.sha256, stop.task_id.clone()));
            // ADR-0169 Amendment H (t-17356): relay the one-card Stop to the holder's machine
            // (and review task's machine, if any) only if it agreed `flow.stop_task.v1`.
            // Never release the claim itself here.
            let mut relay_tasks = vec![ended.task.clone()];
            if let Some(review) = &ended.review_task {
                relay_tasks.push(review.clone());
            }
            self.relay_flow_stop_tasks(g, project, &kept.sha256, &relay_tasks);
            return Ok(flow_info(project, &kept, state));
        }
        // Its run waits where it stands; the same flow enabled again goes on with it (t-6003 Q4).
        let mut bodies = Vec::new();
        let mut stopped = Vec::with_capacity(stopping.len());
        for (kept, mut flow) in stopping {
            stopped.push(kept.sha256);
            flow.runs.move_to(FlowState::Stopped);
            self.boards.set_runs(project, flow);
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
        // t-16032: a later start of a stopped flow tells a waiting card's plan limit again.
        self.flow_gives
            .spent_told
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(p, sha, _), _| p != project || !stopped.contains(sha));
        // The machines keep the flow from the owner's statement: they are told it is stopped (S3d-1b), after the team statement.
        self.carry_team_statement(g, project, None);
        Ok(flow_info(project, &kept, FlowState::Stopped))
    }

    /// t-6269 S3d-2b: one pass of the hub's runner over the shared flows that are enabled, at `now_ms`. Returns how many steps it stored.
    pub(crate) fn drive_shared_flows(&self, now_ms: u64) -> usize {
        let mut stored = 0;
        self.take_kept_answers(now_ms);
        self.load_missed_flow_boards(now_ms);
        // ADR-0169 Amendment D (t-11088 b3a): each flow in force in turn, each its own steps a pass.
        let enabled = self.boards.enabled_flows();
        let of_enabled = |(p, sha, _): &RunKey| enabled.iter().any(|(ep, es)| ep == p && es == sha);
        // Who was asked goes with its flow, and with its card.
        self.flow_gives
            .asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|run, _| of_enabled(run) && self.in_hand(run));
        self.flow_gives
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|run, _| self.in_hand(run));
        self.flow_gives
            .spent_told
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|run, _| of_enabled(run));
        self.note_links(now_ms);
        for (project, sha256) in &enabled {
            self.settle_ended_holder(project, sha256, now_ms);
        }
        for (project, sha256) in enabled {
            // Amendment G decision 8: one step of each card in turn, oldest first, so none starves another.
            let mut waits = std::collections::BTreeSet::new();
            for _ in 0..STEPS_PER_PASS {
                let mut stepped = false;
                for card in self.flow_lanes(&project, &sha256) {
                    if waits.contains(&card) {
                        continue;
                    }
                    if self.shared_flow_step(&project, &sha256, card.as_deref(), now_ms) {
                        (stepped, stored) = (true, stored + 1);
                    } else {
                        waits.insert(card);
                    }
                }
                if !stepped {
                    break;
                }
            }
        }
        self.tell_flow_uses(now_ms);
        self.tell_standing(now_ms);
        stored
    }

    /// What a pass steps of `project`'s flow `sha256` ([`agora_mesh::flow_runs::FlowRuns::lanes`]).
    fn flow_lanes(&self, project: &str, sha256: &[u8; 32]) -> Vec<Option<String>> {
        let Some((kept, _)) = self.boards.flow_by(project, sha256) else {
            return Vec::new();
        };
        // One that is not read any more takes nothing; its step says why.
        let at_once = self.flow_read(project, &kept).map_or(1, |r| r.flow.at_once);
        let runs = self.boards.runs_by(project, sha256);
        runs.map_or_else(Vec::new, |flow| flow.runs.lanes(at_once))
    }

    /// Whether the run `key` still has its card in hand; the lane of the next take always has.
    fn in_hand(&self, (project, sha256, card): &RunKey) -> bool {
        let card = Some(card.as_str()).filter(|c| !c.is_empty());
        self.boards.flow_lane(project, sha256, card).is_some()
    }

    /// Amendment G: whose hands are free for a step of the run `rt` of `project`, whose flow reads as `flow`. `None` while no flow in force there
    /// may have more than one card: then every flow goes on as before that amendment.
    fn hands(
        &self,
        g: &Inner,
        project: &str,
        flow: &agora_core::flow::Flow,
        rt: &FlowRuntime,
    ) -> Option<agora_mesh::flow_drive::Hands> {
        let many = self.boards.flows(project).iter().any(|(kept, _)| {
            self.flow_read(project, kept)
                .is_some_and(|r| r.flow.at_once > 1)
        });
        if !many {
            return None;
        }
        let this = run_key(project, rt);
        let on_the_way = {
            let pending = self.flow_gives.pending.lock();
            let pending = pending.unwrap_or_else(|e| e.into_inner());
            let asked = self.flow_gives.asked.lock();
            let asked = asked.unwrap_or_else(|e| e.into_inner());
            pending
                .iter()
                .filter(|(run, p)| run.0 == project && **run != this && p.reference.is_some())
                .filter_map(|(run, _)| Some((run.2.clone(), asked.get(run)?.last.clone())))
                .collect()
        };
        let free = g.view.agents.iter().filter(|(_, a)| {
            a.running
                && !a.forgotten
                && !in_a_turn(a.state)
                && agora_core::same_project(&a.project_id, project)
        });
        let free = free.map(|(id, _)| id.clone()).collect();
        let sha256 = &rt.sha256;
        Some(
            self.boards
                .flow_hands(project, sha256, flow, on_the_way, free),
        )
    }

    /// t-15779: since when each machine's link of now is up, as this hub's passes saw it: in memory only, so a hub that starts or takes over
    /// begins again.
    fn note_links(&self, now_ms: u64) {
        let g = self.lock();
        let mut links = self
            .flow_gives
            .links
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // A clock set back counts from now, never for as long as it went back.
        links.retain(|node, (generation, since)| {
            let n = g.view.nodes.get(node);
            *since <= now_ms && n.is_some_and(|n| n.online && n.link_generation == *generation)
        });
        for (node, n) in g.view.nodes.iter().filter(|(_, n)| n.online) {
            if !links.contains_key(node) {
                links.insert(node.clone(), (n.link_generation, now_ms));
            }
        }
    }

    /// t-15779: the card in hand of a run (its task, or its review) whose agent runs no more is the board's again, also while nobody calls
    /// the board: the agents may all be waiting for the flow, which waits for this. Who keeps a card is what a board call reads
    /// ([`claim_kept`]), and a machine that is not here, or not yet for [`LINK_SETTLED_MS`], is not judged: it may still say more. The board then does what it
    /// does at a call. A store that refuses leaves the board as it was; the next pass tries again.
    fn settle_ended_holder(&self, project: &str, sha256: &[u8; 32], now_ms: u64) {
        let mut g = self.lock();
        if self.superseded().is_some() {
            return;
        }
        let Some(flow) = self.boards.runs_by(project, sha256) else {
            return;
        };
        let runs = flow.runs.rows();
        let going = runs
            .iter()
            .filter(|rt| rt.run.as_ref().is_some_and(|run| run.paused.is_none()));
        let ended = |id: &String| {
            let Some(task) = g.view.tasks.get(&format!("{project}/{id}")) else {
                return false;
            };
            let links = self.flow_gives.links.lock();
            let links = links.unwrap_or_else(|e| e.into_inner());
            let here = |node: &str| {
                let since = links.get(node).map(|(_, since)| *since);
                since.is_some_and(|since| now_ms.saturating_sub(since) >= LINK_SETTLED_MS)
            };
            !task.done
                && task.owner.split_once('/').is_some_and(|(n, _)| here(n))
                && !claim_kept(&g.view, project, task, crate::server::now_ms())
        };
        let mut cards = going.flat_map(|rt| [&rt.task, &rt.review_task]);
        if !cards.any(|card| card.as_ref().is_some_and(ended)) {
            return;
        }
        let Ok((key, notices)) = self.restore_board(&mut g, project, now_ms) else {
            return;
        };
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        if self
            .reconcile_board_runs(&mut g, project, &key, now_ms)
            .is_err()
        {
            return;
        }
        let checkpoint = self.boards.checkpoint(project);
        let bodies = self.boards.settle_ended(&g.view, project, now_ms);
        if !bodies.is_empty()
            && self
                .store_board(&mut g, project, &key, bodies, (&[], None), now_ms)
                .is_err()
        {
            self.boards.restore(project, checkpoint);
        }
    }

    /// Whether `line`, about what the run `run` could not do, is new since its last step.
    fn unwritten(&self, run: &RunKey, line: &str) -> bool {
        self.flow_gives
            .unwritten
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(run.clone(), line.to_string())
            .as_deref()
            != Some(line)
    }

    /// t-15681: the hub's machine slept, or its clock was set, by `parted_ms` since the last pass: the seconds of the shared flows' waits
    /// do not count it. In memory until the run's next step stores it: a hub that stops before that counts the sleep, as before.
    pub(crate) fn flows_slept(&self, parted_ms: i64) {
        self.flow_gives
            .standing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .slept(parted_ms);
        let _g = self.lock();
        for (project, sha256) in self.boards.enabled_flows() {
            self.boards.flow_slept(&project, &sha256, parted_ms);
        }
    }

    /// t-15681: `kept` read, once for each time it is enabled: the runner asks each second.
    fn flow_read(&self, project: &str, kept: &KeptFlow) -> Option<Arc<ReadFlow>> {
        let mut read = self
            .flow_gives
            .read
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let key = (project.to_string(), kept.sha256);
        if let Some(r) = read.get(&key).filter(|r| r.record == kept.statement) {
            return Some(Arc::clone(r));
        }
        let statement = stored_statement(&kept.statement)?;
        let flow = agora_core::flow::parse(&statement.flow).ok()?;
        let new = Arc::new(ReadFlow {
            record: kept.statement.clone(),
            statement,
            flow,
        });
        read.insert(key, Arc::clone(&new));
        Some(new)
    }

    /// t-15681: a shared flow that stands still is told to its project's leader once for each cause, and a notice that reached nobody
    /// before is tried again. Writes nothing, and holds no lock of the hub while it sends.
    fn tell_standing(&self, now_ms: u64) {
        if self.superseded().is_some() {
            return;
        }
        let mut in_force: Vec<RunKey> = Vec::new();
        let of_flow = |p: &str, sha: &[u8; 32], in_force: &[RunKey]| {
            in_force.iter().any(|(q, s, _)| q == p && s == sha)
        };
        let of_run = |p: &str, sha: &[u8; 32], card: &str, in_force: &[RunKey]| {
            in_force
                .iter()
                .any(|(q, s, c)| q == p && s == sha && c == card)
        };
        for project in self.boards.flow_projects() {
            for (kept, _) in self.boards.flows(&project) {
                let Some(flow) = self.boards.runs_by(&project, &kept.sha256) else {
                    continue;
                };
                in_force.push((project.clone(), kept.sha256, String::new()));
                in_force.extend(flow.runs.rows().iter().map(|rt| run_key(&project, rt)));
                self.tell_flow_standing(&project, &kept, &flow.runs, now_ms);
            }
        }
        self.flow_gives
            .read
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(p, sha), _| of_flow(p, sha, &in_force));
        self.flow_gives
            .untaken
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain_flows(|p, sha, card| of_run(p, sha, card, &in_force));
        self.flow_gives
            .review_away
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain_flows(|p, sha, card| of_run(p, sha, card, &in_force));
        self.flow_gives
            .standing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain_flows(|p, sha, card| of_run(p, sha, card, &in_force));
        self.send_notices(now_ms);
    }

    /// [`Self::tell_standing`] for `project`'s flow `kept`, which has `runs`.
    fn tell_flow_standing(
        &self,
        project: &str,
        kept: &KeptFlow,
        runs: &agora_mesh::flow_runs::FlowRuns,
        now_ms: u64,
    ) {
        let lock = || {
            self.flow_gives
                .standing
                .lock()
                .unwrap_or_else(|e| e.into_inner())
        };
        // Read only for a flow with a card in hand: a flow that waits for its next card stands for nothing.
        if runs.cards() == 0 && runs.state() == FlowState::Enabled {
            lock().clear(project, kept.sha256);
            return;
        }
        let Some(read) = self.flow_read(project, kept) else {
            return;
        };
        let (statement, flow) = (&read.statement, &read.flow);
        // Lock order: standing, then by_project. Boards must not call back into the hub while holding by_project.
        let due = lock().due_of(project, flow, statement, runs, now_ms, |r, t| {
            self.boards.flow_review_left(project, r, t)
        });
        if due.is_empty() {
            return;
        }
        let leaders = agora_mesh::flow_drive::recipients(
            &self.boards.team(project),
            statement,
            &agora_core::flow::MessageTo::Leader,
            Reach::Anywhere,
        );
        for (task, text) in due {
            let sent = leaders
                .iter()
                .filter(|leader| {
                    let notice = Notice {
                        to: leader.agent.clone(),
                        node: leader.node.clone(),
                        flow: statement.name.clone(),
                        task: task.clone(),
                        text: text.clone(),
                    };
                    self.flow_notice(project, &notice, Some(kept.sha256), now_ms)
                })
                .count();
            if sent > 0 || leaders.is_empty() {
                lock().told(project, kept.sha256, task.as_deref());
            }
        }
    }

    /// t-6571 (t-6451's follow-up): the hub loads a shared board at its first use, and its runner walks only loaded boards, so after a
    /// restart (or a takeover) a flow enabled on a board no machine has called yet would wait for a call. The view, rebuilt from the log,
    /// keeps the hub's enabled flows: their boards are loaded here, as a call would load them, once when the runner starts (a board is
    /// never unloaded, and a flow enabled later is enabled through its loaded board). Returns how many it loaded.
    pub(crate) fn load_enabled_flow_boards(&self, now_ms: u64) -> usize {
        *self
            .flow_gives
            .load_again
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        let mut g = self.lock();
        if self.superseded().is_some() {
            return 0;
        }
        // t-17238: discover persisted notices for boards that have no Enabled flow so we load and verify them below.
        self.ensure_owed_flow_notices_loaded(now_ms);
        // ADR-0169 Amendment D (t-11088 b3c): a board whose last flow ended still runs the ones beside it.
        let mut unloaded: Vec<String> = g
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
        for project in self.owed_deferred_projects() {
            if !self.boards.has(&project) && !unloaded.contains(&project) {
                unloaded.push(project);
            }
        }
        let mut loaded = 0;
        for project in unloaded {
            match self.restore_board(&mut g, &project, now_ms) {
                Ok((_, notices)) => {
                    loaded += 1;
                    for notice in &notices {
                        crate::server::board_notice(self, notice);
                    }
                }
                Err(e) => {
                    // t-15684: tried again, or its flows would stand still until some agent calls that board.
                    *self
                        .flow_gives
                        .load_again
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = Some(now_ms);
                    crate::log_line!("flow: shared board {project} not loaded: {e:?}");
                }
            }
        }
        self.ensure_owed_flow_notices_loaded(now_ms);
        loaded
    }

    /// t-15684: a flow of `project` in force (enabled, or paused at its budget) that asks for a Review: its name and that step's id.
    pub(super) fn flow_that_needs_review(
        &self,
        g: &mut Inner,
        project: &str,
        now_ms: u64,
    ) -> Result<Option<(String, String)>, Error> {
        let (_, notices) = self.restore_board(g, project, now_ms)?;
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        Ok(self
            .boards
            .flows(project)
            .into_iter()
            .filter(|(kept, f)| {
                now_ms < kept.expires_at_ms
                    && matches!(f.run.state, FlowState::Enabled | FlowState::BudgetSpent)
            })
            .find_map(|(kept, _)| {
                let statement = stored_statement(&kept.statement)?;
                let flow = agora_core::flow::parse(&statement.flow).ok()?;
                match agora_core::flow_run::runnable(&flow, false) {
                    Err(agora_core::flow_run::Unrunnable::ReviewOff { step }) => {
                        Some((statement.name, step))
                    }
                    _ => None,
                }
            }))
    }

    /// t-15684: `text` for each leader of `project`, from the flow of `statement`.
    fn leader_notices(
        &self,
        project: &str,
        statement: &v1::FlowStatement,
        text: &str,
    ) -> Vec<Notice> {
        agora_mesh::flow_drive::recipients(
            &self.boards.team(project),
            statement,
            &agora_core::flow::MessageTo::Leader,
            Reach::Anywhere,
        )
        .into_iter()
        .map(|leader| Notice {
            to: leader.agent,
            node: leader.node,
            flow: statement.name.clone(),
            task: None,
            text: text.to_string(),
        })
        .collect()
    }

    /// Whether the hub's log shows `project`'s flow `sha256` in force (enabled, or paused at its budget).
    fn logged_in_force(g: &Inner, project: &str, sha256: &[u8; 32]) -> bool {
        let key = (
            String::new(),
            agora_core::fold_project_id(project).into_owned(),
        );
        let named = |c: &v1::FlowChanged| c.flow_sha256.as_slice() == sha256;
        g.view.flows.get(&key).is_some_and(named)
            || g.view
                .flows_beside
                .get(&key)
                .is_some_and(|beside| beside.iter().any(|(c, _)| named(c)))
    }

    /// t-15684: what the log says beside `stored`, the very bytes a board of `project` is loaded from. The board and its events are stored
    /// in one transaction, so on a hub that only stopped the two agree. A standby copy gets the events as they are stored and the boards
    /// with the next round of its tables, so a hub taken over from it may know of a claim that its board does not show.
    #[cfg(test)]
    pub(super) fn logged_flows(
        &self,
        g: &Inner,
        project: &str,
        stored: Option<&[u8]>,
    ) -> LoggedFlows {
        let board =
            stored.and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok());
        self.logged_flows_value(g, project, board.as_ref())
    }

    /// [`Self::logged_flows`] from an already-parsed JSON value (t-19456). `None` (no record or unreadable JSON) marks it not comparable.
    pub(super) fn logged_flows_value(
        &self,
        g: &Inner,
        project: &str,
        board: Option<&serde_json::Value>,
    ) -> LoggedFlows {
        let hub_seq = board
            .and_then(|board| board["hub_seq"].as_u64())
            .filter(|stored| *stored <= g.hub_seq);
        let prefix = format!("{project}/");
        let changed = g
            .view
            .board_changed
            .get(agora_core::fold_project_id(project).as_ref());
        LoggedFlows {
            comparable: hub_seq.is_some(),
            later: hub_seq.zip(changed).is_some_and(|(s, c)| *c > s),
            runs: g
                .view
                .tasks
                .range(prefix.clone()..)
                .take_while(|(key, _)| key.starts_with(&prefix))
                .filter(|(_, row)| row.project_id == project)
                .filter_map(|(key, row)| {
                    Some((key[prefix.len()..].to_string(), row.flow_run.clone()?))
                })
                .collect(),
        }
    }

    /// In every test of this crate: a board as it is stored is never behind the log, so a start that follows pauses no flow. A change of
    /// a card that no stored board carries is found here.
    #[cfg(test)]
    pub(super) fn assert_board_keeps_up(&self, g: &Inner, project: &str) {
        if !self.boards.has(project) {
            return;
        }
        let stored = self
            .store
            .setting(&format!("board.{project}"))
            .ok()
            .flatten();
        let logged = self.logged_flows(g, project, stored.as_deref());
        assert!(
            !logged.later,
            "the stored board of {project} is behind the log: the hub's event {:?} about it",
            g.view.board_changed.get(project)
        );
        for (kept, f) in self.boards.runs_of(project) {
            assert!(
                f.runs.state() != FlowState::Enabled
                    || Self::logged_in_force(g, project, &kept.sha256),
                "the log does not show the flow of {project} in force"
            );
        }
    }

    /// t-15684: `project`'s board was just loaded: its flows are put right, in memory, before their first step and before the board is
    /// stored again (a store says that the board has all of the log: it carries this verdict with it, or nothing).
    ///
    /// A log ahead of the board (`logged`) means that the board misses what happened last: a flow that went on from it could give a card
    /// that an agent already holds, or run a check twice. So each enabled flow stops for its owner, including any free
    /// lanes. Its runs stay in hand and the leader is told. A board that does not say what it was stored
    /// with cannot be compared, and nothing is held against it.
    ///
    /// Besides, a check that was out when the hub stopped is lost, and a run that could not be read stops its flow: the board knows that
    /// from its load, and the cards and the flow's page are told here.
    pub(super) fn judge_loaded_flows(
        &self,
        g: &Inner,
        project: &str,
        logged: &LoggedFlows,
    ) -> Settled {
        let mut settled = Settled {
            bodies: Vec::new(),
            notices: Vec::new(),
            changed: false,
            told: false,
        };
        let flows = self.boards.runs_of(project);
        // A stopped flow names the held cards below. Without one, tell the leader on takeover
        // only: storing the board catches up its sequence even while the cards stay held.
        if logged.later
            && !flows
                .iter()
                .any(|(_, flow)| flow.runs.state() == FlowState::Enabled)
        {
            let held = self.boards.behind(project);
            if !held.is_empty() {
                if let Some((leader, _)) = self.boards.team(project).leader() {
                    settled.notices.push(Notice {
                        to: leader.agent.clone(),
                        node: leader.node.clone(),
                        flow: "board".into(),
                        task: None,
                        text: format!("{BEHIND_CARDS_NOTICE} {}.", held.join(", ")),
                    });
                }
            }
        }
        if flows.is_empty() {
            return settled;
        }
        for (kept, mut flow) in flows {
            let in_force = Self::logged_in_force(g, project, &kept.sha256);
            if flow.runs.state() == FlowState::Enabled
                && logged.comparable
                && (logged.later || !in_force)
            {
                if in_force {
                    flow.runs.each_run(|rt| {
                        if let Some(run) = rt.run.as_mut() {
                            run.paused
                                .get_or_insert(agora_core::flow_run::Pause::Inconsistent);
                        }
                    });
                }
                // A free lane has no run to pause. Stop the flow itself before it can take a stale card.
                flow.runs.move_to(FlowState::Stopped);
                crate::log_line!(
                    "flow: shared board {project}: the log knows more than the board; the flow waits for the owner"
                );
                if let Some(statement) = stored_statement(&kept.statement) {
                    // t-18379: and the cards the log alone says are held or reported, which nobody is given until they are laid in.
                    let held = self.boards.behind(project);
                    let text = if held.is_empty() {
                        BEHIND_NOTICE.to_owned()
                    } else {
                        format!("{BEHIND_NOTICE} {BEHIND_CARDS_NOTICE} {}.", held.join(", "))
                    };
                    let notices = self.leader_notices(project, &statement, &text);
                    settled.notices.extend(notices);
                }
                self.boards.set_runs(project, flow.clone());
                settled.told = true;
            }
            if in_force && matches!(flow.runs.state(), FlowState::Stopped | FlowState::Expired) {
                let state = flow.runs.state();
                settled
                    .bodies
                    .push(Body::FlowChanged(flow_changed(project, &kept, state, "")));
                settled.told = true;
            }
        }
        settled.changed = settled.told || self.boards.flow_runs_now(project) != logged.runs;
        settled
    }

    /// Stores what [`Self::judge_loaded_flows`] put right, unless the board was `stored` with it, and tells it.
    pub(super) fn finish_settled(
        &self,
        g: &mut Inner,
        project: &str,
        settled: Settled,
        stored: bool,
        now_ms: u64,
    ) {
        if settled.changed && !stored {
            let key = format!("board.{project}");
            if let Err(e) = self.store_board(g, project, &key, settled.bodies, (&[], None), now_ms)
            {
                // The board in memory stands as it was put right; the next store says it.
                crate::log_line!("flow: shared board {project} not stored: {e:?}");
            }
        }
        if settled.told {
            self.carry_team_statement(g, project, None);
        }
        for n in &settled.notices {
            self.notice_or_owe(project, n, now_ms);
        }
    }

    /// t-15684: loads the boards [`Self::load_enabled_flow_boards`] could not load, every [`LOAD_RETRY_MS`] until all are.
    fn load_missed_flow_boards(&self, now_ms: u64) {
        let missed = *self
            .flow_gives
            .load_again
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if missed.is_some_and(|at| now_ms.abs_diff(at) >= LOAD_RETRY_MS) {
            let _ = self.load_enabled_flow_boards(now_ms);
        }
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

    /// One step of the run of `card` in `project`'s flow of hash `sha256` (`None`: its take of a next one), under the hub's lock: decided,
    /// made on the board, and stored with its history in one `store_board` (the board and the run put back on a failed store). `false` when the flow waits.
    pub(super) fn shared_flow_step(
        &self,
        project: &str,
        sha256: &[u8; 32],
        card: Option<&str>,
        now_ms: u64,
    ) -> bool {
        let mut g = self.lock();
        if self.superseded().is_some() {
            return false;
        }
        let Some((kept, before)) = self.boards.flow_lane(project, sha256, card) else {
            return false;
        };
        if before.run.state != FlowState::Enabled {
            return false;
        }
        // t-15684: while the hub holds the answer of the check the run waits on (the store refused it), that answer goes first.
        let checking = before.run.run.as_ref().and_then(|r| match r.phase {
            agora_core::flow_run::Phase::CheckSent { run_id, .. } => Some(run_id),
            _ => None,
        });
        if checking.is_some_and(|id| self.flow_gives.holds_answer(&id)) {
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
        // t-16103: not past the flow's end. The runner ends it now, and a claim on its way is refused, since the run is another one then.
        {
            let mut pending = self
                .flow_gives
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let key = run_key(project, &before.run);
            match pending.get(&key) {
                // Stale pins bypass the wait, not the entry: it stays until the pause is stored (the run then differs from the one it
                // gave from, and a later pass removes it), so a failed store and recovered pins never dispatch a second give.
                Some(p)
                    if p.before.same_run(&before.run)
                        && p.holds(now_ms)
                        && now_ms < kept.expires_at_ms =>
                {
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
        // t-17238: finish any first-load pruning against the committed board before mutating it in memory.
        let owed_loaded_before = self.ensure_owed_flow_notices_loaded(now_ms);
        let checkpoint = self.boards.checkpoint(project);
        let mut log = Vec::new();
        // Asked once: a store that answers only the second time never reads as a device taken away.
        let vouched_now = vouched(&self.store, &before.by, &statement, pinned.as_ref());
        // Before each step (as a node's driver): the device that signed the owner's statement still theirs here. Past its end the
        // runner itself expires the flow. A halt pauses the run in hand (refused); with none in hand the flow takes nothing.
        let stepped = if pins_stale {
            self.pause_pinned(project, name, &before, "its pins")
                .map(|done| crate::board::teams::Stepped::Wrote(Box::new(done)))
        } else if now_ms < kept.expires_at_ms && vouched_now != Vouched::Yes {
            // Not known now (the store did not answer): nothing moves until it is.
            if vouched_now == Vouched::Unknown {
                return false;
            }
            let mut halted = before.run.clone();
            match halted.run.as_mut() {
                Some(run) if run.paused.is_none() => {
                    run.paused = Some(agora_core::flow_run::Pause::Refused);
                }
                Some(_) => return false,
                // t-15684: with no run to pause, the flow itself ends: it would stand enabled and take nothing, and nobody would know.
                None => halted.move_to(FlowState::Stopped),
            }
            log.push(format!("flow: {project} {name}: halted here (signature)"));
            self.flow_set(project, &before, halted, Vec::new())
                .map(|mut done| {
                    done.notices = self.leader_notices(project, &statement, UNVOUCHED_NOTICE);
                    crate::board::teams::Stepped::Wrote(Box::new(done))
                })
        } else if !g.view.review_projects.contains(project)
            && before.run.run.as_ref().is_some_and(|r| {
                r.paused.is_none()
                    && flow
                        .steps
                        .get(r.step)
                        .is_some_and(|s| needs_review(&s.kind))
            })
        {
            // t-15684: the run asks for a Review on a board that has none any more: nobody can decide it, so it does not wait.
            let mut halted = before.run.clone();
            if let Some(run) = halted.run.as_mut() {
                run.paused = Some(agora_core::flow_run::Pause::Refused);
            }
            log.push(format!(
                "flow: {project} {name}: halted here (Review is off)"
            ));
            self.flow_set(project, &before, halted, Vec::new())
                .map(|done| crate::board::teams::Stepped::Wrote(Box::new(done)))
        } else {
            let team = self.boards.team(project);
            let held_elsewhere = self.boards.held_by_flows(project);
            let hands = self.hands(&g, project, &flow, &before.run);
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
                claim_revision: before.run.task.as_deref().and_then(|task| {
                    let row = g.view.tasks.get(&format!("{project}/{task}"))?;
                    row.assignment_revision.filter(|_| !row.owner.is_empty())
                }),
                reach: Reach::Anywhere,
                now_ms,
                held_elsewhere: &held_elsewhere,
                away_ms: self.reviewer_away(project, kept.sha256, &before.run, now_ms),
                hands: hands.as_ref(),
            };
            self.boards
                .flow_step(&g.view, project, &step, &before, &mut log)
        };
        let said = log.join("\n");
        if stepped.is_some()
            || (!said.is_empty() && self.unwritten(&run_key(project, &before.run), &said))
        {
            for line in &log {
                crate::log_line!("{line}");
            }
        }
        let Some(done) = stepped else {
            return false;
        };
        let mut out = None;
        let done = match done {
            // Amendment G decision 4: every agent of the slot has a card; also a pinned one, whose pins hold.
            crate::board::teams::Stepped::Give(give) if give.all_busy => {
                self.give_waits(project, name, &give.task, "busy");
                return false;
            }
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
        // force (`before.by`, checked before the step as [`vouched`]), in the step's own commit.
        let mut person_rows: Vec<(String, Vec<u8>)> = done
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
        let has_person_rows = !person_rows.is_empty();
        // t-17238: persist owed notices in the step's own transaction, only when this step actually has a notice.
        let (mut owed_guard, to_owe_loaded, prepared_owed) = if done.notices.is_empty() {
            (None, Vec::new(), None)
        } else {
            if !owed_loaded_before {
                self.boards.restore(project, checkpoint);
                let line = format!(
                    "flow: shared board {project} owed notices could not be loaded; retrying step"
                );
                if self.unwritten(&run_key(project, &before.run), &line) {
                    crate::log_line!("{line}");
                }
                return false;
            }
            let (mirror, loaded) = self.lock_owed_loaded(now_ms);
            if !mirror.loaded {
                drop(mirror);
                self.boards.restore(project, checkpoint);
                let line = format!(
                    "flow: shared board {project} owed notices could not be loaded; retrying step"
                );
                if self.unwritten(&run_key(project, &before.run), &line) {
                    crate::log_line!("{line}");
                }
                return false;
            }
            let prep = mirror.prepare_commit(
                project,
                kept.sha256,
                &done.notices,
                |n| self.is_team_leader(project, n),
                now_ms,
            );
            if let Some(p) = &prep {
                person_rows.push(p.setting.clone());
            }
            (Some(mirror), loaded, prep)
        };
        if let Err(e) = self.store_board(
            &mut g,
            project,
            &key,
            bodies,
            (person_rows.as_slice(), None),
            now_ms,
        ) {
            self.boards.restore(project, checkpoint);
            drop(owed_guard);
            for owed in to_owe_loaded {
                self.owe_notice(owed, now_ms, 0);
            }
            let line = format!("flow: shared board {project} not stored: {e:?}");
            if self.unwritten(&run_key(project, &before.run), &line) {
                crate::log_line!("{line}");
            }
            return false;
        }
        let added_owed = if let (Some(mirror), Some(prep)) = (owed_guard.as_mut(), prepared_owed) {
            let added = prep.added.clone();
            mirror.apply_commit(prep);
            added
        } else {
            Vec::new()
        };
        drop(owed_guard);
        for owed in to_owe_loaded {
            self.owe_notice(owed, now_ms, 0);
        }
        self.flow_gives
            .unwritten
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&run_key(project, &before.run));
        if has_person_rows {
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
        if !added_owed.is_empty() {
            for s in added_owed {
                self.owe_notice(s.to_owed(), now_ms, 0);
            }
            self.send_notices(now_ms);
        } else if !done.notices.is_empty() {
            crate::log_line!(
                "flow: {project}: owed notices could not be persisted; sending from memory"
            );
            for n in &done.notices {
                self.notice_or_owe(project, n, now_ms);
            }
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
            return Some((self.flow_set(project, before, paused, Vec::new())?, None));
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
            self.flow_set(project, before, check.after, check.taken)?,
            Some(out),
        ))
    }

    /// Takes the step from `before` to `run` of `project`'s flow, one that made no card change and took `taken`; `None`, with nothing changed,
    /// when the run is `before` no longer.
    fn flow_set(
        &self,
        project: &str,
        before: &crate::board::teams::HubFlow,
        run: FlowRuntime,
        taken: Vec<agora_mesh::flow_drive::Taken>,
    ) -> Option<crate::board::teams::FlowStepped> {
        if !self.boards.step_flow(project, &before.run, &run) {
            return None;
        }
        Some(crate::board::teams::FlowStepped {
            events: Vec::new(),
            run,
            notices: Vec::new(),
            taken,
            // A check is its own step: no message step rides with it.
            to_person: Vec::new(),
        })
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
                    let flow = sha256.and_then(|sha| self.boards.runs_by(&a.project, &sha));
                    let waited = flow.is_some_and(|flow| {
                        flow.runs.rows().iter().any(|rt| {
                            agora_mesh::flow_drive::waits_on_check(rt) && waits_on(rt, run_id)
                        })
                    });
                    !waited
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
        let mut rows = self.boards.flows(project).into_iter();
        let waiting = rows.find(|(_, f)| waits_on(&f.run, &run_id));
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
        let kept_answer = answer.clone();
        let not_taken = answer == agora_mesh::flow_drive::Checked::NotTaken;
        // How long until the machine is asked again; `None`: it is not.
        let again_ms = match &answer {
            agora_mesh::flow_drive::Checked::NotNow => Some(CHECK_AGAIN_MS),
            agora_mesh::flow_drive::Checked::NotTaken => self
                .flow_gives
                .untaken
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .again(project, &statement, &before.run, now_ms),
            _ => None,
        };
        // Asked long enough: the check still counts nowhere, and the run waits for the owner.
        let never_taken = not_taken && again_ms.is_none();
        let what = match &answer {
            agora_mesh::flow_drive::Checked::Ran { outcome: true, .. } => "passed",
            agora_mesh::flow_drive::Checked::Ran { .. } => "failed",
            agora_mesh::flow_drive::Checked::Refused(_) => "refused there",
            agora_mesh::flow_drive::Checked::NotNow => "put off there",
            agora_mesh::flow_drive::Checked::NotTaken if never_taken => {
                "refused there: its machine never took the flow"
            }
            agora_mesh::flow_drive::Checked::NotTaken => {
                "put off: its machine does not have the flow yet"
            }
            agora_mesh::flow_drive::Checked::Lost => "lost",
        };
        let mut run = before.run.clone();
        let keep = |hub: &Self| {
            hub.flow_gives
                .answers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(run_id, (project.to_string(), kept_answer.clone()));
        };
        let card = run
            .task
            .clone()
            .and_then(|task| self.boards.board_task(project, &task).ok());
        let Some(taken) = agora_mesh::flow_drive::check_answered(
            &mut run,
            &flow,
            &statement,
            kept.expires_at_ms,
            run_id,
            answer,
            card.as_ref(),
            now_ms,
        ) else {
            crate::log_line!("flow: {project}: a check's answer no run waits on, dropped");
            return;
        };
        if never_taken {
            if let Some(run) = run.run.as_mut() {
                run.paused = Some(agora_core::flow_run::Pause::Refused);
            }
            run.refused_why = Some(CheckRefusal::Untaken);
        }
        // t-15684: an answer the store does not take now is kept, not lost: nobody sends it again, and the run would wait for good.
        let Ok((key, notices)) = self.restore_board(&mut g, project, now_ms) else {
            keep(self);
            return;
        };
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        let name = statement.name.as_str();
        let checkpoint = self.boards.checkpoint(project);
        let Some(done) = self.flow_set(project, &before, run, taken) else {
            keep(self);
            return;
        };
        let bodies = flow_step_bodies(project, name, &before.by, &done.taken, now_ms);
        match self.store_board(&mut g, project, &key, bodies, (&[], None), now_ms) {
            Ok(()) => {
                crate::log_line!("flow: {project} {name}: check {what}");
                if never_taken || !not_taken {
                    self.flow_gives
                        .untaken
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clear(project, kept.sha256, before.run.task.as_deref());
                }
                // t-15712: asked again after a while, not at every pass: each time the check is written as sent.
                let card = before.run.task.as_deref();
                if let Some((again_ms, (_, now))) =
                    again_ms.zip(self.boards.flow_lane(project, &kept.sha256, card))
                {
                    self.flow_gives
                        .pending
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(
                            run_key(project, &now.run),
                            PendingGive {
                                before: now.run,
                                reference: None,
                                at_ms: now_ms,
                                until_ms: now_ms.saturating_add(again_ms),
                            },
                        );
                }
            }
            Err(e) => {
                self.boards.restore(project, checkpoint);
                keep(self);
                crate::log_line!(
                    "flow: shared board {project} not stored: {e:?}; the check's answer is kept"
                );
            }
        }
    }

    /// t-15684: the answers to checks the store did not take, given to their runs again; one still not taken is kept again.
    fn take_kept_answers(&self, now_ms: u64) {
        let kept = std::mem::take(
            &mut *self
                .flow_gives
                .answers
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for (run_id, (project, answer)) in kept {
            self.flow_check_answered(&project, run_id, answer, now_ms);
        }
    }

    /// Sends `n` to its agent, over the link to its machine, as the hub's other notices; `false`, and nothing is kept, when that machine
    /// cannot be reached. What becomes of it there is read later ([`Self::flow_notice_answered`]). `stands`: the flow `n` says stands
    /// still.
    fn flow_notice(
        &self,
        project: &str,
        n: &Notice,
        stands: Option<[u8; 32]>,
        now_ms: u64,
    ) -> bool {
        let mut owed = self.notice_of(project, n, now_ms);
        owed.stands = stands;
        self.to_leader_of_now(&mut owed);
        if !self.router().is_connected(owed.notice.node.as_str()) {
            return false;
        }
        self.owe_notice(owed, now_ms, 0);
        self.send_notices(now_ms);
        true
    }

    /// [`Self::flow_notice`], kept to be sent again when it could not be sent.
    pub(super) fn notice_or_owe(&self, project: &str, n: &Notice, now_ms: u64) {
        self.owe_notice(self.notice_of(project, n, now_ms), now_ms, 0);
        self.send_notices(now_ms);
    }

    fn is_team_leader(&self, project: &str, n: &Notice) -> bool {
        self.boards
            .team(project)
            .leader()
            .is_some_and(|(l, _)| l.agent == n.to && l.node == n.node)
    }

    fn notice_of(&self, project: &str, n: &Notice, now_ms: u64) -> agora_mesh::flow_stand::Owed {
        let mut owed = agora_mesh::flow_stand::Owed::new(n.clone(), now_ms);
        owed.project = project.to_string();
        owed.to_leader = self.is_team_leader(project, n);
        owed
    }

    /// t-17238: locks `persisted_owed` and loads/prunes `flow.owed_notices` once after hub start.
    /// Returns restored notices to re-owe *after* the caller drops the guard (avoids `persisted_owed` -> `standing` lock order).
    fn lock_owed_loaded(
        &self,
        now_ms: u64,
    ) -> (
        std::sync::MutexGuard<'_, super::flow_owed::OwedMirror>,
        Vec<agora_mesh::flow_stand::Owed>,
    ) {
        let mut mirror = self
            .flow_gives
            .persisted_owed
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if mirror.loaded {
            let mut dirty = super::flow_owed::prune_expired(&mut mirror.list, now_ms);
            super::flow_owed::prune_expired(&mut mirror.deferred, now_ms);
            let mut to_owe = Vec::new();
            if !mirror.deferred.is_empty() {
                let (ready, still_deferred): (Vec<_>, Vec<_>) = mirror
                    .deferred
                    .drain(..)
                    .partition(|s| self.boards.has(&s.project));
                mirror.deferred = still_deferred;
                for s in ready {
                    // Keep Stopped/Expired/BudgetSpent flows too: drop only when the flow was replaced or deleted.
                    let live = self
                        .boards
                        .flows(&s.project)
                        .into_iter()
                        .any(|(k, _)| super::flow_owed::hex32(&k.sha256) == s.flow_sha256);
                    if live {
                        if now_ms.saturating_sub(s.at_ms) < agora_mesh::flow_stand::OWED_MS {
                            to_owe.push(s.to_owed());
                        }
                    } else {
                        let one = s.to_owed();
                        dirty |= super::flow_owed::remove_ids(&mut mirror.list, &[one]);
                    }
                }
            }
            if dirty {
                super::flow_owed::save(self.store(), mirror.next_id, &mirror.list);
            }
            return (mirror, to_owe);
        }
        let mut read_err_logged = mirror.read_err_logged;
        let outcome = super::flow_owed::load(self.store(), &mut read_err_logged);
        mirror.read_err_logged = read_err_logged;
        let env = match outcome {
            super::flow_owed::LoadOutcome::Loaded(env) => env,
            super::flow_owed::LoadOutcome::ReadError => return (mirror, Vec::new()),
            // Per agent-305 (t-17238): unreadable row is logged once structurally, treated as empty, and overwritten on next save.
            super::flow_owed::LoadOutcome::Corrupt => {
                mirror.loaded = true;
                mirror.next_id = 1;
                super::flow_owed::save(self.store(), 1, &[]);
                return (mirror, Vec::new());
            }
        };
        mirror.loaded = true;
        mirror.next_id = env.next_id.max(1);
        if env.rows.is_empty() {
            return (mirror, Vec::new());
        }
        let before = env.rows.len();
        let mut kept = Vec::with_capacity(before);
        let mut deferred = Vec::new();
        let mut to_owe = Vec::new();
        for s in env.rows {
            if !self.boards.has(&s.project) {
                if now_ms.saturating_sub(s.at_ms) < agora_mesh::flow_stand::OWED_MS {
                    deferred.push(s.clone());
                    kept.push(s);
                }
                continue;
            }
            let live = self
                .boards
                .flows(&s.project)
                .into_iter()
                .any(|(k, _)| super::flow_owed::hex32(&k.sha256) == s.flow_sha256);
            if live && now_ms.saturating_sub(s.at_ms) < agora_mesh::flow_stand::OWED_MS {
                to_owe.push(s.to_owed());
                kept.push(s);
            }
        }
        if kept.len() != before {
            super::flow_owed::save(self.store(), mirror.next_id, &kept);
        }
        mirror.deferred = deferred;
        mirror.list = kept;
        (mirror, to_owe)
    }

    pub(super) fn owed_deferred_projects(&self) -> Vec<String> {
        let mirror = self
            .flow_gives
            .persisted_owed
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        mirror.deferred.iter().map(|s| s.project.clone()).collect()
    }

    pub(crate) fn ensure_owed_flow_notices_loaded(&self, now_ms: u64) -> bool {
        let (guard, to_owe) = self.lock_owed_loaded(now_ms);
        let loaded = guard.loaded;
        let has_deferred = !guard.deferred.is_empty();
        drop(guard);
        if has_deferred {
            self.flow_gives
                .load_again
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert(now_ms);
        }
        for owed in to_owe {
            self.owe_notice(owed, now_ms, 0);
        }
        loaded
    }

    fn clear_persisted_owed(&self, done: &[agora_mesh::flow_stand::Owed]) {
        let mut mirror = self
            .flow_gives
            .persisted_owed
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !mirror.loaded {
            return;
        }
        if super::flow_owed::remove_ids(&mut mirror.list, done) {
            super::flow_owed::save(self.store(), mirror.next_id, &mirror.list);
        }
    }

    fn owe_notice(&self, owed: agora_mesh::flow_stand::Owed, now_ms: u64, wait_ms: u64) {
        self.flow_gives
            .standing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .owe_after(owed, now_ms, wait_ms);
    }

    /// Whether `owed` is for the project's leader and another agent leads now, to whom it is addressed then.
    fn to_leader_of_now(&self, owed: &mut agora_mesh::flow_stand::Owed) -> bool {
        let team = self.boards.team(&owed.project);
        let Some((now, _)) = team.leader().filter(|_| owed.to_leader) else {
            return false;
        };
        let n = &mut owed.notice;
        let other = n.to != now.agent || n.node != now.node;
        if other {
            (n.to, n.node) = (now.agent.clone(), now.node.clone());
        }
        other
    }

    /// Sends the notices that are due, one post for each agent with all that waits for it (t-16565): a machine takes a few posts a minute
    /// from all the hub's flows together, and an agent reads what they say in the order it happened.
    fn send_notices(&self, now_ms: u64) {
        self.ensure_owed_flow_notices_loaded(now_ms);
        let lock = || {
            self.flow_gives
                .standing
                .lock()
                .unwrap_or_else(|e| e.into_inner())
        };
        let mut taken = lock().take_owed(now_ms);
        for owed in &mut taken {
            self.to_leader_of_now(owed);
        }
        let posts = lock().posts(taken, now_ms);
        for owed in posts {
            let Some(n) = owed.first().map(|o| &o.notice) else {
                continue;
            };
            let node = n.node.as_str().to_string();
            let post = CommandRequest {
                command: Some(C::MeshPost(v1::MeshPost {
                    to: n.to.as_str().to_string(),
                    body: agora_mesh::flow_stand::post_text(&owed),
                    origin: crate::ca::RESERVED_HUB_ID.to_string(),
                    from_agent: "flow".to_string(),
                    ..Default::default()
                })),
                ..Default::default()
            };
            match self.router().send(&node, post) {
                Ok(reply) => self
                    .flow_gives
                    .notices
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(NoticeSend { owed, reply }),
                Err(e) => {
                    crate::log_line!("flow: notice to {node} not sent ({:?})", e.code);
                    let mut standing = lock();
                    standing.answered(&owed);
                    for owed in owed {
                        standing.owe_after(owed, now_ms, NOTICE_RETRY_MS);
                    }
                }
            }
        }
    }

    /// t-15842: the notices routed since the last call, for their answers to be awaited outside the hub's lock.
    pub(crate) fn take_notice_sends(&self) -> Vec<NoticeSend> {
        std::mem::take(
            &mut *self
                .flow_gives
                .notices
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    /// t-15842: what the machine made of a notice (`None`: no answer in time, or its link was cut). One it had no room for is owed again;
    /// one without an answer may have arrived, so it is sent once more and no more; an agent that is gone is told nothing, unless it led
    /// the project and another agent leads it now.
    pub(crate) fn flow_notice_answered(
        &self,
        owed: Vec<agora_mesh::flow_stand::Owed>,
        resp: Option<&v1::CommandResponse>,
        now_ms: u64,
    ) {
        use v1::command_response::Result as R;
        self.flow_gives
            .standing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .answered(&owed);
        let refused = match resp.and_then(|r| r.result.as_ref()) {
            Some(R::Ok(_)) => {
                self.clear_persisted_owed(&owed);
                return;
            }
            Some(R::Err(info)) => Some(info.code.as_str()),
            None => None,
        };
        let mut given_up = Vec::new();
        for mut owed in owed {
            let node = owed.notice.node.as_str().to_string();
            let wait_ms = match refused.map(ErrorCode::parse) {
                Some(
                    ErrorCode::MeshRateLimited
                    | ErrorCode::MeshInboxFull
                    | ErrorCode::MeshUnavailable,
                ) => Some(NOTICE_AGAIN_MS),
                Some(ErrorCode::MeshRecipientUnknown) => {
                    self.to_leader_of_now(&mut owed).then_some(0)
                }
                Some(_) => None,
                None => (!std::mem::replace(&mut owed.resent, true)).then_some(0),
            };
            let next = if wait_ms.is_some() {
                "sent again"
            } else {
                "given up"
            };
            let why = refused.unwrap_or("no answer");
            crate::log_line!("flow: notice to {node} not taken ({why}), {next}");
            if let Some(wait_ms) = wait_ms {
                self.owe_notice(owed, now_ms, wait_ms);
            } else {
                given_up.push(owed);
            }
        }
        if !given_up.is_empty() {
            self.clear_persisted_owed(&given_up);
        }
    }

    /// S3d-3b-2: tells `project`'s leader that `task`'s give waits on plan limits, once for the task (t-6571): an agent that stops and
    /// starts again, so the give waits for an agent in between, does not tell it twice, and a later task that waits is told too. It is
    /// used up only when a post went; with none, it is tried again [`SPENT_RETRY_MS`] later. Its look and its mark take `spent_told`
    /// apart: only [`flow_give`](Self::flow_give) calls it, under the hub's lock, so no other call runs between them.
    fn tell_spent(
        &self,
        project: &str,
        sha256: [u8; 32],
        statement: &v1::FlowStatement,
        task: &str,
        now_ms: u64,
    ) {
        let key = (project.to_string(), sha256, task.to_string());
        let told =
            |told: &HashMap<RunKey, u64>| told.get(&key).is_some_and(|again| now_ms < *again);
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
            let notice = Notice {
                to: leader.agent,
                node: leader.node,
                flow: statement.name.clone(),
                task: Some(task.to_string()),
                text: agora_mesh::flow_drive::spent_notice(task),
            };
            went |= self.flow_notice(project, &notice, None, now_ms);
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
    /// spent, by the readings of the project's plan-limit view: the project shares its plan limits, the machine shares its readings, and
    /// the newest reading of any of the route's windows is critical or exhausted and has not reset. Nothing known is not spent.
    fn route_spent(
        &self,
        g: &Inner,
        project: &str,
        node: &str,
        agent: &crate::projection::AgentView,
        now_ms: u64,
    ) -> bool {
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
        crate::quota_view::spent(&rows.rows, &route, &agent.kind, now_ms)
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
        self.flow_set(project, before, paused, Vec::new())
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
            .filter(|(p, _, _)| p == project)
            .map(|(_, sha, _)| *sha)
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
        // t-15684: nor is one whose machine refused this very give while another agent of the slot has not; one whose machine could
        // not take it yet comes after those asked less often.
        let id_of =
            |i: &AgentIdentity| crate::projection::qualified(i.node.as_str(), i.agent.as_str());
        let candidates: Vec<String> = reachable.iter().map(|(i, _)| id_of(i)).collect();
        // t-15712: the agent that left this review without a word, while it is not to be asked again yet.
        let left = self
            .flow_gives
            .spaced
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .holds(project, kept.sha256, &give.after, now_ms)
            .then_some(before.run.given_agent.as_deref())
            .flatten();
        let askable: Vec<String> = reachable
            .iter()
            .filter(|(i, _)| !left.is_some_and(|agent| agent == id_of(i)))
            .filter(|(i, a)| !self.route_spent(g, project, i.node.as_str(), a, now_ms))
            .map(|(i, _)| id_of(i))
            .collect();
        let busy = reachable
            .iter()
            .filter(|(_, a)| in_a_turn(a.state))
            .map(|(i, _)| id_of(i))
            .collect();
        let target = {
            let mut asked = self
                .flow_gives
                .asked
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let asked = asked
                .entry(run_key(project, &before.run))
                .and_modify(|a| {
                    if a.enabled != kept.version || !a.before.same_run(&before.run) {
                        *a = Asked::new(&before.run, kept.version);
                    }
                })
                .or_insert_with(|| Asked::new(&before.run, kept.version));
            if candidates.iter().all(|c| asked.refused.contains(c)) {
                asked.refused.clear();
            }
            asked.note.clone_from(&give.note);
            asked.after.clone_from(&give.after.run);
            asked.candidates = candidates;
            asked.askable = askable;
            asked.in_a_turn = busy;
            let target = reachable
                .iter()
                .filter(|(i, _)| !asked.refused.contains(&id_of(i)))
                .filter(|(i, _)| asked.askable.contains(&id_of(i)))
                .min_by_key(|(i, _)| asked.rank(&id_of(i)))
                .map(|(i, _)| *i);
            if let Some(target) = target {
                asked.last = id_of(target);
            }
            target
        };
        let Some(target) = target else {
            if reachable.is_empty() {
                self.give_waits(project, name, &give.task, "agent");
            } else if left.is_some() {
                self.give_waits(project, name, &give.task, "again");
            } else {
                self.give_waits(project, name, &give.task, "plan_limit");
                self.tell_spent(project, kept.sha256, statement, &give.task, now_ms);
            }
            return;
        };
        let (node, agent) = (target.node.as_str(), target.agent.as_str());
        let mut after = give.after.clone();
        after.given_agent = Some(id_of(target));
        let bound = crate::dispatch_ref::FlowBound {
            sha256: kept.sha256,
            statement: kept.statement.clone(),
            before: before.run.clone(),
            after,
            taken: give.taken.clone(),
            reopen: give.reopen,
            stood: give.stood,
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
                let wait_ms = self
                    .note_asked(project, &before.run, Asked::note_put_off)
                    .unwrap_or(GIVE_RETRY_MS);
                self.flow_gives
                    .pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(
                        run_key(project, &before.run),
                        PendingGive {
                            before: before.run.clone(),
                            reference: None,
                            at_ms: now_ms,
                            until_ms: now_ms + wait_ms,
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
            .remove(&(project.to_string(), kept.sha256, give.task.clone()));
        crate::log_line!(
            "flow: {project} {name}: task {}: given to {node}/{agent}, waiting for its claim",
            give.task
        );
        self.flow_gives
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                run_key(project, &before.run),
                PendingGive {
                    before: before.run.clone(),
                    reference: Some(reference.clone()),
                    at_ms: now_ms,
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

    /// t-15684: notes what the agent asked last answered to the give of the run `before`, as `note` says; `None` when the run has left
    /// that give.
    fn note_asked<T>(
        &self,
        project: &str,
        before: &FlowRuntime,
        note: impl FnOnce(&mut Asked) -> T,
    ) -> Option<T> {
        self.flow_gives
            .asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&run_key(project, before))
            .filter(|a| a.before.same_run(before))
            .map(note)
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
    /// reference is spent (its claim's provenance verified only on a done answer). A refusal goes to another agent of the slot; once every
    /// one that ran has refused, it pauses that run, refused, once, while it is still the run stored. A give that may go later goes to
    /// another agent too, and to the same one again after [`GIVE_RETRY_MS`] and longer.
    pub(crate) fn flow_give_answered(
        &self,
        project: &str,
        reference: &[u8],
        before: &FlowRuntime,
        answer: GiveAnswer,
        now_ms: u64,
    ) {
        self.dispatch_answered(reference, answer == GiveAnswer::Done);
        if answer == GiveAnswer::Unclaimed {
            self.give_back_unclaimed(project, before, reference, now_ms);
        }
        let mut g = self.lock();
        let next = {
            let mut pending = self
                .flow_gives
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let key = run_key(project, before);
            // An answer to a give the runner no longer waits on says nothing: the give sent after it is answered for itself.
            if pending
                .get(&key)
                .is_none_or(|p| p.reference.as_deref() != Some(reference))
            {
                return;
            }
            pending.remove(&key);
            // t-15684: put off, another agent of the slot is asked at once, and the same one after a while; refused, another one is
            // asked, and only with none left does the run wait for the owner.
            match answer {
                GiveAnswer::Done => false,
                GiveAnswer::Wait | GiveAnswer::Unclaimed => {
                    let wait_ms = self
                        .note_asked(project, before, Asked::note_put_off)
                        .unwrap_or(GIVE_RETRY_MS);
                    pending.insert(
                        key,
                        PendingGive {
                            before: before.clone(),
                            reference: None,
                            at_ms: now_ms,
                            until_ms: now_ms + wait_ms,
                        },
                    );
                    false
                }
                GiveAnswer::Refused(..) => self
                    .note_asked(project, before, Asked::note_refused)
                    .unwrap_or(false),
            }
        };
        let GiveAnswer::Refused(code, why) = answer else {
            return;
        };
        if next {
            crate::log_line!(
                "flow: {project}: the give was refused there ({code:?}); another agent of the slot is asked"
            );
            return;
        }
        if self.superseded().is_some() {
            return;
        }
        let Some((_, mut flow)) = self.boards.flow_stands(project, before) else {
            return;
        };
        let now = flow.run.clone();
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
        // Amendment F: this hub would still take the report back, so the machine said it: most likely one of an earlier release, which claims
        // no card in Review (or its copy of the board is behind).
        let work = before
            .task
            .as_deref()
            .filter(|_| code == ErrorCode::TaskNotOpen && g.view.review_projects.contains(project));
        let earlier = work.is_some_and(|task| {
            self.flow_report_is_current(&g.view, project, task, before)
                && self.boards.flow_report(project, task) == before.run.as_ref().map(|r| r.report)
        });
        flow.run.refused_why = match code {
            ErrorCode::FlowPolicyOff => Some(CheckRefusal::NotAllowed),
            _ if earlier => Some(CheckRefusal::Earlier),
            _ => None,
        };
        let checkpoint = self.boards.checkpoint(project);
        crate::log_line!(
            "flow: {project}: the give was refused there ({code:?}{}); the run waits for the owner",
            if why.is_empty() {
                String::new()
            } else {
                format!(", policy {why}")
            }
        );
        if !self.boards.step_flow(project, &now, &flow.run) {
            return;
        }
        if let Err(e) = self.store_board(&mut g, project, &key, Vec::new(), (&[], None), now_ms) {
            self.boards.restore(project, checkpoint);
            crate::log_line!("flow: shared board {project} not stored: {e:?}");
        }
    }

    /// t-18337: the revision of the claim of `task` that the give with the reference of `digest` (SHA-256, in hex) made, while its flow has
    /// the card in hand and no later give of it was claimed. Whether it still holds the card is the release's to check.
    pub(super) fn claim_of_give(&self, project: &str, task: &str, digest: &str) -> Option<u64> {
        self.boards
            .runs_of(project)
            .iter()
            .filter_map(|(_, flow)| flow.deliveries.get(task))
            .find(|d| {
                d.digest
                    .is_some_and(|d| crate::board::teams::hex(&d) == digest)
            })
            .map(|d| d.claim)
    }

    /// t-18337: the machine gave up on the claim of the give that carried `reference` and typed nothing. If the claim was stored here all
    /// the same, the card goes back at that very claim, as a machine gives back a prompt its agent could not take.
    fn give_back_unclaimed(
        &self,
        project: &str,
        before: &FlowRuntime,
        reference: &[u8],
        now_ms: u64,
    ) {
        let digest = crate::board::teams::hex(&digest_of(reference));
        let mut cards = [&before.task, &before.review_task].into_iter().flatten();
        let made = cards.find_map(|task| {
            let claim = self.claim_of_give(project, task, &digest)?;
            let holder = self.boards.board_task(project, task).ok()?.owner?;
            Some((task, holder.as_str().to_owned(), claim))
        });
        let Some((task, holder, claim)) = made else {
            return;
        };
        let Some((node, agent)) = holder.split_once('/') else {
            return;
        };
        crate::log_line!(
            "flow: {project}: task {task}: {holder} never heard of its claim {claim}; given back"
        );
        let answer = self.board_call(
            node,
            &v1::BoardCall {
                project_id: project.to_owned(),
                from_agent: agent.to_owned(),
                tool: "task_dispatch_release".into(),
                arguments_json: serde_json::json!({
                    "task_id": task, "claim_revision": claim.to_string(),
                })
                .to_string(),
                dispatch_failure_reason: v1::DispatchFailureReason::Refused as i32,
                ..Default::default()
            },
            now_ms,
        );
        for notice in &answer.notices {
            crate::server::board_notice(self, notice);
        }
    }

    /// The machine of `agent` gives `task` back before its prompt went out, and nobody said no to the card: the run that gave it stands at
    /// that give again. Set in the boards only: the caller stores it with the card's release, or puts the boards back. Why decides the rest:
    /// - `FlowStopped` (t-16033: its `flow` policy, the agent's mode, the device the flow was started on): the run is paused as refused, and
    ///   the owner enabling the flow gives the card once more. Said of a give claimed under an earlier start of the flow (t-18337), it is
    ///   that start's end: not paused, and the start in force gives the card again.
    /// - `Expired`, or this hub's own end is past (t-16103): not paused. Only the runner ends the flow, at the end this hub holds. A machine
    ///   whose clock is ahead, or that still keeps an earlier end, does not end it; it refuses the next give before any claim, so the hub
    ///   asks again later and later.
    /// - `Refused` (t-16122: the agent could not take the prompt, its queue full): not paused. The give's answer says whether it goes to
    ///   another agent, or to this one later ([`Self::untyped_give_waits`]).
    ///
    /// A review comes back this way only when refused or never delivered: a reviewer that left it is followed by the next one (t-15675).
    /// Returns the flow whose run it was, and whether it was paused.
    pub(super) fn put_at_untyped_give(
        &self,
        project: &str,
        task: &str,
        agent: &str,
        why: v1::DispatchFailureReason,
        revision: u64,
        now_ms: u64,
    ) -> Option<([u8; 32], bool)> {
        use v1::DispatchFailureReason::{FlowStopped, NotDelivered, Refused};
        let (kept, mut flow) = self.boards.flows(project).into_iter().find(|(_, flow)| {
            let review = matches!(why, Refused | NotDelivered)
                && flow.run.review_task.as_deref() == Some(task);
            flow.run.state == FlowState::Enabled
                && (flow.run.task.as_deref() == Some(task) || review)
                && flow.run.given_agent.as_deref() == Some(agent)
        })?;
        let before = flow.run.clone();
        let read = self.flow_read(project, &kept)?;
        flow.run.run.as_ref().filter(|r| r.paused.is_none())?;
        if why == NotDelivered {
            let mut d = self
                .boards
                .runs_by(project, &kept.sha256)?
                .deliveries
                .remove(task)?;
            let run = flow.run.run.as_mut()?;
            let review = run.given_to == agora_core::flow_run::Holder::Review;
            // The owner's decision or the deadline may precede the next pass of the runner.
            if now_ms >= kept.expires_at_ms {
                return None;
            }
            if review {
                let work = self
                    .boards
                    .board_task(project, before.task.as_deref()?)
                    .ok()?;
                use agora_mesh::broker::TaskStatus::{Done, Review};
                // On a board without Review the reported work is done and still its agent's; what the person marks done is nobody's.
                let reported = work.status == Review || work.status == Done && work.owner.is_some();
                let decided = work
                    .review
                    .is_some_and(|r| r.metadata.state() != v1::TaskReviewState::Pending);
                if !reported || decided || work.fields.is_some_and(|f| f.archived) {
                    return None;
                }
            }
            if d.claim != revision
                || d.again >= 3
                || review != (before.review_task.as_deref() == Some(task))
                || !run.undelivered(&read.flow, d.step, d.text, d.tail)
            {
                return None;
            }
            d.again += 1;
            d.retry = d.reason.is_some();
            return self
                .boards
                .step_with_delivery(project, &before, &flow.run, |f| {
                    f.deliveries.insert(task.to_owned(), d);
                })
                .then_some((kept.sha256, false));
        }
        let gave = self.gave_from(project, agent, &flow.run);
        let run = flow.run.run.as_mut()?;
        match gave {
            // The very run the give's answer names, so the wait of that answer holds.
            Some(gave) if why == Refused && just_gave(&read.flow, &gave.after, run) => {
                flow.run = gave.before;
            }
            gave => {
                if !agora_core::flow_run::give_again(&read.flow, run) {
                    return None;
                }
                // After a restart the hub no longer holds what it gave: `give_again` read the note from the run.
                if let Some(gave) = gave.filter(|gave| gave.after.step == run.step) {
                    run.carried = gave.note;
                }
            }
        }
        let earlier_start = || {
            let runs = self.boards.runs_by(project, &kept.sha256);
            runs.as_ref()
                .and_then(|f| f.deliveries.get(task))
                .is_some_and(|d| d.claim == revision && d.start.is_some_and(|s| s != kept.version))
        };
        let paused = why == FlowStopped && now_ms < kept.expires_at_ms && !earlier_start();
        if paused {
            flow.run.run.as_mut()?.paused = Some(agora_core::flow_run::Pause::Refused);
            flow.run.refused_why = Some(CheckRefusal::NotAllowed);
        }
        self.boards
            .step_with_delivery(project, &before, &flow.run, |f| {
                if let Some(d) = f.deliveries.get_mut(task).filter(|d| d.claim == revision) {
                    d.retry = d.reason.is_some();
                }
            })
            .then_some((kept.sha256, paused))
    }

    /// The last give of the flow of `run`, when it went to `agent` and `run` waits for its card, at whichever wait ([`just_gave`]). `None`
    /// after a restart.
    fn gave_from(&self, project: &str, agent: &str, run: &FlowRuntime) -> Option<Gave> {
        use agora_core::flow_run::Phase;
        let phase = &run.run.as_ref()?.phase;
        if !matches!(phase, Phase::Given { .. } | Phase::Waiting { .. }) {
            return None;
        }
        let asked = self
            .flow_gives
            .asked
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let asked = asked.get(&run_key(project, run))?;
        let same = asked.last == agent
            && asked.before.task == run.task
            && asked.before.review_task == run.review_task;
        let after = asked.after.clone().filter(|_| same)?;
        Some(Gave {
            before: FlowRuntime {
                used: run.used.clone(),
                state: run.state,
                stopped: run.stopped.clone(),
                ..asked.before.clone()
            },
            after,
            note: asked.note.clone(),
        })
    }

    /// t-16122: the give of the flow `sha256` whose agent could not take the prompt is asked again as its answer says. With that answer
    /// already read, or no longer waited for since the run had moved on, the agent counts as put off here: another one of the slot is asked,
    /// or this one after a while.
    pub(super) fn untyped_give_waits(
        &self,
        project: &str,
        sha256: [u8; 32],
        task: &str,
        now_ms: u64,
    ) {
        let runs = self.boards.runs_by(project, &sha256).map(|flow| flow.runs);
        let Some(run) = runs.and_then(|runs| runs.lane_of(task)) else {
            return;
        };
        let mut pending = self
            .flow_gives
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let key = run_key(project, &run);
        if pending.get(&key).is_some_and(|p| p.before.same_run(&run)) {
            return;
        }
        let wait_ms = self
            .note_asked(project, &run, Asked::note_put_off)
            .unwrap_or(GIVE_RETRY_MS);
        pending.insert(
            key,
            PendingGive {
                before: run,
                reference: None,
                at_ms: now_ms,
                until_ms: now_ms + wait_ms,
            },
        );
    }

    /// The run [`Self::put_at_untyped_give`] paused is stored: said in the log.
    pub(super) fn paused_at_untyped_give(&self, project: &str, task: &str) {
        crate::log_line!(
            "flow: {project}: task {task}: its machine no longer allows the give (flow.policy_off); the run waits for the owner"
        );
    }

    /// t-15895: how long the machine of the reviewer that `run` waits for was not connected, since it got the review.
    fn reviewer_away(
        &self,
        project: &str,
        sha256: [u8; 32],
        run: &FlowRuntime,
        now_ms: u64,
    ) -> u64 {
        let (Some(task), Some(review), Some(agent)) =
            (&run.task, &run.review_task, &run.given_agent)
        else {
            return 0;
        };
        let here = agent
            .split_once('/')
            .is_none_or(|(node, _)| self.router.is_connected(node));
        self.flow_gives
            .review_away
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .count(project, sha256, (task, review), here, now_ms)
    }

    /// t-6269 S3b-3: whether `project`'s shared flow is about to give card `task`: enabled, its run unpaused and standing at a `give` step
    /// not made yet, with that card (or its review task) in hand. Such a card is claimed only with the give's reference.
    pub(super) fn flow_gives_next(
        &self,
        view: &crate::projection::View,
        project: &str,
        task: &str,
    ) -> bool {
        let review_on = view.review_projects.contains(project);
        // ADR-0169 Amendment D: any flow in force (a card is in one run only).
        self.boards
            .flows(project)
            .iter()
            .any(|(kept, flow)| self.gives_next(project, review_on, kept, flow, task))
    }

    /// t-17069: whether a flow of `project` goes on with card `task` when the person returns its work
    /// ([`agora_mesh::flow_drive::keeps_returned`]).
    pub(super) fn flow_keeps_returned(&self, project: &str, task: &str) -> bool {
        self.boards.flows(project).iter().any(|(kept, flow)| {
            flow.run.task.as_deref() == Some(task)
                && stored_statement(&kept.statement)
                    .and_then(|s| agora_core::flow::parse(&s.flow).ok())
                    .is_some_and(|f| agora_mesh::flow_drive::keeps_returned(&f, &flow.run, task))
        })
    }

    /// t-17069: whether a flow of `project` goes on with card `task` when the person takes it back from its agent
    /// ([`agora_mesh::flow_drive::keeps_taken_back`]).
    pub(super) fn flow_keeps_taken_back(&self, project: &str, task: &str) -> bool {
        self.boards.flows(project).iter().any(|(kept, flow)| {
            flow.run.task.as_deref() == Some(task)
                && stored_statement(&kept.statement)
                    .and_then(|s| agora_core::flow::parse(&s.flow).ok())
                    .is_some_and(|f| agora_mesh::flow_drive::keeps_taken_back(&f, &flow.run, task))
        })
    }

    fn gives_next(
        &self,
        project: &str,
        review_on: bool,
        kept: &KeptFlow,
        flow: &crate::board::teams::HubFlow,
        task: &str,
    ) -> bool {
        let rt = &flow.run;
        if rt.task.as_deref() != Some(task) && rt.review_task.as_deref() != Some(task) {
            return false;
        }
        stored_statement(&kept.statement)
            .and_then(|s| agora_core::flow::parse(&s.flow).ok())
            .is_some_and(|f| self.boards.flow_keeps(project, review_on, &f, rt, task))
    }

    /// Reopen only a report that came from the task assignment recorded by this flow run. On a board with Review (Amendment F) the board
    /// then asks for the report's number too; a report whose GitHub draft waits for the owner stays.
    pub(super) fn flow_report_is_current(
        &self,
        view: &crate::projection::View,
        project: &str,
        task: &str,
        flow: &FlowRuntime,
    ) -> bool {
        let review_on = view.review_projects.contains(project);
        let current = flow
            .run
            .as_ref()
            .filter(|run| !review_on || run.report != 0)
            .and_then(|run| run.task_claim_revision)
            .is_some_and(|revision| {
                view.tasks
                    .get(&format!("{project}/{task}"))
                    .is_some_and(|row| {
                        (review_on || row.done) && row.assignment_revision == Some(revision)
                    })
            });
        // The draft is looked for only where a no may take the report back: the run got one, or its reviewer may still say it.
        let may_go_back = || {
            flow.run.as_ref().is_some_and(|run| {
                run.refused || run.given_to == agora_core::flow_run::Holder::Review
            }) && !self.github_draft_waits(project, task)
        };
        current && (!review_on || may_go_back())
    }

    /// S3d-3b: whether a claim carrying a flow's give reference bound to `bound` may go on, under the hub's lock: the flow it gave under
    /// is still the one enabled on `project`, and its run is still the one it gave from (stopped, replaced or moved on: the claim is
    /// refused, `flow.not_enabled`, and nothing moves). So is one made under an earlier statement of the owner's: the flow was enabled again
    /// since, and the next pass gives to an agent this one names (t-15713). So is one whose work the person accepted or returned in between (t-15725): the
    /// next pass reads the decision.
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
        let work = bound.after.task.as_deref().unwrap_or_default();
        let work = self.boards.board_task(project, work).ok();
        bound.stood == agora_mesh::flow_drive::Stood::of(work.as_ref())
            && self
                .boards
                .flow_stands(project, &bound.before)
                .is_some_and(|(kept, flow)| {
                    kept.sha256 == bound.sha256
                        && kept.statement == bound.statement
                        && flow.run.state == FlowState::Enabled
                        && pinned_of(&kept.statement).is_none_or(|enable| {
                            stored_statement(&kept.statement).is_some_and(|statement| {
                                self.pins_hold(g, project, &statement, &enable, now_ms)
                                    .is_ok()
                            })
                        })
                })
    }

    /// The name of the flow of the give `bound`.
    pub(super) fn flow_name(
        &self,
        project: &str,
        bound: &crate::dispatch_ref::FlowBound,
    ) -> Option<String> {
        let (kept, _) = self.boards.flow_by(project, &bound.sha256)?;
        Some(stored_statement(&kept.statement)?.name)
    }

    /// t-17069: whether the flow of the give `bound`, by its name, was the last one to have the card before this run
    /// ([`agora_mesh::flow_drive::had_it_last`]); `lines` is the card's history, the newest first.
    pub(super) fn flow_had_it_last<'a>(
        &self,
        project: &str,
        bound: &crate::dispatch_ref::FlowBound,
        lines: impl Iterator<Item = &'a v1::TaskHistoryEntry>,
    ) -> bool {
        let Some(name) = self.flow_name(project, bound) else {
            return false;
        };
        let lines = lines.map(|e| (e.actor_agent_id.as_str(), e.text.as_str()));
        agora_mesh::flow_drive::had_it_last(lines, &name, &bound.taken)
    }

    /// S3d-3b: the claim of a flow's give is made with `reference` (at `claim_revision`, when the board numbered it): the run with the
    /// give in it is set, and the history of the steps it took is `project`'s to store with the claim (`by`: who enabled it), with a line on
    /// `closed`, the refused review task closed with it (t-15676).
    pub(super) fn flow_claimed(
        &self,
        project: &str,
        bound: &crate::dispatch_ref::FlowBound,
        (claim_revision, reference): (Option<u64>, &[u8]),
        closed: Option<&str>,
        given_back: &mut Option<String>,
        now_ms: u64,
    ) -> Vec<Body> {
        let Some((kept, flow)) = self.boards.flow_stands(project, &bound.before) else {
            return Vec::new();
        };
        let name = stored_statement(&kept.statement)
            .map(|s| s.name)
            .unwrap_or_default();
        let mut run = bound.after.clone();
        if let (Some(run), Some(revision)) = (run.run.as_mut(), claim_revision) {
            run.record_claim_revision(revision);
        }
        // The very run the give left from: the claim was let through on it ([`Self::flow_claim_holds`]), under the same lock.
        if !self
            .boards
            .step_with_delivery(project, &bound.before, &run, |f| {
                let (Some(state), Some(claim)) = (&run.run, claim_revision) else {
                    return;
                };
                let task = match state.given_to {
                    agora_core::flow_run::Holder::Task => &run.task,
                    agora_core::flow_run::Holder::Review => &run.review_task,
                };
                if let Some(task) = task {
                    let prior = f.deliveries.remove(task);
                    let again = prior.as_ref().map_or(0, |d| d.again);
                    if given_back.is_none() {
                        *given_back = prior
                            .filter(|d| d.retry && d.step == state.step)
                            .and_then(|d| d.reason);
                    }
                    f.deliveries.insert(
                        task.clone(),
                        crate::board::teams::Delivery {
                            claim,
                            step: state.step,
                            again,
                            reason: given_back.clone(),
                            retry: false,
                            text: bound.note.as_ref().is_some_and(|n| n.text.is_some()),
                            tail: bound.note.as_ref().is_some_and(|n| n.tail.is_some()),
                            start: Some(kept.version),
                            digest: Some(digest_of(reference)),
                        },
                    );
                }
            })
        {
            return Vec::new();
        }
        let mut bodies = flow_step_bodies(project, &name, &flow.by, &bound.taken, now_ms);
        if let Some(review) = closed {
            bodies.push(super::task_history::history(
                project,
                review,
                v1::TaskHistoryKind::Archived,
                now_ms,
                &flow.by,
                &format!("flow:{name}"),
                "",
                "",
            ));
        }
        bodies
    }
}
