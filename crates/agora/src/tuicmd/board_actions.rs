//! Shared board editing and task detail in the full-screen console (ADR-0148).

use super::*;
use agora_protocol::v1::{command_ok::Result as CommandResult, PersonRole};
use agora_tui::app::Key;
use agora_tui::board::{self, tasks, Board, Card};

const WAIT: Duration = Duration::from_secs(600);
const COMMAND_WAIT: Duration = Duration::from_secs(15);

pub(super) enum Outcome {
    Stay(String),
    Changed(String),
    Unavailable(String),
}

impl Outcome {
    fn cancel() -> Self {
        Self::Stay(String::new())
    }

    fn result(say: &Say, ask: &mut Over<'_>, result: Result<(), ErrorInfo>, success: &str) -> Self {
        match result {
            Ok(()) => {
                ask.c.stale = true;
                Self::Changed(say.text(success, &[]))
            }
            Err(error) => Self::refused(&error, &|id, args| say.text(id, args)),
        }
    }

    fn refused(error: &ErrorInfo, text: agora_tui::render::Text<'_>) -> Self {
        let line = tasks::refusal(error, text);
        if error.code == "board.unavailable" {
            Self::Unavailable(line)
        } else {
            Self::Stay(line)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum TextEdit {
    Insert(String),
    Erase,
    Done,
    Cancel,
}

fn text_edits(events: &[AppEvent], _area: Area, _lines: &[String]) -> Option<Vec<TextEdit>> {
    let edits: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            AppEvent::Key(Key::Char(c)) if !c.is_control() => Some(TextEdit::Insert(c.to_string())),
            AppEvent::Paste(text) => Some(TextEdit::Insert(text.clone())),
            AppEvent::Key(Key::Backspace) => Some(TextEdit::Erase),
            AppEvent::Key(Key::Enter) => Some(TextEdit::Done),
            AppEvent::Key(Key::Esc | Key::Ctrl('c')) => Some(TextEdit::Cancel),
            _ => None,
        })
        .collect();
    (!edits.is_empty()).then_some(edits)
}

/// The paste event is text, even when it contains a newline or the confirmation key.
fn edit_text(
    say: &Say,
    ask: &mut Over<'_>,
    label: &'static str,
    limit: usize,
    multiline: bool,
    invalid: impl Fn(&str) -> Option<&'static str>,
) -> Option<String> {
    edit_text_keyed(
        say,
        ask,
        (label, key!("tui-task-edit-keys")),
        limit,
        multiline,
        (|_: &str| None, invalid),
    )
}

/// The lines of [`edit_text_keyed`]'s box for `value` so far: the label, the end of the text (as much as `width` shows) with the caret,
/// what is wrong (`problem`), and the keys.
pub(super) fn editor_lines(
    say: &Say,
    (label, keys): (&'static str, &'static str),
    value: &str,
    problem: Option<&'static str>,
    width: usize,
) -> Vec<String> {
    let tail: String = value
        .chars()
        .rev()
        .take(width / 2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let marker = if tail.len() < value.len() { "…" } else { "" };
    let mut lines = vec![
        say.text(label, &[]),
        format!("{marker}{}▏", board::one_line(&tail, width)),
    ];
    if let Some(key) = problem {
        lines.push(say.text(key, &[]));
    }
    lines.push(say.text(keys, &[]));
    lines
}

/// The width [`editor_lines`] shows the text in, in a window `columns` wide.
pub(super) fn editor_width(columns: u16) -> usize {
    usize::from(columns.saturating_sub(14).max(8))
}

/// [`edit_text`] with its own line of keys under the field (`label`, `keys`). Esc answers `None`; Enter the text as typed, once `invalid`
/// finds nothing wrong with it. `refuse` judges the text with a new piece (typed or pasted) as the piece came, before any cleaning: a
/// piece it refuses is not put in, and its word shows (ADR-0125 Amendment E: refused, not dropped).
pub(super) fn edit_text_keyed(
    say: &Say,
    ask: &mut Over<'_>,
    labels: (&'static str, &'static str),
    limit: usize,
    multiline: bool,
    (refuse, invalid): (
        impl Fn(&str) -> Option<&'static str>,
        impl Fn(&str) -> Option<&'static str>,
    ),
) -> Option<String> {
    let mut field = Field::default();
    let mut discard = true;
    loop {
        let width = editor_width(window_area().width);
        let lines = editor_lines(say, labels, &field.value, field.problem, width);
        ask.show(&lines);
        if std::mem::take(&mut discard) {
            ask.discard();
        }
        let edits = ask.read(&lines, WAIT, text_edits)?;
        if let Some(answer) = field.take(edits, limit, multiline, (&refuse, &invalid)) {
            return answer;
        }
    }
}

/// The text of [`edit_text_keyed`]'s field so far, and what is wrong with it.
#[derive(Debug, Default)]
pub(super) struct Field {
    pub(super) value: String,
    pub(super) problem: Option<&'static str>,
}

impl Field {
    /// Takes one read's `edits`. `Some(Some(text))` on an Enter that may send, `Some(None)` on Esc, `None` to draw the field again
    /// and read on. A refused piece ends the read: its word is drawn before any later key counts, so an Enter behind it sends nothing.
    pub(super) fn take(
        &mut self,
        edits: Vec<TextEdit>,
        limit: usize,
        multiline: bool,
        (refuse, invalid): (
            &impl Fn(&str) -> Option<&'static str>,
            &impl Fn(&str) -> Option<&'static str>,
        ),
    ) -> Option<Option<String>> {
        for edit in edits {
            match edit {
                TextEdit::Insert(text) => {
                    let text = text.replace("\r\n", "\n").replace('\r', "\n");
                    if let Some(word) = refuse(&format!("{}{text}", self.value)) {
                        self.problem = Some(word);
                        return None;
                    }
                    let text: String = text
                        .chars()
                        .filter_map(|c| match c {
                            '\n' if multiline => Some('\n'),
                            '\n' | '\t' => Some(' '),
                            c if c.is_control() => None,
                            c => Some(c),
                        })
                        .collect();
                    if self.value.len() + text.len() <= limit {
                        self.value.push_str(&text);
                        self.problem = None;
                    } else {
                        self.problem = Some(key!("tui-task-input-limit"));
                    }
                }
                TextEdit::Erase => {
                    self.value.pop();
                    self.problem = None;
                }
                TextEdit::Done => {
                    if self.problem == Some(key!("tui-task-input-limit")) {
                        return None;
                    }
                    self.problem = invalid(&self.value);
                    return self.problem.is_none().then(|| Some(self.value.clone()));
                }
                TextEdit::Cancel => return Some(None),
            }
        }
        None
    }
}

fn separated(text: &str, delimiter: char) -> Vec<String> {
    text.split(delimiter)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

fn draft(say: &Say, ask: &mut Over<'_>) -> Option<tasks::Draft> {
    let title = edit_text(
        say,
        ask,
        key!("tui-task-title-input"),
        tasks::TITLE_BYTES,
        false,
        |title| {
            title
                .trim()
                .is_empty()
                .then_some(key!("tui-task-title-limit"))
        },
    )?;
    let detail = edit_text(
        say,
        ask,
        key!("tui-task-detail-input"),
        tasks::DETAIL_BYTES,
        true,
        |_| None,
    )?;
    let mut choices = vec![say.text(key!("tui-task-priority-input"), &[])];
    choices.extend(
        tasks::PRIORITIES
            .iter()
            .enumerate()
            .map(|(index, priority)| {
                format!("{index}  {}", say.text(tasks::priority_key(*priority), &[]))
            }),
    );
    let mut key = fresh_key(ask, &choices, WAIT)?;
    let priority = loop {
        match key {
            b'0' | b'\r' | b'\n' => break tasks::PRIORITIES[0],
            b'1'..=b'4' => break tasks::PRIORITIES[usize::from(key - b'0')],
            b'q' | 0x1b | 3 => return None,
            _ => key = ask.answer_more(&choices, WAIT)?,
        }
    };
    let labels = edit_text(
        say,
        ask,
        key!("tui-task-labels-input"),
        (tasks::LABEL_BYTES + 2) * tasks::LABEL_COUNT,
        false,
        |text| {
            (!tasks::valid_labels(&separated(text, ','))).then_some(key!("tui-task-label-limit"))
        },
    )?;
    let depends_on = edit_text(
        say,
        ask,
        key!("tui-task-dependencies-input"),
        (tasks::TASK_ID_BYTES + 2) * tasks::DEPENDENCY_COUNT,
        false,
        |text| {
            (!tasks::valid_dependencies(&separated(text, ',')))
                .then_some(key!("tui-task-dependencies-limit"))
        },
    )?;
    Some(tasks::Draft {
        title,
        detail,
        priority,
        labels: separated(&labels, ','),
        depends_on: separated(&depends_on, ','),
    })
}

pub(super) fn create(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    board: &Board,
) -> Outcome {
    let Some(draft) = draft(say, ask) else {
        return Outcome::cancel();
    };
    let title = board::one_line(&draft.title, board::TITLE_MAX);
    let command = match draft.command(&board.project_id) {
        Ok(command) => command,
        Err(message) => return Outcome::Stay(say.text(message, &[])),
    };
    let prompt = say.text(
        key!("tui-task-create-confirm"),
        &[
            ("title", Arg::Str(title)),
            ("project", Arg::Str(board.project.clone())),
        ],
    );
    confirm(say, session, ask, prompt, command, key!("tui-task-created"))
}

fn confirm(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    prompt: String,
    command: WireCommand,
    success: &str,
) -> Outcome {
    let lines = [prompt, say.text(key!("tui-task-confirm-keys"), &[])];
    let fits = || agora_tui::app::dialog_fits(window_area(), &lines);
    let narrow = || Outcome::Stay(say.text(key!("tui-task-confirm-narrow"), &[]));
    if !fits() {
        return narrow();
    }
    if fresh_key(ask, &lines, WAIT) != Some(b'y') {
        return Outcome::cancel();
    }
    if !fits() {
        return narrow();
    }
    let result = session.command_info("", command, COMMAND_WAIT).map(|_| ());
    Outcome::result(say, ask, result, success)
}

fn read_failure(listed: bool, error: &ErrorInfo, text: agora_tui::render::Text<'_>) -> String {
    if listed && error.code == "task.not_found" {
        text(key!("tui-task-read-failed"), &[])
    } else {
        tasks::refusal(error, text)
    }
}

pub(super) fn details(
    say: &Say,
    session: &mut Session,
    ask: &mut Over<'_>,
    board: &Board,
    card: Option<&Card>,
) -> Outcome {
    // A scoped member can read a known task ID even when its shared cards are absent from the snapshot.
    let task_id = if let Some(card) = card {
        card.task_id.clone()
    } else if session.person_role() == PersonRole::Member {
        let Some(id) = edit_text(
            say,
            ask,
            key!("tui-task-id-input"),
            tasks::TASK_ID_BYTES,
            false,
            |id| (!tasks::valid_id(id.trim())).then_some(key!("tui-task-id-invalid")),
        ) else {
            return Outcome::cancel();
        };
        id.trim().to_owned()
    } else {
        return Outcome::cancel();
    };
    let text = |id: &str, args: &[(&str, Arg)]| say.text(id, args);
    let data =
        match session.command_info("", tasks::read(&board.project_id, &task_id), COMMAND_WAIT) {
            Ok(ok) => match ok.result {
                Some(CommandResult::TaskRead(result)) => result,
                _ => return Outcome::Stay(say.text(key!("tui-task-read-failed"), &[])),
            },
            Err(error) => return Outcome::Stay(read_failure(card.is_some(), &error, &text)),
        };
    let title = card.map_or_else(
        || board::one_line(&task_id, board::TITLE_MAX),
        |card| card.title.clone(),
    );
    let owner = |id: &str| {
        ask.c
            .snapshot
            .as_ref()
            .and_then(|snapshot| {
                snapshot
                    .agents
                    .iter()
                    .find(|agent| agent.agent_id == id)
                    .map(|agent| board::agent_name(snapshot, agent))
            })
            .unwrap_or_else(|| id.to_owned())
    };
    let head = vec![say.text(
        key!("tui-task-detail-title"),
        &[("title", Arg::Str(title.clone()))],
    )];
    let action = card.and_then(|card| {
        board.task_actions.detail_command(
            &board.project_id,
            card,
            data.claim_revision,
            session.supports(agora_protocol::handshake::BOARD_STAGE_V1),
        )
    });
    let give_back = matches!(action, Some(WireCommand::BoardEdit(_)));
    let in_flow = card.and_then(board::stoppable_run).is_some();
    let team = ask.c.snapshot.as_ref().and_then(|snapshot| {
        snapshot.team.iter().find(|team| {
            team.local_board_node_id.is_empty()
                && agora_core::same_project(&team.project_id, &board.project_id)
        })
    });
    let body = tasks::detail_lines(card, &data, team, now_ms(), &owner, &text);
    let foot = vec![say.text(
        if give_back {
            key!("tui-task-detail-flow-keys")
        } else if action.is_some() {
            key!("tui-task-detail-owner-keys")
        } else {
            key!("tui-task-detail-keys")
        },
        &[],
    )];
    let mut top = 0;
    loop {
        let (lines, start, room) =
            agora_tui::app::text_page(window_area(), &head, &body, top, &foot);
        top = start;
        match ask.key(&lines, WAIT) {
            Some(b'j') => top = top.saturating_add(1),
            Some(b'k') => top = top.saturating_sub(1),
            Some(b' ') => top = top.saturating_add(room),
            Some(b'b') => top = top.saturating_sub(room),
            Some(b't') if action.is_some() => break,
            Some(b'q' | 0x1b | 3) | None => return Outcome::cancel(),
            _ => {}
        }
    }
    let Some(command) = action else {
        return Outcome::cancel();
    };
    let prompt = say.text(
        if give_back {
            key!("tui-task-flow-return-confirm")
        } else if in_flow {
            key!("tui-task-take-back-confirm-flow")
        } else {
            key!("tui-task-take-back-confirm")
        },
        &[("title", Arg::Str(title))],
    );
    confirm(
        say,
        session,
        ask,
        prompt,
        command,
        if give_back {
            key!("tui-task-flow-returned")
        } else if in_flow {
            key!("tui-task-taken-back-flow")
        } else {
            key!("tui-task-taken-back")
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_card_survives_a_miss_and_only_an_unavailable_board_blocks_creation() {
        let text = |id: &str, _: &[(&str, Arg)]| id.to_owned();
        let mut error = ErrorInfo {
            code: "task.not_found".into(),
            ..Default::default()
        };
        assert_eq!(read_failure(true, &error, &text), "tui-task-read-failed");
        assert_eq!(
            read_failure(false, &error, &text),
            tasks::refusal(&error, &text)
        );
        error.code = "auth.forbidden".into();
        assert_eq!(
            read_failure(true, &error, &text),
            tasks::refusal(&error, &text)
        );
        assert!(matches!(Outcome::refused(&error, &text), Outcome::Stay(_)));
        error.code = "board.unavailable".into();
        assert!(matches!(
            Outcome::refused(&error, &text),
            Outcome::Unavailable(_)
        ));
    }

    #[test]
    fn creation_treats_unicode_and_paste_as_text_and_paste_cannot_confirm() {
        let events = [
            AppEvent::Key(Key::Char('ğ')),
            AppEvent::Key(Key::Left),
            AppEvent::Paste("y\nsecond line".into()),
            AppEvent::Key(Key::Backspace),
            AppEvent::Key(Key::Enter),
        ];
        assert_eq!(
            text_edits(&events, Area::default(), &[]),
            Some(vec![
                TextEdit::Insert("ğ".into()),
                TextEdit::Insert("y\nsecond line".into()),
                TextEdit::Erase,
                TextEdit::Done
            ])
        );
        assert_eq!(
            one_answer(&[AppEvent::Paste("y".into())], Area::default(), &[]),
            None
        );
    }
}
