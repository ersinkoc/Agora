//! Task creation and detail on a shared board (ADR-0148). The console owns the interaction.
//! The hub authorizes each command and checks the claim revision, task text and dependencies.

use agora_i18n::{key, Arg};
use agora_protocol::v1::{
    board_edit::Edit, command_request::Command, BoardEdit, BoardTaskCreate, DispatchFailureReason,
    PersonRole, ProjectTeam, TaskFields, TaskFlowRun, TaskFlowRunState, TaskHistoryKind,
    TaskPriority, TaskRead, TaskReadResult, TaskTakeBack, TeamRole,
};

use super::{one_line, Card, NAME_MAX, TITLE_MAX};
use crate::render::{plain, plain_keeping_emoji, Text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Actions {
    pub create: bool,
    pub read: bool,
    pub take_back: bool,
    /// ADR-0169 decision 7: the owner stops the flow in force, or one task's run of it.
    pub stop_flow: bool,
}

impl Actions {
    pub fn from_hub(role: PersonRole, local: bool, edits: bool, history: bool) -> Self {
        let owner = role == PersonRole::Owner && !local;
        Self {
            create: owner && edits,
            read: !local && history && matches!(role, PersonRole::Owner | PersonRole::Member),
            take_back: owner && history,
            stop_flow: role == PersonRole::Owner,
        }
    }

    /// The existing t key in shared task details. A fresh claim never becomes an edit.
    pub fn detail_command(
        self,
        project: &str,
        card: &Card,
        revision: u64,
        stage: bool,
    ) -> Option<Command> {
        if card.column == super::Column::Doing {
            return self.take_back(project, &card.task_id, revision);
        }
        // A flow may have parked the card while it was already in To do. Sending
        // the stage again is how the person clears that release reason.
        (self.create
            && self.read
            && stage
            && revision == 0
            && card.column == super::Column::Backlog
            && card.fields.as_ref().is_some_and(|fields| {
                !fields.archived
                    && fields.released_by == "flow"
                    && fields.release_reason == "blocked"
            }))
        .then(|| {
            Command::BoardEdit(BoardEdit {
                project_id: project.to_owned(),
                edit: Some(Edit::Change(agora_protocol::v1::BoardTaskChange {
                    task_id: card.task_id.clone(),
                    stage: Some(agora_protocol::v1::TaskStage::Todo as i32),
                    ..Default::default()
                })),
            })
        })
    }

    pub fn take_back(self, project: &str, task: &str, revision: u64) -> Option<Command> {
        (self.take_back && revision != 0).then(|| {
            Command::TaskTakeBack(TaskTakeBack {
                project_id: project.to_owned(),
                task_id: task.to_owned(),
                claim_revision: revision,
                local_board_node_id: String::new(),
            })
        })
    }
}

pub const TITLE_BYTES: usize = 512;
pub const DETAIL_BYTES: usize = 16 * 1024;
pub const LABEL_COUNT: usize = 8;
pub const LABEL_BYTES: usize = 32;
pub const DEPENDENCY_COUNT: usize = 32;
pub const TASK_ID_BYTES: usize = 128;

#[derive(Default)]
pub struct Draft {
    pub title: String,
    pub detail: String,
    pub priority: TaskPriority,
    pub labels: Vec<String>,
    pub depends_on: Vec<String>,
}

impl Draft {
    pub fn command(self, project: &str) -> Result<Command, &'static str> {
        if self.title.trim().is_empty() || self.title.len() > TITLE_BYTES {
            return Err(key!("tui-task-title-limit"));
        }
        if self.detail.len() > DETAIL_BYTES {
            return Err(key!("tui-task-detail-limit"));
        }
        if !valid_labels(&self.labels) {
            return Err(key!("tui-task-label-limit"));
        }
        if !valid_dependencies(&self.depends_on) {
            return Err(key!("tui-task-dependencies-limit"));
        }
        Ok(Command::BoardEdit(BoardEdit {
            project_id: project.to_owned(),
            edit: Some(Edit::Create(BoardTaskCreate {
                title: self.title,
                detail: self.detail,
                depends_on: self.depends_on,
                priority: self.priority as i32,
                labels: self.labels,
                // ADR-0163: the terminal client adds to the Backlog.
                stage: 0,
            })),
        }))
    }
}

pub fn valid_labels(labels: &[String]) -> bool {
    labels.len() <= LABEL_COUNT
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= LABEL_BYTES
                && !label
                    .chars()
                    .any(|c| c.is_control() || agora_core::text::is_hidden(c))
        })
}

pub fn valid_dependencies(ids: &[String]) -> bool {
    ids.len() <= DEPENDENCY_COUNT && ids.iter().all(|id| valid_id(id))
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= TASK_ID_BYTES
        && !id.contains('/')
        && !id
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || agora_core::text::is_hidden(c))
}

pub fn read(project: &str, task: &str) -> Command {
    Command::TaskRead(TaskRead {
        project_id: project.to_owned(),
        task_id: task.to_owned(),
    })
}

pub const PRIORITIES: [TaskPriority; 5] = [
    TaskPriority::Unspecified,
    TaskPriority::Low,
    TaskPriority::Normal,
    TaskPriority::High,
    TaskPriority::Urgent,
];

pub fn priority_key(priority: TaskPriority) -> &'static str {
    match priority {
        TaskPriority::Unspecified => key!("tui-task-priority-none"),
        TaskPriority::Low => key!("tui-task-priority-low"),
        TaskPriority::Normal => key!("tui-task-priority-normal"),
        TaskPriority::High => key!("tui-task-priority-high"),
        TaskPriority::Urgent => key!("tui-task-priority-urgent"),
    }
}

pub(super) fn labels(fields: &TaskFields) -> String {
    fields
        .labels
        .iter()
        .take(LABEL_COUNT)
        .map(|label| one_line(label, LABEL_BYTES))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn provenance(fields: Option<&TaskFields>, t: Text<'_>) -> Vec<String> {
    let Some(fields) = fields else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if !fields.created_by.is_empty() {
        lines.push(t(
            key!("tui-task-created-by"),
            &[("name", Arg::Str(one_line(&fields.created_by, NAME_MAX)))],
        ));
    }
    if fields.released_by == "flow" && fields.release_reason == "blocked" {
        lines.push(t(key!("tui-flow-set-aside"), &[]));
    } else if !fields.release_reason.is_empty() {
        lines.push(t(
            key!("tui-task-release-reason"),
            &[(
                "reason",
                Arg::Str(one_line(&fields.release_reason, TITLE_MAX)),
            )],
        ));
    }
    lines
}

// Taken::history_text is already on older cards. Parse only the complete stored
// shape. A person's Reopened note can look just like it.
#[derive(Clone, Copy)]
struct FlowHistory<'a> {
    step: &'a str,
    word: &'a str,
    count: u32,
}

