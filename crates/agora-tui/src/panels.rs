//! M8.9: what the panels of a tiled layout that read the hub's snapshot draw (the team chat and the map, usage, the boards), made once
//! per frame and only for the panels on screen. Pure: the snapshot, the tree's rows, the plan-limit readings and the clock in.

use agora_protocol::v1::{AgentQuotaObserved, Snapshot};

use crate::app::Row;
use crate::layout::view::Draws;
use crate::render::Text;
use crate::traffic::Traffic;
use crate::usage::Usage;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Panels {
    /// The team chat and the map.
    pub traffic: Option<Traffic>,
    pub usage: Option<Usage>,
    /// Each project's board that has tasks, by project name.
    pub tasks: Option<Vec<crate::board::Board>>,
}

impl Panels {
    /// The text of the panels `on` says are on screen.
    pub fn of(
        s: &Snapshot,
        rows: &[Row],
        quotas: &[AgentQuotaObserved],
        notices: &[crate::traffic::Notice],
        on: &dyn Fn(Draws) -> bool,
        now_ms: u64,
        t: Text<'_>,
    ) -> Self {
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
        let none = Panels::of(&s, &[], &[], &[], &|_| false, 0, &text);
        assert_eq!(none, Panels::default());
        let p = Panels::of(&s, &[], &[], &[], &|d| d == Draws::Tasks, 0, &text);
        assert!(p.traffic.is_none() && p.usage.is_none());
        let boards = p.tasks.unwrap();
        assert_eq!(boards.len(), 2);
        assert_eq!(
            boards[0].columns[2].cards[0].title, "Add a route[2J",
            "plain text only"
        );
        assert_eq!(boards[1].columns[0].cards[0].title, "Fix the header");
        assert_eq!(boards[1].columns[2].total, 1);
        let p = Panels::of(&s, &[], &[], &[], &|d| d == Draws::Map, 0, &text);
        assert!(p.traffic.is_some() && p.tasks.is_none());
    }
}
