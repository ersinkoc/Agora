//! t-10875: Accept several in the terminal client, as the window's (t-10701, `apps/web/src/components/reviewAccept.ts`, docs/ux/task-board.md
//! "Accept several"). No new message: the console sends the decision one card's own accept sends (ADR-0125 `TaskReviewDecide`, or a
//! machine's own board's `LocalTaskReviewDecide`, signed right before its own send), once per chosen card, one at a time, each at the
//! report revision the card had when it was chosen. A report that changed since then is never accepted unread: it is skipped here when
//! the board already shows the newer one, and otherwise refused by its keeper as `task.review_stale`. Plain data; the console does the
//! sending.

use agora_i18n::{key, Arg};
use agora_protocol::v1::{
    command_request::Command, LocalTaskReviewDecide, TaskReviewDecide, TaskReviewDecision,
};

use super::{one_line, Board, Card, Column, NAME_MAX, TITLE_MAX};
use crate::render::Text;

/// The most cards a page lists by name; the rest are counted.
pub const ROWS: usize = 15;

/// A card chosen for accepting, with the report revision it had then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub task_id: String,
    /// Plain, one line (the card's).
    pub title: String,
    pub owner: String,
    /// The revision of the report the person saw when choosing it: the one every request for it names.
    pub revision: u64,
}

/// What became of one chosen card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Accepted,
    /// A newer report came in after it was chosen.
    Stale,
    /// It is no longer in Review.
    Gone,
    /// Its machine wants the person to allow board decisions first; the run stops there.
    Grant,
    /// The person may not decide on this board.
    Refused,
    /// ADR-0195: the task builds on one not accepted yet; tried again once the others of the batch are.
    Blocked,
    NotSent,
    Uncertain,
    Failed,
}

impl Outcome {
    /// What a refused decision means for the person: the stable code, never its text (the window's `outcomeOfError`).
    pub fn of_error(e: &agora_protocol::v1::ErrorInfo) -> Self {
        if crate::not_relayed(e) {
            return Self::NotSent;
        }
        Self::of_code(&e.code)
    }

    pub fn of_code(code: &str) -> Self {
        match code {
            "task.review_stale" => Self::Stale,
            "task.not_found" => Self::Gone,
            "approval.grant_required" => Self::Grant,
            "auth.forbidden" => Self::Refused,
            "task.blocked" => Self::Blocked,
            _ if crate::outcome_uncertain(code) => Self::Uncertain,
            _ => Self::Failed,
        }
    }

    /// Whether the run goes on to the next card after this one: a grant question stops it, the rest wait until it is answered.
    pub fn goes_on(self) -> bool {
        self != Self::Grant
    }

    fn why(self) -> &'static str {
        match self {
            Self::Accepted => key!("tui-batch-row-accepted"),
            Self::Stale => key!("tui-batch-why-stale"),
            Self::Gone => key!("tui-batch-why-gone"),
            Self::Grant => key!("tui-batch-why-grant"),
            Self::Refused => key!("tui-batch-why-refused"),
            Self::Blocked => key!("tui-batch-why-blocked"),
            Self::NotSent => key!("tui-not-relayed"),
            Self::Uncertain => key!("tui-batch-uncertain"),
            Self::Failed => key!("tui-batch-why-failed"),
        }
    }
}

/// A card that may be chosen: a report in Review that waits for the owner's decision, on a task the board has recorded.
pub fn choice_of(card: &Card) -> Option<Choice> {
    (card.column == Column::Review
        && card.reviews.is_none()
        && card.review_revision != 0
        && !card.task_id.is_empty()
        && !card.task_id.starts_with("local:"))
    .then(|| Choice {
        task_id: card.task_id.clone(),
        title: card.title.clone(),
        owner: card.owner.clone(),
        revision: card.review_revision,
    })
}

/// The cards the board shows that may be chosen, in its order.
pub fn choosable(b: &Board) -> Vec<Choice> {
    b.cards()
        .into_iter()
        .filter_map(|(_, card)| choice_of(card))
        .collect()
}