fn flow_history(body: &str) -> Option<FlowHistory<'_>> {
    let (step, rest) = body.split_once(" · ")?;
    let (word, count) = rest.split_once(" · went back ")?;
    if !agora_protocol::flow::name_ok(step)
        || !word.starts_with(|c: char| c.is_ascii_lowercase())
        || !word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        || !count.as_bytes().first()?.is_ascii_digit()
        || (count.len() > 1 && count.starts_with('0'))
    {
        return None;
    }
    Some(FlowHistory {
        step,
        word,
        count: count.parse().ok()?,
    })
}

// Only show a step when it helps explain the event. Use its recorded id even
// if the project has since replaced the flow.
fn flow_word(word: &str) -> (&'static str, bool) {
    match word {
        "taken" => (key!("tui-flow-word-taken"), false),
        "given" => (key!("tui-flow-word-given"), true),
        "reopened" => (key!("tui-flow-word-reopened"), false),
        "messaged" => (key!("tui-flow-word-messaged"), true),
        "set_aside" => (key!("tui-flow-word-set_aside"), true),
        "moved" => (key!("tui-flow-word-moved"), true),
        "passed" => (key!("tui-flow-word-passed"), true),
        "failed" => (key!("tui-flow-word-failed"), true),
        "decided_before" => (key!("tui-flow-word-decided_before"), true),
        "handed_on" => (key!("tui-flow-word-handed_on"), false),
        "agent_not_confirmed" => (key!("tui-flow-word-agent_not_confirmed"), false),
        "not_delivered" => (key!("tui-flow-word-not_delivered"), true),
        "open" => (key!("tui-flow-word-open"), true),
        "held" => (key!("tui-flow-word-held"), true),
        "reported" => (key!("tui-flow-word-reported"), true),
        "given_back" => (key!("tui-flow-word-given_back"), true),
        "sent_to_review" => (key!("tui-flow-word-sent_to_review"), true),
        "review_withdrawn" => (key!("tui-flow-word-review_withdrawn"), true),
        "left" => (key!("tui-flow-word-left"), true),
        "review_accepted" => (key!("tui-flow-word-review_accepted"), true),
        "review_returned" => (key!("tui-flow-word-review_returned"), true),
        "gone" => (key!("tui-flow-word-gone"), true),
        "next" => (key!("tui-flow-word-next"), false),
        "returned" => (key!("tui-flow-word-returned"), false),
        "blocked" => (key!("tui-flow-word-blocked"), true),
        "task_gone" => (key!("tui-flow-word-task_gone"), false),
        "stopped" => (key!("tui-flow-word-stopped"), false),
        _ => (key!("tui-flow-word-unknown"), false),
    }
}

fn flow_history_lines(out: &mut Vec<String>, row: Option<FlowHistory<'_>>, t: Text<'_>) {
    let Some(row) = row else {
        out.push(format!("  {}", t(key!("tui-flow-word-unknown"), &[])));
        return;
    };
    let (key, show_step) = flow_word(row.word);
    out.push(format!("  {}", t(key, &[])));
    if show_step {
        let step = t(
            key!("tui-flow-word-step"),
            &[("step", Arg::Str(plain(row.step)))],
        );
        out.push(format!("    {step}"));
    }
    if row.count > 0 {
        let count = t(
            key!("tui-flow-word-went-back"),
            &[("n", Arg::Num(i64::from(row.count)))],
        );
        out.push(format!("  {count}"));
    }
}

fn history_key(kind: TaskHistoryKind, reason: DispatchFailureReason) -> &'static str {
    if matches!(
        kind,
        TaskHistoryKind::DispatchFailed | TaskHistoryKind::TakenBack
    ) {
        match reason {
            DispatchFailureReason::LeaderChanged => return key!("tui-task-history-leader-changed"),
            DispatchFailureReason::FlowStopped => return key!("tui-task-history-flow-stopped"),
            DispatchFailureReason::Expired => return key!("tui-task-history-expired"),
            DispatchFailureReason::Refused => return key!("tui-task-history-refused"),
            DispatchFailureReason::NotDelivered => return key!("tui-task-history-not-delivered"),
            DispatchFailureReason::Unspecified => {}
        }
    }
    match kind {
        TaskHistoryKind::Unspecified => key!("tui-task-history-unknown"),
        TaskHistoryKind::Created => key!("tui-task-history-created"),
        TaskHistoryKind::Edited => key!("tui-task-history-edited"),
        TaskHistoryKind::Claimed => key!("tui-task-history-claimed"),
        TaskHistoryKind::Dispatched => key!("tui-task-history-dispatched"),
        TaskHistoryKind::HandedOff => key!("tui-task-history-handed-off"),
        TaskHistoryKind::Released => key!("tui-task-history-released"),
        TaskHistoryKind::Completed => key!("tui-task-history-completed"),
        TaskHistoryKind::Accepted => key!("tui-task-history-accepted"),
        TaskHistoryKind::Returned => key!("tui-task-history-returned"),
        TaskHistoryKind::Archived => key!("tui-task-history-archived"),
        TaskHistoryKind::Restored => key!("tui-task-history-restored"),
        TaskHistoryKind::TakenBack => key!("tui-task-history-taken-back"),
        TaskHistoryKind::DispatchFailed => key!("tui-task-history-dispatch-failed"),
        TaskHistoryKind::Checkpoint => key!("tui-task-history-checkpoint"),
        TaskHistoryKind::Transferred => key!("tui-task-history-transferred"),
        TaskHistoryKind::Staged => key!("tui-task-history-staged"),
        TaskHistoryKind::Reopened => key!("tui-task-history-reopened"),
        TaskHistoryKind::MarkedDone => key!("tui-task-history-marked-done"),
        TaskHistoryKind::SentToReview => key!("tui-task-history-sent-to-review"),
        // ADR-0169 Amendment A (t-6269): a step the flow in force took on the task.
        TaskHistoryKind::FlowStep => key!("tui-task-history-flow-step"),
    }
}

