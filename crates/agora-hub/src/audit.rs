//! The audit trail (ADR-0049): who did what, where, and how it ended. Every routed command, sign-in, and change to the team is a row.
//! Terminal bytes and message bodies are never in it, only that something happened (ADR-0022). Rows are append-only, held by
//! triggers in the database itself (see `store.rs`), so no command and no bug in the hub can edit or delete one.

use agora_protocol::v1::{
    self, command_request::Command as C, command_response, ApprovalResolve, ApprovalScope,
    CommandResponse,
};
use rusqlite::{params, OptionalExtension};

use crate::projection::{qualified, split_key, View};
use crate::store::{SqliteStore, StoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub at_ms: u64,
    pub who: String,
    /// The session that did it (L16): a short id of its token, `""` for the hub itself and for rows written before.
    pub session: String,
    pub action: String,
    pub node: String,
    pub outcome: String,
    pub project_id: String,
    pub agent_id: String,
    pub requested_device_id: String,
    pub signer_verified: bool,
    /// ADR-0088: the forward a `preview.enter` row is about (`""` for every other row).
    pub forward_id: String,
    /// ADR-0088: that forward's port, once the hub knew it (`0`: none).
    pub port: u16,
}

/// Fixed approval metadata captured while the request is still in the hub's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ApprovalDecision {
    action: &'static str,
    outcome: &'static str,
}

impl ApprovalDecision {
    fn new(action: &str, decision: &ApprovalResolve) -> Option<Self> {
        // Keep this vocabulary aligned with the web approval cards' askKind. Only these words go to SQLite.
        let action = match action {
            "agent.start" | "agent.start.remote" => "approval.decision.start",
            "agent.skip_permissions" => "approval.decision.skip",
            action => match action
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_lowercase()
                .as_str()
            {
                "run_command" | "bash" | "shell" | "execute" | "exec" | "run" | "command"
                | "terminal" => "approval.decision.run",
                "edit" | "write" | "write_file" | "edit_file" | "multiedit" | "apply_patch"
                | "patch" | "notebookedit" | "str_replace" => "approval.decision.edit",
                "read" | "read_file" | "view" => "approval.decision.read",
                "fetch" | "webfetch" | "web_fetch" => "approval.decision.fetch",
                "delete" | "delete_file" | "remove" | "rm" => "approval.decision.delete",
                _ => "approval.decision.other",
            },
        };
        let outcome = match (
            decision.approved,
            ApprovalScope::try_from(decision.scope).ok()?,
        ) {
            (false, _) => "denied",
            (true, ApprovalScope::Always) => "allowed_always",
            (true, ApprovalScope::Once | ApprovalScope::Unspecified) => "allowed_once",
        };
        Some(Self { action, outcome })
    }

    /// K18: the same row for a decision the machine reported (`ApprovalResolved`), from the request's action as the hub's view holds
    /// it and the reported answer and scope.
    pub(crate) fn from_resolved(action: &str, approved: bool, scope: i32) -> Option<Self> {
        Self::new(
            action,
            &ApprovalResolve {
                approved,
                scope,
                ..ApprovalResolve::default()
            },
        )
    }
}

/// K18: a signed decision the machine reported, as its marked row will say it (`crate::late_decisions`). `at_ms` is the report's
/// time; `signer_device_id` is the device the machine names, written as it is and never counted as verified by the hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReportedDecision {
    pub(crate) at_ms: u64,
    pub(crate) node: String,
    pub(crate) decision: ApprovalDecision,
    pub(crate) project_id: String,
    pub(crate) agent_id: String,
    pub(crate) signer_device_id: String,
}

#[derive(Default)]
pub(crate) struct Target<'a> {
    pub node: &'a str,
    pub(crate) approval_decision: Option<ApprovalDecision>,
    /// K18: `<node>/<approval id>` of a routed decision, so the hub remembers it was routed.
    approval_key: String,
    project_id: String,
    agent_id: String,
    requested_device_id: String,
    forward_id: String,
    port: u16,
}

/// A routed command whose first audit insert failed. Keep the original target
/// until its answer can append one complete row with the original send time.
pub(crate) struct MissingRow {
    at_ms: u64,
    who: String,
    session: String,
    action: String,
    log_action: String,
    node: String,
    project_id: String,
    agent_id: String,
    requested_device_id: String,
    forward_id: String,
    port: u16,
    approval_key: Option<String>,
    pending_decision: Option<i64>,
    decision: Option<ApprovalDecision>,
}

pub(crate) enum MissingRecorded {
    Complete,
    FinishFailed,
}

#[derive(Clone, Copy)]
pub(crate) enum MissingAnswer<'a> {
    Response {
        response: &'a CommandResponse,
        fresh: bool,
        decision: Option<ApprovalDecision>,
        at_ms: u64,
    },
    Error(&'a str),
}

impl MissingAnswer<'_> {
    pub(crate) fn ending(self) -> crate::late_decisions::Ending {
        use crate::late_decisions::Ending;
        match self {
            Self::Response { response, .. } => match &response.result {
                Some(command_response::Result::Err(info)) => Ending::of(&info.code),
                _ => Ending::Ok,
            },
            Self::Error(code) => Ending::of(code),
        }
    }
}

impl MissingRow {
    pub(crate) fn new(
        at_ms: u64,
        who: &str,
        session: &str,
        action: &str,
        log_action: &str,
        target: &Target<'_>,
    ) -> Self {
        Self {
            at_ms,
            who: who.to_owned(),
            session: session.to_owned(),
            action: action.to_owned(),
            log_action: log_action.to_owned(),
            node: target.node.to_owned(),
            project_id: target.project_id.clone(),
            agent_id: target.agent_id.clone(),
            requested_device_id: target.requested_device_id.clone(),
            forward_id: target.forward_id.clone(),
            port: target.port,
            approval_key: target
                .approval_decision
                .filter(|_| !target.approval_key.is_empty())
                .map(|_| target.approval_key.clone()),
            pending_decision: None,
            decision: target.approval_decision,
        }
    }

    /// A failed insert still represents a forwarded decision to the in-memory
    /// tracker. Reserve a negative id so a machine report waits for its answer.
    pub(crate) fn hold_report(&mut self, store: &SqliteStore, id: i64) {
        if let Some(key) = &self.approval_key {
            store.late_decisions().sent(key, id);
            self.pending_decision = Some(id);
        }
    }

    pub(crate) fn log_action(&self) -> &str {
        &self.log_action
    }

    /// [`Self::record`], and what of it could not be written is counted as lost.
    pub(crate) fn record_or_note(
        &self,
        store: &SqliteStore,
        answer: MissingAnswer<'_>,
        loss: &crate::hub::AuditLoss,
    ) {
        let ending = answer.ending();
        match self.record(store, answer) {
            Ok(MissingRecorded::Complete) => {}
            Ok(MissingRecorded::FinishFailed) => loss.note(&self.log_action, "outcome_missing"),
            Err(_) => {
                loss.note(&self.log_action, "row_missing");
                if self.abandon(store, ending) {
                    loss.note(&self.log_action, "report_missing");
                }
            }
        }
    }

    pub(crate) fn record(
        &self,
        store: &SqliteStore,
        answer: MissingAnswer<'_>,
    ) -> Result<MissingRecorded, StoreError> {
        // Replay the normal sent and finish steps. The first one keeps the
        // original send time; the second preserves signer_verified and the
        // separate approval-decision row on a fresh accepted command.
        let id = self.record_sent(store)?;
        let audit = Audit::new(store);
        let finished = match answer {
            MissingAnswer::Response {
                response,
                fresh,
                decision,
                at_ms,
            } => audit.finish_response(id, response, fresh, decision, at_ms),
            MissingAnswer::Error(code) => audit.finish(id, code),
        };
        Ok(if finished.is_ok() {
            MissingRecorded::Complete
        } else {
            MissingRecorded::FinishFailed
        })
    }

    /// The one row of a command the hub answered itself, with the time it did.
    pub(crate) fn record_whole(&self, store: &SqliteStore, outcome: &str) -> ImmediateAuditWrite {
        let target = Target {
            approval_decision: self.decision,
            approval_key: self.approval_key.clone().unwrap_or_default(),
            ..self.target()
        };
        Audit::new(store).record_target_immediate(
            &self.session,
            self.at_ms,
            &self.who,
            &self.action,
            outcome,
            &target,
        )
    }

    fn target(&self) -> Target<'_> {
        Target {
            node: &self.node,
            project_id: self.project_id.clone(),
            agent_id: self.agent_id.clone(),
            requested_device_id: self.requested_device_id.clone(),
            forward_id: self.forward_id.clone(),
            port: self.port,
            ..Target::default()
        }
    }

    /// The row that says `sent`, with the time the command was sent.
    pub(crate) fn record_sent(&self, store: &SqliteStore) -> Result<i64, StoreError> {
        let id = Audit::new(store).record_target(
            &self.session,
            self.at_ms,
            &self.who,
            &self.action,
            "sent",
            &self.target(),
        )?;
        if let Some(key) = &self.approval_key {
            let mut decisions = store.late_decisions();
            if let Some(pending) = self.pending_decision {
                decisions.replace_row(pending, id);
            } else {
                decisions.sent(key, id);
            }
        }
        Ok(id)
    }

    /// If even the final row cannot be kept, free the pending decision. A
    /// machine's own report can still be written as such, if there is one.
    pub(crate) fn abandon(
        &self,
        store: &SqliteStore,
        ending: crate::late_decisions::Ending,
    ) -> bool {
        let Some(id) = self.pending_decision else {
            return false;
        };
        // A lost node's later report is late even if both row writes failed.
        // An answered command without a row leaves the report as the only evidence.
        let report = store.late_decisions().answered(
            id,
            if ending == crate::late_decisions::Ending::Lost {
                ending
            } else {
                crate::late_decisions::Ending::Refused
            },
        );
        report
            .is_some_and(|(mark, report)| Audit::new(store).write_reported(mark, &report).is_err())
    }
}