/// The cards chosen so far, in the order they were chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    chosen: Vec<Choice>,
}

impl Batch {
    pub fn chosen(&self) -> &[Choice] {
        &self.chosen
    }

    pub fn len(&self) -> usize {
        self.chosen.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chosen.is_empty()
    }

    pub fn is_chosen(&self, task_id: &str) -> bool {
        self.chosen.iter().any(|c| c.task_id == task_id)
    }

    /// Chooses `card` at the report it shows now, or unchooses it. False (nothing changes) for a card that may not be chosen.
    pub fn toggle(&mut self, card: &Card) -> bool {
        if let Some(at) = self.chosen.iter().position(|c| c.task_id == card.task_id) {
            self.chosen.remove(at);
            return true;
        }
        match choice_of(card) {
            Some(choice) => {
                self.chosen.push(choice);
                true
            }
            None => false,
        }
    }

    /// Chooses every card the board shows that may be chosen. One already chosen keeps the revision it was chosen at: a newer report is
    /// never chosen unread by this. Cards a filter hides, or past the column's page, are not chosen.
    pub fn choose_all(&mut self, b: &Board) {
        for choice in choosable(b) {
            if !self.is_chosen(&choice.task_id) {
                self.chosen.push(choice);
            }
        }
    }

    /// Whether every card the board shows that may be chosen is chosen.
    pub fn all_chosen(&self, b: &Board) -> bool {
        choosable(b).iter().all(|c| self.is_chosen(&c.task_id))
    }

    pub fn clear(&mut self) {
        self.chosen.clear();
    }

    /// A chosen card the board now shows out of Review (accepted or returned by another hand) is no longer chosen; one it shows with a
    /// newer report stays chosen at its old revision (it is skipped, never accepted unread), as one it does not show.
    pub fn drop_gone(&mut self, b: &Board) {
        self.chosen
            .retain(|c| standing(c, b) != Some(Outcome::Gone));
    }

    /// After a run: what was accepted, or left Review, is no longer chosen; the rest stay chosen at the revision they were chosen at.
    pub fn keep_after(&mut self, outcomes: &[(String, Outcome)]) {
        self.chosen.retain(|c| {
            !outcomes
                .iter()
                .any(|(id, o)| *id == c.task_id && matches!(o, Outcome::Accepted | Outcome::Gone))
        });
    }
}

/// Where a chosen card stands on the board as the console knows it now: `Some` when it is not sent (it left Review, or the board shows a
/// newer report), `None` when it is. A card the board does not show is sent too: its keeper checks the revision and refuses a stale one.
pub fn standing(choice: &Choice, b: &Board) -> Option<Outcome> {
    let (_, card) = b
        .cards()
        .into_iter()
        .find(|(_, card)| card.task_id == choice.task_id)?;
    if card.reviews.is_some() || card.column != Column::Review || card.review_revision == 0 {
        Some(Outcome::Gone)
    } else if card.review_revision != choice.revision {
        Some(Outcome::Stale)
    } else {
        None
    }
}

/// The hub board's accept for `choice`, at the revision it was chosen at (never the card's revision now).
pub fn accept(project_id: &str, choice: &Choice) -> Command {
    Command::TaskReviewDecide(TaskReviewDecide {
        project_id: project_id.to_string(),
        task_id: choice.task_id.clone(),
        report_revision: choice.revision,
        decision: TaskReviewDecision::Accept as i32,
        return_note: String::new(),
    })
}

/// A machine's own board's accept for `choice`, unsigned: the console signs it right before its own send.
pub fn local_accept(project_id: &str, choice: &Choice) -> LocalTaskReviewDecide {
    LocalTaskReviewDecide {
        project_id: project_id.to_string(),
        task_id: choice.task_id.clone(),
        report_revision: choice.revision,
        decision: TaskReviewDecision::Accept as i32,
        authorization: None,
        return_note: String::new(),
    }
}