/// The most bytes of the agent part of a leader's key a line may carry (the hub's own bound).
const LEADER_AGENT_BYTES: usize = 256;

/// t-6710 (t-3205 S11b, t-6239): the leader a hub's hand-on or give line names, `leader:` and a hub-wide agent key `machine/agent`,
/// read as strictly as the window reads it (`leaderOfLine`): anything else is the owner's own line, shown as text.
fn leader_of_line(text: &str) -> Option<&str> {
    let key = text.strip_prefix("leader:")?;
    let slash = key.find('/')?;
    let agent = &key[slash + 1..];
    if slash == 0
        || agent.is_empty()
        || agent.contains('/')
        || agent.len() > LEADER_AGENT_BYTES
        || key.chars().any(|c| c.is_control())
    {
        return None;
    }
    Some(key)
}

fn history_age(at: u64, now: u64, t: Text<'_>) -> String {
    let seconds = now.saturating_sub(at) / 1000;
    let (unit, n) = match seconds {
        0..=59 => ("s", seconds),
        60..=3599 => ("min", seconds / 60),
        3600..=86_399 => ("h", seconds / 3600),
        _ => ("d", seconds / 86_400),
    };
    t(
        key!("tui-task-history-age"),
        &[
            ("unit", Arg::Str(unit.into())),
            ("n", Arg::Num(i64::try_from(n).unwrap_or(i64::MAX))),
        ],
    )
}

fn is_former_leader(team: Option<&ProjectTeam>, key: &str) -> bool {
    let (Some(team), Some((node, agent))) = (team, key.split_once('/')) else {
        return false;
    };
    match team
        .members
        .iter()
        .find(|member| member.role() == TeamRole::Leader)
    {
        Some(leader) => leader
            .agent
            .as_ref()
            .is_some_and(|identity| identity.node_id != node || identity.agent_id != agent),
        None => true,
    }
}

/// The state word's key (ADR-0169 decision 7): what the run is doing, as the window's Flow section says it.
fn flow_state_key(state: TaskFlowRunState) -> &'static str {
    match state {
        TaskFlowRunState::Running => key!("tui-task-flow-state-running"),
        TaskFlowRunState::Waiting => key!("tui-task-flow-state-waiting"),
        TaskFlowRunState::Paused => key!("tui-task-flow-state-paused"),
        TaskFlowRunState::Ended => key!("tui-task-flow-state-ended"),
        TaskFlowRunState::Unspecified => key!("tui-task-flow-state-unknown"),
    }
}

/// ADR-0169 E: an older writer can omit the word and a newer one can add words.
/// Only known reasons select a translation. Never show the wire value.
pub(super) fn flow_pause_key(word: &str) -> Option<&'static str> {
    Some(match word {
        "tasks" => key!("tui-task-flow-pause-tasks"),
        "steps" => key!("tui-task-flow-pause-steps"),
        "checks" => key!("tui-task-flow-pause-checks"),
        "expired" => key!("tui-task-flow-pause-expired"),
        "lost" => key!("tui-task-flow-pause-lost"),
        "untaken" => key!("tui-task-flow-pause-untaken"),
        "not_allowed" => key!("tui-task-flow-pause-not_allowed"),
        "earlier" => key!("tui-task-flow-pause-earlier"),
        "timeout" => key!("tui-task-flow-pause-timeout"),
        "stopped" => key!("tui-task-flow-pause-stopped"),
        "inconsistent" => key!("tui-task-flow-pause-inconsistent"),
        "refused" => key!("tui-task-flow-pause-refused"),
        "confinement" => key!("tui-task-flow-pause-confinement"),
        "checkout" => key!("tui-task-flow-pause-checkout"),
        "start" => key!("tui-task-flow-pause-start"),
        _ => return None,
    })
}

/// The card's Flow block: the flow's name and state, why it paused, the step, how many times it went back, and the last note. All of it is the
/// flow's own text, so it is shown as plain text, bounded, never interpreted. A card in no flow has no block.
pub(super) fn flow_lines(run: Option<&TaskFlowRun>, t: Text<'_>) -> Vec<String> {
    let Some(run) = run else {
        return Vec::new();
    };
    let state = if run.state() == TaskFlowRunState::Paused && run.paused_why == "stopped" {
        key!("tui-board-flow-stopped")
    } else {
        flow_state_key(run.state())
    };
    let mut out = vec![t(
        key!("tui-task-flow"),
        &[
            ("name", Arg::Str(one_line(&run.name, NAME_MAX))),
            ("state", Arg::Str(t(state, &[]))),
        ],
    )];
    if run.state() == TaskFlowRunState::Paused {
        if let Some(key) = flow_pause_key(&run.paused_why) {
            out.push(format!("  {}", t(key, &[])));
        }
    }
    if !run.step_id.is_empty() {
        out.push(format!(
            "  {}",
            t(
                key!("tui-task-flow-step"),
                &[("step", Arg::Str(one_line(&run.step_id, NAME_MAX)))],
            )
        ));
    }
    if run.loop_count > 0 {
        out.push(format!(
            "  {}",
            t(
                key!("tui-task-flow-went-back"),
                &[("count", Arg::Num(i64::from(run.loop_count)))],
            )
        ));
    }
    // t-13522: a writer that says the note and the check's output apart says them here; an older one has both in `last_note`.
    let apart = !run.note.is_empty() || !run.check_output.is_empty();
    let note = if apart { &run.note } else { &run.last_note };
    for (title, text) in [
        (key!("tui-task-flow-note"), note),
        (key!("tui-task-flow-output"), &run.check_output),
    ] {
        let text = plain_keeping_emoji(text);
        if text.trim().is_empty() {
            continue;
        }
        out.push(format!("  {}", t(title, &[])));
        out.extend(
            text.lines()
                .take(FLOW_NOTE_LINES)
                .map(|line| format!("    {}", one_line(line, FLOW_NOTE_COLS))),
        );
    }
    out
}

/// A run's note and its check's output are at most 1 KiB on the wire; the screen shows no more than this much of each.
const FLOW_NOTE_LINES: usize = 6;
const FLOW_NOTE_COLS: usize = 200;

