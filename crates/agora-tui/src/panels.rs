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
    pub message_everyone: bool,
    pub usage: Option<Usage>,
    /// Each project's board that has tasks, by project name.
    pub tasks: Option<Vec<crate::board::Board>>,
    pub tasks_partial: bool,
    /// M8.9: what each agent a Changes panel shows changed, by hub-wide id (the caller asks the machines; this only carries it).
    pub changes: Vec<(String, Changes)>,
    /// M8.9: the conversations of the chat agents shown in panes that have not the keyboard, by hub-wide id (the caller follows them).
    pub conversations: Vec<(String, Vec<agora_protocol::v1::ChatEntry>)>,
    /// M8.9: the top folder of each agent a Files or File manager panel shows, by hub-wide id (the caller asks the machines).
    pub listings: Vec<(String, Listing)>,
}

/// An agent's top folder as a Files or File manager panel shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Listing {
    /// Asked, no answer yet.
    Asking,
    /// The machine's error code.
    Failed(String),
    /// The agent has no folder or worktree to list.
    Nowhere,
    /// Its entries as the machine listed them (folders first, then files, each by name), and the names among them that hold changed
    /// files (empty when its diff could not be read).
    Entries {
        entries: Vec<agora_protocol::v1::FileEntry>,
        changed: Vec<String>,
    },
}

impl Listing {
    /// The listing of a top folder: `entries` sorted, and of the changed `paths` (relative, `/`-separated) the top names they are under.
    pub fn of(entries: Vec<agora_protocol::v1::FileEntry>, paths: &[String]) -> Self {
        let mut changed: Vec<String> = paths
            .iter()
            .filter_map(|p| p.split('/').find(|s| !s.is_empty()))
            .map(str::to_string)
            .collect();
        changed.sort_unstable();
        changed.dedup();
        Listing::Entries {
            entries: crate::files::sorted(entries),
            changed,
        }
    }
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
    /// M8.9: the Files and File manager panels' agents' top folders.
    pub listings: &'a [(String, Listing)],
    pub board_overflow_truncated: bool,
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
            listings,
            board_overflow_truncated,
        } = asked;
        let show_tasks = on(Draws::Tasks);
        let tasks = show_tasks.then(|| boards(s, t));
        let tasks_partial = show_tasks
            && (board_overflow_truncated
                || s.local_review_boards
                    .iter()
                    .any(|board| !visible_board(board))
                || tasks.as_ref().is_some_and(|boards| {
                    boards.iter().any(|board| {
                        board
                            .columns
                            .iter()
                            .any(|lane| lane.total > lane.cards.len())
                    })
                }));
        Panels {
            message_everyone: false,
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
            tasks,
            tasks_partial,
            changes: if on(Draws::Changes) {
                changes.to_vec()
            } else {
                Vec::new()
            },
            conversations: conversations.to_vec(),
            listings: if on(Draws::Files) || on(Draws::Manager) {
                listings.to_vec()
            } else {
                Vec::new()
            },
        }
    }
}

fn visible_board(board: &agora_protocol::v1::LocalReviewBoardSnapshot) -> bool {
    use agora_protocol::v1::LocalTaskBoardState;
    !board.node_id.is_empty()
        && matches!(
            board.state(),
            LocalTaskBoardState::Writable | LocalTaskBoardState::Frozen
        )
}

/// The board of every project that has tasks, by the project's name (the web's Shared tasks panel lists them all).
pub fn boards(s: &Snapshot, t: Text<'_>) -> Vec<crate::board::Board> {
    use crate::board::{board_for_writer, BoardOptions};
    let mut projects: Vec<_> = s
        .tasks
        .iter()
        .filter(|task| task.local_board_node_id.is_empty())
        .map(|task| (task.project_id.as_str(), None))
        .collect();
    projects.extend(
        s.local_review_boards
            .iter()
            .filter(|board| visible_board(board))
            .map(|board| (board.project_id.as_str(), Some(board.node_id.as_str()))),
    );
    projects.sort_unstable();
    projects.dedup();
    let mut out: Vec<crate::board::Board> = projects
        .into_iter()
        .map(|(project, writer)| {
            board_for_writer(s, project, writer, &[], &BoardOptions::default(), t)
        })
        .collect();
    out.sort_by(|a, b| {
        a.project
            .cmp(&b.project)
            .then_with(|| a.project_id.cmp(&b.project_id))
            .then_with(|| a.writer.cmp(&b.writer))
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

    #[test]
    fn local_review_cards_stay_on_their_writers_board() {
        use agora_protocol::v1::{
            LocalReviewBoardSnapshot, LocalTaskBoardState, TaskReview, TaskReviewState,
        };
        let local = |writer: &str| TaskSnapshot {
            local_board_node_id: writer.into(),
            review: Some(TaskReview {
                state: TaskReviewState::Pending as i32,
                report_revision: 7,
                ..Default::default()
            }),
            ..task("p", "t-1", writer, false)
        };
        let s = Snapshot {
            tasks: vec![task("p", "t-1", "shared", false), local("a"), local("b")],
            local_review_boards: ["a", "b"]
                .into_iter()
                .map(|node| LocalReviewBoardSnapshot {
                    team_only: false,
                    node_id: node.into(),
                    project_id: "p".into(),
                    revision: 1,
                    state: LocalTaskBoardState::Writable as i32,
                })
                .collect(),
            ..Default::default()
        };
        let boards = boards(&s, &text);
        assert_eq!(boards.len(), 3);
        for board in boards {
            let cards = board.cards();
            let [(column, card)] = cards.as_slice() else {
                panic!("expected exactly one card");
            };
            if let Some(writer) = board.writer.as_deref() {
                assert_eq!(*column, crate::board::Column::Review);
                assert_eq!(card.title, writer);
                assert_eq!(card.review_revision, 7);
            } else {
                assert_eq!(*column, crate::board::Column::Backlog);
                assert_eq!(card.title, "shared");
            }
        }
    }

    #[test]
    fn a_listing_sorts_its_entries_and_marks_the_top_names_that_hold_changes() {
        let entry = |name: &str, is_dir: bool| agora_protocol::v1::FileEntry {
            name: name.into(),
            is_dir,
            ..Default::default()
        };
        let got = Listing::of(
            vec![
                entry("README.md", false),
                entry("src", true),
                entry("Cargo.toml", false),
                entry(".github", true),
            ],
            &[
                "src/main.rs".into(),
                "src/lib/a.rs".into(),
                "README.md".into(),
            ],
        );
        let Listing::Entries { entries, changed } = got else {
            panic!("entries");
        };
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, [".github", "src", "Cargo.toml", "README.md"]);
        assert_eq!(changed, ["README.md", "src"]);
        let listings = vec![("n/a".to_string(), Listing::Asking)];
        let asked = Asked {
            listings: &listings,
            ..Asked::default()
        };
        let s = Snapshot::default();
        assert!(Panels::of(&s, &[], asked, &|d| d == Draws::Tasks, 0, &text)
            .listings
            .is_empty());
        assert_eq!(
            Panels::of(&s, &[], asked, &|d| d == Draws::Manager, 0, &text).listings,
            listings
        );
    }
}
