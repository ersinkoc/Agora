//! Task creation and detail on a shared board (ADR-0148). The console owns the interaction.
//! The hub authorizes each command and checks the claim revision, task text and dependencies.

use agora_i18n::{key, Arg};
use agora_protocol::v1::{
    board_edit::Edit, command_request::Command, BoardEdit, BoardTaskCreate, PersonRole, TaskFields,
    TaskHistoryKind, TaskPriority, TaskRead, TaskReadResult, TaskTakeBack,
};

use super::{one_line, Card, NAME_MAX, TITLE_MAX};
use crate::render::{plain, plain_keeping_emoji, Text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Actions {
    pub create: bool,
    pub read: bool,
    pub take_back: bool,
}

impl Actions {
    pub fn from_hub(role: PersonRole, local: bool, edits: bool, history: bool) -> Self {
        let owner = role == PersonRole::Owner && !local;
        Self {
            create: owner && edits,
            read: !local && history && matches!(role, PersonRole::Owner | PersonRole::Member),
            take_back: owner && history,
        }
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
    if !fields.release_reason.is_empty() {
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

fn history_key(kind: TaskHistoryKind) -> &'static str {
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

pub fn detail_lines(
    card: Option<&Card>,
    result: &TaskReadResult,
    now: u64,
    name_of: &dyn Fn(&str) -> String,
    t: Text<'_>,
) -> Vec<String> {
    let mut out = Vec::new();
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
        }
    }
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
    for entry in result.history.iter().take(100) {
        let mut line = t(history_key(entry.kind()), &[]);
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
        out.extend(plain(&entry.text).lines().map(|line| format!("  {line}")));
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
        assert_eq!(
            Actions::from_hub(PersonRole::Owner, true, true, true),
            Actions::default()
        );
        assert_eq!(
            Actions::from_hub(PersonRole::Viewer, false, true, true),
            Actions::default()
        );
        assert_eq!(
            Actions::from_hub(PersonRole::Owner, false, false, false),
            Actions::default()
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
        let lines = detail_lines(None, &result, 61_000, &|_| "Claude".into(), &text);
        assert_eq!(lines[0], "Line 1");
        assert!(!lines
            .iter()
            .any(|line| line.contains('\x1b') || line.contains('\u{202e}')));
        assert!(lines[4].starts_with("Created · Ada"));
        assert!(lines[5].contains("Returned to Backlog · Claude"));
        assert!(lines[6].contains("Retry on a different machine"));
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
            detail_lines(None, &result, 0, &|_| String::new(), &text)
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