pub fn detail_lines(
    card: Option<&Card>,
    result: &TaskReadResult,
    team: Option<&ProjectTeam>,
    now: u64,
    name_of: &dyn Fn(&str) -> String,
    t: Text<'_>,
) -> Vec<String> {
    let mut out = Vec::new();
    // t-10886: its number first, under the title, as people and agents name it.
    if let Some(id) = card.and_then(|card| super::shown_id(&card.task_id)) {
        out.push(one_line(id, TASK_ID_BYTES));
    }
    if let Some(fields) = card.and_then(|card| card.fields.as_ref()) {
        if fields.priority() != TaskPriority::Unspecified {
            out.push(t(priority_key(fields.priority()), &[]));
        }
        if !fields.labels.is_empty() {
            out.push(t(
                key!("tui-task-labels"),
                &[("labels", Arg::Str(labels(fields)))],
            ));
        }
        out.extend(provenance(Some(fields), t));
        if fields.waits_on_archived {
            out.push(t(key!("tui-task-archived-dependency"), &[]));
        } else if fields.waits_on_review {
            // ADR-0195: it can start; what it builds on waits in Review, and it is accepted only after that.
            out.push(t(key!("tui-task-waits-on-review"), &[]));
        }
    }
    let mut flow = flow_lines(card.and_then(|card| card.flow_run.as_ref()), t);
    if let Some(waits) = card.and_then(|card| card.flow_waits.as_ref()) {
        // Under the flow's name and state.
        flow.insert(1.min(flow.len()), format!("  {waits}"));
    }
    out.extend(flow);
    if !result.detail.is_empty() {
        out.extend(
            plain_keeping_emoji(&result.detail)
                .lines()
                .map(str::to_owned),
        );
    }
    if !result.depends_on.is_empty() {
        let dependencies = result
            .depends_on
            .iter()
            .take(DEPENDENCY_COUNT)
            .map(|id| one_line(id, TASK_ID_BYTES))
            .collect::<Vec<_>>()
            .join(", ");
        out.push(t(
            key!("tui-task-dependencies"),
            &[("ids", Arg::Str(dependencies))],
        ));
    }
    out.push(String::new());
    out.push(t(key!("tui-task-history"), &[]));
    if result.history.is_empty() {
        out.push(t(key!("tui-task-history-empty"), &[]));
    }
    let mut previous_block = None;
    for entry in result.history.iter().take(100) {
        let by_flow = entry
            .actor_agent_id
            .strip_prefix("flow:")
            .is_some_and(agora_protocol::flow::name_ok);
        let row = match entry.kind() {
            TaskHistoryKind::FlowStep => flow_history(&entry.text),
            TaskHistoryKind::Reopened if by_flow => flow_history(&entry.text),
            _ => None,
        };
        // One blocked step may also be recorded as the end of the run.
        let block = row
            .filter(|r| by_flow && entry.kind() == TaskHistoryKind::FlowStep && r.word == "blocked")
            .map(|r| (entry.actor_agent_id.as_str(), r.step, r.count));
        let duplicate = block.is_some() && previous_block == block;
        previous_block = block;
        if duplicate {
            continue;
        }
        let mut line = t(history_key(entry.kind(), entry.reason()), &[]);
        let actor = if entry.actor_agent_id.is_empty() {
            one_line(&entry.actor_user_id, NAME_MAX)
        } else {
            one_line(&name_of(&entry.actor_agent_id), NAME_MAX)
        };
        if !actor.is_empty() {
            line.push_str(" · ");
            line.push_str(&actor);
        }
        if !entry.assignee_agent_id.is_empty() && entry.assignee_agent_id != entry.actor_agent_id {
            let name = one_line(&name_of(&entry.assignee_agent_id), NAME_MAX);
            line.push_str(" · ");
            line.push_str(&t(
                key!("tui-task-history-assignee"),
                &[("name", Arg::Str(name))],
            ));
        }
        if entry.at_ms != 0 {
            line.push_str(" · ");
            line.push_str(&history_age(entry.at_ms, now, t));
        }
        out.push(line);
        if entry.kind() == TaskHistoryKind::FlowStep || row.is_some() {
            flow_history_lines(&mut out, row, t);
            continue;
        }
        // A leader's hand-on or give names the leader in its text (`leader:machine/agent`). Compare with the team in the snapshot.
        let leader = match entry.kind() {
            TaskHistoryKind::Transferred | TaskHistoryKind::Dispatched => {
                leader_of_line(&entry.text)
            }
            _ => None,
        };
        match leader {
            Some(leader) => out.push(format!(
                "  {}",
                t(
                    key!("tui-task-history-by-leader"),
                    &[
                        ("leader", Arg::Str(one_line(&name_of(leader), NAME_MAX))),
                        (
                            "former",
                            Arg::Str(
                                if is_former_leader(team, leader) {
                                    "yes"
                                } else {
                                    "no"
                                }
                                .into()
                            )
                        ),
                    ],
                )
            )),
            None => out.extend(plain(&entry.text).lines().map(|line| format!("  {line}"))),
        }
    }
    out
}