fn count(n: usize) -> (&'static str, Arg) {
    ("count", Arg::Num(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn row(choice: &Choice, t: Text<'_>) -> String {
    let title = if choice.title.is_empty() {
        t(key!("tui-board-untitled"), &[])
    } else {
        one_line(&choice.title, TITLE_MAX)
    };
    if choice.owner.is_empty() {
        format!("  {title}")
    } else {
        format!("  {title} · {}", one_line(&choice.owner, NAME_MAX))
    }
}

/// `rows` cut at [`ROWS`], with how many more there are.
fn listed(rows: Vec<String>, t: Text<'_>) -> Vec<String> {
    let more = rows.len().saturating_sub(ROWS);
    let mut out: Vec<String> = rows.into_iter().take(ROWS).collect();
    if more > 0 {
        out.push(format!("  {}", t(key!("tui-board-more"), &[count(more)])));
    }
    out
}

/// The question before a run: what is accepted and what follows. Only a `y` pressed after it is shown sends; `r` reads the reports.
pub fn confirm_lines(list: &[Choice], t: Text<'_>) -> Vec<String> {
    let mut out = vec![
        t(key!("tui-batch-confirm-title"), &[count(list.len())]),
        String::new(),
        t(key!("tui-batch-confirm-body"), &[]),
        String::new(),
    ];
    out.extend(listed(list.iter().map(|c| row(c, t)).collect(), t));
    out.push(String::new());
    out.push(t(key!("tui-batch-note-done"), &[count(list.len())]));
    out.push(t(key!("tui-batch-note-waits"), &[]));
    out.push(t(key!("tui-batch-note-quiet"), &[]));
    out.push(String::new());
    out.push(t(key!("tui-batch-confirm-keys"), &[count(list.len())]));
    out
}

/// The run as it goes: each card's state so far.
pub fn running_lines(list: &[Choice], outcomes: &[(String, Outcome)], t: Text<'_>) -> Vec<String> {
    let mut out = vec![
        t(
            key!("tui-batch-running"),
            &[
                ("done", Arg::Num(i64::try_from(outcomes.len()).unwrap_or(0))),
                ("total", Arg::Num(i64::try_from(list.len()).unwrap_or(0))),
            ],
        ),
        String::new(),
    ];
    let rows = list
        .iter()
        .map(|c| {
            let state = match outcomes.iter().find(|(id, _)| *id == c.task_id) {
                Some((_, Outcome::Accepted)) => key!("tui-batch-row-accepted"),
                Some(_) => key!("tui-batch-row-not"),
                None => key!("tui-batch-row-next"),
            };
            format!("{}  · {}", row(c, t), t(state, &[]))
        })
        .collect();
    out.extend(listed(rows, t));
    out.push(String::new());
    out.push(t(key!("tui-batch-running-keys"), &[]));
    out
}

/// How the run ended: how many were accepted, and why each other one was not.
pub fn result_lines(list: &[Choice], outcomes: &[(String, Outcome)], t: Text<'_>) -> Vec<String> {
    let outcome = |c: &Choice| {
        outcomes
            .iter()
            .find(|(id, _)| *id == c.task_id)
            .map(|(_, o)| *o)
    };
    let not: Vec<&Choice> = list
        .iter()
        .filter(|c| outcome(c) != Some(Outcome::Accepted))
        .collect();
    let mut out = vec![
        t(
            key!("tui-batch-result-title"),
            &[
                (
                    "done",
                    Arg::Num(i64::try_from(list.len() - not.len()).unwrap_or(0)),
                ),
                ("total", Arg::Num(i64::try_from(list.len()).unwrap_or(0))),
            ],
        ),
        String::new(),
        if not.is_empty() {
            t(key!("tui-batch-result-all"), &[])
        } else {
            t(key!("tui-batch-result-body"), &[count(not.len())])
        },
    ];
    if !not.is_empty() {
        out.push(String::new());
        let rows: Vec<[String; 2]> = not
            .iter()
            .map(|c| {
                let why = outcome(c).map_or(key!("tui-batch-why-unsent"), Outcome::why);
                [row(c, t), format!("    {}", t(why, &[]))]
            })
            .collect();
        // Each card takes two lines (title and reason), so keep whole cards within ROWS lines and count cards.
        let shown = (ROWS / 2).max(1);
        let more = rows.len().saturating_sub(shown);
        for [title, why] in rows.into_iter().take(shown) {
            out.push(title);
            out.push(why);
        }
        if more > 0 {
            out.push(format!("  {}", t(key!("tui-board-more"), &[count(more)])));
        }
    }
    out.push(String::new());
    out.push(t(key!("tui-batch-result-keys"), &[]));
    out
}

/// Whether Accept several takes `key` now: Space where the person may choose, `*`, `A`, `q` and Esc while choosing. Never while the
/// board's find line is typed (t-10886): its text takes every key, a space or an `A` included.
pub fn takes_key(key: u8, may_choose: bool, choosing: bool, finding: bool) -> bool {
    !finding
        && match key {
            b' ' => may_choose,
            b'*' | b'A' | b'q' | 0x1b => choosing,
            _ => false,
        }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::board::{Cards, Lane};
    use std::fmt::Write as _;

    fn text(id: &str, args: &[(&str, Arg)]) -> String {
        let mut s = id.to_string();
        for (k, v) in args {
            let v = match v {
                Arg::Num(n) => n.to_string(),
                Arg::Str(s) => s.clone(),
                #[allow(unreachable_patterns)]
                _ => String::new(),
            };
            let _ = write!(s, " {k}={v}");
        }
        s
    }

    fn card(id: &str, column: Column, revision: u64) -> Card {
        Card {
            task_id: id.into(),
            title: format!("Task {id}"),
            column,
            owner: "agent-1".into(),
            owner_state: String::new(),
            machine: String::new(),
            branch: String::new(),
            folder: String::new(),
            held_by: String::new(),
            parent: String::new(),
            subtasks: None,
            review_revision: revision,
            reviews: None,
            handoffs: Vec::new(),
            handoff_history: 0,
            pickup: false,
            anchor: None,
            fields: None,
            flow_run: None,
            flow_waits: None,
            chosen: false,
        }
    }

    fn board(cards: Vec<Card>) -> Board {
        let mut b = crate::board::board(&Default::default(), "p1", &[], &text);
        b.columns = vec![Cards {
            lane: Lane::Column(Column::Review),
            total: cards.len(),
            cards,
        }];
        b
    }

    #[test]
    fn only_a_waiting_report_in_review_may_be_chosen() {
        assert!(choice_of(&card("t1", Column::Review, 3)).is_some());
        assert!(choice_of(&card("t1", Column::Review, 0)).is_none());
        assert!(choice_of(&card("t1", Column::Done, 3)).is_none());
        assert!(choice_of(&card("t1", Column::Backlog, 3)).is_none());
        assert!(choice_of(&card("local:t1", Column::Review, 3)).is_none());
        assert!(choice_of(&card("", Column::Review, 3)).is_none());
    }

    #[test]
    fn a_choice_keeps_the_revision_it_was_chosen_at_and_every_request_names_it() {
        let mut batch = Batch::default();
        assert!(batch.toggle(&card("t1", Column::Review, 3)));
        // The card has a newer report now: choosing all keeps the one chosen at 3; the request names 3, never 4.
        let b = board(vec![
            card("t1", Column::Review, 4),
            card("t2", Column::Review, 7),
        ]);
        batch.choose_all(&b);
        assert_eq!(
            batch
                .chosen()
                .iter()
                .map(|c| (c.task_id.as_str(), c.revision))
                .collect::<Vec<_>>(),
            [("t1", 3), ("t2", 7)]
        );
        match accept("p1", &batch.chosen()[0]) {
            Command::TaskReviewDecide(d) => {
                assert_eq!((d.task_id.as_str(), d.report_revision), ("t1", 3));
                assert_eq!(d.decision, TaskReviewDecision::Accept as i32);
                assert_eq!(d.project_id, "p1");
            }
            other => panic!("{other:?}"),
        }
        let local = local_accept("p1", &batch.chosen()[0]);
        assert_eq!((local.task_id.as_str(), local.report_revision), ("t1", 3));
        assert_eq!(local.decision, TaskReviewDecision::Accept as i32);
        assert!(
            local.authorization.is_none(),
            "signed by the console right before its send"
        );
        // The board shows the newer report: it is not sent.
        assert_eq!(standing(&batch.chosen()[0], &b), Some(Outcome::Stale));
        assert_eq!(standing(&batch.chosen()[1], &b), None);
    }

    #[test]
    fn toggling_chooses_and_unchooses_and_refuses_a_card_that_may_not_be_chosen() {
        let mut batch = Batch::default();
        assert!(batch.toggle(&card("t1", Column::Review, 3)));
        assert!(batch.is_chosen("t1"));
        assert!(batch.toggle(&card("t1", Column::Review, 3)));
        assert!(batch.is_empty());
        assert!(!batch.toggle(&card("t2", Column::Doing, 0)));
        assert!(batch.is_empty());
        let b = board(vec![
            card("t1", Column::Review, 3),
            card("t2", Column::Review, 5),
        ]);
        assert!(!batch.all_chosen(&b));
        batch.choose_all(&b);
        assert!(batch.all_chosen(&b) && batch.len() == 2);
        batch.clear();
        assert!(batch.is_empty());
    }

    #[test]
    fn a_card_that_left_review_or_is_not_shown_stands_as_the_window_says() {
        let choice = choice_of(&card("t1", Column::Review, 3)).unwrap();
        assert_eq!(
            standing(&choice, &board(vec![card("t1", Column::Done, 0)])),
            Some(Outcome::Gone)
        );
        assert_eq!(
            standing(&choice, &board(vec![card("t1", Column::Backlog, 0)])),
            Some(Outcome::Gone)
        );
        assert_eq!(
            standing(&choice, &board(vec![card("t1", Column::Review, 3)])),
            None
        );
        // Not on the board as it is shown (a filter, a page): sent; its keeper checks the revision.
        assert_eq!(standing(&choice, &board(vec![])), None);
    }

    #[test]
    fn a_chosen_card_that_left_review_by_another_hand_is_no_longer_chosen() {
        let mut batch = Batch::default();
        batch.choose_all(&board(vec![
            card("t1", Column::Review, 1),
            card("t2", Column::Review, 2),
            card("t3", Column::Review, 3),
        ]));
        batch.drop_gone(&board(vec![
            card("t1", Column::Done, 0),
            card("t2", Column::Review, 9),
        ]));
        assert_eq!(
            batch
                .chosen()
                .iter()
                .map(|c| (c.task_id.as_str(), c.revision))
                .collect::<Vec<_>>(),
            [("t2", 2), ("t3", 3)]
        );
    }

    #[test]
    fn refusals_map_to_the_windows_outcomes_and_a_grant_stops_the_run() {
        assert_eq!(Outcome::of_code("task.review_stale"), Outcome::Stale);
        assert_eq!(Outcome::of_code("task.not_found"), Outcome::Gone);
        assert_eq!(Outcome::of_code("approval.grant_required"), Outcome::Grant);
        assert_eq!(Outcome::of_code("auth.forbidden"), Outcome::Refused);
        // ADR-0195: tried again once the rest of the batch is accepted; the run goes on past it.
        assert_eq!(Outcome::of_code("task.blocked"), Outcome::Blocked);
        assert!(Outcome::Blocked.goes_on());
        assert_eq!(
            Outcome::of_code("node.timeout").why(),
            "tui-batch-uncertain"
        );
        assert_eq!(Outcome::of_code("internal"), Outcome::Failed);
        assert!(!Outcome::Grant.goes_on());
        assert!(
            Outcome::Stale.goes_on() && Outcome::Failed.goes_on() && Outcome::Accepted.goes_on()
        );
    }

    #[test]
    fn after_a_run_what_was_not_accepted_stays_chosen() {
        let mut batch = Batch::default();
        let b = board(vec![
            card("t1", Column::Review, 1),
            card("t2", Column::Review, 2),
            card("t3", Column::Review, 3),
            card("t4", Column::Review, 4),
        ]);
        batch.choose_all(&b);
        batch.keep_after(&[
            ("t1".into(), Outcome::Accepted),
            ("t2".into(), Outcome::Stale),
            ("t3".into(), Outcome::Gone),
        ]);
        assert_eq!(
            batch
                .chosen()
                .iter()
                .map(|c| c.task_id.as_str())
                .collect::<Vec<_>>(),
            ["t2", "t4"]
        );
    }

    #[test]
    fn the_pages_list_the_cards_and_say_why_each_other_one_was_not_accepted() {
        let list: Vec<Choice> = (1..=3)
            .map(|n| choice_of(&card(&format!("t{n}"), Column::Review, n)).unwrap())
            .collect();
        let confirm = confirm_lines(&list, &text);
        assert_eq!(confirm[0], "tui-batch-confirm-title count=3");
        assert!(
            confirm.contains(&"  Task t2 · agent-1".to_string()),
            "{confirm:#?}"
        );
        assert_eq!(confirm.last().unwrap(), "tui-batch-confirm-keys count=3");
        let outcomes = vec![
            ("t1".to_string(), Outcome::Accepted),
            ("t2".to_string(), Outcome::Stale),
        ];
        let running = running_lines(&list, &outcomes, &text);
        assert_eq!(running[0], "tui-batch-running done=2 total=3");
        assert!(running.contains(&"  Task t1 · agent-1  · tui-batch-row-accepted".to_string()));
        assert!(running.contains(&"  Task t3 · agent-1  · tui-batch-row-next".to_string()));
        let result = result_lines(&list, &outcomes, &text);
        assert_eq!(result[0], "tui-batch-result-title done=1 total=3");
        assert_eq!(result[2], "tui-batch-result-body count=2");
        assert!(
            result.contains(&"    tui-batch-why-stale".to_string()),
            "{result:#?}"
        );
        // Stopped before it: never sent.
        assert!(
            result.contains(&"    tui-batch-why-unsent".to_string()),
            "{result:#?}"
        );
        let all = result_lines(&list[..1], &outcomes[..1], &text);
        assert_eq!(all[2], "tui-batch-result-all");
        // A long list is cut, with how many more.
        let many: Vec<Choice> = (1..=20)
            .map(|n| choice_of(&card(&format!("t{n}"), Column::Review, n)).unwrap())
            .collect();
        let confirm = confirm_lines(&many, &text);
        assert!(
            confirm.contains(&"  tui-board-more count=5".to_string()),
            "{confirm:#?}"
        );
    }

    #[test]
    fn the_find_line_takes_every_key_and_choosing_keys_wait_for_choosing() {
        assert!(takes_key(b' ', true, false, false));
        assert!(!takes_key(b' ', false, false, false));
        for key in [b'*', b'A', b'q', 0x1b] {
            assert!(takes_key(key, true, true, false), "{key}");
            assert!(!takes_key(key, true, false, false), "{key}");
        }
        for key in [b' ', b'*', b'A', b'q', 0x1b] {
            assert!(!takes_key(key, true, true, true), "{key}");
        }
        assert!(!takes_key(b'j', true, true, false));
    }

    #[test]
    fn result_lines_cuts_whole_cards_and_counts_cards_not_lines() {
        let list: Vec<Choice> = (1..=10)
            .map(|n| choice_of(&card(&format!("t{n}"), Column::Review, n)).unwrap())
            .collect();
        let outcomes: Vec<(String, Outcome)> = list
            .iter()
            .map(|c| (c.task_id.clone(), Outcome::Stale))
            .collect();
        let result = result_lines(&list, &outcomes, &text);
        let titles = result
            .iter()
            .filter(|line| line.starts_with("  Task "))
            .count();
        let reasons = result
            .iter()
            .filter(|line| *line == "    tui-batch-why-stale")
            .count();
        assert_eq!(titles, reasons, "cut mid-card:\n{result:#?}");
        let expected_more = list.len() - titles;
        assert!(
            result.contains(&format!("  tui-board-more count={expected_more}")),
            "expected {expected_more} more:\n{result:#?}"
        );
    }
}