enum Resource<'a> {
    Machine,
    Project(&'a str),
    Agent(&'a str),
    Job(&'a [u8]),
    /// ADR-0210: a pause of agents, by its id on the machine.
    Pause(&'a str),
    Approval(&'a str),
    Terminal(&'a str),
    Workspace(&'a str),
    Worktree(&'a str),
    Checkout(&'a str),
}

impl<'a> Target<'a> {
    pub(crate) fn of_node(node: &'a str) -> Self {
        Self {
            node,
            ..Self::default()
        }
    }

    /// ADR-0088: one forward of `node` and its port (`0` when the entry was refused before the hub knew it).
    pub(crate) fn of_preview(node: &'a str, forward_id: &str, port: u16) -> Self {
        Self {
            node,
            forward_id: bounded_id(forward_id),
            port,
            ..Self::default()
        }
    }

    /// ADR-0108: one agent of `node` (its own id) and its project, for a row the hub writes about that agent itself.
    pub(crate) fn of_agent(node: &'a str, agent_id: &str, project_id: &str) -> Self {
        Self {
            node,
            agent_id: bounded_id(agent_id),
            project_id: bounded_id(project_id),
            ..Self::default()
        }
    }

    /// t-3741: a person's Team chat post: its project and its recipient, an agent's hub-wide key or `everyone`. Never its text.
    pub(crate) fn of_team_chat(project_id: &str, to_agent_id: &str) -> Self {
        Self {
            project_id: bounded_id(project_id),
            agent_id: if to_agent_id.is_empty() {
                "everyone".to_string()
            } else {
                bounded_id(to_agent_id)
            },
            ..Self::default()
        }
    }

    /// ADR-0192 (t-10593): the owner's message to every agent: its recipient is `everyone`. Never its text (the record keeps the scope
    /// and the count, shown to the owner's windows).
    pub(crate) fn of_broadcast() -> Self {
        Self {
            agent_id: "everyone".to_string(),
            ..Self::default()
        }
    }

    pub(crate) fn set_verified_preview(&mut self, forward_id: &str) {
        self.forward_id = bounded_id(forward_id);
    }

    /// K14: whether this target can roll up: it names an agent and no device was asked for (signed input stays its own row).
    pub(crate) fn rolls_up(&self) -> bool {
        !self.agent_id.is_empty() && self.requested_device_id.is_empty()
    }

    pub(crate) fn agent_id(&self) -> &str {
        &self.agent_id
    }

    /// Uses only identifiers documented by the command and the hub's current node-qualified projection.
    pub(crate) fn for_command(node: &'a str, command: Option<&'a C>, view: &View) -> Self {
        use Resource::*;
        let mut target = Self {
            node,
            ..Self::default()
        };
        let Some(cmd) = command else { return target };
        let resource = match cmd {
            C::BoardEdit(c) => Project(&c.project_id),
            C::TaskReviewSet(c) => Project(&c.project_id),
            C::TaskTakeBack(c) => Project(&c.project_id),
            C::AgentStart(c) => Project(&c.project_id),
            C::AgentPromptLaunch(c) => Project(c.launch.as_ref().map_or("", |a| &a.project_id)),
            C::AgentLaunch(c) => Project(&c.project_id),
            C::AgentForget(c) => {
                let (producer, id) = split_key(&c.agent_id).unwrap_or((&c.agent_id, ""));
                target.node = producer;
                Agent(id)
            }
            C::AgentRestart(c) => Agent(&c.agent_id),
            C::AgentPromptReview(c) => Agent(&c.agent_id),
            C::AgentResume(c) => Agent(&c.agent_id),
            C::AgentStop(c) => Agent(&c.agent_id),
            C::AgentPrompt(c) => Agent(&c.agent_id),
            C::AgentAttach(c) => Agent(&c.agent_id),
            C::AgentImageRead(c) => Agent(&c.agent_id),
            C::AgentsPausePreview(c) => Project(&c.project_id),
            C::AgentsPause(c) => Project(&c.project_id),
            C::AgentsResume(c) => Project(&c.project_id),
            C::AgentsPauseChange(c) => Pause(&c.pause_id),
            C::JobCancel(c) => Job(&c.job_id),
            C::JobTailRead(c) => Job(&c.job_id),
            C::AgentPromptBound(c) => Agent(&c.agent_id),
            C::AgentPromptBoundStatus(c) => Agent(&c.agent_id),
            C::AgentSetMode(c) => Agent(&c.agent_id),
            C::AgentSetModel(c) => Agent(&c.agent_id),
            C::AgentSetConfig(c) => Agent(&c.agent_id),
            C::AgentCancelTurn(c) => Agent(&c.agent_id),
            C::ChatSubscribe(c) => Agent(&c.agent_id),
            C::ChatHistory(c) => Agent(&c.agent_id),
            C::ChatEarlierHistory(c) => Agent(&c.agent_id),
            C::TaskAnchorConversationRead(c) => Agent(&c.agent_id),
            C::TerminalInput(c) => Terminal(&c.terminal_id),
            C::TerminalResize(c) => Terminal(&c.terminal_id),
            C::TerminalSubscribe(c) => Terminal(&c.terminal_id),
            C::WorkspaceQuery(c) => Workspace(&c.workspace_id),
            C::FilesList(c) => Worktree(&c.worktree_id),
            C::FilesRead(c) => Worktree(&c.worktree_id),
            C::FilesWrite(c) => Worktree(&c.worktree_id),
            C::FilesWatch(c) => Worktree(&c.worktree_id),
            C::GitDiff(c) => Worktree(&c.worktree_id),
            C::GitStatus(c) => Worktree(&c.worktree_id),
            C::GitLog(c) => Worktree(&c.worktree_id),
            C::WorktreeRemove(c) => Worktree(&c.worktree_id),
            C::WorktreeCreate(c) => Checkout(&c.checkout_id),
            C::ApprovalResolve(c) => Approval(&c.approval_id),
            C::TaskUpdate(c) => Project(&c.project_id),
            C::TaskDispatch(c) => {
                target.project_id = bounded_id(&c.project_id);
                Agent(&c.agent_id)
            }
            C::GrantCreate(c) => match c.scope.split_once(':') {
                Some(("agent", id)) => Agent(id),
                Some(("project", id)) => Project(id),
                _ => Machine,
            },
            _ => Machine,
        };
        let node = target.node;
        let q = |id: &str| qualified(node, id);
        // Approval and terminal records carry the qualified agent id. Any other node prefix is outside this command's scope.
        let local_id = |key: &str| match split_key(key) {
            Some((producer, id)) if producer == node => bounded_id(id),
            _ => String::new(),
        };
        let checkout_project = |key: &str| view.checkouts.get(key).map(|c| c.1.as_str());
        let project = match resource {
            Machine => None,
            Job(id) => {
                if let Some(job) = view
                    .nodes
                    .get(node)
                    .and_then(|n| n.jobs.iter().find(|j| j.job_id == id))
                {
                    target.agent_id = bounded_id(&job.agent_id);
                }
                None
            }
            Pause(id) => {
                let pauses = view.nodes.get(node).map_or(&[][..], |n| &n.pauses);
                let pause = pauses.iter().find(|p| p.pause_id == id);
                pause.map(|p| p.project_id.as_str())
            }
            Project(id) => Some(id),
            Agent(id) => {
                target.agent_id = bounded_id(id);
                None
            }
            Approval(id) => {
                if let Some(approval) = view.approvals.get(&q(id)) {
                    target.agent_id = local_id(&approval.agent_id);
                    if let C::ApprovalResolve(decision) = cmd {
                        target.approval_decision =
                            ApprovalDecision::new(&approval.action, decision);
                        target.approval_key = q(id);
                    }
                }
                None
            }
            Terminal(id) => {
                if let Some(terminal) = view.terminals.get(&q(id)) {
                    target.agent_id = local_id(&terminal.agent_id);
                }
                None
            }
            Workspace(id) => view.workspaces.get(&q(id)).map(|w| w.project_id.as_str()),
            Worktree(id) => view
                .worktrees
                .get(&q(id))
                .and_then(|w| checkout_project(&w.checkout_id)),
            Checkout(id) => checkout_project(&q(id)),
        };
        if let Some(id) = project {
            target.project_id = bounded_id(id);
        } else if target.project_id.is_empty() && !target.agent_id.is_empty() {
            if let Some(agent) = view.agents.get(&q(&target.agent_id)) {
                target.project_id = bounded_id(&agent.project_id);
            }
        }
        let device = match cmd {
            C::ApprovalResolve(c) => Some(c.signer_device_id.as_str()),
            C::AgentPromptBound(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::AgentPromptBoundStatus(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::GrantCreate(c) => Some(c.signer_device_id.as_str()),
            C::AgentPromptLaunch(c) => c
                .launch
                .as_ref()
                .and_then(|a| a.authorization.as_ref())
                .map(|a| a.device_id.as_str()),
            C::AgentLaunch(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::AgentResume(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::AgentsPause(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::AgentsResume(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::DirectoryList(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::DirectoryInspect(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            // ADR-0154
            C::AgentRestart(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::AgentPromptReview(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            C::AgentSessions(c) => c.authorization.as_ref().map(|a| a.device_id.as_str()),
            _ => None,
        };
        target.requested_device_id = bounded_id(device.unwrap_or_default());
        target
    }
}

fn bounded_id(id: &str) -> String {
    const MAX_ID_BYTES: usize = 256;
    // A clipped id could look like a different, valid id.
    if id.len() > MAX_ID_BYTES || id.chars().any(char::is_control) {
        return String::new();
    }
    id.to_string()
}

/// K14 (the maintainer, 2026-12-03, after ADR-0086 Amendment B's hash chain): terminal input rolled up into one audit row per terminal
/// and minute. Only input that is unsigned, answered ok, and to an agent with nothing waiting for an answer rolls up; everything else is
/// its own row as before. The hub counts it in memory and writes the minute's row once the minute has closed (`TerminalInput[count=N]`,
/// at the minute's start), an ordinary row linked like any other: no row is ever rewritten, and nothing open is in the database. The
/// accepted cost (threat model T108): a hub that crashes loses the counts of the minute still open.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct RollupKey {
    /// The minute's start (ms); first, so the oldest groups sort first.
    pub(crate) minute_ms: u64,
    pub(crate) who: String,
    pub(crate) session: String,
    pub(crate) node: String,
    pub(crate) project_id: String,
    pub(crate) agent_id: String,
}

/// K14: an input that may roll up, as its send left it: its minute's group and the log position of the agent's last state change then.
/// Its answer counts it only if the agent's state has not changed since (agent-113's review: a prompt the screen showed but detection
/// had not yet marked would make a "y" a counted keystroke; a state that changed meanwhile keeps the input its own row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RollupCandidate {
    pub(crate) key: RollupKey,
    pub(crate) moved: u64,
}

/// How long after the hub first sees an agent in a state input to it still stays its own row (agent-113's review: a state that just
/// changed may be a prompt that just appeared).
pub(crate) const STATE_SETTLE_MS: u64 = 5_000;

/// The most groups open at once; past it the oldest are written early, each as its own row, so memory never grows with the number of
/// terminals.
pub(crate) const ROLLUP_CAP: usize = 4096;
const MINUTE_MS: u64 = 60_000;

impl RollupKey {
    pub(crate) fn of(target: &Target<'_>, who: &str, session: &str, at_ms: u64) -> Self {
        Self {
            minute_ms: at_ms - at_ms % MINUTE_MS,
            who: who.to_string(),
            session: session.to_string(),
            node: target.node.to_string(),
            project_id: target.project_id.clone(),
            agent_id: target.agent_id.clone(),
        }
    }

    fn target(&self) -> Target<'_> {
        Target {
            node: &self.node,
            project_id: self.project_id.clone(),
            agent_id: self.agent_id.clone(),
            ..Target::default()
        }
    }
}

/// The open minutes' counts.
#[derive(Debug, Default)]
pub(crate) struct Rollup {
    groups: std::collections::BTreeMap<RollupKey, u64>,
    /// The start of the first minute the last [`Self::take`] left open. A count for an older minute (an answer whose clock was read
    /// just before a tick took that minute) goes into this one, never into a second row of a minute already written (F2450).
    open_from: u64,
}

impl Rollup {
    /// Counts one input; returns the groups written early because the cap was passed (the oldest).
    pub(crate) fn add(&mut self, mut key: RollupKey) -> Vec<(RollupKey, u64)> {
        key.minute_ms = key.minute_ms.max(self.open_from);
        *self.groups.entry(key).or_insert(0) += 1;
        let mut early = Vec::new();
        while self.groups.len() > ROLLUP_CAP {
            match self.groups.pop_first() {
                Some(g) => early.push(g),
                None => break,
            }
        }
        early
    }

    /// The groups whose minute has closed by `now_ms` (or all of them), taken out.
    pub(crate) fn take(&mut self, now_ms: u64, all: bool) -> Vec<(RollupKey, u64)> {
        let minute = now_ms - now_ms % MINUTE_MS;
        if all {
            // The current minute is written too: a count that comes later goes into the next one.
            self.open_from = self.open_from.max(minute + MINUTE_MS);
            return std::mem::take(&mut self.groups).into_iter().collect();
        }
        self.open_from = self.open_from.max(minute);
        let open = self.groups.split_off(&RollupKey {
            minute_ms: (now_ms - now_ms % MINUTE_MS),
            who: String::new(),
            session: String::new(),
            node: String::new(),
            project_id: String::new(),
            agent_id: String::new(),
        });
        std::mem::replace(&mut self.groups, open)
            .into_iter()
            .collect()
    }

    pub(crate) fn len(&self) -> usize {
        self.groups.len()
    }
}

/// The action of a rolled-up minute: `TerminalInput[count=N]`.
pub fn rollup_action(count: u64) -> String {
    format!("TerminalInput[count={count}]")
}

/// The count of a rolled-up minute's action; `None` for any other.
pub fn rollup_count(action: &str) -> Option<u64> {
    action
        .strip_prefix("TerminalInput[count=")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

pub struct Audit<'a> {
    store: &'a SqliteStore,
    /// Set for a writer that waits for nobody ([`Audit::at_once`]): whether the store was in use, so that nothing was written.
    missed: Option<std::cell::Cell<bool>>,
}

/// The connection of one write: with the store's usual wait, or with none.
enum Held<'a> {
    Waits(std::sync::MutexGuard<'a, rusqlite::Connection>),
    AtOnce(crate::store::AtOnce<'a>),
}

impl std::ops::Deref for Held<'_> {
    type Target = rusqlite::Connection;
    fn deref(&self) -> &rusqlite::Connection {
        match self {
            Self::Waits(conn) => conn,
            Self::AtOnce(conn) => conn,
        }
    }
}

impl std::ops::DerefMut for Held<'_> {
    fn deref_mut(&mut self) -> &mut rusqlite::Connection {
        match self {
            Self::Waits(conn) => conn,
            Self::AtOnce(conn) => conn,
        }
    }
}

struct AuditWriteError {
    store: StoreError,
    busy: bool,
}

impl AuditWriteError {
    fn sqlite(error: rusqlite::Error) -> Self {
        let busy = matches!(
            &error,
            rusqlite::Error::SqliteFailure(code, _)
                if matches!(
                    code.code,
                    rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                )
        );
        Self {
            store: db(error),
            busy,
        }
    }

    fn store(store: StoreError) -> Self {
        Self { store, busy: false }
    }
}

pub(crate) struct ImmediateAuditWrite {
    pub id: Option<i64>,
    pub delayed: bool,
    /// Only a row or report that stayed missing after its permitted retry.
    pub missing: Option<&'static str>,
}

fn db(e: rusqlite::Error) -> StoreError {
    StoreError(e.to_string())
}

/// A row and its link in the chain, in the caller's write transaction.
fn insert_linked(
    tx: &rusqlite::Transaction<'_>,
    session: &str,
    at_ms: u64,
    who: &str,
    action: &str,
    outcome: &str,
    target: &Target<'_>,
) -> rusqlite::Result<i64> {
    tx.execute(
        "INSERT INTO audit (at_ms, who, session, action, node, outcome, project_id, agent_id, requested_device_id,
                            forward_id, port)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![to_i64(at_ms), who, session, action, target.node, outcome,
                target.project_id, target.agent_id, target.requested_device_id,
                target.forward_id, target.port],
    )?;
    let id = tx.last_insert_rowid();
    crate::audit_chain::link_new_row(tx, id)?;
    Ok(id)
}

/// What an owner's change of access did, for its row ([`Audit::owner_change`]).
pub(crate) struct Changed {
    pub target: String,
    pub outcome: &'static str,
    /// It only takes access away: it stands also when its row cannot be written.
    pub takes_away: bool,
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

impl<'a> Audit<'a> {
    pub fn new(store: &'a SqliteStore) -> Self {
        Self {
            store,
            missed: None,
        }
    }

    /// For a write on a runtime worker: it waits for nobody. While the store is in use, here or by another process, it writes nothing
    /// and [`Self::missed`] says so; the caller then hands the row over ([`crate::ended_rows`]).
    pub(crate) fn at_once(store: &'a SqliteStore) -> Self {
        Self {
            store,
            missed: Some(std::cell::Cell::new(false)),
        }
    }

    pub(crate) fn missed(&self) -> bool {
        self.missed.as_ref().is_some_and(std::cell::Cell::get)
    }

    fn held(&self) -> Result<Held<'a>, StoreError> {
        let Some(missed) = &self.missed else {
            return self.store.lock().map(Held::Waits);
        };
        match self.store.at_once()? {
            Some(conn) => Ok(Held::AtOnce(conn)),
            None => {
                missed.set(true);
                Err(StoreError("the store is in use".into()))
            }
        }
    }

    /// The write transaction, its lock first. Another process that writes now is a miss too.
    fn begin<'c>(&self, conn: &'c mut Held<'_>) -> rusqlite::Result<rusqlite::Transaction<'c>> {
        crate::store::write_tx(conn).inspect_err(|e| {
            if let (Some(missed), Some(rusqlite::ErrorCode::DatabaseBusy)) =
                (&self.missed, e.sqlite_error_code())
            {
                missed.set(true);
            }
        })
    }

    /// Appends a row that no session made (the hub itself, the command line) and returns its id. `outcome` is `sent` for a command
    /// still on its way (see [`Self::finish`]), else what ended it.
    pub fn record(
        &self,
        at_ms: u64,
        who: &str,
        action: &str,
        node: &str,
        outcome: &str,
    ) -> Result<i64, StoreError> {
        self.record_in("", at_ms, who, action, node, outcome)
    }

    /// [`Self::record`] for a row a session made: `session` is its [`session_id`].
    pub fn record_in(
        &self,
        session: &str,
        at_ms: u64,
        who: &str,
        action: &str,
        node: &str,
        outcome: &str,
    ) -> Result<i64, StoreError> {
        self.record_target(
            session,
            at_ms,
            who,
            action,
            outcome,
            &Target {
                node,
                ..Target::default()
            },
        )
    }

    pub(crate) fn record_target(
        &self,
        session: &str,
        at_ms: u64,
        who: &str,
        action: &str,
        outcome: &str,
        target: &Target<'_>,
    ) -> Result<i64, StoreError> {
        let (id, report) = self
            .record_target_phased(session, at_ms, who, action, outcome, target)
            .map_err(|error| error.store)?;
        if let Some((mark, report)) = report {
            self.write_reported(mark, &report)?;
        }
        Ok(id)
    }

    /// An immediate answer may retry a failed row without repeating one already committed. Busy/locked never retries.
    /// A writer that waits for nobody (`Audit::at_once`) does not retry here.
    pub(crate) fn record_target_immediate(
        &self,
        session: &str,
        at_ms: u64,
        who: &str,
        action: &str,
        outcome: &str,
        target: &Target<'_>,
    ) -> ImmediateAuditWrite {
        let mut delayed = false;
        let began = std::time::Instant::now();
        let (id, report) =
            match self.record_target_phased(session, at_ms, who, action, outcome, target) {
                Ok(saved) => saved,
                Err(error)
                    if !error.busy
                        && self.missed.is_none()
                        && began.elapsed() < std::time::Duration::from_secs(1) =>
                {
                    delayed = true;
                    match self.record_target_phased(session, at_ms, who, action, outcome, target) {
                        Ok(saved) => saved,
                        Err(_) => {
                            return ImmediateAuditWrite {
                                id: None,
                                delayed,
                                missing: Some("row_missing"),
                            }
                        }
                    }
                }
                Err(_) => {
                    return ImmediateAuditWrite {
                        id: None,
                        delayed,
                        missing: Some("row_missing"),
                    }
                }
            };
        if let Some((mark, report)) = report {
            let began = std::time::Instant::now();
            match self.write_reported_typed(mark, &report) {
                Ok(()) => {}
                Err(error)
                    if !error.busy && began.elapsed() < std::time::Duration::from_secs(1) =>
                {
                    delayed = true;
                    if self.write_reported_typed(mark, &report).is_err() {
                        return ImmediateAuditWrite {
                            id: Some(id),
                            delayed,
                            missing: Some("report_missing"),
                        };
                    }
                }
                Err(_) => {
                    return ImmediateAuditWrite {
                        id: Some(id),
                        delayed,
                        missing: Some("report_missing"),
                    }
                }
            }
        }
        ImmediateAuditWrite {
            id: Some(id),
            delayed,
            missing: None,
        }
    }

    /// A change of who may get in, and its row, in one transaction (t-13611). `change` makes it and says what it did (`None`: nothing).
    /// A row that cannot be written is tried once more with its change. After that, access is not given without a row; access taken
    /// away stays taken, and `notice` (or the log) says that the row is missing.
    pub(crate) fn owner_change<T, E>(
        &self,
        at_ms: u64,
        action: &str,
        notice: Option<&dyn Fn()>,
        change: impl Fn(&rusqlite::Transaction<'_>) -> Result<(T, Option<Changed>), E>,
    ) -> Result<T, E>
    where
        E: From<StoreError> + From<rusqlite::Error>,
    {
        let mut again = true;
        loop {
            let mut conn = self.store.lock()?;
            let tx = crate::store::write_tx(&mut conn)?;
            let (value, changed) = change(&tx)?;
            let Some(changed) = changed else {
                tx.commit()?;
                return Ok(value);
            };
            // The commit counts too: a full disk can show only there.
            let Err(error) = self
                .owner_row(&tx, at_ms, action, &changed)
                .and_then(|()| tx.commit().map_err(db))
            else {
                return Ok(value);
            };
            if std::mem::take(&mut again) {
                continue;
            }
            if !changed.takes_away {
                return Err(error.into());
            }
            break;
        }
        let value = {
            let mut conn = self.store.lock()?;
            let tx = crate::store::write_tx(&mut conn)?;
            let (value, _) = change(&tx)?;
            tx.commit()?;
            value
        };
        if let Some(notice) = notice {
            notice();
        } else {
            crate::log_line!("audit.row_missing[action={action}]");
        }
        Ok(value)
    }

    fn owner_row(
        &self,
        tx: &rusqlite::Transaction<'_>,
        at_ms: u64,
        action: &str,
        changed: &Changed,
    ) -> Result<(), StoreError> {
        #[cfg(test)]
        if self.store.take_audit_insert_failure_for_test() {
            return Err(StoreError("injected audit insert failure".into()));
        }
        insert_linked(
            tx,
            "",
            at_ms,
            "owner",
            action,
            changed.outcome,
            &Target::of_node(&changed.target),
        )
        .map(|_| ())
        .map_err(db)
    }

    /// CLI owner changes run in their own process: report a missing audit to that terminal, after the effect has committed.
    /// Refusals take one write only so unauthenticated input cannot multiply database work.
    pub fn record_owner_action(
        &self,
        at_ms: u64,
        action: &str,
        target: &str,
        outcome: &str,
        retry: bool,
        notice: Option<&dyn Fn()>,
    ) {
        let missing = if retry {
            self.record_target_immediate(
                "",
                at_ms,
                "owner",
                action,
                outcome,
                &Target::of_node(target),
            )
            .missing
            .is_some()
        } else {
            self.record(at_ms, "owner", action, target, outcome)
                .is_err()
        };
        if missing {
            if let Some(notice) = notice {
                notice();
            } else {
                crate::log_line!("audit.row_missing[action={action}]");
            }
        }
    }

    fn record_target_phased(
        &self,
        session: &str,
        at_ms: u64,
        who: &str,
        action: &str,
        outcome: &str,
        target: &Target<'_>,
    ) -> Result<(i64, Option<(crate::late_decisions::Mark, ReportedDecision)>), AuditWriteError>
    {
        #[cfg(test)]
        if self.store.take_audit_insert_failure_for_test() {
            return Err(AuditWriteError::store(StoreError(
                "injected audit insert failure".into(),
            )));
        }
        // The row and its link in one write transaction (ADR-0086 Amendment B): the lock first, as the chain's head is read.
        let mut conn = self.held().map_err(AuditWriteError::store)?;
        let tx = self.begin(&mut conn).map_err(AuditWriteError::sqlite)?;
        let id = insert_linked(&tx, session, at_ms, who, action, outcome, target)
            .map_err(AuditWriteError::sqlite)?;
        tx.commit().map_err(AuditWriteError::sqlite)?;
        drop(conn);
        // K18: a decision on its way is remembered with its row until its answer says how it ended; one the hub refused or could not
        // send is said so at once (review: only a real forward is `sent`).
        let report = if target.approval_decision.is_some() && !target.approval_key.is_empty() {
            let late = {
                let mut decisions = self.store.late_decisions();
                if outcome == "sent" {
                    decisions.sent(&target.approval_key, id);
                    None
                } else {
                    decisions.not_sent(
                        &target.approval_key,
                        crate::late_decisions::Ending::of(outcome),
                    )
                }
            };
            late
        } else {
            None
        };
        Ok((id, report))
    }

    /// K14: writes a closed minute's roll-up as one row (at the minute's start, `ok`), linked like any other.
    pub(crate) fn record_rollup(&self, key: &RollupKey, count: u64) -> Result<i64, StoreError> {
        self.record_target(
            &key.session,
            key.minute_ms,
            &key.who,
            &rollup_action(count),
            "ok",
            &key.target(),
        )
    }

    /// K14: an input that would have rolled up but did not end `ok`: its own row, written when its answer came, with how it ended.
    pub(crate) fn record_unrolled(
        &self,
        key: &RollupKey,
        at_ms: u64,
        outcome: &str,
    ) -> Result<i64, StoreError> {
        self.record_target(
            &key.session,
            at_ms,
            &key.who,
            "TerminalInput",
            outcome,
            &key.target(),
        )
    }

    /// Says how a `sent` command ended: `ok` or the error code. A row that is no longer `sent` is left as it is.
    pub fn finish(&self, id: i64, outcome: &str) -> Result<(), StoreError> {
        let settled = self.settle(id, outcome, false);
        self.answered(id, outcome)?;
        settled
    }

    /// K18: a forwarded decision's command `id` ended with `outcome`; a report that waited for it is written now (late after a lost
    /// command, the machine's own after a refused one).
    fn answered(&self, id: i64, outcome: &str) -> Result<(), StoreError> {
        let waited = self
            .store
            .late_decisions()
            .answered(id, crate::late_decisions::Ending::of(outcome));
        match waited {
            Some((mark, report)) => self.write_reported(mark, &report),
            None => Ok(()),
        }
    }

    /// K18: the machine reported a signed decision for `key` (`<node>/<approval id>`, a request the hub's view held undecided);
    /// writes its marked row unless the forwarded command's own row records it or will. A report the hub knows nothing about waits
    /// for [`Self::flush_held`].
    pub(crate) fn reported(&self, key: &str, report: ReportedDecision) -> Result<(), StoreError> {
        self.reported_at(key, report, crate::server::now_ms())
    }

    pub(crate) fn reported_at(
        &self,
        key: &str,
        report: ReportedDecision,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        let node = report.node.clone();
        let taken = self
            .store
            .late_decisions()
            .reported(key, &node, report, now_ms);
        match taken {
            crate::late_decisions::Taken::Write(mark, report) => self.write_reported(mark, &report),
            crate::late_decisions::Taken::Capped { log: true } => {
                crate::log_line!(
                    "audit: machine {node} reported more than {} decisions this minute; the rest are not recorded",
                    crate::late_decisions::REPORTS_PER_MINUTE
                );
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// K18: the held reports whose wait is over (all of them at a stop), written "from the machine". Returns how many.
    pub(crate) fn flush_held(&self, now_ms: u64, all: bool) -> Result<usize, (StoreError, usize)> {
        let due = self.store.late_decisions().due(now_ms, all);
        for (index, report) in due.iter().enumerate() {
            if let Err(error) = self.write_reported(crate::late_decisions::Mark::Machine, report) {
                return Err((error, due.len() - index));
            }
        }
        Ok(due.len())
    }

    /// The marked row: the signer device's person (when the hub knows the device), the device as the machine named it, never
    /// verified by the hub (agent-113's ruling: a node's report is a claim), linked into the chain like any other row.
    fn write_reported(
        &self,
        mark: crate::late_decisions::Mark,
        report: &ReportedDecision,
    ) -> Result<(), StoreError> {
        self.write_reported_typed(mark, report)
            .map_err(|error| error.store)
    }

    fn write_reported_typed(
        &self,
        mark: crate::late_decisions::Mark,
        report: &ReportedDecision,
    ) -> Result<(), AuditWriteError> {
        let mut conn = self.store.lock().map_err(AuditWriteError::store)?;
        let who: String = conn
            .prepare_cached("SELECT user_id FROM user_devices WHERE device_id = ?1")
            .and_then(|mut st| {
                st.query_row([&report.signer_device_id], |r| r.get(0))
                    .optional()
            })
            .map_err(AuditWriteError::sqlite)?
            .unwrap_or_default();
        let outcome = format!("{}{}", report.decision.outcome, mark.suffix());
        let tx = crate::store::write_tx(&mut conn).map_err(AuditWriteError::sqlite)?;
        tx.execute(
            "INSERT INTO audit (at_ms, who, session, action, node, outcome, project_id, agent_id,
                                requested_device_id, signer_verified)
             VALUES (?1, ?2, '', ?3, ?4, ?5, ?6, ?7, ?8, 0)",
            params![
                to_i64(report.at_ms),
                who,
                report.decision.action,
                report.node,
                outcome,
                bounded_id(&report.project_id),
                bounded_id(&report.agent_id),
                bounded_id(&report.signer_device_id)
            ],
        )
        .map_err(AuditWriteError::sqlite)?;
        crate::audit_chain::link_new_row(&tx, tx.last_insert_rowid())
            .map_err(AuditWriteError::sqlite)?;
        tx.commit().map_err(AuditWriteError::sqlite)
    }

    pub(crate) fn finish_response(
        &self,
        id: i64,
        response: &CommandResponse,
        fresh: bool,
        decision: Option<ApprovalDecision>,
        at_ms: u64,
    ) -> Result<(), StoreError> {
        match &response.result {
            Some(command_response::Result::Ok(ok)) => {
                use v1::agent_prompt_bound_receipt::State;
                let outcome = match &ok.result {
                    Some(v1::command_ok::Result::AgentPromptBound(receipt)) => {
                        match receipt.state() {
                            State::Queued => "queued",
                            State::Delivered => "delivered",
                            State::Cancelled => "cancelled",
                            State::Unconfirmed | State::Unspecified => "unconfirmed",
                        }
                    }
                    _ => "ok",
                };
                let settled = match decision.filter(|_| fresh) {
                    Some(decision) => self.settle_approval(id, decision, at_ms),
                    None => self.settle(id, outcome, fresh),
                };
                // Review: a store error must not leave the request waiting for good.
                self.answered(id, outcome)?;
                settled
            }
            Some(command_response::Result::Err(info)) => self.finish(id, &info.code),
            None => self.finish(id, "ok"),
        }
    }

    fn settle(&self, id: i64, outcome: &str, accepted: bool) -> Result<(), StoreError> {
        let mut conn = self.held()?;
        // A row no longer `sent` (answered already) is left as it is, without taking the write lock.
        let open: Option<String> = conn
            .prepare_cached("SELECT outcome FROM audit WHERE id = ?1")
            .and_then(|mut st| st.query_row([id], |r| r.get(0)).optional())
            .map_err(db)?;
        if open.as_deref() != Some("sent") {
            return Ok(());
        }
        let tx = self.begin(&mut conn).map_err(db)?;
        Self::settle_on(&tx, id, outcome, accepted)?;
        tx.commit().map_err(db)
    }

    fn settle_on(
        conn: &rusqlite::Connection,
        id: i64,
        outcome: &str,
        accepted: bool,
    ) -> Result<usize, StoreError> {
        // Never settle a row back to `"sent"`: that would leave it open to a second update and duplicate outcome link in `audit_chain`.
        let outcome = if outcome == "sent" {
            "protocol.invalid_message"
        } else {
            outcome
        };
        let changed = conn
            .execute(
                "UPDATE audit SET outcome = ?2, signer_verified = (?3 AND requested_device_id != '')
                 WHERE id = ?1 AND outcome = 'sent'",
                params![id, outcome, accepted],
            )
            .map_err(db)?;
        // The one change a row may have is a link of the chain too, in the same transaction (ADR-0086 Amendment B).
        if changed == 1 {
            crate::audit_chain::link_outcome(conn, id).map_err(db)?;
        }
        Ok(changed)
    }

    fn settle_approval(
        &self,
        id: i64,
        decision: ApprovalDecision,
        at_ms: u64,
    ) -> Result<(), StoreError> {
        let mut conn = self.store.lock()?;
        let tx = crate::store::write_tx(&mut conn).map_err(db)?;
        if Self::settle_on(&tx, id, "ok", true)? == 1 {
            let added = tx.execute(
                "INSERT INTO audit (at_ms, who, session, action, node, outcome, project_id, agent_id,
                                    requested_device_id, signer_verified)
                 SELECT ?2, who, session, ?3, node, ?4, project_id, agent_id, requested_device_id,
                        signer_verified FROM audit WHERE id = ?1 AND action = 'ApprovalResolve'
                        AND signer_verified AND agent_id != ''",
                params![id, to_i64(at_ms), decision.action, decision.outcome],
            )
            .map_err(db)?;
            if added == 1 {
                crate::audit_chain::link_new_row(&tx, tx.last_insert_rowid()).map_err(db)?;
            }
        }
        tx.commit().map_err(db)
    }

    /// The newest `limit` rows at or after `since_ms`, oldest first; `who` narrows it to one person.
    pub fn list(
        &self,
        since_ms: u64,
        who: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Entry>, StoreError> {
        let conn = self.store.lock()?;
        let mut st = conn
            .prepare(
                "SELECT id, at_ms, who, session, action, node, outcome,
                        project_id, agent_id, requested_device_id, signer_verified, forward_id, port FROM (
                     SELECT * FROM audit WHERE at_ms >= ?1 AND (?2 IS NULL OR who = ?2) ORDER BY id DESC LIMIT ?3
                 ) ORDER BY id",
            )
            .map_err(db)?;
        let rows = st
            .query_map(
                params![
                    to_i64(since_ms),
                    who,
                    i64::try_from(limit).unwrap_or(i64::MAX)
                ],
                |r| {
                    Ok(Entry {
                        id: r.get(0)?,
                        at_ms: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                        who: r.get(2)?,
                        session: r.get(3)?,
                        action: r.get(4)?,
                        node: r.get(5)?,
                        outcome: r.get(6)?,
                        project_id: r.get(7)?,
                        agent_id: r.get(8)?,
                        requested_device_id: r.get(9)?,
                        signer_verified: r.get(10)?,
                        forward_id: r.get(11)?,
                        port: u16::try_from(r.get::<_, i64>(12)?).unwrap_or(0),
                    })
                },
            )
            .map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }

    /// The outcome of one row (for tests and the page).
    pub fn outcome(&self, id: i64) -> Option<String> {
        let conn = self.store.lock().ok()?;
        conn.query_row("SELECT outcome FROM audit WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()
        .ok()?
    }
}

/// One row as JSON.
/// A short id of a session for the audit trail: the first 6 hex digits of its token's hash. It tells two sessions apart on the page
/// and says nothing about the token (L16).
pub fn session_id(token_hash: &[u8]) -> String {
    token_hash
        .iter()
        .take(3)
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn json_value(e: &Entry) -> serde_json::Value {
    let mut v = serde_json::json!({
        "id": e.id, "at_ms": e.at_ms, "who": e.who, "session": e.session, "action": e.action, "node": e.node, "outcome": e.outcome,
        "project_id": e.project_id, "agent_id": e.agent_id, "requested_device_id": e.requested_device_id,
        "signer_device_id": if e.signer_verified { e.requested_device_id.as_str() } else { "" },
        "forward_id": e.forward_id, "port": e.port,
    });
    // K14: a rolled-up minute of terminal input says how many inputs it stands for (the action keeps its text).
    if let (Some(count), Some(map)) = (rollup_count(&e.action), v.as_object_mut()) {
        map.insert("count".into(), count.into());
    }
    v
}

/// One row as a JSON line (`agora hub audit export`).
pub fn json_line(e: &Entry) -> String {
    json_value(e).to_string()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn held_flush_reports_every_row_left_unwritten_after_a_failure() {
        use agora_protocol::v1::ApprovalScope;
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        for id in ["one", "two"] {
            audit
                .reported_at(
                    &format!("machine/{id}"),
                    ReportedDecision {
                        at_ms: 10,
                        node: "machine".into(),
                        decision: ApprovalDecision::from_resolved(
                            "run_command",
                            true,
                            ApprovalScope::Once as i32,
                        )
                        .unwrap(),
                        project_id: "project".into(),
                        agent_id: id.into(),
                        signer_device_id: "phone".into(),
                    },
                    10,
                )
                .unwrap();
        }
        store
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TEMP TRIGGER fail_held BEFORE INSERT ON main.audit
                 BEGIN SELECT RAISE(FAIL, 'test audit insert failure'); END;",
            )
            .unwrap();
        let (_, unwritten) = audit.flush_held(10, true).unwrap_err();
        assert_eq!(unwritten, 2);
        assert!(audit.list(0, None, 10).unwrap().is_empty());
    }

    #[test]
    fn a_late_decision_row_replays_sent_then_answered_when_the_machine_already_reported() {
        use agora_protocol::v1::ApprovalScope;
        for outcome in ["ok", "auth.forbidden"] {
            let store = SqliteStore::open_in_memory().unwrap();
            let audit = Audit::new(&store);
            let decision = ApprovalDecision::new(
                "run_command",
                &v1::ApprovalResolve {
                    approved: true,
                    scope: ApprovalScope::Once as i32,
                    ..Default::default()
                },
            )
            .unwrap();
            let target = Target {
                node: "machine",
                approval_decision: Some(decision),
                approval_key: "machine/approval".into(),
                agent_id: "agent".into(),
                requested_device_id: "phone".into(),
                ..Default::default()
            };
            let mut missing = MissingRow::new(
                10,
                "eda",
                "session",
                "ApprovalResolve",
                "ApprovalResolve",
                &target,
            );
            missing.hold_report(&store, -1);
            audit
                .reported_at(
                    "machine/approval",
                    ReportedDecision {
                        at_ms: 11,
                        node: "machine".into(),
                        decision,
                        project_id: "project".into(),
                        agent_id: "agent".into(),
                        signer_device_id: "phone".into(),
                    },
                    12,
                )
                .unwrap();
            assert_eq!(audit.flush_held(10_000, true).unwrap(), 0);
            let finished = v1::CommandResponse {
                result: Some(command_response::Result::Ok(v1::CommandOk::default())),
                ..Default::default()
            };
            let answer = if outcome == "ok" {
                MissingAnswer::Response {
                    response: &finished,
                    fresh: true,
                    decision: Some(decision),
                    at_ms: 13,
                }
            } else {
                MissingAnswer::Error(outcome)
            };
            assert!(matches!(
                missing.record(&store, answer),
                Ok(MissingRecorded::Complete)
            ));
            assert_eq!(audit.flush_held(10_000, true).unwrap(), 0);
            let rows = audit.list(0, None, 10).unwrap();
            let own = rows
                .iter()
                .find(|row| row.action == "ApprovalResolve")
                .unwrap();
            assert_eq!(own.outcome, outcome);
            assert_eq!(own.at_ms, 10);
            assert_eq!(own.requested_device_id, "phone");
            assert_eq!(rows.len(), 2);
            if outcome == "ok" {
                assert!(rows
                    .iter()
                    .any(|row| row.action == "approval.decision.run"
                        && row.outcome == "allowed_once"));
                assert!(own.signer_verified);
            } else {
                assert!(rows.iter().any(|row| row.outcome == "allowed_once:machine"));
            }
        }
    }

    #[test]
    fn a_machine_report_survives_when_both_decision_audit_inserts_fail() {
        use agora_protocol::v1::ApprovalScope;
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        let decision = ApprovalDecision::new(
            "run_command",
            &v1::ApprovalResolve {
                approved: true,
                scope: ApprovalScope::Once as i32,
                ..Default::default()
            },
        )
        .unwrap();
        let target = Target {
            node: "machine",
            approval_decision: Some(decision),
            approval_key: "machine/approval".into(),
            agent_id: "agent".into(),
            ..Default::default()
        };
        let mut missing = MissingRow::new(
            10,
            "eda",
            "session",
            "ApprovalResolve",
            "ApprovalResolve",
            &target,
        );
        missing.hold_report(&store, -1);
        audit
            .reported_at(
                "machine/approval",
                ReportedDecision {
                    at_ms: 11,
                    node: "machine".into(),
                    decision,
                    project_id: "project".into(),
                    agent_id: "agent".into(),
                    signer_device_id: "phone".into(),
                },
                12,
            )
            .unwrap();
        store
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TEMP TRIGGER fail_decision_audit BEFORE INSERT ON main.audit
             WHEN NEW.action = 'ApprovalResolve'
             BEGIN SELECT RAISE(FAIL, 'test audit insert failure'); END;",
            )
            .unwrap();
        let answer = v1::CommandResponse {
            result: Some(command_response::Result::Ok(v1::CommandOk::default())),
            ..Default::default()
        };
        assert!(missing
            .record(
                &store,
                MissingAnswer::Response {
                    response: &answer,
                    fresh: true,
                    decision: Some(decision),
                    at_ms: 13
                }
            )
            .is_err());
        assert!(!missing.abandon(&store, crate::late_decisions::Ending::Refused));
        let rows = audit.list(0, None, 10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].outcome, "allowed_once:machine");
    }

    #[test]
    fn a_lost_decision_with_both_audit_writes_failed_marks_reports_late() {
        use agora_protocol::v1::ApprovalScope;
        for report_before_answer in [true, false] {
            let store = SqliteStore::open_in_memory().unwrap();
            let audit = Audit::new(&store);
            let decision = ApprovalDecision::new(
                "run_command",
                &v1::ApprovalResolve {
                    approved: true,
                    scope: ApprovalScope::Once as i32,
                    ..Default::default()
                },
            )
            .unwrap();
            let target = Target {
                node: "machine",
                approval_decision: Some(decision),
                approval_key: "machine/approval".into(),
                agent_id: "agent".into(),
                ..Default::default()
            };
            let mut missing = MissingRow::new(
                10,
                "eda",
                "session",
                "ApprovalResolve",
                "ApprovalResolve",
                &target,
            );
            missing.hold_report(&store, -1);
            let report = || ReportedDecision {
                at_ms: 11,
                node: "machine".into(),
                decision,
                project_id: "project".into(),
                agent_id: "agent".into(),
                signer_device_id: "phone".into(),
            };
            if report_before_answer {
                audit.reported_at("machine/approval", report(), 12).unwrap();
            }
            store
                .lock()
                .unwrap()
                .execute_batch(
                    "CREATE TEMP TRIGGER fail_decision_audit BEFORE INSERT ON main.audit
                 WHEN NEW.action = 'ApprovalResolve'
                 BEGIN SELECT RAISE(FAIL, 'test audit insert failure'); END;",
                )
                .unwrap();
            assert!(missing
                .record(&store, MissingAnswer::Error("node.timeout"))
                .is_err());
            assert!(!missing.abandon(&store, crate::late_decisions::Ending::Lost));
            if !report_before_answer {
                audit.reported_at("machine/approval", report(), 14).unwrap();
            }
            let rows = audit.list(0, None, 10).unwrap();
            assert_eq!(rows.len(), 1, "report before={report_before_answer}");
            assert_eq!(rows[0].outcome, "allowed_once:late");
        }
    }

    /// t-15856: a decision's first row waits in the queue, and the machine's own report of it comes in between: one row for the decision.
    #[tokio::test(flavor = "current_thread")]
    async fn a_report_between_a_decisions_send_and_its_row_makes_no_second_row() {
        use crate::ended_rows::Record;
        let hub = crate::hub::Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let resolve = v1::ApprovalResolve {
            approved: true,
            scope: ApprovalScope::Once as i32,
            ..Default::default()
        };
        let decision = ApprovalDecision::new("run_command", &resolve).unwrap();
        let target = Target {
            node: "machine",
            approval_decision: Some(decision),
            approval_key: "machine/approval".into(),
            agent_id: "agent".into(),
            requested_device_id: "phone".into(),
            ..Default::default()
        };
        let action = "ApprovalResolve";
        let held = hub.store().lock().unwrap();
        let row = hub.ended_rows().sent(
            |audit| audit.record_target("session", 10, "eda", action, "sent", &target),
            || MissingRow::new(10, "eda", "session", action, action, &target),
            || hub.next_missing_audit_id(),
        );
        assert!(matches!(row, Record::Queued(_)));
        let report = ReportedDecision {
            at_ms: 11,
            node: "machine".into(),
            decision,
            project_id: "project".into(),
            agent_id: "agent".into(),
            signer_device_id: "phone".into(),
        };
        let audit = Audit::new(hub.store());
        audit.reported_at("machine/approval", report, 12).unwrap();
        drop(held);
        let ok = CommandResponse {
            result: Some(command_response::Result::Ok(v1::CommandOk::default())),
            ..Default::default()
        };
        let handed = hub
            .ended_rows()
            .answered(row, &ok, true, Some(decision), 30);
        assert!(handed);
        hub.ended_rows().settled().await;
        let rows = audit.list(0, None, 10).unwrap();
        let said: Vec<_> = rows.iter().map(|r| (&*r.action, &*r.outcome)).collect();
        assert_eq!(said, [(action, "ok"), (decision.action, "allowed_once")]);
    }

    /// K18: a decision the machine reports gets one marked row: late after the routed command failed (whichever came first), from
    /// the machine when the hub routed none, and nothing when the routed command ended `ok` (its own row records it).
    #[test]
    fn a_reported_decision_gets_one_marked_row_unless_the_routed_command_recorded_it() {
        use agora_protocol::v1::{self, event::Body};

        let mut view = View::default();
        view.apply(&v1::Event {
            producer_id: "machine".into(),
            body: Some(Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                node_id: "machine".into(),
                project_id: "project".into(),
                ..Default::default()
            })),
            ..Default::default()
        });
        for id in ["a", "b", "c", "d"] {
            view.apply(&v1::Event {
                producer_id: "machine".into(),
                body: Some(Body::ApprovalRequested(v1::ApprovalRequested {
                    approval_id: id.into(),
                    agent_id: "agent-1".into(),
                    action: "edit".into(),
                    ..Default::default()
                })),
                ..Default::default()
            });
        }
        let store = SqliteStore::open_in_memory().unwrap();
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO user_devices (device_id, user_id, name, public_key, created_ms, last_used_ms)
                 VALUES ('phone', 'eda', 'Phone', x'00', 1, 1)",
                [],
            )
            .unwrap();
        let audit = Audit::new(&store);
        let report = |agent: &str| ReportedDecision {
            at_ms: 30,
            node: "machine".into(),
            decision: ApprovalDecision::from_resolved("edit", true, ApprovalScope::Once as i32)
                .unwrap(),
            project_id: "project".into(),
            agent_id: agent.into(),
            signer_device_id: "phone".into(),
        };
        let send = |approval: &str| {
            let cmd = C::ApprovalResolve(ApprovalResolve {
                approval_id: approval.into(),
                approved: true,
                scope: ApprovalScope::Once as i32,
                signer_device_id: "phone".into(),
                ..Default::default()
            });
            let target = Target::for_command("machine", Some(&cmd), &view);
            audit
                .record_target("s1", 10, "eda", "ApprovalResolve", "sent", &target)
                .unwrap()
        };
        let marked = || {
            audit
                .list(0, None, 100)
                .unwrap()
                .into_iter()
                .filter(|e| e.action == "approval.decision.edit")
                .map(|e| e.outcome)
                .collect::<Vec<_>>()
        };
        // a: the command timed out, then the machine reported: late.
        let a = send("a");
        audit.finish(a, "node.timeout").unwrap();
        audit.reported("machine/a", report("agent-1")).unwrap();
        audit.reported("machine/a", report("agent-1")).unwrap();
        assert_eq!(marked(), ["allowed_once:late"]);
        // b: the report came while the command waited; the command then failed: late, once.
        let b = send("b");
        audit.reported("machine/b", report("agent-1")).unwrap();
        assert_eq!(marked().len(), 1, "nothing while the command waits");
        audit.finish(b, "node.offline").unwrap();
        assert_eq!(marked(), ["allowed_once:late", "allowed_once:late"]);
        // c: the command ended ok: its own decision row, and the report adds nothing (either order).
        let c = send("c");
        audit.reported("machine/c", report("agent-1")).unwrap();
        let ok = CommandResponse {
            result: Some(command_response::Result::Ok(v1::CommandOk::default())),
            ..Default::default()
        };
        let cmd = C::ApprovalResolve(ApprovalResolve {
            approval_id: "c".into(),
            approved: true,
            scope: ApprovalScope::Once as i32,
            signer_device_id: "phone".into(),
            ..Default::default()
        });
        let decision = Target::for_command("machine", Some(&cmd), &view).approval_decision;
        audit.finish_response(c, &ok, true, decision, 20).unwrap();
        audit.reported("machine/c", report("agent-1")).unwrap();
        assert_eq!(
            marked(),
            ["allowed_once:late", "allowed_once:late", "allowed_once"]
        );
        // d: never routed through the hub: held, then from the machine, once.
        let hold = crate::late_decisions::HOLD_MS;
        audit
            .reported_at("machine/d", report("agent-1"), 1_000)
            .unwrap();
        audit
            .reported_at("machine/d", report("agent-1"), 1_000)
            .unwrap();
        assert_eq!(audit.flush_held(1_000 + hold - 1, false).unwrap(), 0);
        assert_eq!(audit.flush_held(1_000 + hold, false).unwrap(), 1);
        assert_eq!(audit.flush_held(1_000 + 9 * hold, true).unwrap(), 0);
        let rows: Vec<_> = audit
            .list(0, None, 100)
            .unwrap()
            .into_iter()
            .filter(|e| e.outcome.ends_with(":machine"))
            .collect();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(
            (
                row.who.as_str(),
                row.session.as_str(),
                row.outcome.as_str(),
                row.requested_device_id.as_str(),
                row.signer_verified,
                row.project_id.as_str(),
                row.agent_id.as_str(),
                row.at_ms
            ),
            (
                "eda",
                "",
                "allowed_once:machine",
                "phone",
                false,
                "project",
                "agent-1",
                30
            )
        );
        // An unknown signer device: no person, the device kept as named.
        let mut unknown = report("agent-1");
        unknown.signer_device_id = "someone-else".into();
        audit.reported_at("machine/e", unknown, 1_000).unwrap();
        audit.flush_held(1_000, true).unwrap();
        let row = audit
            .list(0, None, 100)
            .unwrap()
            .into_iter()
            .last()
            .unwrap();
        assert_eq!(
            (row.who.as_str(), row.requested_device_id.as_str()),
            ("", "someone-else")
        );
        assert!(crate::audit_chain::verify(&store.lock().unwrap()).is_ok());
    }

    /// K18 review: a refusal by the hub never arms anything (the machine's report stays its own), a send that failed offline arms
    /// "late", and a report that comes between the hub's send and its own row waits for that row.
    #[test]
    fn refused_and_failed_sends_and_a_report_before_the_hubs_row() {
        use agora_protocol::v1::{self, event::Body};

        let mut view = View::default();
        view.apply(&v1::Event {
            producer_id: "machine".into(),
            body: Some(Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                node_id: "machine".into(),
                project_id: "project".into(),
                ..Default::default()
            })),
            ..Default::default()
        });
        for id in ["f", "g", "h"] {
            view.apply(&v1::Event {
                producer_id: "machine".into(),
                body: Some(Body::ApprovalRequested(v1::ApprovalRequested {
                    approval_id: id.into(),
                    agent_id: "agent-1".into(),
                    action: "bash".into(),
                    ..Default::default()
                })),
                ..Default::default()
            });
        }
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        let hold = crate::late_decisions::HOLD_MS;
        let target = |approval: &str| {
            let cmd = C::ApprovalResolve(ApprovalResolve {
                approval_id: approval.into(),
                approved: false,
                signer_device_id: "phone".into(),
                ..Default::default()
            });
            (cmd, approval.to_string())
        };
        let report = || ReportedDecision {
            at_ms: 30,
            node: "machine".into(),
            decision: ApprovalDecision::from_resolved("bash", false, 0).unwrap(),
            project_id: "project".into(),
            agent_id: "agent-1".into(),
            signer_device_id: "phone".into(),
        };
        let outcomes = || {
            audit
                .list(0, None, 100)
                .unwrap()
                .into_iter()
                .filter(|e| e.action == "approval.decision.run")
                .map(|e| e.outcome)
                .collect::<Vec<_>>()
        };
        // f: a viewer's resolve refused by the hub, then the machine's report: from the machine.
        let (cmd, _) = target("f");
        let t = Target::for_command("machine", Some(&cmd), &view);
        audit
            .record_target("s1", 10, "viewer", "ApprovalResolve", "auth.forbidden", &t)
            .unwrap();
        audit.reported_at("machine/f", report(), 1_000).unwrap();
        audit.flush_held(1_000 + hold, false).unwrap();
        assert_eq!(outcomes(), ["denied:machine"]);
        // g: the send failed (the machine was offline), then the machine's report: late, at once.
        let (cmd, _) = target("g");
        let t = Target::for_command("machine", Some(&cmd), &view);
        audit
            .record_target("s1", 11, "eda", "ApprovalResolve", "node.offline", &t)
            .unwrap();
        audit.reported_at("machine/g", report(), 1_000).unwrap();
        assert_eq!(outcomes(), ["denied:machine", "denied:late"]);
        // h: the report comes between the send and the hub's own row; the command then ends ok: only its own row.
        audit.reported_at("machine/h", report(), 1_000).unwrap();
        let (cmd, _) = target("h");
        let t = Target::for_command("machine", Some(&cmd), &view);
        let id = audit
            .record_target("s1", 12, "eda", "ApprovalResolve", "sent", &t)
            .unwrap();
        let ok = CommandResponse {
            result: Some(command_response::Result::Ok(v1::CommandOk::default())),
            ..Default::default()
        };
        audit
            .finish_response(id, &ok, true, t.approval_decision, 20)
            .unwrap();
        assert_eq!(audit.flush_held(1_000 + 9 * hold, true).unwrap(), 0);
        assert_eq!(outcomes(), ["denied:machine", "denied:late", "denied"]);
    }

    #[test]
    fn approval_decisions_settle_with_the_command_and_export_only_the_category() {
        use agora_protocol::v1::{self, event::Body};

        let mut view = View::default();
        for body in [
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-1".into(),
                node_id: "machine".into(),
                project_id: "project".into(),
                ..Default::default()
            }),
            Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: "ask".into(),
                agent_id: "agent-1".into(),
                action: "Run_Command PRIVATE_ACTION_SUFFIX".into(),
                detail: "PRIVATE_REQUEST_DETAIL".into(),
                ..Default::default()
            }),
        ] {
            view.apply(&v1::Event {
                producer_id: "machine".into(),
                body: Some(body),
                ..Default::default()
            });
        }
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        let ok = CommandResponse {
            result: Some(command_response::Result::Ok(v1::CommandOk::default())),
            ..Default::default()
        };
        let rejected = CommandResponse {
            result: Some(command_response::Result::Err(v1::ErrorInfo {
                code: "approval.signature_invalid".into(),
                ..Default::default()
            })),
            ..Default::default()
        };
        for (approved, scope, fresh, resp, expected) in [
            (true, ApprovalScope::Once, true, &ok, Some("allowed_once")),
            (
                true,
                ApprovalScope::Always,
                true,
                &ok,
                Some("allowed_always"),
            ),
            (
                true,
                ApprovalScope::Unspecified,
                true,
                &ok,
                Some("allowed_once"),
            ),
            (false, ApprovalScope::Unspecified, true, &ok, Some("denied")),
            (true, ApprovalScope::Always, false, &ok, None),
            (true, ApprovalScope::Once, true, &rejected, None),
            (
                true,
                ApprovalScope::Once,
                true,
                &CommandResponse::default(),
                None,
            ),
        ] {
            let cmd = C::ApprovalResolve(ApprovalResolve {
                approval_id: "ask".into(),
                approved,
                scope: scope as i32,
                signer_device_id: "browser".into(),
                signature: b"PRIVATE_SIGNATURE".to_vec(),
                ..Default::default()
            });
            assert!(Target::for_command("other", Some(&cmd), &view)
                .approval_decision
                .is_none());
            let target = Target::for_command("machine", Some(&cmd), &view);
            let id = audit
                .record_target("abc123", 10, "eda", "ApprovalResolve", "sent", &target)
                .unwrap();
            for _ in 0..2 {
                audit
                    .finish_response(id, resp, fresh, target.approval_decision, 20)
                    .unwrap();
            }
            let rows = audit.list(0, Some("eda"), 1).unwrap();
            let entry = &rows[0];
            if let Some(expected) = expected {
                assert_eq!(
                    (
                        entry.at_ms,
                        entry.who.as_str(),
                        entry.session.as_str(),
                        entry.node.as_str(),
                        entry.project_id.as_str(),
                        entry.agent_id.as_str()
                    ),
                    (20, "eda", "abc123", "machine", "project", "agent-1")
                );
                let row = json_value(entry);
                assert_eq!(row["action"], "approval.decision.run");
                assert_eq!(row["outcome"], expected);
                assert_eq!(row["signer_device_id"], "browser");
                assert!(!json_line(entry).contains("PRIVATE_"));
            } else {
                assert_eq!(entry.id, id);
            }
            assert_ne!(audit.outcome(id).as_deref(), Some("sent"));
        }
        let rows = audit.list(0, None, 100).unwrap();
        assert_eq!(
            rows.iter()
                .filter(|row| row.action == "approval.decision.run")
                .count(),
            4
        );
        assert_eq!(
            rows.iter()
                .filter(|row| row.action == "ApprovalResolve")
                .count(),
            7
        );
    }

    #[test]
    fn approval_command_remains_sent_if_its_decision_row_cannot_be_written() {
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        let id = audit
            .record_target(
                "abc123",
                10,
                "eda",
                "ApprovalResolve",
                "sent",
                &Target {
                    node: "machine",
                    agent_id: "agent".into(),
                    requested_device_id: "browser".into(),
                    ..Target::default()
                },
            )
            .unwrap();
        store
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER reject_decision BEFORE INSERT ON audit
             WHEN NEW.action = 'approval.decision.edit'
             BEGIN SELECT RAISE(ABORT, 'fixture write failure'); END;",
            )
            .unwrap();
        let decision = ApprovalDecision::new(
            "write_file",
            &ApprovalResolve {
                approved: true,
                ..ApprovalResolve::default()
            },
        )
        .unwrap();
        assert!(audit.settle_approval(id, decision, 20).is_err());
        assert_eq!(audit.outcome(id).as_deref(), Some("sent"));
        assert_eq!(audit.list(0, None, 10).unwrap().len(), 1);
    }

    #[test]
    fn command_targets_cover_each_resource_and_signed_request_ids() {
        use agora_protocol::v1::{self, event::Body};

        let mut view = View::default();
        for (node, body) in [
            (
                "n1",
                Body::AgentStarted(v1::AgentStarted {
                    agent_id: "a".into(),
                    node_id: "n1".into(),
                    project_id: "agent-project".into(),
                    ..Default::default()
                }),
            ),
            (
                "n2",
                Body::AgentStarted(v1::AgentStarted {
                    agent_id: "unseen".into(),
                    node_id: "n2".into(),
                    project_id: "other-machine".into(),
                    ..Default::default()
                }),
            ),
            (
                "n1",
                Body::TerminalOpened(v1::TerminalOpened {
                    terminal_id: "t".into(),
                    agent_id: "a".into(),
                    ..Default::default()
                }),
            ),
            (
                "n1",
                Body::ApprovalRequested(v1::ApprovalRequested {
                    approval_id: "ap".into(),
                    agent_id: "a".into(),
                    ..Default::default()
                }),
            ),
            (
                "n1",
                Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                    workspace_id: "w".into(),
                    project_id: "workspace-project".into(),
                    ..Default::default()
                }),
            ),
            (
                "n1",
                Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    project_id: "checkout-project".into(),
                    ..Default::default()
                }),
            ),
            (
                "n1",
                Body::WorktreeCreated(v1::WorktreeCreated {
                    worktree_id: "wt".into(),
                    checkout_id: "c".into(),
                    ..Default::default()
                }),
            ),
        ] {
            view.apply(&v1::Event {
                producer_id: node.into(),
                body: Some(body),
                ..Default::default()
            });
        }

        // The local agent and project ids are separate from the node; the device is a request claim here.
        let cases = [
            (C::TerminalOpen(v1::TerminalOpen::default()), ("", "", "")),
            (C::GrantRevoke(v1::GrantRevoke::default()), ("", "", "")),
            (C::PreviewOpen(v1::PreviewOpen::default()), ("", "", "")),
            (
                C::TaskUpdate(v1::TaskUpdate {
                    project_id: "sent-project".into(),
                    ..Default::default()
                }),
                ("sent-project", "", ""),
            ),
            (
                C::TaskDispatch(v1::TaskDispatch {
                    replace_claim_revision: 0,
                    project_id: "sent-project".into(),
                    agent_id: "a".into(),
                    ..Default::default()
                }),
                ("sent-project", "a", ""),
            ),
            (
                C::AgentLaunch(v1::AgentLaunch {
                    project_id: "launch-project".into(),
                    authorization: Some(v1::DirectoryAuthorization {
                        device_id: "launch-device".into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ("launch-project", "", "launch-device"),
            ),
            (
                C::GrantCreate(v1::GrantCreate {
                    scope: "agent:a".into(),
                    signer_device_id: "grant-device".into(),
                    ..Default::default()
                }),
                ("agent-project", "a", "grant-device"),
            ),
            (
                C::ApprovalResolve(v1::ApprovalResolve {
                    approval_id: "ap".into(),
                    signer_device_id: "approval-device".into(),
                    ..Default::default()
                }),
                ("agent-project", "a", "approval-device"),
            ),
            (
                C::TerminalInput(v1::TerminalInput {
                    terminal_id: "t".into(),
                    ..Default::default()
                }),
                ("agent-project", "a", ""),
            ),
            (
                C::WorkspaceQuery(v1::WorkspaceQuery {
                    workspace_id: "w".into(),
                    ..Default::default()
                }),
                ("workspace-project", "", ""),
            ),
            (
                C::FilesRead(v1::FilesRead {
                    worktree_id: "wt".into(),
                    ..Default::default()
                }),
                ("checkout-project", "", ""),
            ),
            (
                C::WorktreeCreate(v1::WorktreeCreate {
                    checkout_id: "c".into(),
                    ..Default::default()
                }),
                ("checkout-project", "", ""),
            ),
            (
                C::TerminalInput(v1::TerminalInput {
                    terminal_id: "missing".into(),
                    ..Default::default()
                }),
                ("", "", ""),
            ),
            (
                C::AgentStop(v1::AgentStop {
                    agent_id: "unseen".into(),
                    ..Default::default()
                }),
                ("", "unseen", ""),
            ),
        ];
        for (command, expected) in cases {
            let target = Target::for_command("n1", Some(&command), &view);
            assert_eq!(target.node, "n1");
            assert_eq!(
                (
                    target.project_id.as_str(),
                    target.agent_id.as_str(),
                    target.requested_device_id.as_str()
                ),
                expected,
                "{command:?}",
            );
        }
        let no_command = Target::for_command("n1", None, &view);
        assert_eq!(no_command.node, "n1");
        assert!(
            no_command.project_id.is_empty()
                && no_command.agent_id.is_empty()
                && no_command.requested_device_id.is_empty()
        );
    }

    #[test]
    fn audit_identifier_limits_count_utf8_bytes_and_reject_controls() {
        let at_limit = "é".repeat(128);
        assert_eq!(bounded_id(&at_limit), at_limit);
        assert_eq!(bounded_id(&format!("{at_limit}x")), "");
        assert_eq!(bounded_id(&"a".repeat(257)), "");
        assert_eq!(bounded_id("agent\nalpha"), "");
        assert_eq!(bounded_id("agent\u{0085}alpha"), "");
    }

    #[test]
    fn rows_are_appended_finished_once_and_never_edited_or_deleted() {
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        let a = audit
            .record(10, "owner", "AgentStop", "n1", "sent")
            .unwrap();
        let b = audit.record(11, "eda", "sign_in", "", "ok").unwrap();
        audit.finish(a, "ok").unwrap();
        audit.finish(a, "node.timeout").unwrap(); // already finished: unchanged
        assert_eq!(audit.outcome(a).as_deref(), Some("ok"));
        assert_eq!(audit.list(0, None, 10).unwrap().len(), 2);
        assert_eq!(audit.list(0, Some("eda"), 10).unwrap()[0].id, b);
        assert_eq!(audit.list(11, None, 10).unwrap().len(), 1);
        assert_eq!(
            audit.list(0, None, 1).unwrap()[0].id,
            b,
            "the newest rows win the limit"
        );
        let conn = store.lock().unwrap();
        assert!(conn.execute("DELETE FROM audit", []).is_err());
        assert!(conn
            .execute("UPDATE audit SET project_id = 'other'", [])
            .is_err());
        assert!(conn
            .execute("UPDATE audit SET signer_verified = 1", [])
            .is_err());
        assert!(conn.execute("UPDATE audit SET who = 'x'", []).is_err());
        assert!(conn
            .execute("UPDATE audit SET outcome = 'x' WHERE id = 1", [])
            .is_err());
    }

    /// ADR-0088: a preview entry's row names the forward and its port (none for a refused entry), fixed like the rest; other rows
    /// name neither.
    #[test]
    fn a_preview_entry_row_names_the_forward_and_its_port() {
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        audit
            .record_target(
                "abc123",
                10,
                "eda",
                "preview.enter",
                "ok",
                &Target::of_preview("n1", "fw-1", 5173),
            )
            .unwrap();
        audit
            .record_target(
                "abc123",
                11,
                "eda",
                "preview.enter",
                "preview.unknown",
                &Target::of_preview("n1", "fw-2", 0),
            )
            .unwrap();
        audit
            .record(12, "owner", "AgentStop", "n1", "sent")
            .unwrap();
        let rows: Vec<_> = audit.list(0, None, 10).unwrap();
        let json: Vec<_> = rows.iter().map(json_value).collect();
        assert_eq!(
            (json[0]["forward_id"].as_str(), json[0]["port"].as_u64()),
            (Some("fw-1"), Some(5173))
        );
        assert_eq!(json[0]["node"], "n1");
        assert_eq!(
            (json[1]["forward_id"].as_str(), json[1]["port"].as_u64()),
            (Some("fw-2"), Some(0))
        );
        assert_eq!(
            (json[2]["forward_id"].as_str(), json[2]["port"].as_u64()),
            (Some(""), Some(0))
        );
        let conn = store.lock().unwrap();
        assert!(conn
            .execute("UPDATE audit SET port = 1 WHERE id = 3", [])
            .is_err());
        assert!(conn
            .execute("UPDATE audit SET forward_id = 'x' WHERE id = 3", [])
            .is_err());
        // The outcome of a `sent` row still settles.
        drop(conn);
        audit.finish(3, "ok").unwrap();
        assert_eq!(audit.outcome(3).as_deref(), Some("ok"));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod rollup_tests {
    use super::*;
    use crate::hub::Hub;
    use crate::session::NodeSession;
    use agora_protocol::handshake::Support;
    use agora_protocol::v1::{self, event::Body, Event, Hello, Resume, Role};
    use prost::Message;

    const MIN: u64 = 60_000;

    fn key(minute: u64, who: &str) -> RollupKey {
        RollupKey {
            minute_ms: minute * MIN,
            who: who.into(),
            session: "s1".into(),
            node: "n1".into(),
            project_id: String::new(),
            agent_id: "a-1".into(),
        }
    }

    fn cand(f: &Fixture, minute: u64) -> RollupCandidate {
        RollupCandidate {
            key: key(minute, "owner"),
            moved: f.hub.state_moved_at("n1/a-1"),
        }
    }

    /// The open minutes: a closed one is taken, the open one stays; all at once on a flush; past the cap the oldest go early.
    #[test]
    fn minutes_close_and_the_oldest_go_first_past_the_cap() {
        let mut r = Rollup::default();
        assert!(
            r.add(key(1, "owner")).is_empty()
                && r.add(key(1, "owner")).is_empty()
                && r.add(key(2, "owner")).is_empty()
        );
        let closed = r.take(2 * MIN + 5, false);
        assert_eq!(closed, vec![(key(1, "owner"), 2)]);
        assert_eq!(r.len(), 1);
        assert_eq!(r.take(2 * MIN + 5, true), vec![(key(2, "owner"), 1)]);
        for i in 0..ROLLUP_CAP {
            assert!(r.add(key(10, &format!("u{i:05}"))).is_empty());
        }
        let early = r.add(key(11, "late"));
        assert_eq!(early, vec![(key(10, "u00000"), 1)]);
        assert_eq!(r.len(), ROLLUP_CAP);
        assert_eq!(rollup_count(&rollup_action(37)), Some(37));
        assert_eq!(rollup_count("TerminalInput"), None);
        assert_eq!(rollup_count("TerminalInput[count=x]"), None);
    }

    fn ok() -> v1::CommandResponse {
        v1::CommandResponse {
            request_id: "r".into(),
            result: Some(v1::command_response::Result::Ok(v1::CommandOk::default())),
        }
    }

    fn refused(code: &str) -> v1::CommandResponse {
        v1::CommandResponse {
            request_id: "r".into(),
            result: Some(v1::command_response::Result::Err(v1::ErrorInfo {
                code: code.into(),
                ..Default::default()
            })),
        }
    }

    fn event(seq: u64, body: Body) -> Vec<u8> {
        Event {
            producer_id: "n1".into(),
            seq,
            at_ms: seq,
            body: Some(body),
        }
        .encode_to_vec()
    }

    /// A hub whose view has machine n1, its agent a-1 (working) and that agent's terminal t-1; `feed` gives it more of n1's events.
    struct Fixture {
        hub: Hub,
        seq: u64,
    }

    impl Fixture {
        fn new(store: SqliteStore) -> Self {
            let mut f = Self {
                hub: Hub::open(store).unwrap(),
                seq: 0,
            };
            f.feed(Body::NodeOnline(v1::NodeOnline {
                node_id: "n1".into(),
                hostname: "h".into(),
                ..Default::default()
            }));
            f.feed(Body::AgentStarted(v1::AgentStarted {
                agent_id: "a-1".into(),
                node_id: "n1".into(),
                ..Default::default()
            }));
            f.state(v1::AgentState::Working);
            f.feed(Body::TerminalOpened(v1::TerminalOpened {
                terminal_id: "t-1".into(),
                agent_id: "a-1".into(),
                node_id: "n1".into(),
                ..Default::default()
            }));
            f
        }

        fn feed(&mut self, body: Body) {
            self.feed_at(self.seq + 1, body);
        }

        /// [`Self::feed`] with the time the event says.
        fn feed_at(&mut self, at_ms: u64, body: Body) {
            let sup = Support {
                generations: vec![1],
                capabilities: vec![],
                required: vec![],
            };
            let mut s = NodeSession::new(self.hub.store(), "n1", &sup);
            s.hello(
                &Hello {
                    known_hub_epoch: 0,
                    role: Role::Node as i32,
                    protocol_generations: vec![1],
                    capabilities: vec![],
                    build: "t".into(),
                    locale: None,
                    hub_record: None,
                },
                0,
            )
            .unwrap();
            s.resume(&Resume {
                last_acked_seq: Some(self.seq),
            })
            .unwrap();
            self.seq += 1;
            let mut e = Event::decode(event(self.seq, body).as_slice()).unwrap();
            e.at_ms = at_ms;
            self.hub.ingest(&mut s, &e.encode_to_vec()).unwrap();
        }

        fn state(&mut self, state: v1::AgentState) {
            self.feed(Body::AgentStateChanged(v1::AgentStateChanged {
                agent_id: "a-1".into(),
                state: state as i32,
                reported: true,
            }));
        }

        fn candidate(&self, req: &v1::CommandRequest, now_ms: u64) -> Option<RollupCandidate> {
            let (target, _) = self.hub.audit_target(req);
            self.hub
                .audit_rollup_key(req, &target, "owner", "s1", now_ms)
        }
    }

    fn input(terminal: &str) -> v1::CommandRequest {
        v1::CommandRequest {
            request_id: "r".into(),
            target_node: "n1".into(),
            command: Some(v1::command_request::Command::TerminalInput(
                v1::TerminalInput {
                    terminal_id: terminal.into(),
                    data: b"ls".to_vec(),
                },
            )),
            ..Default::default()
        }
    }

    /// A request to start an agent that its machine says again after a new connection carries the time it was asked: its audit row has
    /// that earlier time, stands after the rows written before it, and the chain holds.
    #[test]
    fn a_start_request_said_again_is_audited_at_the_time_it_was_asked() {
        let mut f = Fixture::new(SqliteStore::open_in_memory().unwrap());
        let ask = |id: &str| {
            Body::ApprovalRequested(v1::ApprovalRequested {
                approval_id: id.into(),
                agent_id: "a-1".into(),
                action: "agent.start".into(),
                detail: "{}".into(),
                ..Default::default()
            })
        };
        f.feed_at(1_000, ask("first"));
        f.feed_at(5_000, ask("second"));
        f.feed_at(1_000, ask("first"));
        let store = f.hub.store();
        let rows: Vec<(u64, String)> = Audit::new(store)
            .list(0, Some("n1/a-1"), 100)
            .unwrap()
            .into_iter()
            .filter(|e| e.action == "agent.start.asked")
            .map(|e| (e.at_ms, e.outcome))
            .collect();
        let row = |at, id: &str| (at, id.to_string());
        assert_eq!(
            rows,
            [
                row(1_000, "first"),
                row(5_000, "second"),
                row(1_000, "first")
            ]
        );
        assert!(crate::audit_chain::verify(&store.lock().unwrap()).is_ok());
    }

    /// A minute of ok input is one row at its start, linked; a refusal, an error, an answer without a result, and an input whose agent
    /// changed state meanwhile are each their own row at once; rows written at a minute's close come after rows of a later time in link
    /// order, and the chain, the list and the JSON take that; a copy made after the flush holds them.
    #[test]
    fn a_minute_of_input_is_one_linked_row_and_the_rest_their_own() {
        let dir = std::env::temp_dir().join(format!("agora-rollup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut f = Fixture::new(SqliteStore::open(&dir.join("hub.db")).unwrap());
        let sent_before_change = cand(&f, 6);
        let hub = &f.hub;
        for _ in 0..3 {
            hub.audit_rollup_answered(cand(&f, 5), Ok(&ok()), 5 * MIN + 10);
        }
        hub.audit_rollup_answered(cand(&f, 6), Ok(&ok()), 6 * MIN + 1);
        hub.audit_rollup_answered(cand(&f, 6), Ok(&ok()), 6 * MIN + 2);
        hub.audit_rollup_answered(
            cand(&f, 6),
            Ok(&refused("approval.grant_required")),
            6 * MIN + 3,
        );
        hub.audit_rollup_answered(cand(&f, 6), Err("node.timeout"), 6 * MIN + 4);
        let empty = v1::CommandResponse {
            request_id: "r".into(),
            result: None,
        };
        hub.audit_rollup_answered(cand(&f, 6), Ok(&empty), 6 * MIN + 5);
        assert_eq!(hub.audit_rollup_open(), 2);
        // The agent changed state between the send and the answer (a prompt came up): that "ok" is its own row.
        f.state(v1::AgentState::Idle);
        f.hub
            .audit_rollup_answered(sent_before_change, Ok(&ok()), 6 * MIN + 6);
        let hub = &f.hub;
        // Minute 5 closed by 6:30, minute 6 not.
        assert_eq!(hub.flush_audit_rollup(6 * MIN + 30_000, false), 1);
        assert_eq!(hub.flush_audit_rollup(6 * MIN + 31_000, true), 1);
        assert_eq!(hub.audit_rollup_open(), 0);
        let rows = Audit::new(hub.store()).list(0, None, 20).unwrap();
        let seen: Vec<(&str, u64, &str)> = rows
            .iter()
            .map(|r| (r.action.as_str(), r.at_ms, r.outcome.as_str()))
            .collect();
        assert_eq!(
            seen,
            vec![
                ("TerminalInput", 6 * MIN + 3, "approval.grant_required"),
                ("TerminalInput", 6 * MIN + 4, "node.timeout"),
                ("TerminalInput", 6 * MIN + 5, "protocol.invalid_message"),
                ("TerminalInput", 6 * MIN + 6, "ok"),
                ("TerminalInput[count=3]", 5 * MIN, "ok"),
                ("TerminalInput[count=2]", 6 * MIN, "ok"),
            ]
        );
        assert_eq!(json_value(&rows[4])["count"], 3);
        assert!(json_value(&rows[0]).get("count").is_none());
        let report = crate::audit_chain::verify(&hub.store().lock().unwrap()).unwrap();
        assert_eq!((report.links, report.late), (6, 0));
        let export = dir.join("export.db");
        hub.store().export_to(&export).unwrap();
        let (copied, _) = crate::audit_chain::verify_file(&export, None).unwrap();
        assert_eq!(copied.links, 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F2450 (K14 audit): one row per terminal and minute (protocol.md). An input sent in a minute and answered after the 5 s tick
    /// already wrote that minute (any tick that falls between a send and its answer across a minute's end) must not make a second row
    /// for the same terminal and minute.
    #[test]
    fn an_input_answered_after_its_minute_was_written_makes_no_second_row_for_it() {
        let f = Fixture::new(SqliteStore::open_in_memory().unwrap());
        let hub = &f.hub;
        // Control: two inputs of minute 5, both answered in it, are one row.
        hub.audit_rollup_answered(cand(&f, 5), Ok(&ok()), 5 * MIN + 10);
        hub.audit_rollup_answered(cand(&f, 5), Ok(&ok()), 5 * MIN + 20);
        // Sent at the end of minute 5, still on its way when the tick writes minute 5 at 6:00.1.
        let late = cand(&f, 5);
        assert_eq!(hub.flush_audit_rollup(6 * MIN + 100, false), 1);
        // Answered at 6:00.2.
        hub.audit_rollup_answered(late, Ok(&ok()), 6 * MIN + 200);
        hub.flush_audit_rollup(7 * MIN + 100, false);
        let rows = Audit::new(hub.store()).list(0, None, 20).unwrap();
        let mut by_minute = std::collections::BTreeMap::<u64, Vec<&str>>::new();
        for r in &rows {
            by_minute
                .entry(r.at_ms)
                .or_default()
                .push(r.action.as_str());
        }
        let minute_5 = by_minute.get(&(5 * MIN)).cloned().unwrap_or_default();
        println!("rows by at_ms: {by_minute:?}");
        assert_eq!(
            minute_5,
            vec!["TerminalInput[count=2]"],
            "the rows of minute 5 and terminal t-1"
        );
        let counted: u64 = rows.iter().filter_map(|r| rollup_count(&r.action)).sum();
        assert_eq!(counted, 3, "every input counted once");
        // It counts in the first minute still open when it was answered.
        assert_eq!(
            by_minute.get(&(6 * MIN)).cloned().unwrap_or_default(),
            vec!["TerminalInput[count=1]"]
        );
    }

    /// F2450 (agent-113's review): a flush of everything (a stop, a step down) at 6:30 writes the open minute 6 too, so an answer of
    /// minute 6 that comes after it counts in minute 7, never in a second row of minute 6.
    #[test]
    fn an_answer_after_a_flush_of_everything_counts_in_the_next_minute() {
        let f = Fixture::new(SqliteStore::open_in_memory().unwrap());
        let hub = &f.hub;
        hub.audit_rollup_answered(cand(&f, 6), Ok(&ok()), 6 * MIN + 10_000);
        let late = cand(&f, 6);
        assert_eq!(hub.flush_audit_rollup(6 * MIN + 30_000, true), 1);
        hub.audit_rollup_answered(late, Ok(&ok()), 6 * MIN + 40_000);
        assert_eq!(hub.flush_audit_rollup(8 * MIN, false), 1);
        let rows = Audit::new(hub.store()).list(0, None, 20).unwrap();
        let seen: Vec<(&str, u64)> = rows.iter().map(|r| (r.action.as_str(), r.at_ms)).collect();
        assert_eq!(
            seen,
            vec![
                ("TerminalInput[count=1]", 6 * MIN),
                ("TerminalInput[count=1]", 7 * MIN)
            ]
        );
    }

    /// F2450: a count for a minute a take already wrote (its answer's clock was read just before the tick took that minute) goes into
    /// the first open minute; minutes still open are counted as they are; an all-flush, which writes the current minute too, moves the
    /// first open minute to the next one.
    #[test]
    fn a_count_for_a_written_minute_goes_into_the_first_open_one() {
        let mut r = Rollup::default();
        assert!(r.add(key(5, "owner")).is_empty());
        assert_eq!(r.take(6 * MIN + 100, false), vec![(key(5, "owner"), 1)]);
        assert!(r.add(key(5, "owner")).is_empty());
        assert!(r.add(key(6, "owner")).is_empty());
        assert!(r.add(key(7, "owner")).is_empty());
        assert_eq!(
            r.take(8 * MIN, false),
            vec![(key(6, "owner"), 2), (key(7, "owner"), 1)]
        );
        // An all-flush (a stop, a step down) at 9:30 writes minute 9 as well: a late answer of minute 9, or of an older one, counts in
        // minute 10, never in a second row of minute 9.
        assert!(r.add(key(9, "owner")).is_empty());
        assert_eq!(r.take(9 * MIN + 30_000, true), vec![(key(9, "owner"), 1)]);
        assert!(r.add(key(9, "owner")).is_empty());
        assert!(r.add(key(8, "owner")).is_empty());
        assert!(r.take(10 * MIN - 1, false).is_empty());
        assert_eq!(r.take(11 * MIN, false), vec![(key(10, "owner"), 2)]);
    }

    /// Only input to an agent with nothing waiting for an answer, in a state the hub has known for 5 s, rolls up: not right after its
    /// state changed, not while it is blocked, not while a request of its is open, never to a terminal the hub does not know, and never
    /// another command.
    #[test]
    fn input_rolls_up_only_while_nothing_waits_for_an_answer() {
        let mut f = Fixture::new(SqliteStore::open_in_memory().unwrap());
        let t0 = 5 * MIN;
        assert!(
            f.candidate(&input("t-1"), t0).is_none(),
            "first seen in this state: it may have just changed"
        );
        assert!(f
            .candidate(&input("t-1"), t0 + STATE_SETTLE_MS - 1)
            .is_none());
        let c = f
            .candidate(&input("t-1"), t0 + STATE_SETTLE_MS)
            .expect("rolls up");
        assert_eq!(
            (
                c.key.minute_ms,
                c.key.agent_id.as_str(),
                c.key.node.as_str(),
                c.moved
            ),
            (5 * MIN, "a-1", "n1", f.hub.state_moved_at("n1/a-1"))
        );
        assert!(
            f.candidate(&input("t-9"), t0 + 9_000).is_none(),
            "an unknown terminal"
        );
        let resize = v1::CommandRequest {
            target_node: "n1".into(),
            command: Some(v1::command_request::Command::TerminalResize(
                v1::TerminalResize {
                    terminal_id: "t-1".into(),
                    cols: 80,
                    rows: 24,
                },
            )),
            ..Default::default()
        };
        assert!(
            f.candidate(&resize, t0 + 9_000).is_none(),
            "another command"
        );
        f.state(v1::AgentState::Blocked);
        assert!(
            f.candidate(&input("t-1"), t0 + 20_000).is_none(),
            "blocked: it waits for an answer"
        );
        f.state(v1::AgentState::Working);
        assert!(
            f.candidate(&input("t-1"), t0 + 30_000).is_none(),
            "working again, but only just"
        );
        assert!(f.candidate(&input("t-1"), t0 + 36_000).is_some());
        f.feed(Body::ApprovalRequested(v1::ApprovalRequested {
            approval_id: "ap-1".into(),
            agent_id: "a-1".into(),
            action: "run_command".into(),
            ..Default::default()
        }));
        assert!(
            f.candidate(&input("t-1"), t0 + 40_000).is_none(),
            "a request of its is open"
        );
    }

    /// K14: an agent that ended (or whose node restarted) between an input's send and its answer changed state meanwhile: an
    /// "ok" then is its own row, never a count in the minute. `AgentStateChanged` already moves the rollup position; `AgentExited`,
    /// `AgentInterrupted` and a `NodeOnline` that moves every agent to `Done` must too.
    #[test]
    fn an_input_answered_after_its_agent_ended_is_its_own_row() {
        for end in ["exit", "interrupt", "restart"] {
            let mut f = Fixture::new(SqliteStore::open_in_memory().unwrap());
            let sent_before_end = cand(&f, 6);
            let moved_before = f.hub.state_moved_at("n1/a-1");
            match end {
                "exit" => f.feed(Body::AgentExited(v1::AgentExited {
                    agent_id: "a-1".into(),
                    exit_code: 0,
                    ..Default::default()
                })),
                "interrupt" => f.feed(Body::AgentInterrupted(v1::AgentInterrupted {
                    agent_id: "a-1".into(),
                    kind: "fixture".into(),
                    resumable: false,
                    ..Default::default()
                })),
                _ => f.feed(Body::NodeOnline(v1::NodeOnline {
                    node_id: "n1".into(),
                    ..Default::default()
                })),
            }
            assert_ne!(
                f.hub.state_moved_at("n1/a-1"),
                moved_before,
                "{end}: an end is a state change the rollup sees"
            );
            // (That the end moved the agent to Done is the projection's own contract, covered there.)
            f.hub
                .audit_rollup_answered(sent_before_end, Ok(&ok()), 6 * MIN + 6);
            f.hub.flush_audit_rollup(8 * MIN, false);
            let rows = Audit::new(f.hub.store()).list(0, None, 20).unwrap();
            let seen: Vec<(&str, &str)> = rows
                .iter()
                .map(|r| (r.action.as_str(), r.outcome.as_str()))
                .collect();
            assert_eq!(
                seen,
                vec![("TerminalInput", "ok")],
                "{end}: the answered input is its own row, never a count"
            );
        }
    }

    /// K14 (hot path: terminal input): what one input costs the hub's audit before (a `sent` row, then its outcome) and after (the
    /// roll-up check and a count in memory), interleaved on one WAL file, best of 8 rounds of 2000; `threads` clients at once. Run by
    /// hand: `cargo test --release -p agora-hub --lib rollup_tests::input_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn input_cost() {
        let dir = std::env::temp_dir().join(format!("agora-rollup-cost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = Fixture::new(SqliteStore::open(&dir.join("hub.db")).unwrap());
        let req = input("t-1");
        let t0 = 10 * MIN;
        let _ = f.candidate(&req, t0);
        let target = Target::of_agent("n1", "a-1", "");
        for threads in [1usize, 2, 4] {
            let (mut before, mut after) = (f64::MAX, f64::MAX);
            for round in 0..8u64 {
                let t = std::time::Instant::now();
                std::thread::scope(|sc| {
                    for _ in 0..threads {
                        sc.spawn(|| {
                            let audit = Audit::new(f.hub.store());
                            for i in 0..2000u64 {
                                let id = audit
                                    .record_target(
                                        "s1",
                                        round * 10_000 + i,
                                        "owner",
                                        "TerminalInput",
                                        "sent",
                                        &target,
                                    )
                                    .unwrap();
                                audit.finish(id, "ok").unwrap();
                            }
                        });
                    }
                });
                before = before.min(t.elapsed().as_secs_f64() / (2000.0 * threads as f64) * 1e6);
                let t = std::time::Instant::now();
                std::thread::scope(|sc| {
                    for _ in 0..threads {
                        sc.spawn(|| {
                            for i in 0..2000u64 {
                                let now = t0 + STATE_SETTLE_MS + round * 10_000 + i;
                                let c = f.candidate(&req, now).unwrap();
                                f.hub.audit_rollup_answered(c, Ok(&ok()), now);
                            }
                        });
                    }
                });
                after = after.min(t.elapsed().as_secs_f64() / (2000.0 * threads as f64) * 1e6);
                f.hub.flush_audit_rollup(u64::MAX / 2, true);
            }
            println!("ROLLUP_COST {threads} client(s), per input, best of 8 x 2000 each: before {before:.1} us (sent row + outcome), after {after:.2} us (check + count)");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finish_with_sent_does_not_corrupt_audit_chain_f2780() {
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        let id = audit
            .record(10, "eda", "AgentStop", "node-1", "sent")
            .unwrap();
        audit.finish(id, "sent").unwrap();
        audit.finish(id, "ok").unwrap();
        let conn = store.lock().unwrap();
        assert!(crate::audit_chain::verify(&conn).is_ok());
    }

    #[test]
    fn a_report_write_failure_after_commit_does_not_repeat_the_command_row() {
        let store = SqliteStore::open_in_memory().unwrap();
        let audit = Audit::new(&store);
        let decision = ApprovalDecision::from_resolved("bash", false, 0).unwrap();
        let target = Target {
            node: "machine",
            approval_decision: Some(decision),
            approval_key: "machine/ask".into(),
            ..Target::default()
        };
        audit
            .reported_at(
                "machine/ask",
                ReportedDecision {
                    at_ms: 20,
                    node: "machine".into(),
                    decision,
                    project_id: "project".into(),
                    agent_id: "agent".into(),
                    signer_device_id: "phone".into(),
                },
                100,
            )
            .unwrap();
        store
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TEMP TRIGGER fail_report BEFORE INSERT ON audit
                 WHEN NEW.session = '' AND NEW.signer_verified = 0
                 BEGIN SELECT RAISE(FAIL, 'report blocked'); END;",
            )
            .unwrap();
        let result = audit.record_target_immediate(
            "s1",
            10,
            "owner",
            "ApprovalResolve",
            "node.offline",
            &target,
        );
        assert!(result.id.is_some());
        assert_eq!(result.missing, Some("report_missing"));
        assert_eq!(
            audit
                .list(0, None, 100)
                .unwrap()
                .into_iter()
                .filter(|row| row.action == "ApprovalResolve")
                .count(),
            1
        );
    }

    #[test]
    fn a_busy_immediate_insert_is_not_tried_again() {
        let dir = std::env::temp_dir().join(format!(
            "agora-audit-busy-{}-{}",
            std::process::id(),
            crate::server::now_ms()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("hub.db");
        let store = SqliteStore::open(&path).unwrap();
        let other = SqliteStore::open(&path).unwrap();
        store
            .lock()
            .unwrap()
            .busy_timeout(std::time::Duration::from_millis(20))
            .unwrap();
        other
            .lock()
            .unwrap()
            .execute_batch("BEGIN IMMEDIATE")
            .unwrap();
        let result = Audit::new(&store).record_target_immediate(
            "s1",
            10,
            "owner",
            "node.forget",
            "ok",
            &Target::default(),
        );
        assert!(result.id.is_none());
        assert!(!result.delayed);
        assert_eq!(result.missing, Some("row_missing"));
        other.lock().unwrap().execute_batch("ROLLBACK").unwrap();
        drop(other);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