pub fn refusal(error: &agora_protocol::v1::ErrorInfo, t: Text<'_>) -> String {
    use agora_protocol::v1::param_value::Value;
    let param = error
        .params
        .get("field")
        .and_then(|param| param.value.as_ref());
    match (error.code.as_str(), param) {
        ("protocol.invalid_message", Some(Value::Str(field))) if field == "claim_revision" => {
            t(key!("tui-task-claim-changed"), &[])
        }
        _ => super::code_text(error, t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agora_protocol::v1::TaskHistoryEntry;

    #[test]
    fn creation_sends_metadata_and_checks_byte_limits() {
        let draft = Draft {
            title: "Verify Turkish input: ğ".into(),
            detail: "Read the report\nCheck the build".into(),
            priority: TaskPriority::High,
            labels: vec!["QA".into()],
            depends_on: vec!["t-2".into()],
        };
        let Ok(Command::BoardEdit(edit)) = draft.command("project") else {
            panic!("expected BoardEdit")
        };
        assert_eq!(edit.project_id, "project");
        let Some(Edit::Create(create)) = edit.edit else {
            panic!("expected create")
        };
        assert_eq!(create.title, "Verify Turkish input: ğ");
        assert_eq!(create.detail, "Read the report\nCheck the build");
        assert_eq!(create.priority(), TaskPriority::High);
        assert_eq!(create.labels, ["QA"]);
        assert_eq!(create.depends_on, ["t-2"]);
        assert!(!valid_labels(&["QA\u{202e}".into()]));
        assert!(!valid_labels(&["ö".repeat(17)]));
        assert!(!valid_dependencies(&["other/t-1".into()]));
        assert!(matches!(
            Draft {
                title: "π".repeat(257),
                ..Draft::default()
            }
            .command("p"),
            Err("tui-task-title-limit")
        ));
    }

    #[test]
    fn only_a_supported_shared_owner_can_take_back_the_revision_that_was_read() {
        let member = Actions::from_hub(PersonRole::Member, false, true, true);
        assert!(member.read && !member.create);
        assert!(member.take_back("p", "t-2", 73).is_none());
        // A machine's own board has none of the shared board's task actions; stopping a flow is the owner's on either board (a
        // `FlowStop` goes to the board's writer) and nobody else's.
        let only_stop = Actions {
            stop_flow: true,
            ..Actions::default()
        };
        assert_eq!(
            Actions::from_hub(PersonRole::Owner, true, true, true),
            only_stop
        );
        assert_eq!(
            Actions::from_hub(PersonRole::Viewer, false, true, true),
            Actions::default()
        );
        assert!(!member.stop_flow);
        assert_eq!(
            Actions::from_hub(PersonRole::Owner, false, false, false),
            only_stop
        );
        let owner = Actions::from_hub(PersonRole::Owner, false, true, true);
        assert!(owner.take_back("p", "t-2", 0).is_none());
        assert!(matches!(
            owner.take_back("p", "t-2", 73),
            Some(Command::TaskTakeBack(request))
                if request.project_id == "p" && request.task_id == "t-2" && request.claim_revision == 73
        ));
    }

    #[test]
    fn a_card_set_aside_by_a_flow_does_not_name_a_column() {
        use agora_protocol::v1::{Snapshot, TaskFields, TaskSnapshot};
        for (writer, released_by) in [(None, "flow"), (Some("desk"), "desk/flow")] {
            let snapshot = Snapshot {
                tasks: vec![TaskSnapshot {
                    task_id: "t-1".into(),
                    project_id: "p".into(),
                    local_board_node_id: writer.unwrap_or_default().into(),
                    fields: Some(TaskFields {
                        released_by: released_by.into(),
                        release_reason: "blocked".into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                }],
                ..Default::default()
            };
            for (catalog, expected) in [
                (agora_i18n::Catalog::english(), "Set aside by the flow"),
                (agora_i18n::Catalog::turkish(), "Akış kenara ayırdı"),
            ] {
                let t =
                    |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
                let b = crate::board::board_for_writer(
                    &snapshot,
                    "p",
                    writer,
                    &[],
                    &Default::default(),
                    &t,
                );
                let mut fields = b.cards()[0].1.fields.clone().unwrap_or_default();
                assert_eq!(provenance(Some(&fields), &t), [expected]);
                fields.released_by = "desk/agent-1".into();
                assert!(provenance(Some(&fields), &t)[0].contains("blocked"));
            }
        }
    }

    #[test]
    fn only_a_shared_owner_can_give_a_parked_card_back_to_the_flow_even_from_to_do() {
        use agora_protocol::v1::{BoardTaskChange, Snapshot, TaskFields, TaskSnapshot, TaskStage};
        let snapshot = Snapshot {
            tasks: vec![TaskSnapshot {
                project_id: "p".into(),
                task_id: "t-2".into(),
                title: "Work".into(),
                fields: Some(TaskFields {
                    released_by: "flow".into(),
                    release_reason: "blocked".into(),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let board = crate::board::board(&snapshot, "p", &[], &|id, _| id.to_owned());
        let mut card = board.cards()[0].1.clone();
        let owner = Actions::from_hub(PersonRole::Owner, false, true, true);
        for stage in [TaskStage::Unspecified, TaskStage::Todo] {
            card.fields.get_or_insert_default().stage = stage as i32;
            assert_eq!(
                owner.detail_command("p", &card, 0, true),
                Some(Command::BoardEdit(BoardEdit {
                    project_id: "p".into(),
                    edit: Some(Edit::Change(BoardTaskChange {
                        task_id: "t-2".into(),
                        stage: Some(TaskStage::Todo as i32),
                        ..Default::default()
                    }))
                }))
            );
        }
        for unavailable in [
            Actions::from_hub(PersonRole::Member, false, true, true),
            Actions::from_hub(PersonRole::Owner, true, true, true),
            Actions::from_hub(PersonRole::Owner, false, false, true),
            Actions::from_hub(PersonRole::Owner, false, true, false),
        ] {
            assert!(unavailable.detail_command("p", &card, 0, true).is_none());
        }
        assert!(owner.detail_command("p", &card, 0, false).is_none());
        assert!(owner.detail_command("p", &card, 73, true).is_none());
        card.column = super::super::Column::Doing;
        assert_eq!(
            owner.detail_command("p", &card, 73, false),
            owner.take_back("p", "t-2", 73)
        );
        card.column = super::super::Column::Backlog;
        card.fields.get_or_insert_default().released_by = "agent-1".into();
        assert!(owner.detail_command("p", &card, 0, true).is_none());
        card.fields = None;
        assert!(owner.detail_command("p", &card, 0, true).is_none());
    }

    /// t-6684: a card in a flow shows the flow, its state, the step, how many times it went back and the last note, as plain bounded
    /// text; a card in none shows no block.
    #[test]
    fn a_card_in_a_flow_shows_its_run_as_plain_bounded_text() {
        let catalog = agora_i18n::Catalog::english();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        assert!(flow_lines(None, &text).is_empty());
        let note = (0..20)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let run = TaskFlowRun {
            name: "lead-dev-review".into(),
            step_id: "review".into(),
            loop_count: 2,
            last_note: format!("\x1b[2Jsent back\u{202e}\n{note}"),
            state: TaskFlowRunState::Waiting.into(),
            ..Default::default()
        };
        let lines = flow_lines(Some(&run), &text);
        assert_eq!(lines[0], "Flow · lead-dev-review · Waiting");
        assert_eq!(lines[1], "  Step · review");
        assert_eq!(lines[2], "  Went back 2 times");
        assert_eq!(lines[3], "  Last note");
        assert!(lines[4].starts_with("    ") && lines[4].contains("sent back"));
        assert_eq!(lines.len(), 4 + FLOW_NOTE_LINES);
        assert!(!lines
            .iter()
            .any(|l| l.contains('\x1b') || l.contains('\u{202e}')));
        let apart = TaskFlowRun {
            loop_count: 0,
            note: "Fix it.\n\nThen again.".into(),
            check_output: "2 failed\u{202e}".into(),
            ..run.clone()
        };
        let lines = flow_lines(Some(&apart), &text);
        assert_eq!(
            lines[2..7],
            [
                "  Last note",
                "    Fix it.",
                "    ",
                "    Then again.",
                "  Check output"
            ]
        );
        assert!(lines.len() == 8 && lines[7].starts_with("    2 failed"));
        assert!(!lines[7].contains('\u{202e}'));
        let once = TaskFlowRun {
            loop_count: 1,
            state: TaskFlowRunState::Ended.into(),
            last_note: String::new(),
            ..run
        };
        let lines = flow_lines(Some(&once), &text);
        assert_eq!(
            lines,
            [
                "Flow · lead-dev-review · Ended",
                "  Step · review",
                "  Went back 1 time"
            ]
        );
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn terminal_flow_words_describe_the_action_without_guessing_an_actor_or_destination() {
        for (catalog, tr) in [
            (agora_i18n::Catalog::english(), false),
            (agora_i18n::Catalog::turkish(), true),
        ] {
            let args = [
                ("name", Arg::Str("triage".into())),
                ("title", Arg::Str("demo".into())),
            ];
            for (id, en, turkish) in [
                ("tui-flow-word-given_back", "Given back.", "Geri verildi."),
                (
                    "tui-flow-word-gone",
                    "The task left the flow.",
                    "Kart akıştan çıktı.",
                ),
                (
                    "tui-task-flow-pause-stopped",
                    "The owner can start",
                    "Devam etmek için",
                ),
                (
                    "tui-task-detail-flow-keys",
                    "t Move to To do",
                    "t Sıradaki’ye taşı",
                ),
                (
                    "tui-task-flow-return-confirm",
                    "” to To do?",
                    "” Sıradaki’ye taşınsın mı?",
                ),
                (
                    "tui-board-flow-stop-run-body",
                    "Work already given stays with its agent.",
                    "Verilmiş iş ajanda kalır.",
                ),
                (
                    "tui-report-keys-flow",
                    "x return for changes",
                    "x düzeltme için geri gönder",
                ),
                (
                    "tui-report-returned-flow",
                    "Returned for changes.",
                    "Düzeltme için geri gönderildi.",
                ),
                (
                    "tui-task-take-back-confirm-flow",
                    "Take back “",
                    "” geri alınsın mı?",
                ),
                (
                    "tui-task-taken-back-flow",
                    "Task taken back.",
                    "Görev geri alındı.",
                ),
            ] {
                let shown = catalog.render(id, &args).unwrap();
                let expected = if tr { turkish } else { en };
                if id == "tui-task-flow-pause-stopped" {
                    assert!(shown.starts_with(expected), "{id}: {shown}");
                } else {
                    assert!(shown.contains(expected), "{id}: {shown}");
                }
            }
        }
    }

    #[test]
    fn a_paused_flow_explains_only_known_reasons_in_the_readers_language() {
        for catalog in [
            agora_i18n::Catalog::english(),
            agora_i18n::Catalog::turkish(),
        ] {
            let text =
                |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
            let lines = |state: TaskFlowRunState, word: &str| {
                let run = TaskFlowRun {
                    name: "triage".into(),
                    state: state.into(),
                    paused_why: word.into(),
                    ..Default::default()
                };
                flow_lines(Some(&run), &text)
            };
            let paused = TaskFlowRunState::Paused;
            let plain = lines(paused, "");
            let stopped = lines(paused, "stopped");
            assert!(stopped[0].contains(&text(key!("tui-board-flow-stopped"), &[])));
            assert_ne!(stopped[0], plain[0]);
            assert_eq!(plain.len(), 1);
            assert_eq!(lines(paused, "tui-task-flow-state-running"), plain);
            assert_eq!(lines(paused, "future\nreason"), plain);
            assert_eq!(
                flow_state_key(TaskFlowRunState::Unspecified),
                key!("tui-task-flow-state-unknown")
            );
            for state in [
                TaskFlowRunState::Running,
                TaskFlowRunState::Waiting,
                TaskFlowRunState::Ended,
            ] {
                assert_eq!(lines(state, "lost"), lines(state, ""));
            }
            for word in [
                "tasks",
                "steps",
                "checks",
                "expired",
                "lost",
                "stopped",
                "inconsistent",
                "refused",
                "confinement",
                "checkout",
                "start",
            ] {
                let shown = lines(paused, word);
                assert_eq!(shown.len(), 2, "{word}");
                let reason = text(&format!("tui-task-flow-pause-{word}"), &[]);
                assert!(!reason.is_empty());
                assert_eq!(shown[1].trim(), reason);
            }
        }
    }

    #[test]
    fn a_long_turkish_pause_reason_wraps_in_the_task_details_without_losing_words() {
        use crate::app::{text_page, text_width, Area};

        let catalog = agora_i18n::Catalog::turkish();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let run = TaskFlowRun {
            name: "triage".into(),
            state: TaskFlowRunState::Paused.into(),
            paused_why: "start".into(),
            ..Default::default()
        };
        let body = flow_lines(Some(&run), &text);
        let reason = text(key!("tui-task-flow-pause-start"), &[]);
        assert!(text_width(&reason) > 80);
        for width in [40, 80] {
            let (page, _, _) = text_page(Area::new(0, 0, width, 24), &[], &body, 0, &[]);
            assert!(page
                .iter()
                .all(|line| text_width(line) <= usize::from(width) - 8));
            let shown = page
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            assert!(shown.ends_with(&reason), "{width}: {shown}");
        }
    }

    fn flow_row(kind: TaskHistoryKind, actor: &str, body: &str) -> TaskHistoryEntry {
        TaskHistoryEntry {
            kind: kind.into(),
            actor_agent_id: actor.into(),
            text: body.into(),
            ..Default::default()
        }
    }

    fn history_rows(history: Vec<TaskHistoryEntry>, t: Text<'_>) -> Vec<String> {
        let result = TaskReadResult {
            history,
            ..Default::default()
        };
        detail_lines(None, &result, None, 0, &|id| id.into(), t)
    }

    #[test]
    fn flow_history_covers_every_word_written_by_the_board_in_both_languages() {
        let words = include_str!("../../../agora-mesh/src/flow-words.txt");
        for catalog in [
            agora_i18n::Catalog::english(),
            agora_i18n::Catalog::turkish(),
        ] {
            let text =
                |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
            for word in words.lines() {
                let kind = if word == "reopened" {
                    TaskHistoryKind::Reopened
                } else {
                    TaskHistoryKind::FlowStep
                };
                let body = format!("wait-review · {word} · went back 0");
                let lines = history_rows(vec![flow_row(kind, "flow:triage", &body)], &text);
                let message = text(&format!("tui-flow-word-{word}"), &[]);
                assert!(!message.is_empty(), "{word}");
                assert_ne!(message, text("tui-flow-word-unknown", &[]), "{word}");
                assert!(
                    lines.iter().any(|line| line.trim() == message),
                    "{word}: {lines:?}"
                );
                assert!(!lines.join(" ").contains("went back"));
            }
        }
    }

    #[test]
    fn flow_history_never_rewrites_a_persons_note_or_prints_an_internal_word() {
        let catalog = agora_i18n::Catalog::turkish();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let note = "triage · reopened · went back 0";
        let other = "triage · reopened · went back 2 trailing";
        let lines = history_rows(
            vec![
                flow_row(TaskHistoryKind::Reopened, "", note),
                flow_row(TaskHistoryKind::Reopened, "flow:triage", other),
                flow_row(
                    TaskHistoryKind::FlowStep,
                    "flow:triage",
                    "start · future_word · went back 0",
                ),
                flow_row(
                    TaskHistoryKind::FlowStep,
                    "flow:triage",
                    "bad step · moved · went back 1",
                ),
                flow_row(
                    TaskHistoryKind::FlowStep,
                    "flow:triage",
                    "start · moved · went back +1",
                ),
            ],
            &text,
        );
        let neutral = text("tui-flow-word-unknown", &[]);
        assert_eq!(lines.iter().filter(|s| s.trim() == neutral).count(), 3);
        assert!(lines.iter().any(|s| s.trim() == note));
        assert!(lines.iter().any(|s| s.trim() == other));
        assert!(!lines.join(" ").contains("future_word"));
    }

    #[test]
    fn flow_history_keeps_the_whole_step_and_the_positive_count_on_a_narrow_screen() {
        use crate::app::{text_page, Area};
        let catalog = agora_i18n::Catalog::turkish();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let step = format!("{}-42", "a".repeat(61));
        let body = format!("{step} · blocked · went back 2");
        let entry = flow_row(TaskHistoryKind::FlowStep, "flow:triage", &body);
        let lines = history_rows(vec![entry.clone(), entry], &text);
        let message = text("tui-flow-word-blocked", &[]);
        assert_eq!(lines.iter().filter(|s| s.trim() == message).count(), 1);
        let count = text("tui-flow-word-went-back", &[("n", Arg::Num(2))]);
        assert!(!count.is_empty() && lines.iter().any(|s| s.trim() == count));
        let (page, _, _) = text_page(Area::new(0, 0, 40, 30), &[], &lines, 0, &[]);
        assert!(
            page.join("")
                .split_whitespace()
                .collect::<String>()
                .contains(&step),
            "{page:?}"
        );
    }

    #[test]
    fn flow_history_keeps_distinct_blocked_steps_and_separated_repeats() {
        let catalog = agora_i18n::Catalog::english();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let row = |actor, body| flow_row(TaskHistoryKind::FlowStep, actor, body);
        let first = "check · blocked · went back 0";
        let lines = history_rows(
            vec![
                row("flow:one", first),
                row("flow:two", first),
                row("flow:two", "wait · blocked · went back 0"),
                row("flow:two", "wait · blocked · went back 1"),
                row("flow:two", "wait · future_word · went back 0"),
                row("flow:two", "wait · blocked · went back 1"),
            ],
            &text,
        );
        let message = text("tui-flow-word-blocked", &[]);
        assert_eq!(lines.iter().filter(|s| s.trim() == message).count(), 5);
    }

    #[test]
    fn history_keeps_order_and_shows_untrusted_detail_as_plain_text() {
        let result = TaskReadResult {
            detail: "Line 1\nLine 2\u{202e}".into(),
            history: vec![
                TaskHistoryEntry {
                    kind: TaskHistoryKind::Created.into(),
                    actor_user_id: "Ada".into(),
                    at_ms: 1000,
                    ..Default::default()
                },
                TaskHistoryEntry {
                    kind: TaskHistoryKind::Released.into(),
                    actor_agent_id: "n/a".into(),
                    text: "\x1b[2JRetry on a different machine".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let catalog = agora_i18n::Catalog::english();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let lines = detail_lines(None, &result, None, 61_000, &|_| "Claude".into(), &text);
        assert_eq!(lines[0], "Line 1");
        assert!(!lines
            .iter()
            .any(|line| line.contains('\x1b') || line.contains('\u{202e}')));
        assert!(lines[4].starts_with("Created · Ada"));
        assert!(lines[5].contains("Returned to Backlog · Claude"));
        assert!(lines[6].contains("Retry on a different machine"));
    }

    /// t-6710: a leader's give or hand-on is said by the leader's name; any other line, or one that is not a strict `leader:machine/agent`,
    /// keeps its text (as plain text).
    #[test]
    fn a_leaders_give_or_hand_on_is_said_by_name_and_other_text_stays() {
        use agora_protocol::v1::TaskHistoryEntry;
        let line = |kind: TaskHistoryKind, text: &str| TaskHistoryEntry {
            kind: kind.into(),
            actor_user_id: "owner".into(),
            text: text.into(),
            ..Default::default()
        };
        let catalog = agora_i18n::Catalog::english();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let rows = |entries: Vec<TaskHistoryEntry>| {
            let result = TaskReadResult {
                history: entries,
                ..Default::default()
            };
            detail_lines(None, &result, None, 0, &|id| format!("<{id}>"), &text)
        };
        let said = rows(vec![
            line(TaskHistoryKind::Dispatched, "leader:g/lead"),
            line(TaskHistoryKind::Transferred, "leader:g/lead"),
        ]);
        let by = "  By <g/lead>, with your permission";
        assert_eq!(said.iter().filter(|l| *l == by).count(), 2, "{said:?}");
        assert!(!said.iter().any(|l| l.contains("leader:")), "{said:?}");
        // Not a leader's line: another kind keeps its text, and anything but a strict key is the owner's own words.
        for (kind, text) in [
            (TaskHistoryKind::Released, "leader:g/lead"),
            (TaskHistoryKind::Dispatched, "leader:/lead"),
            (TaskHistoryKind::Dispatched, "leader:g/"),
            (TaskHistoryKind::Dispatched, "leader:lead"),
            (TaskHistoryKind::Dispatched, "leader:g/a/b"),
            (TaskHistoryKind::Dispatched, "leader:g/le\u{7}ad"),
            (TaskHistoryKind::Dispatched, "Leader:g/lead"),
        ] {
            let said = rows(vec![line(kind, text)]);
            assert!(
                said.iter().all(|l| !l.contains("with your permission")),
                "{text:?}: {said:?}"
            );
        }
        let long = format!("leader:g/{}", "a".repeat(257));
        let said = rows(vec![line(TaskHistoryKind::Dispatched, &long)]);
        assert!(
            said.iter().all(|l| !l.contains("with your permission")),
            "{said:?}"
        );
        let said = rows(vec![line(
            TaskHistoryKind::Dispatched,
            &format!("leader:g/{}", "a".repeat(256)),
        )]);
        assert!(
            said.iter().any(|l| l.contains("with your permission")),
            "{said:?}"
        );
    }

    fn leader_history_screen(current: Option<&str>, expected: &str) {
        use agora_protocol::v1::{TaskHistoryEntry, TeamAgentIdentity, TeamMember};

        let team = ProjectTeam {
            project_id: "project".into(),
            team_version: 2,
            members: current
                .into_iter()
                .map(|agent| TeamMember {
                    agent: Some(TeamAgentIdentity {
                        node_id: "machine".into(),
                        agent_id: agent.into(),
                        first_run_id: vec![1; 16],
                    }),
                    role: TeamRole::Leader.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let result = TaskReadResult {
            history: vec![TaskHistoryEntry {
                kind: TaskHistoryKind::Dispatched.into(),
                text: "leader:machine/old".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let catalog = agora_i18n::Catalog::english();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let body = detail_lines(None, &result, Some(&team), 0, &|_| "Robin".into(), &text);
        let (screen, _, _) =
            crate::app::text_page(ratatui::layout::Rect::new(0, 0, 80, 20), &[], &body, 0, &[]);
        let line = screen
            .iter()
            .find(|line| line.trim_start().starts_with("By "));
        assert_eq!(line.map(|line| line.trim()), Some(expected), "{screen:?}");
    }

    #[test]
    fn leader_history_screen_names_the_current_leader() {
        leader_history_screen(Some("old"), "By Robin, with your permission");
    }

    #[test]
    fn leader_history_screen_marks_a_replaced_leader() {
        leader_history_screen(
            Some("new"),
            "By Robin (former leader), with your permission",
        );
    }

    #[test]
    fn leader_history_screen_marks_a_removed_leader() {
        leader_history_screen(None, "By Robin (former leader), with your permission");
    }

    /// t-942: a task's detail keeps an emoji sequence whole and a CRLF line break as a break, and stays as strict as before for
    /// everything else an untrusted writer could hide in it.
    #[test]
    fn detail_keeps_emoji_sequences_and_crlf_and_nothing_else_hidden() {
        let lines_of = |detail: &str| {
            let result = TaskReadResult {
                detail: detail.into(),
                ..Default::default()
            };
            let catalog = agora_i18n::Catalog::english();
            let text =
                |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
            detail_lines(None, &result, None, 0, &|_| String::new(), &text)
        };
        // A family (joiners between emoji), a heart with its selector, a keycap, a flag of two regional indicators.
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        let lines = lines_of(&format!(
            "Ship it {family} \u{2764}\u{fe0f} 1\u{fe0f}\u{20e3}\r\nnext line"
        ));
        assert_eq!(
            lines[0],
            format!("Ship it {family} \u{2764}\u{fe0f} 1\u{fe0f}\u{20e3}")
        );
        assert_eq!(lines[1], "next line", "CRLF is one line break: {lines:?}");
        // A lone joiner, a joiner beside a letter, a selector after a letter: each still shows as its escape.
        let lines = lines_of("a\u{200d}b \u{1f468}\u{200d}x x\u{fe0f} \u{200d}");
        assert_eq!(
            lines[0],
            "a\\u{200d}b \u{1f468}\\u{200d}x x\\u{fe0f} \\u{200d}"
        );
        // Direction overrides and isolates, C0 and C1 controls (ESC, BEL, CSI) and a lone CR are still dropped, also inside a sequence.
        let lines = lines_of(
            "safe\u{202e}txt.exe\u{2066}x\u{2069} \x1b[2J\x07\u{9b}31m\rend \u{1f468}\x1b\u{200d}\u{1f469}",
        );
        assert_eq!(
            lines[0],
            "safetxt.exex [2J31mend \u{1f468}\\u{200d}\u{1f469}"
        );
        assert!(!lines.iter().any(|l| l.chars().any(|c| c.is_control()
            || ('\u{202a}'..='\u{202e}').contains(&c)
            || ('\u{2066}'..='\u{2069}').contains(&c))));
    }
}

#[test]
fn the_legacy_assignment_line_stays_when_the_reason_is_absent() {
    use DispatchFailureReason::{LeaderChanged, NotDelivered, Unspecified};
    use TaskHistoryKind::{Created, DispatchFailed, TakenBack};
    assert_eq!(
        history_key(DispatchFailed, Unspecified),
        key!("tui-task-history-dispatch-failed")
    );
    assert_eq!(
        history_key(DispatchFailed, LeaderChanged),
        key!("tui-task-history-leader-changed")
    );
    assert_eq!(
        history_key(DispatchFailed, NotDelivered),
        key!("tui-task-history-not-delivered")
    );
    assert_eq!(
        history_key(TakenBack, LeaderChanged),
        history_key(DispatchFailed, LeaderChanged)
    );
    assert_eq!(
        history_key(Created, LeaderChanged),
        history_key(Created, Unspecified)
    );
}
