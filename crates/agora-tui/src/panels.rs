//! M8.9: what the panels of a tiled layout that read the hub's snapshot draw (the team chat and the map, usage, the boards), made once
//! per frame and only for the panels on screen. Pure: the snapshot, the tree's rows, the plan-limit readings and the clock in.

use agora_protocol::v1::{AgentQuotaObserved, Snapshot};

use crate::app::Row;
use crate::layout::view::Draws;
use crate::render::Text;
use crate::traffic::Traffic;
use crate::usage::Usage;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panels {
    /// The team chat and the map.
    pub traffic: Option<Traffic>,
    pub usage: Option<Usage>,
    /// Each project's board that has tasks, by project name.
    pub tasks: Option<Vec<crate::board::Board>>,
    /// M8.9: what each agent a Changes panel shows changed, by hub-wide id (the caller asks the machines; this only carries it).
    pub changes: Vec<(String, Changes)>,
    /// M8.9: the conversations of the chat agents shown in panes that have not the keyboard, by hub-wide id (the caller follows them).
    pub conversations: Vec<(String, Vec<agora_protocol::v1::ChatEntry>)>,
}

/// An agent's changes as a Changes panel shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Changes {
    /// Asked, no answer yet.
    Asking,
    /// The machine's error code.
    Failed(String),
    /// The agent has no folder or worktree to show changes for.
    Nowhere,
    Files(Vec<crate::review::FileChange>),
}

/// What the session asked of the hub and the machines besides the snapshot, which some panels draw.
#[derive(Clone, Copy, Default)]
pub struct Asked<'a> {
    /// ADR-0091: the plan-limit readings.
    pub quotas: &'a [AgentQuotaObserved],
    /// ADR-0130: the accepted-task notices.
    pub notices: &'a [crate::traffic::Notice],
    /// M8.9: the Changes panels' agents' changes.
    pub changes: &'a [(String, Changes)],
    /// M8.9: the conversations followed for panes that have not the keyboard.
    pub conversations: &'a [(String, Vec<agora_protocol::v1::ChatEntry>)],
}

impl Panels {
    /// The text of the panels `on` says are on screen.
    pub fn of(
        s: &Snapshot,
        rows: &[Row],
        asked: Asked<'_>,
        on: &dyn Fn(Draws) -> bool,
        now_ms: u64,
        t: Text<'_>,
    ) -> Self {
        let Asked {
            quotas,
            notices,
            changes,
            conversations,
        } = asked;
        Panels {
            traffic: (on(Draws::Messages) || on(Draws::Map)).then(|| {
                Traffic::of(
                    s,
                    rows,
                    &|n| crate::render::presence_text(n, now_ms, t),
                    now_ms,
                    notices,
                )
            }),
            usage: on(Draws::Usage).then(|| Usage::of(s, rows, quotas, now_ms)),
            tasks: on(Draws::Tasks).then(|| boards(s, t)),
            changes: if on(Draws::Changes) {
                changes.to_vec()
            } else {
                Vec::new()
            },
            conversations: conversations.to_vec(),
        }
    }
}

/// The board of every project that has tasks, by the project's name (the web's Shared tasks panel lists them all).
pub fn boards(s: &Snapshot, t: Text<'_>) -> Vec<crate::board::Board> {
    let mut projects: Vec<&str> = s.tasks.iter().map(|x| x.project_id.as_str()).collect();
    projects.sort_unstable();
    projects.dedup();
    let mut out: Vec<crate::board::Board> = projects
        .into_iter()
        .map(|p| crate::board::board(s, p, &[], t))
        .collect();
    out.sort_by(|a, b| {
        a.project
            .cmp(&b.project)
            .then_with(|| a.project_id.cmp(&b.project_id))
    });
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_i18n::Arg;
    use agora_protocol::v1::TaskSnapshot;

    fn text(id: &str, _: &[(&str, Arg)]) -> String {
        id.to_string()
    }

    fn task(project: &str, id: &str, title: &str, done: bool) -> TaskSnapshot {
        TaskSnapshot {
            project_id: project.into(),
            task_id: id.into(),
            title: title.into(),
            done,
            ..Default::default()
        }
    }

    #[test]
    fn only_the_panels_on_screen_are_made_and_every_project_with_tasks_has_its_board() {
        let s = Snapshot {
            tasks: vec![
                task("p-web", "t1", "Fix the header", false),
                task("p-api", "t2", "Add a route\u{1b}[2J", true),
                task("p-web", "t3", "Ship", true),
            ],
            ..Default::default()
        };
        let none = Panels::of(&s, &[], Asked::default(), &|_| false, 0, &text);
        assert_eq!(none, Panels::default());
        let p = Panels::of(&s, &[], Asked::default(), &|d| d == Draws::Tasks, 0, &text);
        assert!(p.traffic.is_none() && p.usage.is_none());
        let boards = p.tasks.unwrap();
        assert_eq!(boards.len(), 2);
        assert_eq!(
            boards[0].columns[2].cards[0].title, "Add a route[2J",
            "plain text only"
        );
        assert_eq!(boards[1].columns[0].cards[0].title, "Fix the header");
        assert_eq!(boards[1].columns[2].total, 1);
        let p = Panels::of(&s, &[], Asked::default(), &|d| d == Draws::Map, 0, &text);
        assert!(p.traffic.is_some() && p.tasks.is_none());
    }
}
