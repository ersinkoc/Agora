//! A project's board in the terminal client (ADR-0095): Backlog, Doing and Done from the hub's snapshot (step 1), and "Give to an
//! agent" (step 2, decisions 3, 4, 8, 10, 11): the agents a Backlog task can be given to, the confirmation, the command, and what an
//! answer means, by the web window's rules (`apps/web/src/net/give.ts`, `apps/web/src/components/boardColumns.ts`). Pure: the snapshot
//! and where the keyboard points in, lines and frames out (render never mutates state, AGENTS.md); the caller asks the hub and reads the
//! keys. Task text and names are untrusted: they are drawn as plain text on one line, cut short.

use std::collections::{BTreeMap, BTreeSet};

use agora_i18n::{key, Arg};
use agora_protocol::v1::{
    command_request::Command, param_value::Value, AgentSnapshot, ErrorInfo, NodeSnapshot,
    PersonRole, Snapshot, TaskDispatch, TaskDispatchResult,
};
use agora_protocol::ErrorCode;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use ratatui::Frame;

use crate::client::Configs;
use crate::render::{plain, Text};

pub mod flow_wait;
pub mod review_batch;
pub mod tasks;

/// A board's columns over the statuses the board already has: Backlog (nobody holds it), Doing (an agent holds it), Review (a report
/// waits for the owner, only on a board with Review on, ADR-0125), Done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Backlog,
    Doing,
    Review,
    Done,
}

/// A column draws this many cards; the rest are counted ("and 12 more"), so a spammed board cannot flood the terminal.
pub const COLUMN_PAGE: usize = 200;
/// A task's title as a card shows it: one line, cut to this many characters (task text is untrusted).
pub const TITLE_MAX: usize = 120;
/// An agent's or a project's name in a row.
pub const NAME_MAX: usize = 48;
/// Names in the confirmation are shown whole; this bound only stops a hostile one from filling the screen.
pub const FULL: usize = 256;

/// One task as the board shows it. `title` is already plain, one line and cut short.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// The id the board and the node know (`TaskDispatch.task_id`).
    pub task_id: String,
    pub title: String,
    pub column: Column,
    /// The agent that holds or finished the task, with live state only while claimed.
    pub owner: String,
    pub owner_state: String,
    pub machine: String,
    pub branch: String,
    pub folder: String,
    held_by: String,
    /// ADR-0126: the title of the task this one is part of (plain, one line, cut short); empty for a task of its own.
    pub parent: String,
    /// ADR-0126: of this task's direct subtasks, how many were accepted and how many there are; `None` when it has none.
    pub subtasks: Option<(usize, usize)>,
    /// ADR-0125: the revision of the report waiting for the owner (what reading and deciding name); 0 when none waits.
    pub review_revision: u64,
    /// The work awaiting the decision for this flow review, on this same board.
    pub reviews: Option<String>,
    /// ADR-0121: the task's handoff deliveries the card shows, newest first: those still going on, or else the latest finished one.
    pub handoffs: Vec<Handoff>,
    /// How many earlier, finished deliveries are not shown.
    pub handoff_history: usize,
    /// ADR-0131: the owner offered it to idle agents (an open task only).
    pub pickup: bool,
    pub anchor: Option<Anchor>,
    pub fields: Option<agora_protocol::v1::TaskFields>,
    /// ADR-0169 decision 7: where the card is in its flow; `None` when it is in none.
    pub flow_run: Option<agora_protocol::v1::TaskFlowRun>,
    /// What that run waits for ([`flow_wait::run_waits_for`]), set by the console, which has the plan-limit readings and the clock.
    pub flow_waits: Option<String>,
    /// t-10875: chosen for Accept several (the console sets it from its [`review_batch::Batch`]).
    pub chosen: bool,
}

/// The recorded assignment and the workspace it can still open on this window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub wire: agora_protocol::v1::TaskAnchor,
    pub workspace: String,
    pub folder: String,
    pub place: Option<crate::client::Place>,
    pub online: bool,
}

type AnchorPlaces<'a> =
    std::collections::BTreeMap<String, (&'a str, &'a str, crate::client::Place)>;

fn anchor_places<'a>(s: &'a Snapshot, project: &str) -> AnchorPlaces<'a> {
    use crate::client::Place;
    use ring::digest::{Context, SHA256};
    let key = |id: &str| {
        let mut hash = Context::new(&SHA256);
        hash.update(b"task-workspace-v1\0");
        hash.update(id.as_bytes());
        hash.finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    };
    let mut places: AnchorPlaces<'_> = s
        .worktrees
        .iter()
        .filter_map(|w| {
            let c = s.checkouts.iter().find(|c| {
                c.checkout_id == w.checkout_id && agora_core::same_project(&c.project_id, project)
            })?;
            let (node, id) = w.worktree_id.split_once('/')?;
            (node == c.node_id).then(|| {
                (
                    key(&w.worktree_id),
                    (node, w.path.as_str(), Place::Worktree(id.to_owned())),
                )
            })
        })
        .collect();
    places.extend(s.workspaces.iter().filter_map(|w| {
        let (node, id) = w.workspace_id.split_once('/')?;
        (agora_core::same_project(&w.project_id, project) && node == w.node_id).then(|| {
            (
                key(&w.workspace_id),
                (node, w.path.as_str(), Place::Folder(id.to_owned())),
            )
        })
    }));
    places
}

fn anchor_of(
    s: &Snapshot,
    places: &AnchorPlaces<'_>,
    a: &agora_protocol::v1::TaskAnchor,
) -> Option<Anchor> {
    let (node, _) = a
        .agent_id
        .split_once('/')
        .filter(|(node, _)| !node.is_empty())?;
    let machine = s.nodes.iter().find(|m| m.node_id == node);
    let place = a
        .context
        .as_ref()
        .and_then(|c| places.get(&c.workspace_id))
        .filter(|(machine, _, _)| *machine == node);
    Some(Anchor {
        wire: a.clone(),
        workspace: place.map_or_else(String::new, |(_, path, _)| one_line(path, FULL)),
        folder: place.map_or_else(String::new, |(_, path, _)| {
            one_line(last_folder(path), NAME_MAX)
        }),
        place: place.map(|(_, _, place)| place.clone()),
        online: machine.is_some_and(|m| m.online),
    })
}

/// One delivery of a task's handoff to an agent (ADR-0121).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff {
    pub delivery_id: String,
    pub state: HandoffState,
    /// The receiving agent's name (plain, one line, cut short).
    pub receiver: String,
    /// The refusal's stable code, for a failed delivery (plain, cut short); empty otherwise.
    pub error_code: String,
    /// An unconfirmed delivery whose place in the queue the owner freed.
    pub acknowledged: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoffState {
    Pending,
    Delivered,
    Failed,
    Unresolved,
}

impl Handoff {
    /// Finished: delivered, failed, or an unconfirmed one the owner acknowledged.
    pub fn settled(&self) -> bool {
        matches!(self.state, HandoffState::Delivered | HandoffState::Failed) || self.acknowledged
    }

    /// The owner can acknowledge it: it could not be confirmed and holds its place in the queue.
    pub fn acknowledgeable(&self) -> bool {
        self.state == HandoffState::Unresolved && !self.acknowledged
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Group {
    #[default]
    Column,
    Agent,
    Machine,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoardOptions {
    group: Group,
    agent: Option<String>,
    machine: Option<String>,
    /// t-10886: the words typed after `/`, as typed (UTF-8 bytes, one key at a time); a card matches when each word is part of its
    /// id, title, labels, parent's title, agent or machine ([`find_words`]).
    find: Vec<u8>,
    /// `/` was pressed and Enter or Esc not yet: every key goes into [`BoardOptions::find`].
    finding: bool,
}

/// The most bytes the board's find line keeps (a task id is 32 at most; a few words beside it).
const FIND_MAX: usize = 120;

impl BoardOptions {
    /// What the find line holds, as text.
    pub fn find_text(&self) -> String {
        String::from_utf8_lossy(&self.find).into_owned()
    }

    /// Whether the find line is being typed (its keys are not the board's).
    pub fn finding(&self) -> bool {
        self.finding
    }

    /// Handle the local board controls. Lowercase m, g, and f keep their existing task actions. `/` starts the find line (t-10886):
    /// what is typed then filters the cards as it is typed, Enter keeps it, Esc clears it, ⌫ takes a character back.
    pub fn handle(&mut self, key: u8, board: &Board) -> bool {
        if self.finding {
            match key {
                b'\r' | b'\n' => self.finding = false,
                0x1b => {
                    self.finding = false;
                    self.find.clear();
                }
                0x7f | 0x08 => while self.find.pop().is_some_and(|b| b & 0xC0 == 0x80) {},
                b if b >= 0x20 && self.find.len() < FIND_MAX => self.find.push(b),
                _ => {}
            }
            return true;
        }
        fn cycle(value: &mut Option<String>, choices: &[(String, String)]) -> bool {
            if choices.is_empty() && value.is_none() {
                return false;
            }
            let next = value
                .as_ref()
                .and_then(|id| choices.iter().position(|(key, _)| key == id));
            *value = choices
                .get(next.map_or(0, |i| i + 1))
                .map(|(id, _)| id.clone());
            true
        }
        match key {
            b'/' => {
                self.finding = true;
                true
            }
            b'a' => cycle(&mut self.agent, &board.agents),
            b'M' => cycle(&mut self.machine, &board.machines),
            b'G' => {
                self.group = match board.group {
                    Group::Column => Group::Agent,
                    Group::Agent if board.multi_machine => Group::Machine,
                    Group::Agent | Group::Machine => Group::Column,
                };
                true
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Lane {
    Column(Column),
    Agent(String),
    /// Held by an agent out of this person's sight (`owner_redacted`), grouped by agent or machine: never a name.
    Unseen,
    Machine(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cards {
    lane: Lane,
    /// Every matching task in the lane, also those past [`COLUMN_PAGE`].
    pub total: usize,
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct HeldFiles {
    total: usize,
    paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    pub project_id: String,
    pub writer: Option<String>,
    /// A local board's cards can be given: its writer's link carries `task.dispatch.local_writer.v1` (ADR-0095 Amendment A).
    pub local_give: bool,
    pub frozen: bool,
    pub partial: bool,
    pub task_actions: tasks::Actions,
    /// The hub keeps a board for this project: two machines share it, or the hub already holds a card of it. Without one the hub
    /// answers `board.unavailable` to a new card, so none is offered (the window's Add task is hidden the same way).
    pub shared: bool,
    /// The project's name (plain, one line).
    pub project: String,
    pub columns: Vec<Cards>,
    group: Group,
    multi_machine: bool,
    agents: Vec<(String, String)>,
    machines: Vec<(String, String)>,
    options: BoardOptions,
    held: BTreeMap<String, HeldFiles>,
    held_total: usize,
    /// ADR-0169 decision 7: the flow in force on this board and what is left of its budget, as one plain line; `None` when none is.
    pub flow: Option<String>,
    /// ADR-0169 Amendment D (t-15907): every flow in force on this board (enabled or paused on its budget), so the owner can stop any of them.
    pub flow_stop_targets: Vec<FlowStopTarget>,
    /// t-10875: the person may accept several reports here (the console decides: the owner, a board that is not frozen); the keys line
    /// then offers it while two or more reports wait.
    pub may_choose: bool,
    /// t-10875: how many reports are chosen while the person chooses; `None` otherwise.
    pub choosing: Option<usize>,
}

/// The flow in force on a board as `FlowStop` names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowStopTarget {
    pub name: String,
    pub sha256: Vec<u8>,
    /// Paused at its budget: an Agora from before t-15684 refuses to stop it, with the code that else says it has ended.
    pub spent: bool,
}

impl Board {
    /// Says what the flow's runs and parts wait for (t-15884), from the snapshot, the plan-limit readings and the clock.
    pub fn say_flow_waits(
        &mut self,
        s: &Snapshot,
        quotas: &[agora_protocol::v1::AgentQuotaObserved],
        now_ms: u64,
        t: Text<'_>,
    ) {
        let (project, writer) = (self.project_id.as_str(), self.writer.as_deref());
        // Read once: this runs at every key press on the board.
        let flows = flow_wait::read_flows(s, project, writer);
        if flows.is_empty() {
            return;
        }
        let board = (project, writer, flows.as_slice());
        for card in self.columns.iter_mut().flat_map(|c| &mut c.cards) {
            if card.reviews.is_some() {
                continue;
            }
            let in_review = card.column == Column::Review;
            card.flow_waits = card.flow_run.as_ref().and_then(|run| {
                flow_wait::run_waits_for(s, board, (run, in_review), quotas, now_ms, t)
            });
        }
        if flows.iter().any(|r| r.several()) {
            self.flow = flow_line_read(s, project, writer, &flows, Some(now_ms), t);
        }
        if let Some(line) = &mut self.flow {
            for part in flow_wait::parts_at_limit(s, board, quotas, now_ms, t) {
                line.push_str(" · ");
                line.push_str(&part);
            }
        }
    }

    /// The cards drawn, in order, with their column: what the keyboard steps through.
    pub fn cards(&self) -> Vec<(Column, &Card)> {
        self.columns
            .iter()
            .flat_map(|c| c.cards.iter().map(|card| (card.column, card)))
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.columns.iter().all(|c| c.total == 0)
    }

    /// Where the keyboard is after the board changed: on the task it was on (`task_id`, wherever that task is now: a task just given
    /// is in Doing), else at the same place in the list, else the last card.
    pub fn select(&self, task_id: Option<&str>, at: usize) -> usize {
        let cards = self.cards();
        task_id
            .and_then(|id| cards.iter().position(|(_, c)| c.task_id == id))
            .unwrap_or_else(|| at.min(cards.len().saturating_sub(1)))
    }
}

/// Text from an agent or a person as one plain line (control, escape and direction characters dropped, `render::plain`), runs of white
/// space as one space, cut to `max` characters with an ellipsis.
pub fn one_line(text: &str, max: usize) -> String {
    // A title can be long: only what may be shown is cleaned.
    let head: String = text.chars().take(max.saturating_mul(4)).collect();
    let clean = plain(&head);
    let words: Vec<&str> = clean.split_whitespace().collect();
    let line = words.join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let mut out: String = line.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn local(id: &str) -> &str {
    id.split_once('/').map_or(id, |(_, l)| l)
}

/// The project `agent_id` works in, as the web window decides it: the folder it was started in (its workspace), else its worktree's
/// checkout, else what its machine said; `None` when it has none.
pub fn project_of(s: &Snapshot, agent_id: &str) -> Option<String> {
    let a = s.agents.iter().find(|a| a.agent_id == agent_id)?;
    let workspace = s
        .agent_workspaces
        .iter()
        .find(|b| b.agent_id == agent_id)
        .and_then(|b| {
            s.workspaces
                .iter()
                .find(|w| w.workspace_id == b.workspace_id)
        })
        .map(|w| w.project_id.clone());
    let checkout = || {
        s.worktrees
            .iter()
            .find(|w| !a.worktree_id.is_empty() && w.worktree_id == a.worktree_id)
            .and_then(|w| s.checkouts.iter().find(|c| c.checkout_id == w.checkout_id))
            .map(|c| c.project_id.clone())
    };
    workspace
        .or_else(checkout)
        .or_else(|| Some(a.project_id.clone()))
        .filter(|p| !p.is_empty())
}

/// A project's name as the web's board names it: the folder name of a checkout or a folder of it, else a name from its id.
pub fn project_label(s: &Snapshot, project_id: &str) -> String {
    let from_checkout = s
        .checkouts
        .iter()
        .filter(|c| agora_core::same_project(&c.project_id, project_id))
        .map(|c| last_folder(&c.path))
        .chain(
            s.workspaces
                .iter()
                .filter(|w| {
                    agora_core::same_project(&w.project_id, project_id) && !w.managed_worktree
                })
                .map(|w| {
                    last_folder(if w.git_root.is_empty() {
                        &w.path
                    } else {
                        &w.git_root
                    })
                }),
        )
        .find(|n| !n.is_empty());
    let name =
        from_checkout.map_or_else(|| crate::split::project_from_id(project_id), str::to_owned);
    one_line(if name.is_empty() { project_id } else { &name }, FULL)
}

/// An agent's name as the tree shows it (kind and colour), with its number when another agent reads the same.
pub fn agent_name(s: &Snapshot, a: &AgentSnapshot) -> String {
    let name = crate::split::agent_name(&a.agent_id, crate::render::shown_kind(a));
    let twin = s.agents.iter().any(|o| {
        o.agent_id != a.agent_id
            && crate::split::agent_name(&o.agent_id, crate::render::shown_kind(o)) == name
    });
    if twin {
        let number = local(&a.agent_id).trim_start_matches("agent-");
        format!("{name} {number}")
    } else {
        name
    }
}

/// A machine's name, with its id when another machine has the same name.
pub fn machine_label(s: &Snapshot, node_id: &str, t: Text<'_>) -> String {
    let Some(n) = s.nodes.iter().find(|n| n.node_id == node_id) else {
        return one_line(node_id, FULL);
    };
    let name = crate::split::machine_name(n);
    let twin = s
        .nodes
        .iter()
        .any(|o| o.node_id != n.node_id && crate::split::machine_name(o) == name);
    if twin {
        one_line(
            &t(
                key!("tui-machine-name-id"),
                &[
                    ("name", Arg::Str(name.to_string())),
                    ("id", Arg::Str(n.node_id.clone())),
                ],
            ),
            FULL,
        )
    } else {
        one_line(name, FULL)
    }
}

fn last_folder(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
}

// A selected workspace is authoritative. A missing selected workspace cannot stand in for the task's worktree.
fn live_place<'a>(s: &'a Snapshot, project: &str, a: &AgentSnapshot) -> (&'a str, &'a str) {
    if let Some(binding) = s.agent_workspaces.iter().find(|b| b.agent_id == a.agent_id) {
        return s
            .workspaces
            .iter()
            .find(|w| {
                w.workspace_id == binding.workspace_id
                    && w.node_id == a.node_id
                    && agora_core::same_project(&w.project_id, project)
            })
            .map_or(("", ""), |w| {
                (
                    w.path.as_str(),
                    if w.git_root.is_empty() {
                        ""
                    } else {
                        w.branch.as_str()
                    },
                )
            });
    }
    s.worktrees
        .iter()
        .find(|w| !a.worktree_id.is_empty() && w.worktree_id == a.worktree_id)
        .filter(|w| {
            s.checkouts.iter().any(|c| {
                c.checkout_id == w.checkout_id
                    && c.node_id == a.node_id
                    && agora_core::same_project(&c.project_id, project)
            })
        })
        .map_or(("", ""), |w| (w.path.as_str(), w.branch.as_str()))
}

const HELD_PREVIEW: usize = 3;

/// The board of `project_id`. `given` maps tasks given locally to their owner until the snapshot catches up.
pub fn board(s: &Snapshot, project_id: &str, given: &[(String, String)], t: Text<'_>) -> Board {
    board_with(s, project_id, given, &BoardOptions::default(), t)
}

pub fn board_with(
    s: &Snapshot,
    project_id: &str,
    given: &[(String, String)],
    options: &BoardOptions,
    t: Text<'_>,
) -> Board {
    board_for_writer(s, project_id, None, given, options, t)
}

pub fn board_for_writer(
    s: &Snapshot,
    project_id: &str,
    writer: Option<&str>,
    given: &[(String, String)],
    options: &BoardOptions,
    t: Text<'_>,
) -> Board {
    use agora_protocol::v1::TaskReviewState;
    let review_on = writer.is_some()
        || s.review_enabled_project_ids
            .iter()
            .any(|p| agora_core::same_project(p, project_id));
    let frozen = writer.is_some_and(|writer| {
        s.local_review_boards.iter().any(|board| {
            board.node_id == writer
                && agora_core::same_project(&board.project_id, project_id)
                && board.state() == agora_protocol::v1::LocalTaskBoardState::Frozen
        })
    });
    let order: &[Column] = if review_on {
        &[Column::Backlog, Column::Doing, Column::Review, Column::Done]
    } else {
        &[Column::Backlog, Column::Doing, Column::Done]
    };
    let tasks: Vec<_> = s
        .tasks
        .iter()
        .filter(|x| {
            agora_core::same_project(&x.project_id, project_id)
                && x.local_board_node_id == writer.unwrap_or_default()
                && !x.fields.as_ref().is_some_and(|fields| fields.archived)
        })
        .collect();
    let places = if tasks.iter().any(|task| task.anchor.is_some()) {
        anchor_places(s, project_id)
    } else {
        AnchorPlaces::new()
    };
    let waiting: BTreeSet<_> = tasks
        .iter()
        .filter(|task| {
            task.review
                .as_ref()
                .is_some_and(|r| r.state() == TaskReviewState::Pending)
        })
        .map(|task| task.task_id.as_str())
        .collect();
    let titles: BTreeMap<_, _> = tasks
        .iter()
        .map(|task| (task.task_id.as_str(), task.title.as_str()))
        .collect();
    let mut progress = BTreeMap::<&str, (usize, usize)>::new();
    for task in &tasks {
        if let Some(parent) = task.parent_task_id.as_deref().filter(|p| !p.is_empty()) {
            let count = progress.entry(parent).or_default();
            count.1 += 1;
            if task
                .review
                .as_ref()
                .is_some_and(|r| r.state == TaskReviewState::Accepted as i32)
            {
                count.0 += 1;
            }
        }
    }
    let agents_by_id: BTreeMap<_, _> = s.agents.iter().map(|a| (a.agent_id.as_str(), a)).collect();
    let given: BTreeMap<_, _> = given
        .iter()
        .map(|(task, owner)| (task.as_str(), owner.as_str()))
        .collect();
    let mut project_machines: BTreeSet<&str> = s
        .checkouts
        .iter()
        .filter(|c| agora_core::same_project(&c.project_id, project_id))
        .map(|c| c.node_id.as_str())
        .chain(
            s.workspaces
                .iter()
                .filter(|w| {
                    agora_core::same_project(&w.project_id, project_id) && !w.managed_worktree
                })
                .map(|w| w.node_id.as_str()),
        )
        .filter(|id| !id.is_empty())
        .filter(|id| writer.is_none_or(|writer| *id == writer))
        .collect();
    let hub_holds_cards = writer.is_none() && !tasks.is_empty();
    let mut agent_choices = BTreeMap::new();
    let mut machine_choices = BTreeMap::new();
    let mut rows = Vec::new();
    for task in tasks {
        let owner_id = if task.claimed_by_agent_id.is_empty() && !task.done {
            given
                .get(task.task_id.as_str())
                .copied()
                .unwrap_or_default()
        } else {
            &task.claimed_by_agent_id
        };
        let agent = agents_by_id.get(owner_id).copied();
        let owner_node = agent
            .map(|a| a.node_id.as_str())
            .filter(|id| !id.is_empty())
            .or_else(|| owner_id.split_once('/').map(|(node, _)| node));
        let machine_id = task
            .anchor
            .as_ref()
            .and_then(|a| a.agent_id.split_once('/').map(|(node, _)| node))
            .filter(|id| !id.is_empty())
            .or(owner_node)
            .or(writer)
            .unwrap_or_default();
        if !owner_id.is_empty() {
            agent_choices.entry(owner_id).or_insert_with(|| {
                agent.map_or_else(
                    || one_line(local(owner_id), NAME_MAX),
                    |a| one_line(&agent_name(s, a), NAME_MAX),
                )
            });
        }
        if !machine_id.is_empty() {
            project_machines.insert(machine_id);
            machine_choices
                .entry(machine_id)
                .or_insert_with(|| one_line(&machine_label(s, machine_id, t), NAME_MAX));
        }
        // t-10886: the find line's words, each part of the card's id, title, labels, parent's title, agent or machine.
        let found = options.find.is_empty() || {
            let labels = task
                .fields
                .as_ref()
                .map(|f| f.labels.join(" "))
                .unwrap_or_default();
            let parent = task
                .parent_task_id
                .as_deref()
                .and_then(|p| titles.get(p).copied())
                .unwrap_or_default();
            find_words(
                &options.find_text(),
                &[
                    shown_id(&task.task_id).unwrap_or_default(),
                    &task.title,
                    &labels,
                    parent,
                    agent_choices.get(owner_id).map_or("", String::as_str),
                    machine_choices.get(machine_id).map_or("", String::as_str),
                ],
            )
        };
        if options.agent.as_deref().is_none_or(|id| id == owner_id)
            && options.machine.as_deref().is_none_or(|id| id == machine_id)
            && found
        {
            rows.push((task, owner_id, agent, machine_id));
        }
    }
    let open = |task: &agora_protocol::v1::TaskSnapshot, owner: &str| {
        owner.is_empty()
            && !task.owner_redacted
            && !task.done
            && task
                .review
                .as_ref()
                .is_none_or(|review| review.state() != TaskReviewState::Pending)
    };
    if rows.iter().any(|(task, owner, _, _)| {
        open(task, owner)
            && task
                .fields
                .as_ref()
                .is_some_and(|fields| fields.rank != 0 || fields.priority != 0)
    }) {
        rows.sort_by_key(|(task, owner, _, _)| {
            if !open(task, owner) {
                return (true, true, 0, std::cmp::Reverse(0), 0);
            }
            let (rank, priority) = task
                .fields
                .as_ref()
                .map_or((0, 0), |fields| (fields.rank, fields.priority));
            let age = task
                .task_id
                .rsplit_once('-')
                .and_then(|(_, sequence)| sequence.parse::<u64>().ok())
                .unwrap_or_default();
            (false, rank == 0, rank, std::cmp::Reverse(priority), age)
        });
    }
    let multi_machine = project_machines.len() >= 2;
    let group = match options.group {
        Group::Machine if !multi_machine => Group::Column,
        group => group,
    };
    let mut columns: Vec<_> = if group == Group::Column {
        order
            .iter()
            .map(|&column| Cards {
                lane: Lane::Column(column),
                total: 0,
                cards: Vec::new(),
            })
            .collect()
    } else {
        Vec::new()
    };
    // ADR-0049 Amendment B addendum: the words for an owner out of this person's sight.
    let elsewhere = t(key!("tui-board-owner-elsewhere"), &[]);
    let mut grouped = BTreeMap::new();
    for (task, owner_id, agent, machine_id) in rows {
        let pending = task
            .review
            .as_ref()
            .is_some_and(|r| r.state == TaskReviewState::Pending as i32);
        let column = if pending && review_on {
            Column::Review
        } else if task.done {
            Column::Done
        } else if owner_id.is_empty() && !task.owner_redacted && !pending {
            // ADR-0049 Amendment B addendum: a task held by an agent out of this person's sight stays held.
            Column::Backlog
        } else {
            Column::Doing
        };
        let owner = if owner_id.is_empty() && task.owner_redacted {
            elsewhere.as_str()
        } else {
            agent_choices.get(owner_id).map_or("", String::as_str)
        };
        let machine = machine_choices.get(machine_id).map_or("", String::as_str);
        let lane = if group == Group::Column {
            let Some(lane) = columns.iter_mut().find(|c| c.lane == Lane::Column(column)) else {
                continue;
            };
            lane
        } else {
            let (id, name) = if group == Group::Agent {
                (owner_id, owner)
            } else {
                (machine_id, machine)
            };
            // Nobody's cards and an unseen agent's have no id either; the flag keeps the two apart.
            let unseen = id.is_empty() && task.owner_redacted;
            grouped.entry((name, id, unseen)).or_insert_with(|| Cards {
                lane: if unseen {
                    Lane::Unseen
                } else if group == Group::Agent {
                    Lane::Agent(name.to_owned())
                } else {
                    Lane::Machine(name.to_owned())
                },
                total: 0,
                cards: Vec::new(),
            })
        };
        lane.total += 1;
        if lane.cards.len() >= COLUMN_PAGE {
            continue;
        }
        let anchor = task.anchor.as_ref().and_then(|a| anchor_of(s, &places, a));
        let (folder, branch) = if let Some(a) = &anchor {
            (
                a.folder.clone(),
                a.wire
                    .context
                    .as_ref()
                    .map_or("", |ctx| ctx.branch.as_str()),
            )
        } else {
            let (path, branch) = agent.map_or(("", ""), |a| live_place(s, project_id, a));
            (one_line(last_folder(path), NAME_MAX), branch)
        };
        let (handoffs, handoff_history) = if writer.is_none() {
            handoffs_of(s, project_id, &task.task_id)
        } else {
            (Vec::new(), 0)
        };
        lane.cards.push(Card {
            column,
            pickup: task.pickup_eligible && column == Column::Backlog,
            handoffs,
            handoff_history,
            fields: task.fields.clone().map(|mut fields| {
                // A local board qualifies its flow with its own writer, as it does its agents.
                if writer.is_some_and(|id| fields.released_by.strip_suffix("/flow") == Some(id)) {
                    fields.released_by = "flow".into();
                }
                fields
            }),
            flow_run: task.flow_run.clone(),
            reviews: task.reviews.clone().filter(|id| {
                column == Column::Review
                    && !id.is_empty()
                    && id != &task.task_id
                    && waiting.contains(id.as_str())
                    && task.fields.as_ref().is_some_and(|f| f.created_by == "flow")
            }),
            flow_waits: None,
            chosen: false,
            task_id: task.task_id.clone(),
            title: one_line(&task.title, TITLE_MAX),
            owner: owner.to_owned(),
            owner_state: agent
                .filter(|_| column == Column::Doing && !pending)
                .map_or_else(String::new, |a| crate::split::state_text(s, a, t)),
            machine: machine.to_owned(),
            branch: one_line(branch, NAME_MAX),
            folder,
            held_by: if matches!(column, Column::Doing | Column::Review) {
                owner_id.to_owned()
            } else {
                String::new()
            },
            anchor,
            parent: task
                .parent_task_id
                .as_deref()
                .and_then(|id| titles.get(id))
                .map_or_else(String::new, |title| one_line(title, NAME_MAX)),
            subtasks: progress.get(task.task_id.as_str()).copied(),
            review_revision: task
                .review
                .as_ref()
                .filter(|_| pending || writer.is_some())
                .map_or(0, |r| r.report_revision),
        });
    }
    columns.extend(grouped.into_values());
    let sorted = |choices: BTreeMap<&str, String>| {
        let mut choices: Vec<_> = choices
            .into_iter()
            .map(|(id, name)| (id.to_owned(), name))
            .collect();
        choices.sort_by(|(a, x), (b, y)| x.cmp(y).then_with(|| a.cmp(b)));
        choices
    };
    let mut held = BTreeMap::<String, HeldFiles>::new();
    let mut held_total = 0;
    for l in &s.leases {
        if project_of(s, &l.agent_id)
            .as_deref()
            .is_some_and(|p| agora_core::same_project(p, project_id))
            && writer.is_none_or(|writer| {
                l.agent_id
                    .split_once('/')
                    .is_some_and(|(node, _)| node == writer)
            })
        {
            held_total += 1;
            let files = held.entry(l.agent_id.clone()).or_default();
            files.total += 1;
            if files.paths.len() < HELD_PREVIEW {
                files.paths.push(one_line(&l.path, FULL));
            }
        }
    }
    let project = project_label(s, project_id);
    let project = if let Some(writer) = writer {
        t(
            key!("tui-board-project-machine"),
            &[
                ("project", Arg::Str(project)),
                (
                    "machine",
                    Arg::Str(one_line(&machine_label(s, writer, t), NAME_MAX)),
                ),
            ],
        )
    } else {
        project
    };
    Board {
        project_id: project_id.to_string(),
        writer: writer.map(str::to_owned),
        local_give: writer.is_some_and(|writer| offers_local_give(s, writer)),
        frozen,
        partial: columns.iter().any(|lane| lane.total > lane.cards.len())
            || (writer.is_none()
                && s.local_review_boards
                    .iter()
                    .any(|board| agora_core::same_project(&board.project_id, project_id))),
        task_actions: tasks::Actions::default(),
        shared: writer.is_none() && (multi_machine || hub_holds_cards),
        project,
        columns,
        group,
        multi_machine,
        agents: sorted(agent_choices),
        machines: sorted(machine_choices),
        options: options.clone(),
        held,
        held_total,
        // A snapshot has no clock. The live board supplies it in say_flow_waits.
        flow: flow_line_read(
            s,
            project_id,
            writer,
            &flow_wait::read_flows(s, project_id, writer),
            None,
            t,
        ),
        flow_stop_targets: flow_stop_targets(s, project_id, writer),
        may_choose: false,
        choosing: None,
    }
}

impl Board {
    /// What this person may do with the board's cards: their role and the hub's abilities (see [`tasks::Actions::from_hub`]), and
    /// no new card where the hub keeps no board for the project.
    pub fn actions(&self, role: PersonRole, edits: bool, history: bool) -> tasks::Actions {
        let mut actions = tasks::Actions::from_hub(role, self.writer.is_some(), edits, history);
        actions.create &= self.shared;
        actions
    }
}

/// Every flow on the board of `project_id` written by `writer` (`None`: the hub's shared board).
fn flows_in_force<'a>(
    s: &'a Snapshot,
    project_id: &str,
    writer: Option<&str>,
) -> Vec<&'a agora_protocol::v1::FlowInForce> {
    s.flows
        .iter()
        .filter(|f| {
            f.local_board_node_id == writer.unwrap_or_default()
                && f.change
                    .as_ref()
                    .is_some_and(|c| agora_core::same_project(&c.project_id, project_id))
        })
        .collect()
}

/// Every flow in force on the board that the owner can stop (enabled or paused on its budget), carrying `spent` per flow for refusals.
fn flow_stop_targets(s: &Snapshot, project_id: &str, writer: Option<&str>) -> Vec<FlowStopTarget> {
    use agora_protocol::v1::FlowState;
    flows_in_force(s, project_id, writer)
        .into_iter()
        .filter_map(|f| f.change.as_ref())
        .filter(|c| matches!(c.state(), FlowState::Enabled | FlowState::BudgetSpent))
        .map(|change| FlowStopTarget {
            name: one_line(&change.name, NAME_MAX),
            sha256: change.flow_sha256.clone(),
            spent: change.state() == FlowState::BudgetSpent,
        })
        .collect()
}

/// The run on `card` the owner's stop key can stop: one still going (running, waiting or paused), not one that ended.
pub fn stoppable_run(card: &Card) -> Option<&agora_protocol::v1::TaskFlowRun> {
    use agora_protocol::v1::TaskFlowRunState as S;
    card.flow_run
        .as_ref()
        .filter(|r| matches!(r.state(), S::Running | S::Waiting | S::Paused))
}

/// ADR-0169 decision 7: `FlowStop` of the flow in force (`task_id` empty), or of one task's run. Not signed: a stop only narrows.
pub fn flow_stop(project_id: &str, sha256: &[u8], task_id: &str) -> Command {
    Command::FlowStop(agora_protocol::v1::FlowStop {
        project_id: project_id.to_string(),
        flow_sha256: sha256.to_vec(),
        task_id: task_id.to_string(),
    })
}

/// At most this many characters of the multi-flow names list before cutting at the end (keeping the count visible).
const FLOW_MANY_MAX: usize = 96;

/// The board's flow line (ADR-0169 decision 7 and Amendment D, the web board's `BoardFlowLine`): with two or more active flows it lists
/// their count and names (cut at the end when long so the count stays visible); with one flow it shows its state and budget use (hourly
/// checks only while enabled or out of budget, and unset budget values resolved to the engine defaults).
#[cfg(test)]
fn flow_line(s: &Snapshot, project_id: &str, writer: Option<&str>, t: Text<'_>) -> Option<String> {
    let parsed = flow_wait::read_flows(s, project_id, writer);
    flow_line_read(s, project_id, writer, &parsed, None, t)
}

fn flow_line_read(
    s: &Snapshot,
    project_id: &str,
    writer: Option<&str>,
    parsed: &[flow_wait::Read<'_>],
    now: Option<u64>,
    t: Text<'_>,
) -> Option<String> {
    use agora_protocol::v1::FlowState;
    let all = flows_in_force(s, project_id, writer);
    let state_key = |state: FlowState| match state {
        FlowState::Enabled => Some(key!("tui-board-flow-running")),
        FlowState::BudgetSpent => Some(key!("tui-board-flow-budget-spent")),
        FlowState::Stopped => Some(key!("tui-board-flow-stopped")),
        FlowState::Expired => Some(key!("tui-board-flow-expired")),
        FlowState::Replaced | FlowState::Unspecified => None,
    };
    let active: Vec<_> = all
        .iter()
        .copied()
        .filter(|f| {
            f.change
                .as_ref()
                .is_some_and(|c| matches!(c.state(), FlowState::Enabled | FlowState::BudgetSpent))
        })
        .collect();
    if active.len() > 1 {
        // Put interruptions first so a long running name cannot hide them on a narrow board.
        let mut interrupted = Vec::new();
        let mut other = Vec::new();
        let mut reasons = Vec::new();
        for change in active.iter().filter_map(|f| f.change.as_ref()) {
            let name = one_line(&change.name, NAME_MAX);
            if let Some((state, why)) = flow_wait::interruption(s, change, writer, parsed, now, t) {
                interrupted.push(format!("{state} · {name}"));
                if let Some(why) = why {
                    reasons.push(format!("{name} · {why}"));
                }
            } else if let Some(key) = state_key(change.state()) {
                other.push(format!("{name} ({})", t(key, &[])));
            }
        }
        interrupted.extend(other);
        let mut names = interrupted.join(", ");
        if names.chars().count() > FLOW_MANY_MAX {
            names = names
                .chars()
                .take(FLOW_MANY_MAX.saturating_sub(1))
                .collect::<String>();
            names.push('…');
        }
        for reason in reasons {
            names.push_str(" · ");
            names.push_str(&reason);
        }
        return Some(t(
            key!("tui-board-flow-many"),
            &[
                ("count", Arg::Num(i64::try_from(active.len()).unwrap_or(0))),
                ("flows", Arg::Str(names)),
            ],
        ));
    }
    let in_force = active.first().copied().or_else(|| all.first().copied())?;
    let change = in_force.change.as_ref()?;
    let interruption = flow_wait::interruption(s, change, writer, parsed, now, t);
    let (key, state, why) = match interruption {
        Some((state, why)) => (key!("tui-board-flow-interrupted"), state, why),
        None => (
            key!("tui-board-flow"),
            t(state_key(change.state())?, &[]),
            None,
        ),
    };
    let mut line = t(
        key,
        &[
            ("name", Arg::Str(one_line(&change.name, NAME_MAX))),
            ("state", Arg::Str(state)),
        ],
    );
    if let Some(why) = why {
        line.push_str(" · ");
        line.push_str(&why);
    }
    let budget = change.statement.as_ref().and_then(|st| st.budget.as_ref());
    let in_force_now = matches!(change.state(), FlowState::Enabled | FlowState::BudgetSpent);
    let count = |n: u32| Arg::Num(i64::from(n));
    let resolve = |n: u32, default: u32| if n == 0 { default } else { n };
    let tasks_part = (
        in_force.r#use.as_ref().map(|u| u.tasks_taken),
        budget.map(|b| resolve(b.tasks, agora_core::flow_run::DEFAULT_TASKS)),
        key!("tui-board-flow-tasks"),
        key!("tui-board-flow-tasks-of"),
    );
    let checks_part = in_force_now.then_some((
        in_force.r#use.as_ref().map(|u| u.checks_this_hour),
        budget.map(|b| {
            resolve(
                b.checks_per_hour,
                agora_core::flow_run::DEFAULT_CHECKS_PER_HOUR,
            )
        }),
        key!("tui-board-flow-checks"),
        key!("tui-board-flow-checks-of"),
    ));
    for (used, limit, once, of) in std::iter::once(tasks_part).chain(checks_part) {
        let part = match (used, limit) {
            (Some(used), Some(limit)) => t(of, &[("used", count(used)), ("limit", count(limit))]),
            (None, Some(limit)) => t(once, &[("limit", count(limit))]),
            (Some(_), None) | (None, None) => continue,
        };
        line.push_str(" · ");
        line.push_str(&part);
    }
    Some(line)
}

/// `task`'s handoff deliveries as its card shows them (the web board's rule): newest first, those still going on, or else the latest
/// finished one, and how many finished ones are left out.
fn handoffs_of(s: &Snapshot, project_id: &str, task_id: &str) -> (Vec<Handoff>, usize) {
    use agora_protocol::v1::TaskHandoffDeliveryState as St;
    let all: Vec<Handoff> = s
        .task_handoff_deliveries
        .iter()
        .rev()
        .filter(|d| {
            agora_core::same_project(&d.project_id, project_id)
                && d.task_id == task_id
                && !d.delivery_id.is_empty()
        })
        .filter_map(|d| {
            let state = match St::try_from(d.state).ok()? {
                St::Pending => HandoffState::Pending,
                St::Delivered => HandoffState::Delivered,
                St::Failed => HandoffState::Failed,
                St::Unresolved => HandoffState::Unresolved,
                St::Unspecified => return None,
            };
            let receiver = s
                .agents
                .iter()
                .find(|a| a.agent_id == d.receiver_agent_id)
                .map_or_else(
                    || local(&d.receiver_agent_id).to_string(),
                    |a| agent_name(s, a),
                );
            Some(Handoff {
                delivery_id: d.delivery_id.clone(),
                state,
                receiver: one_line(&receiver, NAME_MAX),
                error_code: one_line(&d.error_code, 64),
                acknowledged: d.acknowledged,
            })
        })
        .collect();
    let settled = all.iter().filter(|h| h.settled()).count();
    let mut shown: Vec<Handoff> = all.iter().filter(|h| !h.settled()).cloned().collect();
    if shown.is_empty() {
        shown.extend(all.iter().find(|h| h.settled()).cloned());
    }
    let left = settled - shown.iter().filter(|h| h.settled()).count();
    (shown, left)
}

/// ADR-0121: the owner frees the queue place of an unconfirmed handoff delivery (the hub's own command).
pub fn acknowledge_handoff(delivery_id: &str) -> Command {
    Command::AcknowledgeTaskHandoff(agora_protocol::v1::AcknowledgeTaskHandoff {
        delivery_id: delivery_id.to_string(),
    })
}

/// What one line of the board is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Heading,
    /// The n-th card of [`Board::cards`].
    Card(usize),
    Quiet,
}

/// The passive board shows the same compact rows without expanding a card.
pub fn board_lines(b: &Board, t: Text<'_>) -> Vec<(LineKind, String)> {
    lines_for(b, None, t)
}

fn column_name(column: Column) -> &'static str {
    match column {
        Column::Backlog => key!("tui-board-status-backlog"),
        Column::Doing => key!("tui-board-status-doing"),
        Column::Review => key!("tui-board-status-review"),
        Column::Done => key!("tui-board-status-done"),
    }
}

/// t-10886: a task's id as people and agents name it (`t-6641`), or `None` for a card the board has not recorded yet (a local board's
/// `local:` id) or none.
pub fn shown_id(task_id: &str) -> Option<&str> {
    (!task_id.is_empty() && !task_id.starts_with("local:")).then_some(task_id)
}

/// t-10886: whether every word of `query` is part of one of `fields`, case ignored: "t-6641", "T-6641" and "6641" find `t-6641`, and
/// "6641 codex" finds it held by a Codex agent. An empty query finds everything.
pub fn find_words(query: &str, fields: &[&str]) -> bool {
    let fields: Vec<String> = fields.iter().map(|f| f.to_lowercase()).collect();
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .all(|word| fields.iter().any(|f| f.contains(&word)))
}

fn lines_for(b: &Board, selected: Option<usize>, t: Text<'_>) -> Vec<(LineKind, String)> {
    let count = |n: usize| ("count", Arg::Num(i64::try_from(n).unwrap_or(i64::MAX)));
    let mut out = Vec::new();
    // The full board pins the flow above the scrolling rows. A tile has no separate header.
    if let (None, Some(flow)) = (selected, &b.flow) {
        out.push((LineKind::Quiet, flow.clone()));
    }
    if b.is_empty() {
        let id = if b.options.agent.is_some()
            || b.options.machine.is_some()
            || !b.options.find.is_empty()
        {
            key!("tui-board-no-matches")
        } else {
            key!("tui-board-empty")
        };
        out.push((LineKind::Quiet, t(id, &[])));
        out.push((LineKind::Quiet, String::new()));
    }
    let mut n = 0usize;
    for col in &b.columns {
        let args = [count(col.total)];
        let heading = match &col.lane {
            Lane::Column(column) => {
                let (heading, empty) = match column {
                    Column::Backlog => (
                        key!("tui-board-col-backlog"),
                        key!("tui-board-col-backlog-empty"),
                    ),
                    Column::Doing => (
                        key!("tui-board-col-doing"),
                        key!("tui-board-col-doing-empty"),
                    ),
                    Column::Review => (
                        key!("tui-board-col-review"),
                        key!("tui-board-col-review-empty"),
                    ),
                    Column::Done => (key!("tui-board-col-done"), key!("tui-board-col-done-empty")),
                };
                (t(heading, &args), col.cards.is_empty().then_some(empty))
            }
            Lane::Unseen => {
                let name = t(
                    if b.group == Group::Agent {
                        key!("tui-board-unseen-agent")
                    } else {
                        key!("tui-board-unseen-machine")
                    },
                    &[],
                );
                (
                    t(
                        key!("tui-board-lane"),
                        &[("name", Arg::Str(name)), count(col.total)],
                    ),
                    None,
                )
            }
            Lane::Agent(name) | Lane::Machine(name) => {
                let name = if name.is_empty() {
                    t(
                        if b.group == Group::Agent {
                            key!("tui-board-no-agent")
                        } else {
                            key!("tui-board-no-machine")
                        },
                        &[],
                    )
                } else {
                    name.clone()
                };
                (
                    t(
                        key!("tui-board-lane"),
                        &[("name", Arg::Str(name)), count(col.total)],
                    ),
                    None,
                )
            }
        };
        out.push((LineKind::Heading, heading.0));
        if let Some(empty) = heading.1 {
            out.push((LineKind::Quiet, format!("  {}", t(empty, &[]))));
        }
        for card in &col.cards {
            let title = if card.title.is_empty() {
                t(key!("tui-board-untitled"), &[])
            } else {
                card.title.clone()
            };
            // t-10875: while the person chooses, each Review card says whether it is chosen.
            let mut line = match b.choosing {
                Some(_)
                    if card.column == Column::Review
                        && card.review_revision != 0
                        && card.reviews.is_none() =>
                {
                    format!("  {} {title}", if card.chosen { "[x]" } else { "[ ]" })
                }
                _ => format!("  {title}"),
            };
            if let Some(id) = &card.reviews {
                let of = t(
                    key!("tui-task-review-of"),
                    &[("id", Arg::Str(one_line(id, FULL)))],
                );
                line = format!("  {of} · {title}");
            }
            if let Some(fields) = &card.fields {
                if fields.priority() != agora_protocol::v1::TaskPriority::Unspecified {
                    line.push_str(" · ");
                    line.push_str(&t(tasks::priority_key(fields.priority()), &[]));
                }
                if !fields.labels.is_empty() {
                    line.push_str(" · ");
                    line.push_str(&tasks::labels(fields));
                }
                if fields.waits_on_archived {
                    line.push_str(" · ");
                    line.push_str(&t(key!("tui-task-archived-dependency"), &[]));
                } else if fields.waits_on_review && card.column != Column::Review {
                    // ADR-0195: it can start; what it builds on waits in Review.
                    line.push_str(" · ");
                    line.push_str(&t(key!("tui-task-waits-on-review"), &[]));
                }
            }
            for field in [
                &card.owner,
                &card.owner_state,
                &card.machine,
                &card.branch,
                &card.folder,
            ] {
                if !field.is_empty() {
                    line.push_str(" · ");
                    line.push_str(field);
                }
            }
            if let Some((done, all)) = card.subtasks {
                line.push_str(&format!(" · {done}/{all}"));
            }
            if b.group != Group::Column {
                line.push_str(&format!(" · {}", t(column_name(card.column), &[])));
            }
            let held = b.held.get(&card.held_by);
            if let Some(files) = held {
                line.push_str(&format!(
                    " · {}",
                    t(key!("tui-board-card-held"), &[count(files.total)])
                ));
            }
            if card.pickup {
                line.push_str(&format!("  · {}", t(key!("tui-board-offered"), &[])));
            }
            if !card.parent.is_empty() {
                line.push_str(&format!(
                    "  · {}",
                    t(
                        key!("tui-board-part-of"),
                        &[("parent", Arg::Str(card.parent.clone()))]
                    )
                ));
            }
            // t-10886: its number last, as people and agents name it (t-6641); a card the board has not recorded yet has none.
            if let Some(id) = shown_id(&card.task_id) {
                line.push_str(" · ");
                line.push_str(&one_line(id, tasks::TASK_ID_BYTES));
            }
            out.push((LineKind::Card(n), line));
            if selected == Some(n) {
                out.extend(
                    tasks::provenance(card.fields.as_ref(), t)
                        .into_iter()
                        .map(|line| (LineKind::Quiet, format!("    {line}"))),
                );
                if let Some(files) = held {
                    out.extend(
                        files
                            .paths
                            .iter()
                            .map(|path| (LineKind::Quiet, format!("    {path}"))),
                    );
                    if files.total > files.paths.len() {
                        out.push((
                            LineKind::Quiet,
                            format!(
                                "    {}",
                                t(
                                    key!("tui-board-more"),
                                    &[count(files.total - files.paths.len())]
                                )
                            ),
                        ));
                    }
                }
            }
            n += 1;
            for h in &card.handoffs {
                let name = [("name", Arg::Str(h.receiver.clone()))];
                let id = if h.acknowledged {
                    key!("tui-board-handoff-acknowledged")
                } else {
                    match h.state {
                        HandoffState::Pending => key!("tui-board-handoff-pending"),
                        HandoffState::Delivered => key!("tui-board-handoff-delivered"),
                        HandoffState::Failed => key!("tui-board-handoff-failed"),
                        HandoffState::Unresolved => key!("tui-board-handoff-unresolved"),
                    }
                };
                let mut line = format!("    {}", t(id, &name));
                if !h.error_code.is_empty() {
                    line.push_str(&format!(" ({})", h.error_code));
                }
                if h.acknowledgeable() {
                    line.push_str(&format!(
                        " · {}",
                        t(key!("tui-board-handoff-acknowledge"), &[])
                    ));
                }
                out.push((LineKind::Quiet, line));
            }
            if card.handoff_history > 0 {
                out.push((
                    LineKind::Quiet,
                    format!(
                        "    {}",
                        t(
                            key!("tui-board-handoff-history"),
                            &[(
                                "count",
                                Arg::Num(i64::try_from(card.handoff_history).unwrap_or(0))
                            )]
                        )
                    ),
                ));
            }
        }
        if col.total > col.cards.len() {
            out.push((
                LineKind::Quiet,
                format!(
                    "  {}",
                    t(
                        key!("tui-board-more"),
                        &[(
                            "count",
                            Arg::Num(i64::try_from(col.total - col.cards.len()).unwrap_or(0))
                        )]
                    )
                ),
            ));
        }
        out.push((LineKind::Quiet, String::new()));
    }
    if b.held_total > 0 {
        let count = [(
            "count",
            Arg::Num(i64::try_from(b.held_total).unwrap_or(i64::MAX)),
        )];
        out.push((LineKind::Heading, t(key!("tui-board-held"), &count)));
    }
    out
}

/// The first line shown so that line `at` stays in a body of `room` rows, the view moving as little as it can from `top`.
fn top_for(at: usize, top: usize, room: usize) -> usize {
    if room == 0 || at < top {
        at
    } else if at >= top.saturating_add(room) {
        at.saturating_sub(room - 1)
    } else {
        top
    }
}

/// Keep the number usable for search when a long card row would show only its prefix.
fn fit_card_row(line: String, card: Option<&Card>, width: usize) -> String {
    use crate::app::{clip_to, text_width};
    if text_width(&line) <= width {
        return line;
    }
    if let Some(id) = card.and_then(|c| shown_id(&c.task_id)) {
        let suffix = format!(" · {}", one_line(id, tasks::TASK_ID_BYTES));
        let room = width.saturating_sub(text_width(&suffix));
        if room >= 16 {
            if let Some(prefix) = line.strip_suffix(&suffix) {
                return format!("{}{suffix}", clip_to(prefix, room));
            }
        }
    }
    clip_to(&line, width)
}

fn parts(f: &mut Frame<'_>, heads: &[Line<'_>], body: Vec<Line<'_>>, foot: Line<'_>) {
    let area = f.area();
    let height = area.height.saturating_sub(1).min(heads.len() as u16);
    let buf = f.buffer_mut();
    for (offset, line) in (0..height).zip(heads) {
        line.render(
            Rect {
                y: area.y + offset,
                height: 1,
                ..area
            },
            buf,
        );
    }
    Paragraph::new(body).render(
        Rect {
            y: area.y + height,
            height: area.height.saturating_sub(height + 1),
            ..area
        },
        buf,
    );
    // Keep the notice and banner. Shorten only the trailing shortcut list, between whole commands.
    let mut foot = foot;
    let width = usize::from(area.width);
    let used = foot.width();
    if used > width {
        if let Some(keys) = foot.spans.last_mut() {
            let room = width.saturating_sub(used.saturating_sub(keys.width()));
            let mut shown = keys.content.as_ref();
            while crate::app::text_width(shown) > room {
                let Some((head, _)) = shown.rsplit_once('·') else {
                    break;
                };
                shown = head.trim_end();
            }
            keys.content = crate::app::clip_to(shown, room).into();
        }
    }
    foot.render(
        Rect {
            y: area.bottom().saturating_sub(1),
            height: area.height.min(1),
            ..area
        },
        buf,
    );
}

fn footer<'a>(banner: &str, notice: &str, keys: String) -> Line<'a> {
    let strong = Style::default().add_modifier(Modifier::BOLD);
    let dim = Style::default().add_modifier(Modifier::DIM);
    let mut foot = Vec::new();
    if !banner.is_empty() {
        foot.push(Span::styled(format!("{banner}  "), strong));
    }
    if !notice.is_empty() {
        foot.push(Span::styled(
            format!("{}  ", one_line(notice, FULL)),
            strong,
        ));
    }
    foot.push(Span::styled(keys, dim));
    Line::from(foot)
}

/// Draws the board: its project, the columns with the `selected` card chosen (kept in view), and the keys. `notice` (what the last
/// "Give to an agent" came to) and `banner` (a request that wants the user meanwhile) lead the footer.
/// `watching`: the person is a viewer (ADR-0106), whose footer does not offer giving a task.
pub fn draw_board(
    f: &mut Frame<'_>,
    b: &Board,
    selected: usize,
    notice: &str,
    banner: &str,
    t: Text<'_>,
    watching: bool,
) {
    let strong = Style::default().add_modifier(Modifier::BOLD);
    let dim = Style::default().add_modifier(Modifier::DIM);
    let chosen = Style::default().add_modifier(Modifier::REVERSED);
    let fixed = 3 + u16::from(b.flow.is_some());
    let room = usize::from(f.area().height.saturating_sub(fixed)).max(1);
    let lines = lines_for(b, Some(selected), t);
    let at = lines
        .iter()
        .position(|(k, _)| *k == LineKind::Card(selected))
        .unwrap_or(0);
    let cards = b.cards();
    let detail = cards.get(selected).map_or(0, |(_, card)| {
        let files = b.held.get(&card.held_by).map_or(0, |files| {
            files.paths.len() + usize::from(files.total > files.paths.len())
        });
        let metadata = card.fields.as_ref().map_or(0, |fields| {
            usize::from(!fields.created_by.is_empty())
                + usize::from(!fields.release_reason.is_empty())
        });
        files + metadata
    });
    let top = top_for(at + detail.min(room.saturating_sub(1)), 0, room);
    let width = usize::from(f.area().width);
    let body: Vec<Line<'_>> = lines
        .into_iter()
        .skip(top)
        .take(room)
        .map(|(k, l)| match k {
            LineKind::Heading => Line::styled(l, strong),
            LineKind::Card(n) => {
                let line = fit_card_row(l, cards.get(n).map(|(_, card)| *card), width);
                if n == selected {
                    Line::styled(line, chosen)
                } else {
                    Line::raw(line)
                }
            }
            LineKind::Quiet => Line::styled(l, dim),
        })
        .collect();
    let head = Line::styled(
        t(
            key!("tui-board-title"),
            &[("project", Arg::Str(one_line(&b.project, NAME_MAX)))],
        ),
        strong,
    );
    let label = |selected: Option<&str>, choices: &[(String, String)]| {
        selected.map_or_else(
            || t(key!("tui-board-filter-all"), &[]),
            |id| {
                choices
                    .iter()
                    .find(|(key, _)| id == key)
                    .map_or_else(|| one_line(id, NAME_MAX), |(_, name)| name.clone())
            },
        )
    };
    let controls = t(
        key!("tui-board-controls"),
        &[
            (
                "group",
                Arg::Str(t(
                    match b.group {
                        Group::Column => key!("tui-board-group-column"),
                        Group::Agent => key!("tui-board-group-agent"),
                        Group::Machine => key!("tui-board-group-machine"),
                    },
                    &[],
                )),
            ),
            (
                "agent",
                Arg::Str(label(b.options.agent.as_deref(), &b.agents)),
            ),
            (
                "machine",
                Arg::Str(label(b.options.machine.as_deref(), &b.machines)),
            ),
        ],
    );
    // t-10886: the find line, or the key that opens it.
    let find = b.options.find_text();
    let controls = if b.options.finding || !find.is_empty() {
        format!(
            "{controls} · {}",
            t(
                key!("tui-board-find-text"),
                &[("text", Arg::Str(crate::render::plain(&find)))]
            )
        )
    } else {
        format!("{controls} · {}", t(key!("tui-board-find"), &[]))
    };
    let controls = if b.partial {
        format!("{}  {controls}", t(key!("tui-board-partial"), &[]))
    } else {
        controls
    };
    let mut keys = Vec::new();
    // t-10875: while choosing, only the keys that choose, accept or stop choosing.
    if let Some(chosen) = b.choosing {
        keys.push(t(
            key!("tui-batch-keys"),
            &[("count", Arg::Num(i64::try_from(chosen).unwrap_or(0)))],
        ));
        let mut heads = vec![head, Line::styled(controls, dim)];
        heads.extend(b.flow.as_ref().map(|flow| Line::styled(flow.clone(), dim)));
        parts(f, &heads, body, footer(banner, notice, keys.join(" · ")));
        return;
    }
    if b.may_choose && review_batch::choosable(b).len() >= 2 {
        keys.push(t(key!("tui-batch-start-key"), &[]));
    }
    if b.task_actions.create {
        keys.push(t(key!("tui-task-create-key"), &[]));
    }
    if b.task_actions.read {
        keys.push(t(key!("tui-task-detail-key"), &[]));
    }
    if b.task_actions.stop_flow && !b.flow_stop_targets.is_empty() {
        keys.push(t(
            if b.flow_stop_targets.len() > 1 {
                key!("tui-board-flow-stop-keys-many")
            } else {
                key!("tui-board-flow-stop-keys")
            },
            &[],
        ));
    }
    keys.push(t(
        if b.writer.is_some() && !b.local_give {
            key!("tui-board-local-keys")
        } else if watching {
            key!("tui-board-keys-viewer")
        } else if b.writer.is_some() {
            key!("tui-board-local-give-keys")
        } else {
            key!("tui-board-keys")
        },
        &[],
    ));
    // While the find line is typed, its keys are said instead of the board's.
    let keys = if b.options.finding {
        vec![t(key!("tui-board-find-keys"), &[])]
    } else {
        keys
    };
    let mut heads = vec![head, Line::styled(controls, dim)];
    heads.extend(b.flow.as_ref().map(|flow| Line::styled(flow.clone(), dim)));
    parts(f, &heads, body, footer(banner, notice, keys.join(" · ")));
}

pub use crate::client::acts_freely;

/// Refusals from machines whose task dispatch support is unknown (ADR-0132), keyed by machine and tied to its build and program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lacking(std::collections::HashMap<String, (String, String)>);

impl Lacking {
    /// Remembers a refusal when `s` has no published capabilities for that machine.
    pub fn note(&mut self, s: &Snapshot, node: &str) {
        if let Some(machine) = s
            .nodes
            .iter()
            .find(|n| n.node_id == node && n.capabilities.is_none())
        {
            self.0.insert(
                node.to_string(),
                (machine.build.clone(), machine.binary.clone()),
            );
        }
    }

    pub fn contains(&self, node: &str) -> bool {
        self.0.contains_key(node)
    }

    fn machine_lacks_give(&self, machine: &NodeSnapshot) -> bool {
        machine.capabilities.as_ref().map_or_else(
            || self.contains(&machine.node_id),
            |capabilities| {
                !capabilities
                    .names
                    .iter()
                    .any(|name| name == "task.dispatch")
            },
        )
    }

    /// Keeps refusals only for connected machines whose capabilities are still unknown and whose build and program match.
    pub fn settle(&mut self, s: &Snapshot) {
        self.0.retain(|node, (build, binary)| {
            s.nodes.iter().any(|n| {
                n.node_id == *node
                    && n.online
                    && n.capabilities.is_none()
                    && n.build == *build
                    && n.binary == *binary
            })
        });
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Whether `a` may be given a task of `project_id` now: an agent (not a plain shell) of that project, running and neither closed nor
/// interrupted, on a connected machine not known to lack `task.dispatch`. By its lifecycle, not its
/// state word: a running agent whose last turn finished is between turns and takes it.
pub fn can_take(s: &Snapshot, a: &AgentSnapshot, project_id: &str, lacking: &Lacking) -> bool {
    !project_id.is_empty()
        && a.running
        && !a.interrupted
        && a.kind != "shell"
        && !a.node_id.is_empty()
        && s.nodes
            .iter()
            .any(|n| n.node_id == a.node_id && n.online && !lacking.machine_lacks_give(n))
        && project_of(s, &a.agent_id)
            .as_deref()
            .is_some_and(|p| agora_core::same_project(p, project_id))
}

/// The agents a task of `project_id` can be given to, helpers right under the agent that started them (ADR-0057), with their depth.
pub fn candidates<'a>(
    s: &'a Snapshot,
    project_id: &str,
    lacking: &Lacking,
) -> Vec<(&'a AgentSnapshot, usize)> {
    let mut list: Vec<&AgentSnapshot> = s
        .agents
        .iter()
        .filter(|a| can_take(s, a, project_id, lacking))
        .collect();
    list.sort_by(|a, b| {
        crate::split::by_number(&a.agent_id).cmp(&crate::split::by_number(&b.agent_id))
    });
    crate::render::helper_order(&list)
}

/// One agent in the picker: its name, kind and machine (a helper says so), its state, and whether it acts without asking.
pub fn choice_line(
    s: &Snapshot,
    a: &AgentSnapshot,
    depth: usize,
    configs: &Configs,
    t: Text<'_>,
) -> String {
    let args = [
        ("kind", Arg::Str(one_line(&a.kind, NAME_MAX))),
        ("machine", Arg::Str(machine_label(s, &a.node_id, t))),
    ];
    let detail = if depth > 0 {
        t(key!("tui-give-row-helper"), &args)
    } else {
        t(key!("tui-give-row-detail"), &args)
    };
    let lead = if depth == 0 {
        String::new()
    } else {
        format!("{}↳ ", "  ".repeat(depth - 1))
    };
    let mut line = format!(
        "{lead}{}  {detail} · {}",
        one_line(&agent_name(s, a), NAME_MAX),
        crate::split::state_text(s, a, t)
    );
    if acts_freely(a, configs) {
        line.push_str(&format!("  [{}]", t(key!("tui-badge-no-ask"), &[])));
    }
    line
}

/// Draws the flow picker when two or more flows are in force on a board (t-15907), reusing the same layout as [`draw_picker`].
pub fn draw_flow_picker(
    f: &mut Frame<'_>,
    flows: &[FlowStopTarget],
    selected: usize,
    banner: &str,
    t: Text<'_>,
) {
    let strong = Style::default().add_modifier(Modifier::BOLD);
    let chosen = Style::default().add_modifier(Modifier::REVERSED);
    let mut body = vec![Line::raw(String::new())];
    let room = usize::from(f.area().height.saturating_sub(2))
        .saturating_sub(body.len())
        .max(1);
    let top = top_for(selected, selected.saturating_sub(room - 1), room);
    for (i, flow) in flows.iter().enumerate().skip(top).take(room) {
        if i == selected {
            body.push(Line::styled(format!(" ▸ {}", flow.name), chosen));
        } else {
            body.push(Line::raw(format!("   {}", flow.name)));
        }
    }
    parts(
        f,
        &[Line::styled(
            t(key!("tui-board-flow-stop-pick-title"), &[]),
            strong,
        )],
        body,
        footer(banner, "", t(key!("tui-board-flow-stop-pick-keys"), &[])),
    );
}

/// Draws the picker: the task, which agents are listed, the agents (`choices`: id and line) with `selected` chosen, and the keys.
/// With no agent to take the task it says so.
#[allow(clippy::too_many_arguments)] // one screen: what it shows
pub fn draw_picker(
    f: &mut Frame<'_>,
    task: &str,
    project: &str,
    choices: &[(String, String)],
    selected: usize,
    notice: &str,
    banner: &str,
    t: Text<'_>,
) {
    let strong = Style::default().add_modifier(Modifier::BOLD);
    let dim = Style::default().add_modifier(Modifier::DIM);
    let chosen = Style::default().add_modifier(Modifier::REVERSED);
    let project = [("project", Arg::Str(one_line(project, FULL)))];
    let task = if task.is_empty() {
        t(key!("tui-board-untitled"), &[])
    } else {
        one_line(task, TITLE_MAX)
    };
    let mut body = vec![Line::raw(format!("  {task}")), Line::raw(String::new())];
    if choices.is_empty() {
        body.push(Line::styled(t(key!("tui-give-none"), &project), dim));
    } else {
        let hint = t(key!("tui-give-pick-hint"), &project);
        let width = usize::from(f.area().width).max(1);
        // Keep a row for the selected agent even in a short terminal.
        let limit = usize::from(f.area().height.saturating_sub(6)).max(1);
        body.extend(
            crate::render::wrap_row(&hint, width, width)
                .into_iter()
                .take(limit)
                .map(|row| Line::styled(row, dim)),
        );
        body.push(Line::raw(String::new()));
        let room = usize::from(f.area().height.saturating_sub(2))
            .saturating_sub(body.len())
            .max(1);
        let top = top_for(selected, selected.saturating_sub(room - 1), room);
        for (i, (_, line)) in choices.iter().enumerate().skip(top).take(room) {
            if i == selected {
                body.push(Line::styled(format!(" ▸ {line}"), chosen));
            } else {
                body.push(Line::raw(format!("   {line}")));
            }
        }
    }
    let keys = if choices.is_empty() {
        t(key!("tui-give-none-keys"), &[])
    } else {
        t(key!("tui-give-pick-keys"), &[])
    };
    parts(
        f,
        &[Line::styled(t(key!("tui-give-title"), &[]), strong)],
        body,
        footer(banner, notice, keys),
    );
}

/// The confirmation as it fits a window of `area` (the box over the console, `app::dialog_layout`): the question naming the agent, the
/// task, that the agent acts without asking when it does, and the keys are always in it, near the top and at the bottom; the agent,
/// machine, kind and project rows, what giving does and the spacing follow in that order as far as there is room. Only `g` gives the
/// task: not Enter, the key that chose the agent, so a key held down since the picker never gives it.
///
/// `Err`: the window cannot show the lines that must be read before `g` (the box would cut them), so it says the terminal is too small
/// and `g` must not give the task.
#[allow(clippy::too_many_arguments)] // one question: what it names
pub fn confirm_lines(
    s: &Snapshot,
    a: &AgentSnapshot,
    configs: &Configs,
    task: &str,
    project: &str,
    area: Rect,
    t: Text<'_>,
) -> Result<Vec<String>, Vec<String>> {
    let name = one_line(&agent_name(s, a), FULL);
    let agent = [("agent", Arg::Str(name.clone()))];
    let task = if task.is_empty() {
        t(key!("tui-board-untitled"), &[])
    } else {
        one_line(task, TITLE_MAX)
    };
    let field = |id: &str, value: String| t(id, &[("value", Arg::Str(value))]);
    // In the order shown, each with its place in what is kept when room runs out (0: always).
    let mut all: Vec<(usize, String)> = vec![
        (0, t(key!("tui-give-confirm-title"), &agent)),
        (8, String::new()),
    ];
    if acts_freely(a, configs) {
        all.push((0, t(key!("tui-give-confirm-no-ask"), &agent)));
        all.push((9, String::new()));
    }
    all.extend([
        (0, field(key!("tui-give-field-task"), task)),
        (1, field(key!("tui-give-field-agent"), name.clone())),
        (
            2,
            field(
                key!("tui-give-field-machine"),
                machine_label(s, &a.node_id, t),
            ),
        ),
        (
            3,
            field(key!("tui-give-field-kind"), one_line(&a.kind, FULL)),
        ),
        (
            4,
            field(key!("tui-give-field-project"), one_line(project, FULL)),
        ),
        (7, String::new()),
        (5, t(key!("tui-give-confirm-body"), &[])),
        (6, String::new()),
        (0, t(key!("tui-give-confirm-keys"), &[])),
    ]);
    let fits = |lines: &[String]| {
        let (_, wrapped) = crate::app::dialog_layout(area, lines);
        wrapped.len() + 2 <= usize::from(area.height.saturating_sub(2))
    };
    let pick = |most: usize| -> Vec<String> {
        all.iter()
            .filter(|(p, _)| *p <= most)
            .map(|(_, l)| l.clone())
            .collect()
    };
    let required = pick(0);
    if !fits(&required) {
        return Err(vec![t(key!("tui-give-too-small"), &[])]);
    }
    // What fits, adding one kind of row at a time in its order; a row that does not fit is left out and the next is tried.
    let mut kept: Vec<usize> = vec![0];
    for p in 1..=9 {
        let mut with = kept.clone();
        with.push(p);
        let lines: Vec<String> = all
            .iter()
            .filter(|(q, _)| with.contains(q))
            .map(|(_, l)| l.clone())
            .collect();
        if fits(&lines) {
            kept = with;
        }
    }
    Ok(all
        .iter()
        .filter(|(q, _)| kept.contains(q))
        .map(|(_, l)| l.clone())
        .collect())
}

/// Whether a card of the board machine `writer` keeps can be given (ADR-0095 Amendment A): the hub published that machine's link
/// with both `task.dispatch` and `task.dispatch.local_writer.v1`. Unknown capabilities are not an offer.
pub fn offers_local_give(s: &Snapshot, writer: &str) -> bool {
    s.nodes.iter().any(|n| {
        n.node_id == writer
            && n.capabilities.as_ref().is_some_and(|c| {
                ["task.dispatch", "task.dispatch.local_writer.v1"]
                    .iter()
                    .all(|want| c.names.iter().any(|name| name == want))
            })
    })
}

/// The command that gives task `task_id` of `project_id` to `a`, and the machine it goes to (the agent's own): `by_user` is left
/// empty, the hub writes who asked. A card of a board one machine keeps names that machine, `writer`, so only its board claims it.
pub fn give_request(
    a: &AgentSnapshot,
    project_id: &str,
    task_id: &str,
    writer: Option<&str>,
) -> (String, Command) {
    (
        a.node_id.clone(),
        Command::TaskDispatch(TaskDispatch {
            // ADR-0155 slice 2 supplement (t-2128) and t-3205 S11: a person's dispatch carries no leader's give or hand-on.
            leader_give: None,
            leader_transfer: None,
            flow_give: None,
            replace_claim_revision: 0,
            local_board_node_id: writer.unwrap_or_default().to_string(),
            project_id: project_id.to_string(),
            task_id: task_id.to_string(),
            agent_id: local(&a.agent_id).to_string(),
            by_user: String::new(),
            dispatch_ref: Vec::new(),
        }),
    )
}

fn param(e: &ErrorInfo, name: &str) -> Option<String> {
    e.params.get(name).and_then(|p| match &p.value {
        Some(Value::Str(s)) => Some(s.clone()),
        Some(Value::Int(i)) => Some(i.to_string()),
        None => None,
    })
}

/// Whether a refusal says the machine does not take tasks: the hub's `protocol.capability_missing` for `task.dispatch`, or
/// `protocol.invalid_message` for the field `command` (a node too old to read the command). That machine is not offered again in
/// this connection.
pub fn lacks_give(e: &ErrorInfo) -> bool {
    match e.code.as_str() {
        "protocol.capability_missing" => {
            param(e, "capability").is_none_or(|c| c == "task.dispatch")
        }
        "protocol.invalid_message" => param(e, "field").as_deref() == Some("command"),
        _ => false,
    }
}

/// Why a task was not given, in words: the board's own sentences for what only giving a task says, else the code's sentence from
/// `errors.ftl` with its parameters (plain), else the general one with the code. One plain line.
pub fn refusal_text(e: &ErrorInfo, t: Text<'_>) -> String {
    let own = match e.code.as_str() {
        "protocol.capability_missing"
            if param(e, "capability").as_deref() == Some("terminal.bracketed_paste") =>
        {
            Some((key!("tui-give-refused-paste"), Vec::new()))
        }
        _ if lacks_give(e) => Some((key!("tui-give-machine-unsupported"), Vec::new())),
        "agent.queue_full" if param(e, "limit").as_deref() == Some("1") => {
            Some((key!("tui-give-refused-waiting"), Vec::new()))
        }
        "task.dispatch_limited" => Some((
            key!("tui-give-refused-limited"),
            vec![(
                "limit",
                Arg::Str(
                    param(e, "limit")
                        .filter(|l| !l.is_empty())
                        .map_or_else(|| "8".to_string(), |l| one_line(&l, 8)),
                ),
            )],
        )),
        "approval.grant_required" => Some((key!("tui-give-refused-grant"), Vec::new())),
        "mesh.recipient_unknown" => Some((key!("tui-give-refused-other-project"), Vec::new())),
        "node.offline" if crate::not_relayed(e) => Some((key!("tui-not-relayed"), Vec::new())),
        "node.offline" => Some((key!("tui-give-offline-uncertain"), Vec::new())),
        code if crate::outcome_uncertain(code) => Some((key!("tui-give-uncertain"), Vec::new())),
        "auth.forbidden" => Some((key!("tui-give-refused-forbidden"), Vec::new())),
        _ => None,
    };
    match own {
        Some((id, args)) => one_line(&t(id, &args), FULL * 2),
        None => board_error(e, t, key!("tui-give-failed")),
    }
}

/// The words for an error the board's other requests met: a code this build knows in its own sentence, else the code.
pub fn code_text(e: &ErrorInfo, t: Text<'_>) -> String {
    if crate::not_relayed(e) {
        return t(key!("tui-not-relayed"), &[]);
    }
    if crate::outcome_uncertain(&e.code) {
        return t(key!("tui-board-uncertain"), &[]);
    }
    board_error(e, t, key!("tui-report-failed"))
}

fn board_error(e: &ErrorInfo, t: Text<'_>, fallback: &str) -> String {
    let text = match ErrorCode::parse(&e.code) {
        ErrorCode::Unknown(_) => t(fallback, &[("code", Arg::Str(one_line(&e.code, NAME_MAX)))]),
        // ADR-0169 Amendment A: this optional selector is absent from FlowNotEnabled.params().
        ErrorCode::FlowNotEnabled if param(e, "reason").as_deref() == Some("giving") => t(
            &ErrorCode::FlowNotEnabled.fluent_key(),
            &[("reason", Arg::Str("giving".into()))],
        ),
        code => {
            let args: Vec<(&str, Arg)> = code
                .params()
                .iter()
                .filter_map(|k| match e.params.get(*k)?.value.as_ref()? {
                    Value::Str(s) => Some((*k, Arg::Str(one_line(s, FULL)))),
                    Value::Int(i) => Some((*k, Arg::Num(*i))),
                })
                .collect();
            t(&code.fluent_key(), &args)
        }
    };
    one_line(&text, FULL * 2)
}

/// ADR-0125: the request that reads the report waiting on `card` (the hub's own command: it names no machine).
pub fn review_read(project_id: &str, card: &Card) -> Command {
    Command::TaskReviewRead(agora_protocol::v1::TaskReviewRead {
        project_id: project_id.to_string(),
        task_id: card.task_id.clone(),
        report_revision: card.review_revision,
    })
}

/// ADR-0125: the owner's decision on the report `card` shows: accept it into Done, or return the task to Backlog, with `note`, what the
/// person wrote for the next agent (Amendment E; `""` for none, and always with an Accept).
pub fn review_decide(project_id: &str, card: &Card, accept: bool, note: &str) -> Command {
    use agora_protocol::v1::TaskReviewDecision;
    Command::TaskReviewDecide(agora_protocol::v1::TaskReviewDecide {
        project_id: project_id.to_string(),
        task_id: card.task_id.clone(),
        report_revision: card.review_revision,
        decision: if accept {
            TaskReviewDecision::Accept
        } else {
            TaskReviewDecision::Return
        } as i32,
        return_note: if accept {
            String::new()
        } else {
            note.to_string()
        },
    })
}

/// ADR-0125 Amendment E (t-17665): whether a Return of a report on the board `writer` keeps (`""`: the hub's) takes the person's words:
/// the hub's board when the hub agreed on `board.review_note.v1` (`hub_takes`), a machine's own board when that machine publishes it.
/// A machine whose published words are not known yet takes none, as the window has it.
pub fn takes_return_note(snapshot: &Snapshot, writer: &str, hub_takes: bool) -> bool {
    if writer.is_empty() {
        return hub_takes;
    }
    let word = agora_protocol::handshake::BOARD_REVIEW_NOTE_V1;
    snapshot.nodes.iter().any(|n| {
        n.node_id == writer
            && n.capabilities
                .as_ref()
                .is_some_and(|c| c.names.iter().any(|w| w == word))
    })
}

/// ADR-0125 Amendment E: what is wrong with the words of a Return as typed, as the board would judge them: the fluent key, or `None`.
pub fn return_note_problem(note: &str) -> Option<&'static str> {
    use agora_protocol::v1::TaskReviewDecision;
    if agora_protocol::local_review::return_note_ok(note, TaskReviewDecision::Return) {
        None
    } else if note.len() > agora_protocol::local_review::RETURN_NOTE_MAX_BYTES {
        Some(key!("tui-report-return-note-long"))
    } else {
        Some(key!("tui-report-return-note-control"))
    }
}

/// The most lines of a report's summary, and of its references, the reader shows (the report is the agent's untrusted text).
pub const REPORT_LINES: usize = 40;
pub const REPORT_REFS: usize = 20;

/// ADR-0125: the report as the reader shows it, in a box: the task, the agent's summary as plain lines (each cut short, at most
/// [`REPORT_LINES`]), its references, and the keys (`decide`: the card the person may accept or return).
pub fn review_lines(
    title: &str,
    report: &agora_protocol::v1::TaskReviewReport,
    decide: Option<&Card>,
    waits: bool,
    t: Text<'_>,
) -> Vec<String> {
    review_lines_noted(title, report, decide, waits, false, t)
}

/// [`review_lines`] whose key line also names `X`, return with words (ADR-0125 Amendment E, t-17665), when `note`: the board's keeper
/// takes them ([`takes_return_note`]) and the owner may decide.
pub fn review_lines_noted(
    title: &str,
    report: &agora_protocol::v1::TaskReviewReport,
    decide: Option<&Card>,
    waits: bool,
    note: bool,
    t: Text<'_>,
) -> Vec<String> {
    let mut out = vec![t(
        key!("tui-report-title"),
        &[("task", Arg::Str(one_line(title, TITLE_MAX)))],
    )];
    out.push(String::new());
    let summary = plain(&report.summary);
    let lines: Vec<&str> = summary.lines().collect();
    for l in lines.iter().take(REPORT_LINES) {
        out.push(one_line(l, TITLE_MAX));
    }
    if lines.len() > REPORT_LINES {
        out.push(t(
            key!("tui-board-more"),
            &[(
                "count",
                Arg::Num(i64::try_from(lines.len() - REPORT_LINES).unwrap_or(0)),
            )],
        ));
    }
    if summary.trim().is_empty() {
        out.push(t(key!("tui-report-no-summary"), &[]));
    }
    if !report.refs.is_empty() {
        out.push(String::new());
        out.push(t(key!("tui-report-refs"), &[]));
        for r in report.refs.iter().take(REPORT_REFS) {
            out.push(format!("  {}", one_line(r, TITLE_MAX)));
        }
        if report.refs.len() > REPORT_REFS {
            out.push(format!(
                "  {}",
                t(
                    key!("tui-board-more"),
                    &[(
                        "count",
                        Arg::Num(i64::try_from(report.refs.len() - REPORT_REFS).unwrap_or(0))
                    )]
                )
            ));
        }
    }
    out.push(String::new());
    // ADR-0195: the task builds on one not accepted yet, so `a` is refused until that one is (the refusal names it).
    if decide.is_some() && waits {
        out.push(t(key!("tui-report-waits"), &[]));
    }
    let flow = decide.and_then(stoppable_run).is_some();
    let note = note && decide.is_some();
    out.push(t(
        match (flow, note) {
            (true, true) => key!("tui-report-keys-flow-note"),
            (true, false) => key!("tui-report-keys-flow"),
            (false, true) => key!("tui-report-keys-note"),
            (false, false) if decide.is_some() => key!("tui-report-keys"),
            (false, false) => key!("tui-report-keys-read"),
        },
        &[],
    ));
    out
}

/// What a review request came to, in words: the owner's own refusal, a stale review, or the code's sentence.
pub fn review_refusal_text(e: &ErrorInfo, t: Text<'_>) -> String {
    match e.code.as_str() {
        "auth.forbidden" => t(key!("tui-report-forbidden"), &[]),
        _ => code_text(e, t),
    }
}

/// Why the owner's Stop of `flow` (`whole`), or of one task's run in it, was refused: a Stop's own sentences, else the code's.
pub fn stop_refusal_text(e: &ErrorInfo, flow: &FlowStopTarget, whole: bool, t: Text<'_>) -> String {
    let key = match e.code.as_str() {
        "auth.forbidden" => key!("tui-flow-stop-forbidden"),
        "flow.not_enabled" if flow.spent => key!("tui-flow-stop-refused"),
        "flow.not_enabled" if whole => key!("tui-flow-ended"),
        "flow.not_enabled" => key!("tui-flow-task-ended"),
        _ if crate::not_relayed(e) => key!("tui-not-relayed"),
        code if crate::outcome_uncertain(code) && whole => key!("tui-flow-stop-uncertain"),
        code if crate::outcome_uncertain(code) => key!("tui-run-stop-uncertain"),
        _ => return code_text(e, t),
    };
    t(key, &[])
}

/// What a given task came to: sent, or sent and waiting (for the agent's turn to end, or for unsent words to leave its box).
pub fn result_text(r: Option<&TaskDispatchResult>, agent: &str, t: Text<'_>) -> String {
    let agent = [("agent", Arg::Str(one_line(agent, FULL)))];
    if r.is_some_and(|r| r.queued) {
        t(key!("tui-give-queued"), &agent)
    } else {
        t(key!("tui-give-sent"), &agent)
    }
}

/// Why `agent_id` cannot be given a task of `project_id` now (checked again when sending): its machine is not connected, or was heard
/// not to take tasks, or the agent stopped, was closed or interrupted, or left the project (or is gone).
pub fn cannot_take_text(s: &Snapshot, agent_id: &str, lacking: &Lacking, t: Text<'_>) -> String {
    if let Some(a) = s
        .agents
        .iter()
        .find(|a| a.agent_id == agent_id && a.running && !a.interrupted)
    {
        let Some(machine) = s.nodes.iter().find(|n| n.node_id == a.node_id && n.online) else {
            return t(key!("tui-give-refused-offline"), &[]);
        };
        if lacking.machine_lacks_give(machine) {
            return t(key!("tui-give-machine-unsupported"), &[]);
        }
    }
    t(key!("tui-give-target-gone"), &[])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{
        AgentWorkspaceBound, NodeCapabilities, ParamValue, SessionOption, TaskSnapshot,
        WorkspaceRegistered,
    };
    use std::fmt::Write as _;

    /// t-6684 step 2: the owner's stop keys name what they stop: the flow in force while it runs or waits on its budget, and a run
    /// that has not ended; `FlowStop` carries that flow's hash, with the task for one run.
    #[test]
    fn the_stop_keys_name_the_flow_in_force_and_a_run_that_has_not_ended() {
        use agora_protocol::v1::{
            FlowChanged, FlowInForce, FlowState, TaskFlowRun, TaskFlowRunState,
        };
        let sha = vec![7u8; 32];
        let snapshot = |node: &str, state: FlowState| Snapshot {
            flows: vec![FlowInForce {
                local_board_node_id: node.into(),
                change: Some(FlowChanged {
                    project_id: "p".into(),
                    name: "review\nloop".into(),
                    flow_sha256: sha.clone(),
                    state: state.into(),
                    ..Default::default()
                }),
                r#use: None,
            }],
            ..Default::default()
        };
        let target = |s: &Snapshot, writer: Option<&str>| {
            flow_stop_targets(s, "p", writer).into_iter().next()
        };
        let on = target(&snapshot("", FlowState::Enabled), None).unwrap();
        assert_eq!(
            (on.sha256.as_slice(), on.name.as_str()),
            (&sha[..], "review loop")
        );
        assert!(target(&snapshot("", FlowState::BudgetSpent), None).is_some());
        for gone in [FlowState::Stopped, FlowState::Expired, FlowState::Replaced] {
            assert_eq!(target(&snapshot("", gone), None), None, "{gone:?}");
        }
        // A machine's own board and the shared board are two boards.
        assert_eq!(target(&snapshot("m1", FlowState::Enabled), None), None);
        assert!(target(&snapshot("m1", FlowState::Enabled), Some("m1")).is_some());
        // t-15889: why it was refused, in a Stop's own words; one paused at its budget is known, for an older Agora refuses that.
        assert!(!on.spent);
        let spent = target(&snapshot("", FlowState::BudgetSpent), None).unwrap();
        assert!(spent.spent);
        let info = |code: &str| ErrorInfo {
            code: code.into(),
            ..Default::default()
        };
        let said = |code: &str, flow: &FlowStopTarget, whole| {
            stop_refusal_text(&info(code), flow, whole, &|k: &str, _: &[(&str, Arg)]| {
                k.to_string()
            })
        };
        for (code, flow, whole, want) in [
            ("auth.forbidden", &on, true, "tui-flow-stop-forbidden"),
            ("auth.forbidden", &on, false, "tui-flow-stop-forbidden"),
            ("flow.not_enabled", &on, false, "tui-flow-task-ended"),
            ("flow.not_enabled", &on, true, "tui-flow-ended"),
            ("flow.not_enabled", &spent, false, "tui-flow-stop-refused"),
            ("flow.not_enabled", &spent, true, "tui-flow-stop-refused"),
            // Without the hub's explicit relayed=false the stop may already have reached the machine.
            ("node.offline", &on, true, "tui-flow-stop-uncertain"),
            ("node.offline", &on, false, "tui-run-stop-uncertain"),
        ] {
            assert_eq!(said(code, flow, whole), want, "{code} {whole}");
        }
        match flow_stop("p", &sha, "") {
            Command::FlowStop(f) => assert_eq!(
                (
                    f.project_id.as_str(),
                    f.flow_sha256.as_slice(),
                    f.task_id.as_str()
                ),
                ("p", &sha[..], "")
            ),
            other => panic!("{other:?}"),
        }
        match flow_stop("p", &sha, "t1") {
            Command::FlowStop(f) => assert_eq!(f.task_id, "t1"),
            other => panic!("{other:?}"),
        }
        // t-15907: stopped/expired lines omit hourly checks; unset budget (0) uses engine defaults (10 / 20).
        let catalog = agora_i18n::Catalog::english();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let with_budget = |state: FlowState, tasks: u32, checks_per_hour: u32| Snapshot {
            flows: vec![FlowInForce {
                local_board_node_id: String::new(),
                change: Some(FlowChanged {
                    project_id: "p".into(),
                    name: "f".into(),
                    flow_sha256: sha.clone(),
                    state: state.into(),
                    statement: Some(agora_protocol::v1::FlowStatement {
                        budget: Some(agora_protocol::v1::FlowBudget {
                            tasks,
                            checks_per_hour,
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                r#use: Some(agora_protocol::v1::FlowUse {
                    tasks_taken: 1,
                    checks_this_hour: 2,
                }),
            }],
            ..Default::default()
        };
        let running = flow_line(&with_budget(FlowState::Enabled, 0, 0), "p", None, &text).unwrap();
        assert!(running.contains("1 of 10 tasks"), "{running}");
        assert!(running.contains("2 of 20 checks"), "{running}");
        let stopped = flow_line(&with_budget(FlowState::Stopped, 0, 0), "p", None, &text).unwrap();
        assert!(stopped.contains("1 of 10 tasks"), "{stopped}");
        assert!(!stopped.contains("checks"), "{stopped}");
        // t-15907: two active flows are both listed and both stoppable by their own hashes, each keeping its own `spent`.
        let sha2 = vec![8; 32];
        let two = Snapshot {
            flows: vec![
                FlowInForce {
                    local_board_node_id: String::new(),
                    change: Some(FlowChanged {
                        project_id: "p".into(),
                        name: "alpha".into(),
                        flow_sha256: sha.clone(),
                        state: FlowState::Enabled.into(),
                        ..Default::default()
                    }),
                    r#use: None,
                },
                FlowInForce {
                    local_board_node_id: String::new(),
                    change: Some(FlowChanged {
                        project_id: "p".into(),
                        name: "beta".into(),
                        flow_sha256: sha2.clone(),
                        state: FlowState::BudgetSpent.into(),
                        ..Default::default()
                    }),
                    r#use: None,
                },
            ],
            ..Default::default()
        };
        let targets = flow_stop_targets(&two, "p", None);
        assert_eq!(targets.len(), 2);
        assert_eq!(
            (targets[0].sha256.as_slice(), targets[0].spent),
            (sha.as_slice(), false)
        );
        assert_eq!(
            (targets[1].sha256.as_slice(), targets[1].spent),
            (sha2.as_slice(), true)
        );
        // Selecting the second row stops with the second flow's hash and reports a refused stop using its `spent`.
        match flow_stop("p", &targets[1].sha256, "") {
            Command::FlowStop(f) => assert_eq!(f.flow_sha256, sha2),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            said("flow.not_enabled", &targets[1], true),
            "tui-flow-stop-refused"
        );
        // The picker draws both flow names whole and marks the selected row.
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 12)).unwrap();
        for (locale, action) in [
            ("en", "Enter choose this flow"),
            ("tr", "Enter bu akışı seç"),
        ] {
            let catalog = agora_i18n::Catalog::for_locale(locale);
            let say = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            terminal
                .draw(|f| draw_flow_picker(f, &targets, 1, "", &say))
                .unwrap();
            let screen: String = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|c| c.symbol())
                .collect();
            assert!(screen.contains("alpha"), "{screen}");
            assert!(screen.contains("▸ beta"), "{screen}");
            assert!(screen.contains(action), "{screen}");
        }
        // Stopping a card's own run (`x`) reads the card's `flow_run`, even when no board-level flow is in force.
        let stopped_board = Snapshot {
            flows: vec![FlowInForce {
                local_board_node_id: String::new(),
                change: Some(FlowChanged {
                    project_id: "p".into(),
                    name: "alpha".into(),
                    flow_sha256: sha.clone(),
                    state: FlowState::Stopped.into(),
                    ..Default::default()
                }),
                r#use: None,
            }],
            ..Default::default()
        };
        assert!(flow_stop_targets(&stopped_board, "p", None).is_empty());
        let card_in = |state: Option<TaskFlowRunState>| {
            let s = Snapshot {
                tasks: vec![TaskSnapshot {
                    flow_run: state.map(|st| TaskFlowRun {
                        name: "f".into(),
                        flow_sha256: sha.clone(),
                        state: st.into(),
                        ..Default::default()
                    }),
                    ..task("t1", "A task", "", false)
                }],
                ..Default::default()
            };
            board(&s, "p1", &[], &text)
                .columns
                .iter()
                .flat_map(|c| c.cards.clone())
                .next()
                .unwrap()
        };
        let card_still_going = card_in(Some(TaskFlowRunState::Running));
        assert_eq!(
            stoppable_run(&card_still_going).map(|r| r.flow_sha256.as_slice()),
            Some(sha.as_slice())
        );
        let many_line = flow_line(&two, "p", None, &text).unwrap();
        assert!(many_line.contains('2'), "{many_line}");
        assert!(
            many_line.contains("alpha") && many_line.contains("beta"),
            "{many_line}"
        );
        for live in [
            TaskFlowRunState::Running,
            TaskFlowRunState::Waiting,
            TaskFlowRunState::Paused,
        ] {
            assert!(stoppable_run(&card_in(Some(live))).is_some(), "{live:?}");
        }
        assert!(stoppable_run(&card_in(Some(TaskFlowRunState::Ended))).is_none());
        assert!(stoppable_run(&card_in(None)).is_none());
    }

    /// t-6684: the board's header names the flow in force and what is left of its budget, as far as the window was told.
    #[test]
    fn the_boards_flow_line_says_the_flow_its_state_and_what_it_has_used() {
        use agora_protocol::v1::{
            FlowBudget, FlowChanged, FlowInForce, FlowState, FlowStatement, FlowUse,
        };
        let catalog = agora_i18n::Catalog::english();
        let say = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let flow = |node: &str, project: &str, state: FlowState, owner: bool, used: bool| {
            let statement = owner.then(|| FlowStatement {
                budget: Some(FlowBudget {
                    tasks: 10,
                    steps_per_task: 50,
                    checks_per_hour: 20,
                }),
                ..Default::default()
            });
            Snapshot {
                flows: vec![FlowInForce {
                    local_board_node_id: node.into(),
                    change: Some(FlowChanged {
                        project_id: project.into(),
                        name: "lead-dev-review".into(),
                        state: state.into(),
                        statement,
                        ..Default::default()
                    }),
                    r#use: used.then_some(FlowUse {
                        tasks_taken: 3,
                        checks_this_hour: 1,
                    }),
                }],
                ..Default::default()
            }
        };
        let line = |s: &Snapshot, writer: Option<&str>| flow_line(s, "p", writer, &say);
        let running = flow_line_for(&flow("", "p", FlowState::Enabled, true, true));
        assert_eq!(
            running.as_deref(),
            Some("Flow · lead-dev-review · Running · 3 of 10 tasks · 1 of 20 checks this hour")
        );
        assert_eq!(
            line(&flow("", "p", FlowState::Enabled, true, false), None).as_deref(),
            Some("Flow · lead-dev-review · Running · up to 10 tasks · up to 20 checks an hour")
        );
        // A window that was not told the budget names no limit, and none that the writer did not say.
        assert_eq!(
            line(&flow("", "p", FlowState::Enabled, false, true), None).as_deref(),
            Some("Flow · lead-dev-review · Running")
        );
        assert_eq!(
            line(&flow("", "p", FlowState::BudgetSpent, true, true), None).as_deref(),
            Some(
                "Flow · lead-dev-review · Budget spent · 3 of 10 tasks · 1 of 20 checks this hour"
            )
        );
        // Another project's flow, a machine's own board's flow on the shared board, and a replaced flow are not this board's line.
        assert_eq!(
            line(&flow("", "q", FlowState::Enabled, true, true), None),
            None
        );
        assert_eq!(
            line(&flow("m1", "p", FlowState::Enabled, true, true), None),
            None
        );
        assert!(line(&flow("m1", "p", FlowState::Enabled, true, true), Some("m1")).is_some());
        assert_eq!(
            line(&flow("", "p", FlowState::Replaced, true, true), None),
            None
        );
        assert_eq!(line(&Snapshot::default(), None), None);
        // The name is untrusted text: one line, cut short.
        let mut s = flow("", "p", FlowState::Enabled, false, false);
        s.flows[0].change.as_mut().unwrap().name = format!("a\nb{}", "x".repeat(200));
        let named = line(&s, None).unwrap();
        assert!(
            !named.contains('\n') && named.chars().count() < 100,
            "{named}"
        );

        fn flow_line_for(s: &Snapshot) -> Option<String> {
            let catalog = agora_i18n::Catalog::english();
            flow_line(s, "p", None, &|id: &str, args: &[(&str, Arg)]| {
                catalog.render(id, args).unwrap_or_default()
            })
        }
    }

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

    fn agent(id: &str, kind: &str, project: &str) -> AgentSnapshot {
        AgentSnapshot {
            agent_id: id.into(),
            node_id: id.split_once('/').unwrap().0.into(),
            project_id: project.into(),
            kind: kind.into(),
            running: true,
            state: agora_protocol::v1::AgentState::Working as i32,
            ..Default::default()
        }
    }

    fn task(id: &str, title: &str, owner: &str, done: bool) -> TaskSnapshot {
        TaskSnapshot {
            task_id: id.into(),
            project_id: "p1".into(),
            title: title.into(),
            claimed_by_agent_id: owner.into(),
            done,
            review: None,
            parent_task_id: None,
            ..Default::default()
        }
    }

    fn snapshot() -> Snapshot {
        let node = |id: &str, online: bool| NodeSnapshot {
            node_id: id.into(),
            hostname: id.into(),
            online,
            ..Default::default()
        };
        let mut helper = agent("mac/agent-3", "codex", "p1");
        helper.parent_agent_id = "mac/agent-1".into();
        let mut free = agent("mac/agent-1", "claude", "p1");
        free.modes = vec![SessionOption {
            id: "yolo".into(),
            skips_permissions: true,
            ..Default::default()
        }];
        free.current_mode = "yolo".into();
        let mut closed = agent("mac/agent-4", "claude", "p1");
        closed.running = false;
        let mut interrupted = agent("mac/agent-5", "claude", "p1");
        interrupted.interrupted = true;
        Snapshot {
            nodes: vec![node("mac", true), node("win", false), node("old", true)],
            agents: vec![
                helper,
                free,
                agent("mac/agent-2", "shell", "p1"),
                closed,
                interrupted,
                agent("mac/agent-6", "claude", "p2"),
                agent("win/agent-1", "claude", "p1"),
                agent("old/agent-1", "claude", "p1"),
            ],
            tasks: vec![
                task("t1", "Fix the \x1b[2Jlogin\nredirect\u{202e}", "", false),
                task("t2", "Write docs", "mac/agent-1", false),
                task("t3", "Ship", "", true),
                TaskSnapshot {
                    project_id: "p2".into(),
                    ..task("t4", "Other project", "", false)
                },
                task("t5", "", "", false),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn the_board_has_backlog_doing_and_done_with_counts_and_plain_cut_titles() {
        let s = snapshot();
        let b = board(&s, "p1", &[], &text);
        assert_eq!(b.columns[0].total, 2);
        assert_eq!(b.columns[1].total, 1);
        assert_eq!(b.columns[2].total, 1);
        // No escape, no line break, no direction override reaches the terminal.
        assert_eq!(b.columns[0].cards[0].title, "Fix the [2Jlogin redirect");
        assert_eq!(b.columns[1].cards[0].owner_state, "tui-state-working");
        assert!(b.columns[1].cards[0].owner.starts_with("claude · "));
        let lines = board_lines(&b, &text);
        let words: Vec<&str> = lines.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(words[0], "tui-board-col-backlog count=2");
        assert_eq!(words[1], "  Fix the [2Jlogin redirect · t1");
        assert_eq!(words[2], "  tui-board-untitled · t5");
        assert!(words.contains(&"tui-board-col-doing count=1"));
        assert!(words
            .iter()
            .any(|l| l.starts_with("  Write docs · claude · ")
                && l.ends_with(" · tui-state-working · mac · t2")));
        // Another project's task is not on this board.
        assert!(!words.iter().any(|l| l.contains("Other project")));
        assert_eq!(
            b.cards().iter().map(|(c, _)| *c).collect::<Vec<_>>(),
            [
                Column::Backlog,
                Column::Backlog,
                Column::Doing,
                Column::Done
            ]
        );
    }

    /// ADR-0049 Amendment B addendum (t-945): a task the hub says is held by an agent out of this person's sight (`owner_redacted`)
    /// stays held (Doing, not Backlog), says so in words, and is never offered to idle agents; an open task stays in Backlog.
    #[test]
    fn a_task_held_out_of_sight_stays_held_and_says_so() {
        let mut s = snapshot();
        s.tasks = vec![
            TaskSnapshot {
                owner_redacted: true,
                pickup_eligible: true,
                ..task("t1", "Held elsewhere", "", false)
            },
            task("t2", "Open work", "", false),
        ];
        let b = board(&s, "p1", &[], &text);
        let cards = b.cards();
        assert_eq!(
            cards
                .iter()
                .map(|(c, card)| (*c, card.title.as_str()))
                .collect::<Vec<_>>(),
            [
                (Column::Backlog, "Open work"),
                (Column::Doing, "Held elsewhere")
            ]
        );
        let held = cards
            .iter()
            .find(|(_, c)| c.title == "Held elsewhere")
            .unwrap()
            .1;
        assert_eq!(held.owner, "tui-board-owner-elsewhere");
        assert!(held.held_by.is_empty() && held.owner_state.is_empty() && !held.pickup);
        let lines = board_lines(&b, &text);
        assert!(lines
            .iter()
            .any(|(_, l)| l.starts_with("  Held elsewhere · tui-board-owner-elsewhere")));

        // t-16326: grouped by agent it is not among the cards nobody holds.
        let mut options = BoardOptions::default();
        assert!(options.handle(b'G', &b));
        let by_agent = board_with(&s, "p1", &[], &options, &text);
        let lane = |title: &str| {
            by_agent
                .columns
                .iter()
                .find(|c| c.cards.iter().any(|card| card.title == title))
                .map(|c| c.lane.clone())
        };
        assert_eq!(lane("Held elsewhere"), Some(Lane::Unseen));
        assert_eq!(lane("Open work"), Some(Lane::Agent(String::new())));
        let lines = board_lines(&by_agent, &text);
        for heading in ["tui-board-unseen-agent", "tui-board-no-agent"] {
            assert!(lines
                .iter()
                .any(|(kind, l)| *kind == LineKind::Heading && l.contains(heading)));
        }

        // By machine (offered once the board has two), the same: its machine is not known here, which is not "no machine yet".
        s.tasks.push(task("t3", "On mac", "mac/agent-1", false));
        s.tasks.push(task("t4", "On win", "win/agent-1", false));
        let b = board_with(&s, "p1", &[], &options, &text);
        assert!(options.handle(b'G', &b));
        let by_machine = board_with(&s, "p1", &[], &options, &text);
        assert_eq!(by_machine.group, Group::Machine);
        let of = |title: &str| {
            by_machine
                .columns
                .iter()
                .find(|c| c.cards.iter().any(|card| card.title == title))
                .map(|c| c.lane.clone())
        };
        assert_eq!(of("Held elsewhere"), Some(Lane::Unseen));
        assert_ne!(of("Open work"), Some(Lane::Unseen));
        assert!(board_lines(&by_machine, &text)
            .iter()
            .any(|(kind, l)| *kind == LineKind::Heading && l.contains("tui-board-unseen-machine")));
    }

    #[test]
    fn one_flow_review_keeps_both_reports_but_has_one_decision() {
        use agora_protocol::v1::{TaskFields, TaskReview, TaskReviewState};
        for writer in [None, Some("mac")] {
            let mut s = snapshot();
            s.review_enabled_project_ids.push("p1".into());
            let row = |id| TaskSnapshot {
                review: Some(TaskReview {
                    state: TaskReviewState::Pending as i32,
                    report_revision: 3,
                    ..Default::default()
                }),
                local_board_node_id: writer.unwrap_or_default().into(),
                ..task(id, "Work", "mac/agent-1", true)
            };
            s.tasks = vec![
                row("t1"),
                TaskSnapshot {
                    reviews: Some("t1".into()),
                    fields: Some(TaskFields {
                        created_by: "flow".into(),
                        ..Default::default()
                    }),
                    ..row("t2")
                },
            ];
            let show =
                |s: &Snapshot| board_for_writer(s, "p1", writer, &[], &Default::default(), &text);
            let b = show(&s);
            assert_eq!(b.cards().len(), 2);
            let Some((_, card)) = b.cards().into_iter().find(|(_, c)| c.task_id == "t2") else {
                panic!("missing report")
            };
            assert_eq!(card.reviews.as_deref(), Some("t1"));
            assert_eq!(card.review_revision, 3);
            assert!(review_batch::choice_of(card).is_none());
            assert!(board_lines(&b, &text)
                .iter()
                .any(|(_, line)| line.contains("tui-task-review-of")));
            s.tasks.remove(0);
            let b = show(&s);
            assert!(review_batch::choice_of(b.cards()[0].1).is_some());
        }
    }

    #[test]
    fn a_board_with_review_on_has_a_review_column_subtask_progress_and_the_files_its_agents_hold() {
        use agora_protocol::v1::{LeaseSnapshot, TaskReview, TaskReviewState};
        let mut s = snapshot();
        let review = |state: TaskReviewState| {
            Some(TaskReview {
                state: state as i32,
                ..Default::default()
            })
        };
        s.tasks = vec![
            TaskSnapshot {
                review: review(TaskReviewState::Pending),
                ..task("t1", "Report ready", "mac/agent-1", false)
            },
            task("t2", "Parent", "", false),
            TaskSnapshot {
                parent_task_id: Some("t2".into()),
                review: review(TaskReviewState::Accepted),
                ..task("t3", "Child one", "", true)
            },
            TaskSnapshot {
                parent_task_id: Some("t2".into()),
                ..task("t4", "Child two", "", false)
            },
        ];
        s.leases = vec![
            LeaseSnapshot {
                agent_id: "mac/agent-1".into(),
                path: "src/\x1b[2Jmain.rs".into(),
                expires_at_ms: 0,
            },
            LeaseSnapshot {
                agent_id: "nobody/agent-9".into(),
                path: "elsewhere.rs".into(),
                expires_at_ms: 0,
            },
        ];
        // Without Review on, the waiting report stays in Doing with its agent.
        let b = board(&s, "p1", &[], &text);
        assert_eq!(b.columns.len(), 3);
        assert_eq!(b.columns[1].cards[0].task_id, "t1");
        s.review_enabled_project_ids = vec!["p1".into()];
        let b = board(&s, "p1", &[], &text);
        assert_eq!(
            b.columns
                .iter()
                .map(|c| (c.lane.clone(), c.total))
                .collect::<Vec<_>>(),
            [
                (Lane::Column(Column::Backlog), 2),
                (Lane::Column(Column::Doing), 0),
                (Lane::Column(Column::Review), 1),
                (Lane::Column(Column::Done), 1)
            ]
        );
        assert!(b.columns[2].cards[0].owner.starts_with("claude · "));
        let parent = &b.columns[0].cards[0];
        assert_eq!(
            (parent.title.as_str(), parent.subtasks),
            ("Parent", Some((1, 2)))
        );
        assert_eq!(b.columns[0].cards[1].parent, "Parent");
        assert_eq!(b.held.len(), 1, "a holder of no known project is not shown");
        assert_eq!(b.held["mac/agent-1"].paths, ["src/[2Jmain.rs"]);
        let lines: Vec<String> = board_lines(&b, &text).into_iter().map(|(_, l)| l).collect();
        assert!(
            lines.contains(&"tui-board-col-review count=1".to_string()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"  Parent · 1/2 · t2".to_string()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"  Child two  · tui-board-part-of parent=Parent · t4".to_string()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"tui-board-held count=1".to_string()),
            "{lines:?}"
        );
        assert!(!lines.iter().any(|l| l.contains("src/[2Jmain.rs")));
        assert!(lines
            .iter()
            .any(|l| l.contains("tui-board-card-held count=1")));
        assert!(lines_for(&b, Some(2), &text)
            .iter()
            .any(|(_, l)| l == "    src/[2Jmain.rs"));
    }

    /// A project that one machine runs has no board at the hub until a second machine joins or the hub holds a card (the hub
    /// answers `board.unavailable` to a new card there): the terminal client must not offer "N add task" for it, as the window
    /// does not offer Add task (t-9745).
    #[test]
    fn a_new_card_is_offered_only_where_the_hub_keeps_a_board() {
        use agora_protocol::v1::{CheckoutSnapshot, PersonRole};
        let checkout = |id: &str, node: &str| CheckoutSnapshot {
            checkout_id: id.into(),
            node_id: node.into(),
            project_id: "solo".into(),
            ..Default::default()
        };
        let offered = |s: &Snapshot| {
            board_with(s, "solo", &[], &BoardOptions::default(), &text)
                .actions(PersonRole::Owner, true, true)
                .create
        };
        let mut s = Snapshot {
            checkouts: vec![checkout("c1", "mac")],
            ..Default::default()
        };
        assert!(!offered(&s), "one machine, no card at the hub");
        s.checkouts.push(checkout("c2", "win"));
        assert!(offered(&s), "two machines share the board");
        s.checkouts.pop();
        s.tasks = vec![TaskSnapshot {
            project_id: "solo".into(),
            ..task("t9", "Held by the hub", "", false)
        }];
        assert!(offered(&s), "the hub already holds a card of it");
    }

    /// t-10886: every card ends with its number (none for a card the board has not recorded yet), and `/` opens a find line whose words
    /// must each be part of the card's id, title, labels, parent's title, agent or machine: "6641", "T-6641" and "6641 parser" find
    /// t-6641. Its keys are its own until Enter keeps it or Esc clears it.
    #[test]
    fn the_board_shows_each_tasks_number_and_finds_a_task_by_it() {
        let mut s = snapshot();
        let mut docs = task("t-7000", "Fix the docs", "", false);
        docs.fields = Some(agora_protocol::v1::TaskFields {
            labels: vec!["manual".into()],
            ..Default::default()
        });
        s.tasks = vec![
            task("t-6641", "Port the parser", "mac/agent-1", false),
            docs,
            task("local:3:mac:t-1", "Not recorded yet", "", false),
        ];
        let mut options = BoardOptions::default();
        let all = board_with(&s, "p1", &[], &options, &text);
        assert_eq!(all.cards().len(), 3);
        let lines = board_lines(&all, &text);
        let line = |title: &str| {
            lines
                .iter()
                .find(|(_, l)| l.contains(title))
                .map(|(_, l)| l.clone())
                .unwrap()
        };
        assert!(line("Port the parser").ends_with(" · t-6641"), "{lines:?}");
        assert!(line("Fix the docs").ends_with(" · t-7000"), "{lines:?}");
        assert!(!line("Not recorded yet").contains("local:"), "{lines:?}");
        let found = |options: &BoardOptions| {
            let mut ids = board_with(&s, "p1", &[], options, &text)
                .cards()
                .iter()
                .map(|(_, c)| c.task_id.clone())
                .collect::<Vec<_>>();
            ids.sort();
            ids
        };
        assert!(options.handle(b'/', &all));
        assert!(options.finding());
        for k in b"T-6641" {
            assert!(options.handle(*k, &all), "typed keys are the find line's");
        }
        assert_eq!(found(&options), ["t-6641"]);
        assert!(options.handle(b'\r', &all));
        assert!(!options.finding());
        assert!(
            !options.handle(b'j', &all),
            "after Enter keys are the board's again"
        );
        assert_eq!(found(&options), ["t-6641"], "Enter keeps the filter");
        for (typed, want) in [
            ("6641", vec!["t-6641"]),
            ("6641 parser", vec!["t-6641"]),
            ("MANUAL", vec!["t-7000"]),
            ("t-", vec!["t-6641", "t-7000"]),
        ] {
            options.find = typed.as_bytes().to_vec();
            assert_eq!(found(&options), want, "{typed}");
        }
        options.find = b"6641 manual".to_vec();
        let none = board_with(&s, "p1", &[], &options, &text);
        assert!(none.cards().is_empty());
        assert_eq!(board_lines(&none, &text)[0].1, "tui-board-no-matches");
        // ⌫ takes back a whole character; Esc clears the line and gives the keys back.
        assert!(options.handle(b'/', &none));
        for k in "ç".as_bytes() {
            assert!(options.handle(*k, &none));
        }
        assert!(options.handle(0x7f, &none));
        assert_eq!(options.find_text(), "6641 manual");
        assert!(options.handle(0x1b, &none));
        assert!(!options.finding() && options.find.is_empty());
        assert_eq!(found(&options).len(), 3);
        assert_eq!(shown_id("t-1"), Some("t-1"));
        assert_eq!(shown_id("local:3:mac:t-1"), None);
        assert_eq!(shown_id(""), None);
        // The details say the number first, under the title; a card not recorded yet says none.
        let detail = |id: &str| {
            let card = all
                .cards()
                .into_iter()
                .find(|(_, c)| c.task_id == id)
                .unwrap()
                .1;
            tasks::detail_lines(
                Some(card),
                &agora_protocol::v1::TaskReadResult::default(),
                None,
                0,
                &|_| String::new(),
                &text,
            )
        };
        assert_eq!(detail("t-6641")[0], "t-6641");
        assert!(detail("local:3:mac:t-1")
            .iter()
            .all(|l| !l.contains("local:")));
    }

    #[test]
    fn filters_apply_before_the_page_limit_and_grouping_keeps_task_status() {
        let mut s = snapshot();
        s.tasks = (0..COLUMN_PAGE + 1)
            .map(|i| task(&format!("t{i}"), "Mac task", "mac/agent-1", false))
            .collect();
        s.tasks
            .push(task("last", "Windows task", "win/agent-1", false));
        let mut options = BoardOptions::default();
        let initial = board_with(&s, "p1", &[], &options, &text);
        assert!(initial.multi_machine);
        assert_eq!(initial.cards().len(), COLUMN_PAGE);
        assert!(options.handle(b'G', &initial));
        let by_agent = board_with(&s, "p1", &[], &options, &text);
        assert_eq!(by_agent.group, Group::Agent);
        assert_eq!(by_agent.columns.len(), 2);
        let last = by_agent.select(Some("last"), 0);
        assert_eq!(by_agent.cards()[last].0, Column::Doing);
        assert!(options.handle(b'G', &by_agent));
        let by_machine = board_with(&s, "p1", &[], &options, &text);
        assert_eq!(by_machine.group, Group::Machine);
        assert!(options.handle(b'M', &by_machine));
        let filtered = board_with(&s, "p1", &[], &options, &text);
        assert!(options.handle(b'M', &filtered));
        let filtered = board_with(&s, "p1", &[], &options, &text);
        let [(column, card)] = filtered.cards()[..] else {
            panic!("only the Windows task should match");
        };
        assert_eq!((column, card.task_id.as_str()), (Column::Doing, "last"));
        let wrong_agent = filtered
            .agents
            .iter()
            .find(|(id, _)| id == "mac/agent-1")
            .unwrap();
        assert!(options.handle(b'a', &filtered));
        assert_eq!(options.agent.as_deref(), Some(wrong_agent.0.as_str()));
        let no_match = board_with(&s, "p1", &[], &options, &text);
        assert_eq!(board_lines(&no_match, &text)[0].1, "tui-board-no-matches");
        assert!(options.handle(b'a', &no_match));
        assert!(options.handle(b'a', &no_match));
        assert!(options.agent.is_none());
        s.tasks.pop();
        let only_mac = board_with(&s, "p1", &[], &options, &text);
        assert_eq!(
            only_mac.group,
            Group::Column,
            "other fleet machines do not count"
        );
        assert!(!only_mac.multi_machine);
        assert!(options.handle(b'G', &only_mac));
        let only_mac = board_with(&s, "p1", &[], &options, &text);
        assert_eq!(only_mac.group, Group::Agent);
        assert!(options.handle(b'G', &only_mac));
        assert_eq!(options.group, Group::Column);
    }

    #[test]
    fn compact_board_uses_assignment_metadata_and_expands_only_the_selected_cards_held_files() {
        use agora_protocol::v1::{
            LeaseSnapshot, TaskAnchor, TaskOwnerContext, TaskReview, TaskReviewState,
        };
        use ratatui::{backend::TestBackend, Terminal};
        let catalog = agora_i18n::Catalog::english();
        let text = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
        let mut s = snapshot();
        s.nodes[0].hostname = "Laptop".into();
        s.nodes[1].hostname = "Build machine".into();
        s.workspaces = vec![
            WorkspaceRegistered {
                workspace_id: "mac/live".into(),
                node_id: "mac".into(),
                project_id: "p1".into(),
                path: "/work/shop".into(),
                git_root: "/work/shop".into(),
                branch: "main".into(),
                ..Default::default()
            },
            WorkspaceRegistered {
                workspace_id: "win/saved".into(),
                node_id: "win".into(),
                project_id: "p1".into(),
                path: r"C:\work\shop\parser".into(),
                git_root: r"C:\work\shop".into(),
                branch: "moved".into(),
                ..Default::default()
            },
        ];
        s.agent_workspaces.push(AgentWorkspaceBound {
            agent_id: "mac/agent-1".into(),
            workspace_id: "mac/live".into(),
        });
        let saved_place = anchor_places(&s, "p1")
            .into_iter()
            .find(|(_, (node, _, _))| *node == "win")
            .unwrap()
            .0;
        s.review_enabled_project_ids.push("p1".into());
        s.tasks = vec![
            task("notes", "Write the release notes", "", false),
            TaskSnapshot {
                anchor: Some(TaskAnchor {
                    agent_id: "win/agent-1".into(),
                    captured_at_ms: 0,
                    context: Some(TaskOwnerContext {
                        workspace_id: saved_place,
                        branch: "feat/pars\x1ber\u{202e}".into(),
                        ..Default::default()
                    }),
                }),
                ..task("parser", "Port the parser", "mac/agent-1", false)
            },
            TaskSnapshot {
                parent_task_id: Some("parser".into()),
                review: Some(TaskReview {
                    state: TaskReviewState::Accepted as i32,
                    ..Default::default()
                }),
                ..task("tests", "Add parser tests", "mac/agent-1", true)
            },
            TaskSnapshot {
                parent_task_id: Some("parser".into()),
                ..task("docs", "Document the parser", "", false)
            },
        ];
        s.leases = ["src/parser.rs", "src/lexer.rs"]
            .map(|path| LeaseSnapshot {
                agent_id: "mac/agent-1".into(),
                path: path.into(),
                ..Default::default()
            })
            .into();
        let b = board(&s, "p1", &[], &text);
        let selected = b.select(Some("parser"), 0);
        let board_cards = b.cards();
        let parser = board_cards[selected].1;
        assert_eq!(
            (&*parser.machine, &*parser.branch, &*parser.folder),
            ("Build machine", "feat/parser", "parser")
        );
        let done = board_cards.last().unwrap().1;
        assert_eq!(
            (
                &*done.machine,
                &*done.branch,
                &*done.folder,
                &*done.owner_state
            ),
            ("Laptop", "main", "shop", "")
        );
        assert!(board_lines(&b, &text)
            .iter()
            .all(|(_, line)| !line.contains("src/parser.rs")));
        let mut term = Terminal::new(TestBackend::new(115, 18)).unwrap();
        term.draw(|f| draw_board(f, &b, selected, "", "", &text, false))
            .unwrap();
        let buf = term.backend().buffer();
        let rows: Vec<String> = (0..18)
            .map(|y| (0..115).map(|x| buf[(x, y)].symbol()).collect())
            .collect();
        let row = rows
            .iter()
            .position(|row| row.trim_start().starts_with("Port the parser"))
            .unwrap();
        assert!(rows[row].contains("Build machine · feat/parser · parser · 1/2 · 2 files held"));
        assert_eq!(rows[row + 1].trim(), "src/parser.rs");
        assert_eq!(rows[row + 2].trim(), "src/lexer.rs");
        assert!(rows
            .iter()
            .any(|row| row.contains("No tasks awaiting review.")));
        assert!(rows[1].contains("G group: Stage"));
    }

    /// ADR-0125 Amendment E (t-17665): a Return asks why on the hub's board once the hub agreed on `board.review_note.v1`, and on a
    /// machine's own board once that machine publishes it; a machine whose words are unknown or lack it takes none. The words are judged
    /// as the board would.
    #[test]
    fn a_return_asks_why_only_where_the_board_keeps_the_words() {
        let mut s = Snapshot::default();
        assert!(takes_return_note(&s, "", true));
        assert!(!takes_return_note(&s, "", false));
        assert!(!takes_return_note(&s, "mac", true), "its words are unknown");
        let node = |id: &str, words: &[&str]| NodeSnapshot {
            node_id: id.into(),
            capabilities: Some(agora_protocol::v1::NodeCapabilities {
                names: words.iter().map(|w| w.to_string()).collect(),
            }),
            ..Default::default()
        };
        s.nodes = vec![
            node("mac", &[agora_protocol::handshake::BOARD_REVIEW_NOTE_V1]),
            node("old", &[agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1]),
        ];
        assert!(takes_return_note(&s, "mac", false));
        assert!(!takes_return_note(&s, "old", true));
        assert_eq!(return_note_problem(""), None);
        assert_eq!(return_note_problem("Add the test.\nAnd the doc."), None);
        assert_eq!(
            return_note_problem(
                &"x".repeat(agora_protocol::local_review::RETURN_NOTE_MAX_BYTES + 1)
            ),
            Some("tui-report-return-note-long")
        );
        assert_eq!(
            return_note_problem("a\tb"),
            Some("tui-report-return-note-control")
        );
    }

    #[test]
    fn a_report_is_read_and_decided_by_its_revision_and_shown_as_plain_bounded_lines() {
        use agora_protocol::v1::{
            TaskReview, TaskReviewDecision, TaskReviewReport, TaskReviewState,
        };
        let mut s = snapshot();
        s.review_enabled_project_ids = vec!["p1".into()];
        s.tasks = vec![TaskSnapshot {
            review: Some(TaskReview {
                state: TaskReviewState::Pending as i32,
                report_revision: 7,
                ..Default::default()
            }),
            ..task("t1", "Report ready", "mac/agent-1", false)
        }];
        let b = board(&s, "p1", &[], &text);
        let card = &b.columns[2].cards[0];
        assert_eq!(card.review_revision, 7);
        match review_read("p1", card) {
            Command::TaskReviewRead(r) => {
                assert_eq!((r.task_id.as_str(), r.report_revision), ("t1", 7))
            }
            other => panic!("{other:?}"),
        }
        for (accept, want) in [
            (true, TaskReviewDecision::Accept),
            (false, TaskReviewDecision::Return),
        ] {
            match review_decide("p1", card, accept, "Add the test.") {
                Command::TaskReviewDecide(d) => {
                    assert_eq!(
                        (d.project_id.as_str(), d.report_revision, d.decision),
                        ("p1", 7, want as i32)
                    );
                    // ADR-0125 Amendment E (t-17665): the words go with a Return only.
                    let words = if accept { "" } else { "Add the test." };
                    assert_eq!(d.return_note, words);
                }
                other => panic!("{other:?}"),
            }
        }
        let report = TaskReviewReport {
            summary: format!(
                "Done.\x1b]0;owned\x07\n{}",
                "line\n".repeat(REPORT_LINES + 5)
            ),
            refs: (0..REPORT_REFS + 2)
                .map(|i| format!("src/f{i}.rs"))
                .collect(),
        };
        let lines = review_lines(&card.title, &report, Some(card), false, &text);
        assert_eq!(lines[0], "tui-report-title task=Report ready");
        assert_eq!(lines[2], "Done.]0;owned", "no escape reaches the terminal");
        assert!(
            lines.contains(&"tui-board-more count=6".to_string()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"  tui-board-more count=2".to_string()),
            "{lines:?}"
        );
        assert_eq!(lines.last().map(String::as_str), Some("tui-report-keys"));
        assert!(!lines.contains(&"tui-report-waits".to_string()));
        // ADR-0195: a task that builds on one not accepted yet says so above the keys; one only read says nothing of it.
        let mut assigned = card.clone();
        assigned.flow_run = Some(agora_protocol::v1::TaskFlowRun {
            state: agora_protocol::v1::TaskFlowRunState::Waiting.into(),
            ..Default::default()
        });
        let active = review_lines(&assigned.title, &report, Some(&assigned), false, &text);
        assert_eq!(
            active.last().map(String::as_str),
            Some("tui-report-keys-flow")
        );
        let waiting = review_lines(&card.title, &report, Some(card), true, &text);
        assert_eq!(
            waiting[waiting.len() - 2..],
            [
                "tui-report-waits".to_string(),
                "tui-report-keys".to_string()
            ]
        );
        assert!(!review_lines(&card.title, &report, None, true, &text)
            .contains(&"tui-report-waits".to_string()));
        let read_only = review_lines(
            &card.title,
            &TaskReviewReport::default(),
            None,
            false,
            &text,
        );
        assert!(read_only.contains(&"tui-report-no-summary".to_string()));
        assert_eq!(
            read_only.last().map(String::as_str),
            Some("tui-report-keys-read")
        );
        // ADR-0125 Amendment E (t-17665): `X`, return with words, is named only where the board keeps them and the owner decides.
        let last = |decide, note| {
            review_lines_noted(&card.title, &report, decide, false, note, &text)
                .last()
                .cloned()
        };
        assert_eq!(
            last(Some(card), true).as_deref(),
            Some("tui-report-keys-note")
        );
        assert_eq!(last(Some(card), false).as_deref(), Some("tui-report-keys"));
        assert_eq!(
            last(Some(&assigned), true).as_deref(),
            Some("tui-report-keys-flow-note")
        );
        assert_eq!(last(None, true).as_deref(), Some("tui-report-keys-read"));
        // A card that waits for no review names no revision.
        let mut s2 = s.clone();
        s2.tasks[0].review = None;
        assert_eq!(
            board(&s2, "p1", &[], &text).columns[1].cards[0].review_revision,
            0
        );
        let forbidden = ErrorInfo {
            code: "auth.forbidden".into(),
            ..Default::default()
        };
        assert_eq!(
            review_refusal_text(&forbidden, &text),
            "tui-report-forbidden"
        );
    }

    #[test]
    fn a_card_shows_its_handoffs_still_going_on_or_else_the_latest_finished_one() {
        use agora_protocol::v1::{TaskHandoffDeliveryChanged, TaskHandoffDeliveryState as St};
        let d = |id: &str, task: &str, state: St, code: &str, acknowledged: bool| {
            TaskHandoffDeliveryChanged {
                delivery_id: id.into(),
                project_id: "p1".into(),
                task_id: task.into(),
                receiver_agent_id: "mac/agent-1".into(),
                state: state as i32,
                error_code: code.into(),
                acknowledged,
                ..Default::default()
            }
        };
        let mut s = snapshot();
        s.task_handoff_deliveries = vec![
            d(
                "d1",
                "t2",
                St::Failed,
                "mesh.recipient_unknown\x1b[2J",
                false,
            ),
            d("d2", "t2", St::Delivered, "", false),
            d("d3", "t2", St::Unresolved, "", false),
            d("d4", "t2", St::Pending, "", false),
            d("d5", "t3", St::Failed, "node.offline", false),
            d("d6", "t3", St::Unresolved, "", true),
        ];
        let b = board(&s, "p1", &[], &text);
        let doing = &b.columns[1].cards[0];
        assert_eq!(
            doing
                .handoffs
                .iter()
                .map(|h| h.delivery_id.as_str())
                .collect::<Vec<_>>(),
            ["d4", "d3"],
            "newest first, only those still going on"
        );
        assert_eq!(doing.handoff_history, 2);
        assert!(doing.handoffs[1].acknowledgeable() && !doing.handoffs[0].acknowledgeable());
        let done = &b.columns[2].cards[0];
        assert_eq!(
            done.handoffs.len(),
            1,
            "nothing going on: the latest finished one"
        );
        assert_eq!(done.handoffs[0].delivery_id, "d6");
        assert_eq!(done.handoff_history, 1);
        let lines: Vec<String> = board_lines(&b, &text).into_iter().map(|(_, l)| l).collect();
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("    tui-board-handoff-pending name=claude · ")),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("    tui-board-handoff-unresolved")
                    && l.ends_with(" · tui-board-handoff-acknowledge")),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"    tui-board-handoff-history count=2".to_string()),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("    tui-board-handoff-acknowledged")),
            "{lines:?}"
        );
        match acknowledge_handoff("d3") {
            Command::AcknowledgeTaskHandoff(a) => assert_eq!(a.delivery_id, "d3"),
            other => panic!("{other:?}"),
        }
        // A failed delivery shows its code as plain text.
        s.task_handoff_deliveries.truncate(1);
        let b = board(&s, "p1", &[], &text);
        let lines: Vec<String> = board_lines(&b, &text).into_iter().map(|(_, l)| l).collect();
        assert!(
            lines
                .iter()
                .any(|l| l.ends_with("(mesh.recipient_unknown[2J)")),
            "{lines:?}"
        );
    }

    #[test]
    fn task_fields_order_the_backlog_before_the_cap_and_explain_the_card() {
        use agora_protocol::v1::{TaskFields, TaskPriority};
        let mut s = snapshot();
        s.tasks = (10..10 + COLUMN_PAGE)
            .map(|id| task(&format!("t-{id}"), "Later", "", false))
            .collect();
        s.tasks.extend([
            TaskSnapshot {
                fields: Some(TaskFields {
                    rank: 10,
                    labels: vec!["QA\u{202e}".into()],
                    ..Default::default()
                }),
                ..task("t-1", "Placed", "", false)
            },
            TaskSnapshot {
                fields: Some(TaskFields {
                    priority: TaskPriority::Urgent.into(),
                    created_by: "Ada".into(),
                    release_reason: "Waiting for review".into(),
                    waits_on_archived: true,
                    ..Default::default()
                }),
                ..task("t-2", "Urgent", "", false)
            },
            TaskSnapshot {
                fields: Some(TaskFields {
                    archived: true,
                    ..Default::default()
                }),
                ..task("t-3", "Archived", "", false)
            },
        ]);
        let model = board(&s, "p1", &[], &text);
        assert!(model.partial);
        assert_eq!(model.columns[0].total, COLUMN_PAGE + 2);
        let cards = model.cards();
        assert_eq!(cards[0].1.task_id, "t-1");
        assert_eq!(cards[1].1.task_id, "t-2");
        assert_eq!(cards[2].1.task_id, "t-10");
        let body = lines_for(&model, Some(1), &text);
        assert!(body
            .iter()
            .any(|(_, line)| !line.contains("QA\u{202e}") && line.contains("QA")));
        assert!(body
            .iter()
            .any(|(_, line)| line.contains("tui-task-priority-urgent")));
        assert!(body
            .iter()
            .any(|(_, line)| line.contains("tui-task-archived-dependency")));
        assert!(body
            .iter()
            .any(|(_, line)| line.contains("tui-task-release-reason reason=Waiting for review")));
        let catalog = agora_i18n::Catalog::english();
        let loc = |key: &str, args: &[(&str, Arg)]| catalog.render(key, args).unwrap();
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(72, 12)).unwrap();
        terminal
            .draw(|frame| draw_board(frame, &model, 1, "", "", &loc, false))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let controls: String = (0..72).map(|x| buffer[(x, 1)].symbol()).collect();
        assert!(controls.contains("Only part of the task board is shown."));
    }

    #[test]
    fn an_open_task_offered_to_idle_agents_says_so_and_a_taken_one_does_not() {
        let mut s = snapshot();
        s.tasks = vec![
            TaskSnapshot {
                pickup_eligible: true,
                ..task("t1", "Offered", "", false)
            },
            TaskSnapshot {
                pickup_eligible: true,
                ..task("t2", "Taken", "mac/agent-1", false)
            },
        ];
        let b = board(&s, "p1", &[], &text);
        assert!(b.columns[0].cards[0].pickup);
        assert!(
            !b.columns[1].cards[0].pickup,
            "a claimed task is no longer an offer"
        );
        let lines: Vec<String> = board_lines(&b, &text).into_iter().map(|(_, l)| l).collect();
        assert!(
            lines.contains(&"  Offered  · tui-board-offered · t1".to_string()),
            "{lines:?}"
        );
    }

    #[test]
    fn a_long_title_is_cut_and_a_full_column_counts_the_rest() {
        let mut s = snapshot();
        s.tasks = (0..COLUMN_PAGE + 3)
            .map(|i| task(&format!("t{i}"), &"x".repeat(500), "", false))
            .collect();
        let b = board(&s, "p1", &[], &text);
        assert_eq!(b.columns[0].total, COLUMN_PAGE + 3);
        assert_eq!(b.columns[0].cards.len(), COLUMN_PAGE);
        assert_eq!(b.columns[0].cards[0].title.chars().count(), TITLE_MAX);
        assert!(b.columns[0].cards[0].title.ends_with('…'));
        let lines = board_lines(&b, &text);
        assert!(lines.iter().any(|(_, l)| l == "  tui-board-more count=3"));
        assert!(lines
            .iter()
            .any(|(_, l)| l == "  tui-board-col-doing-empty"));
    }

    #[test]
    fn an_empty_board_says_so() {
        let mut s = snapshot();
        s.tasks.clear();
        let b = board(&s, "p1", &[], &text);
        assert!(b.is_empty());
        assert_eq!(board_lines(&b, &text)[0].1, "tui-board-empty");
    }

    #[test]
    fn a_task_given_here_shows_under_doing_until_the_hub_says_where_it_is() {
        let s = snapshot();
        let given = [("t1".to_string(), "mac/agent-3".to_string())];
        let b = board(&s, "p1", &given, &text);
        assert_eq!(b.columns[0].total, 1);
        assert_eq!(b.columns[1].total, 2);
        // The hub's word wins: a task it shows done stays done.
        let given = [("t3".to_string(), "mac/agent-3".to_string())];
        assert_eq!(board(&s, "p1", &given, &text).columns[2].total, 1);
    }

    #[test]
    fn t19128_the_board_keeps_whole_shortcuts_and_wraps_the_picker_hint() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let banner = "B".repeat(57);
        term.draw(|f| {
            parts(
                f,
                &[],
                vec![],
                footer(&banner, "", "d details · ↑↓ choose·q back".into()),
            )
        })
        .unwrap();
        let row = |term: &Terminal<TestBackend>, y: u16| {
            (0..80)
                .map(|x| term.backend().buffer()[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert_eq!(
            row(&term, 23).trim_end(),
            format!("{banner}  d details · ↑↓ choose")
        );
        let hint = format!("{} lastword", "a".repeat(77));
        term.draw(|f| {
            draw_picker(
                f,
                "task",
                "project",
                &[("a".into(), "Agent A".into())],
                0,
                "",
                "",
                &|id, _| {
                    if id == "tui-give-pick-hint" {
                        hint.clone()
                    } else {
                        id.into()
                    }
                },
            )
        })
        .unwrap();
        assert_eq!(row(&term, 4).trim(), "lastword");
        assert!(row(&term, 6).contains("Agent A"));
    }

    #[test]
    fn t19128_the_flow_is_shown_once_on_the_board_and_in_its_tile() {
        let mut b = board(&snapshot(), "p1", &[], &text);
        b.flow = Some("Running 1/3".into());
        assert_eq!(
            board_lines(&b, &text)
                .iter()
                .filter(|(_, s)| s == "Running 1/3")
                .count(),
            1
        );
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 8)).unwrap();
        term.draw(|f| draw_board(f, &b, 2, "", "", &text, false))
            .unwrap();
        let screen = term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect::<String>();
        assert_eq!(screen.matches("Running 1/3").count(), 1);
        assert!(screen.contains("Write docs"), "{screen}");
    }

    #[test]
    fn t19128_the_board_keeps_the_whole_searchable_number() {
        let mut b = board(&snapshot(), "p1", &[], &text);
        let card = &mut b.columns[0].cards[0];
        card.task_id = "t-1798805666749006".into();
        let line = format!("  {} · {}", "文".repeat(36), card.task_id);
        let shown = fit_card_row(line.clone(), Some(card), 80);
        assert!(shown.ends_with("… · t-1798805666749006"));
        assert!(crate::app::text_width(&shown) <= 80);
        assert_eq!(fit_card_row(line.clone(), Some(card), 144), line);
    }

    #[test]
    fn the_board_is_drawn_with_its_project_columns_and_keys() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        let s = snapshot();
        let b = board(&s, "p1", &[], &text);
        let mut term = Terminal::new(TestBackend::new(60, 12)).unwrap();
        term.draw(|f| draw_board(f, &b, 1, "", "", &text, false))
            .unwrap();
        let buf = term.backend().buffer().clone();
        let row = |y: u16| {
            (0..60)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert!(
            row(0).starts_with("tui-board-title project=p1"),
            "{}",
            row(0)
        );
        assert!(
            row(2).starts_with("tui-board-col-backlog count=2"),
            "{}",
            row(2)
        );
        assert!(row(4).starts_with("  tui-board-untitled"), "{}", row(4));
        assert!(buf[(2, 4)].modifier.contains(Modifier::REVERSED));
        assert!(!buf[(2, 3)].modifier.contains(Modifier::REVERSED));
        assert!(row(11).starts_with("tui-board-keys"), "{}", row(11));
        // ADR-0106: a viewer's board offers no Give.
        term.draw(|f| draw_board(f, &b, 1, "", "", &text, true))
            .unwrap();
        let buf = term.backend().buffer().clone();
        let last: String = (0..60).map(|x| buf[(x, 11)].symbol().to_string()).collect();
        assert!(last.starts_with("tui-board-keys-viewer"), "{last}");
    }

    #[test]
    fn only_running_agents_of_the_project_on_a_connected_machine_are_offered_helpers_under_their_parent(
    ) {
        let s = snapshot();
        let mut lacking = Lacking::default();
        let ids = |lacking: &Lacking| {
            candidates(&s, "p1", lacking)
                .into_iter()
                .map(|(a, d)| (a.agent_id.clone(), d))
                .collect::<Vec<_>>()
        };
        // Not the shell, the closed or interrupted agent, another project's, nor one on an offline machine.
        assert_eq!(
            ids(&lacking),
            [
                ("mac/agent-1".to_string(), 0),
                ("mac/agent-3".to_string(), 1),
                ("old/agent-1".to_string(), 0)
            ]
        );
        // A machine heard to lack `task.dispatch` is not offered.
        lacking.note(&s, "old");
        assert_eq!(ids(&lacking).len(), 2);
        assert!(candidates(&s, "", &lacking).is_empty());
    }

    #[test]
    fn the_board_uses_published_dispatch_support_before_a_refusal() {
        let mut s = snapshot();
        let mut lacking = Lacking::default();
        let agent_id = "old/agent-1";
        let offered = |s: &Snapshot, lacking: &Lacking| {
            candidates(s, "p1", lacking)
                .iter()
                .any(|(agent, _)| agent.agent_id == agent_id)
        };
        let machine = s.nodes.iter().position(|n| n.node_id == "old").unwrap();

        assert!(offered(&s, &lacking));
        s.nodes[machine].capabilities = Some(NodeCapabilities { names: vec![] });
        assert!(!offered(&s, &lacking));
        assert_eq!(
            cannot_take_text(&s, agent_id, &lacking, &text),
            "tui-give-machine-unsupported"
        );

        s.nodes[machine].capabilities = None;
        lacking.note(&s, "old");
        assert!(!offered(&s, &lacking));
        s.nodes[machine].capabilities = Some(NodeCapabilities {
            names: vec!["task.dispatch".into()],
        });
        assert!(offered(&s, &lacking));
        lacking.settle(&s);
        lacking.note(&s, "old");
        s.nodes[machine].capabilities = None;
        assert!(offered(&s, &lacking));
    }

    #[test]
    fn an_agent_started_in_a_folder_belongs_to_that_folders_project() {
        let mut s = snapshot();
        s.agents.push(agent("mac/agent-9", "claude", ""));
        s.workspaces.push(WorkspaceRegistered {
            workspace_id: "mac/ws-1".into(),
            node_id: "mac".into(),
            project_id: "p1".into(),
            path: "/home/me/web".into(),
            ..Default::default()
        });
        s.agent_workspaces.push(AgentWorkspaceBound {
            agent_id: "mac/agent-9".into(),
            workspace_id: "mac/ws-1".into(),
        });
        assert_eq!(project_of(&s, "mac/agent-9").as_deref(), Some("p1"));
        assert_eq!(project_label(&s, "p1"), "web");
        assert!(candidates(&s, "p1", &Lacking::default())
            .iter()
            .any(|(a, _)| a.agent_id == "mac/agent-9"));
        assert_eq!(project_label(&s, "github.com/me/Agora#ab12"), "Agora");
    }

    /// Replay of the shared-folder pile (ADR-0115): two spellings of one project id (case, `.git`) name one project, so a board asked for one spelling
    /// finds the folder a workspace registered under the other.
    #[test]
    fn a_project_is_found_under_another_spelling_of_its_id() {
        let mut s = snapshot();
        s.workspaces.push(WorkspaceRegistered {
            workspace_id: "mac/ws-7".into(),
            node_id: "mac".into(),
            project_id: "github.com/Me/Agora.git#ab12".into(),
            path: "/home/me/agora-checkout".into(),
            ..Default::default()
        });
        assert_eq!(
            project_label(&s, "github.com/me/agora#ab12"),
            "agora-checkout"
        );
    }

    #[test]
    fn a_row_says_kind_machine_state_and_whether_it_acts_without_asking() {
        let s = snapshot();
        let list = candidates(&s, "p1", &Lacking::default());
        let lines: Vec<String> = list
            .iter()
            .map(|(a, d)| choice_line(&s, a, *d, &Configs::default(), &text))
            .collect();
        assert!(
            lines[0].contains("tui-give-row-detail kind=claude machine=mac"),
            "{}",
            lines[0]
        );
        assert!(lines[0].ends_with("[tui-badge-no-ask]"), "{}", lines[0]);
        assert!(lines[1].starts_with("↳ codex · "), "{}", lines[1]);
        assert!(lines[1].contains("tui-give-row-helper kind=codex machine=mac"));
        assert!(!lines[1].contains("tui-badge-no-ask"));
        // A launch option that skips approvals counts as well.
        let mut a = agent("mac/agent-7", "claude", "p1");
        assert!(!acts_freely(&a, &Configs::default()));
        a.skips_permissions = true;
        assert!(acts_freely(&a, &Configs::default()));
    }

    #[test]
    fn a_config_option_on_a_value_that_skips_approvals_marks_the_agent_as_the_web_does() {
        use agora_protocol::v1::{SessionConfigOption, SessionConfigType};
        let s = snapshot();
        let a = s
            .agents
            .iter()
            .find(|a| a.agent_id == "mac/agent-3")
            .unwrap();
        let boolean = |current: &str, skips: bool| SessionConfigOption {
            id: "yolo".into(),
            r#type: SessionConfigType::Boolean as i32,
            current: current.into(),
            skips_permissions: skips,
            ..Default::default()
        };
        let select = |current: &str| SessionConfigOption {
            id: "approvals".into(),
            r#type: SessionConfigType::Select as i32,
            current: current.into(),
            choices: vec![
                SessionOption {
                    id: "ask".into(),
                    ..Default::default()
                },
                SessionOption {
                    id: "never".into(),
                    skips_permissions: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let with = |options: Vec<SessionConfigOption>| Configs {
            options: [("mac/agent-3".to_string(), options)].into(),
            ..Default::default()
        };
        assert!(!acts_freely(a, &Configs::default()));
        assert!(acts_freely(a, &with(vec![boolean("true", true)])));
        // Off, or a boolean that does not skip approvals, does not count.
        assert!(!acts_freely(a, &with(vec![boolean("false", true)])));
        assert!(!acts_freely(a, &with(vec![boolean("true", false)])));
        assert!(acts_freely(a, &with(vec![select("never")])));
        assert!(!acts_freely(a, &with(vec![select("ask")])));
        // Another agent's options are not this one's.
        let other = Configs {
            options: [("mac/agent-1".to_string(), vec![boolean("true", true)])].into(),
            ..Default::default()
        };
        assert!(!acts_freely(a, &other));
        // The row and the confirmation say it.
        let configs = with(vec![select("never")]);
        assert!(choice_line(&s, a, 1, &configs, &text).ends_with("[tui-badge-no-ask]"));
        assert!(confirm_lines(&s, a, &configs, "x", "web", BIG, &text)
            .unwrap()
            .join("\n")
            .contains("tui-give-confirm-no-ask"));
        // ADR-0058: a live mode change after the snapshot stands in for the snapshot's mode, both ways.
        let to = |mode: &str| Configs {
            modes: [(
                "mac/agent-3".to_string(),
                (
                    vec![SessionOption {
                        id: "bypassPermissions".into(),
                        skips_permissions: true,
                        ..Default::default()
                    }],
                    mode.to_string(),
                ),
            )]
            .into(),
            ..Default::default()
        };
        assert!(acts_freely(a, &to("bypassPermissions")));
        assert!(!acts_freely(a, &to("default")));
        let free = s
            .agents
            .iter()
            .find(|a| a.agent_id == "mac/agent-1")
            .unwrap();
        let back = Configs {
            modes: [(
                "mac/agent-1".to_string(),
                (free.modes.clone(), "plan".to_string()),
            )]
            .into(),
            ..Default::default()
        };
        assert!(acts_freely(free, &Configs::default()) && !acts_freely(free, &back));
        assert!(
            confirm_lines(&s, a, &to("bypassPermissions"), "x", "web", BIG, &text)
                .unwrap()
                .join("\n")
                .contains("tui-give-confirm-no-ask")
        );
    }

    const BIG: Rect = Rect {
        x: 0,
        y: 0,
        width: 160,
        height: 50,
    };

    /// Codex review of #893: in a small window the question, the task, the warning and the keys are always in the box, before the
    /// details; when even they cannot be shown the confirmation says the terminal is too small (and `g` gives nothing).
    #[test]
    fn a_small_window_keeps_the_warning_and_the_keys_or_says_it_is_too_small() {
        let catalog = agora_i18n::Catalog::english();
        let en = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap_or_default();
        let s = snapshot();
        let free = s
            .agents
            .iter()
            .find(|a| a.agent_id == "mac/agent-1")
            .unwrap();
        let shown = |area: Rect| {
            confirm_lines(
                &s,
                free,
                &Configs::default(),
                "Fix the login redirect",
                "web",
                area,
                &en,
            )
        };
        let whole = shown(BIG).unwrap();
        let warning = en(
            key!("tui-give-confirm-no-ask"),
            &[("agent", Arg::Str(one_line(&agent_name(&s, free), FULL)))],
        );
        let keys = en(key!("tui-give-confirm-keys"), &[]);
        assert!(whole.contains(&warning) && whole.contains(&keys));
        assert!(whole.iter().any(|l| l.starts_with("Machine: ")));
        let compact = Rect::new(0, 0, 80, 12);
        let lines = shown(compact).unwrap();
        assert!(lines[0].starts_with("Give this task to "), "{lines:?}");
        assert!(lines.contains(&warning), "{lines:?}");
        assert!(lines.iter().any(|l| l.starts_with("Task: ")), "{lines:?}");
        assert_eq!(lines.last(), Some(&keys));
        // Every line is in the box: nothing is cut at its bottom.
        let (_, wrapped) = crate::app::dialog_layout(compact, &lines);
        assert!(
            wrapped.len() + 2 <= usize::from(compact.height - 2),
            "{wrapped:?}"
        );
        assert!(lines.len() < whole.len(), "details were left out");
        // Too small for what must be read: said, and nothing to answer with g.
        for area in [Rect::new(0, 0, 40, 8), Rect::new(0, 0, 80, 6)] {
            let said = shown(area).unwrap_err();
            assert_eq!(said, [en(key!("tui-give-too-small"), &[])], "{area:?}");
        }
        // An agent that asks needs no warning, so it fits sooner.
        let helper = s
            .agents
            .iter()
            .find(|a| a.agent_id == "mac/agent-3")
            .unwrap();
        assert!(confirm_lines(
            &s,
            helper,
            &Configs::default(),
            "x",
            "web",
            Rect::new(0, 0, 80, 9),
            &en
        )
        .is_ok());
    }

    #[test]
    fn a_machine_that_refused_is_offered_again_once_it_was_updated_or_went_offline() {
        let mut s = snapshot();
        s.nodes[2].build = "0.3.32".into();
        s.nodes[2].binary = "bin/agora".into();
        let mut lacking = Lacking::default();
        lacking.note(&s, "old");
        lacking.note(&s, "mac");
        // The same build, still connected: still not offered.
        lacking.settle(&s);
        assert!(lacking.contains("old") && lacking.contains("mac"));
        assert!(!candidates(&s, "p1", &lacking)
            .iter()
            .any(|(a, _)| a.node_id == "old"));
        // Updated (a restart within one refresh: never seen offline): offered again.
        s.nodes[2].build = "0.3.33".into();
        lacking.settle(&s);
        assert!(!lacking.contains("old") && lacking.contains("mac"));
        // Another program, or offline: forgotten too.
        lacking.note(&s, "old");
        s.nodes[2].binary = "other/agora".into();
        s.nodes[0].online = false;
        lacking.settle(&s);
        assert_eq!(lacking, Lacking::default());
        lacking.note(&s, "old");
        lacking.clear();
        assert!(!lacking.contains("old"));
    }

    #[test]
    fn the_keyboard_stays_on_the_task_it_gave_now_in_doing() {
        let s = snapshot();
        let before = board(&s, "p1", &[], &text);
        // The first Backlog task is chosen, then given to an agent.
        assert_eq!(before.cards()[0].1.task_id, "t1");
        let given = [("t1".to_string(), "mac/agent-3".to_string())];
        let after = board(&s, "p1", &given, &text);
        let at = after.select(Some("t1"), 0);
        assert_eq!(after.cards()[at].0, Column::Doing);
        assert_eq!(after.cards()[at].1.task_id, "t1");
        // A task gone from the board: the same place, kept inside the list.
        assert_eq!(after.select(Some("gone"), 2), 2);
        assert_eq!(after.select(Some("gone"), 99), after.cards().len() - 1);
        assert_eq!(after.select(None, 1), 1);
    }

    #[test]
    fn the_confirmation_names_task_agent_kind_machine_project_and_the_warning() {
        let s = snapshot();
        let free = s
            .agents
            .iter()
            .find(|a| a.agent_id == "mac/agent-1")
            .unwrap();
        let lines = confirm_lines(
            &s,
            free,
            &Configs::default(),
            "Fix \x1b]0;x\x07it",
            "web",
            BIG,
            &text,
        )
        .unwrap();
        let all = lines.join("\n");
        assert!(lines[0].starts_with("tui-give-confirm-title agent=claude · "));
        assert!(
            all.contains("tui-give-field-task value=Fix ]0;xit"),
            "{all}"
        );
        assert!(all.contains("tui-give-field-kind value=claude"));
        assert!(all.contains("tui-give-field-machine value=mac"));
        assert!(all.contains("tui-give-field-project value=web"));
        assert!(all.contains("tui-give-confirm-no-ask"));
        assert!(!all.contains('\x1b') && !all.contains('\x07'));
        assert_eq!(lines.last().unwrap(), "tui-give-confirm-keys");
        let helper = s
            .agents
            .iter()
            .find(|a| a.agent_id == "mac/agent-3")
            .unwrap();
        assert!(
            !confirm_lines(&s, helper, &Configs::default(), "x", "web", BIG, &text)
                .unwrap()
                .join("\n")
                .contains("tui-give-confirm-no-ask")
        );
    }

    #[test]
    fn the_request_goes_to_the_agents_machine_with_its_own_id_and_no_user() {
        let s = snapshot();
        let a = s
            .agents
            .iter()
            .find(|a| a.agent_id == "mac/agent-3")
            .unwrap();
        let (node, cmd) = give_request(a, "p1", "t1", None);
        assert_eq!(node, "mac");
        assert_eq!(
            cmd,
            Command::TaskDispatch(TaskDispatch {
                leader_transfer: None,
                flow_give: None,
                leader_give: None,
                replace_claim_revision: 0,
                local_board_node_id: String::new(),
                project_id: "p1".into(),
                task_id: "t1".into(),
                agent_id: "agent-3".into(),
                by_user: String::new(),
                dispatch_ref: Vec::new(),
            })
        );
    }

    /// ADR-0095 Amendment A (t-2315): a local board's card is given only while its writer's link carries the capability, and the
    /// command names the writer.
    #[test]
    fn a_local_boards_card_is_given_only_while_its_writer_offers_it() {
        let mut s = snapshot();
        let machine = s.nodes.iter().position(|n| n.node_id == "mac").unwrap();
        let local = |s: &Snapshot| {
            board_for_writer(s, "p1", Some("mac"), &[], &BoardOptions::default(), &text)
        };
        s.nodes[machine].capabilities = None;
        assert!(!offers_local_give(&s, "mac") && !local(&s).local_give);
        s.nodes[machine].capabilities = Some(NodeCapabilities {
            names: vec!["task.dispatch".into()],
        });
        assert!(!offers_local_give(&s, "mac"));
        s.nodes[machine].capabilities = Some(NodeCapabilities {
            names: vec!["task.dispatch.local_writer.v1".into()],
        });
        assert!(!offers_local_give(&s, "mac"));
        s.nodes[machine].capabilities = Some(NodeCapabilities {
            names: vec![
                "task.dispatch".into(),
                "task.dispatch.local_writer.v1".into(),
            ],
        });
        assert!(offers_local_give(&s, "mac") && local(&s).local_give);
        assert!(!offers_local_give(&s, "other"));
        // A shared board does not use it.
        assert!(!board(&s, "p1", &[], &text).local_give);

        let a = s
            .agents
            .iter()
            .find(|a| a.agent_id == "mac/agent-3")
            .unwrap();
        let (node, cmd) = give_request(a, "p1", "t1", Some("mac"));
        assert_eq!(node, "mac");
        let Command::TaskDispatch(d) = cmd else {
            panic!("{cmd:?}")
        };
        assert_eq!(d.local_board_node_id, "mac");
        assert_eq!(d.dispatch_ref, Vec::<u8>::new());
    }

    fn err(code: &str, params: &[(&str, &str)]) -> ErrorInfo {
        ErrorInfo {
            code: code.into(),
            params: params
                .iter()
                .map(|(k, v)| {
                    (
                        k.to_string(),
                        ParamValue {
                            value: Some(Value::Str(v.to_string())),
                        },
                    )
                })
                .collect(),
        }
    }

    #[test]
    fn a_flow_about_to_give_a_card_says_how_to_free_it_in_one_footer_line() {
        let giving = err("flow.not_enabled", &[("reason", "giving")]);
        for (locale, action) in [
            ("en", "Stop the flow for this task first."),
            ("tr", "Önce bu görev için akışı durdurun."),
        ] {
            let catalog = agora_i18n::Catalog::for_locale(locale);
            let say = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            let notice = refusal_text(&giving, &say);
            assert!(notice.contains(action), "{notice}");
            assert!(footer("", &notice, String::new()).width() <= 80);
            assert_eq!(code_text(&giving, &say), notice);
            let other = err("flow.not_enabled", &[("reason", "other")]);
            assert_eq!(
                refusal_text(&other, &say),
                refusal_text(&err("flow.not_enabled", &[]), &say)
            );
            assert!(!refusal_text(&other, &say).contains(action));
        }
    }

    #[test]
    fn a_refusal_is_said_in_words_and_a_machine_that_cannot_take_tasks_is_known() {
        for (e, lacks, said) in [
            (
                err(
                    "protocol.capability_missing",
                    &[("capability", "task.dispatch")],
                ),
                true,
                "tui-give-machine-unsupported",
            ),
            (
                err("protocol.capability_missing", &[]),
                true,
                "tui-give-machine-unsupported",
            ),
            (
                err("protocol.invalid_message", &[("field", "command")]),
                true,
                "tui-give-machine-unsupported",
            ),
            (
                err("protocol.invalid_message", &[("field", "task_id")]),
                false,
                "protocol-invalid_message field=task_id",
            ),
            (
                err(
                    "protocol.capability_missing",
                    &[("capability", "terminal.bracketed_paste")],
                ),
                false,
                "tui-give-refused-paste",
            ),
            (
                err("agent.queue_full", &[("limit", "1")]),
                false,
                "tui-give-refused-waiting",
            ),
            (
                err("agent.queue_full", &[("limit", "8")]),
                false,
                "agent-queue_full limit=8",
            ),
            (
                err("task.dispatch_limited", &[]),
                false,
                "tui-give-refused-limited limit=8",
            ),
            (
                err("approval.grant_required", &[]),
                false,
                "tui-give-refused-grant",
            ),
            (
                err("mesh.recipient_unknown", &[("to", "x")]),
                false,
                "tui-give-refused-other-project",
            ),
            (
                err("node.offline", &[]),
                false,
                "tui-give-offline-uncertain",
            ),
            (
                err("node.offline", &[("relayed", "true")]),
                false,
                "tui-give-offline-uncertain",
            ),
            (
                err("node.offline", &[("relayed", "false")]),
                false,
                "tui-not-relayed",
            ),
            (
                err("auth.forbidden", &[]),
                false,
                "tui-give-refused-forbidden",
            ),
            (
                err("task.not_open", &[("task_id", "t\x1b[2J1")]),
                false,
                "task-not_open task_id=t[2J1",
            ),
        ] {
            assert_eq!(lacks_give(&e), lacks, "{e:?}");
            assert_eq!(refusal_text(&e, &text), said, "{e:?}");
        }
        assert_eq!(
            code_text(&err("client.unreachable", &[]), &text),
            "tui-board-uncertain"
        );
        // A code this build does not know is never looked up (it could name any message of the catalog): the general sentence
        // with the code. A known code's sentence gets only the parameters it takes.
        assert_eq!(
            refusal_text(&err("x.new", &[]), &text),
            "tui-give-failed code=x.new"
        );
        assert_eq!(
            refusal_text(&err("tui.give.sent", &[("agent", "me")]), &text),
            "tui-give-failed code=tui.give.sent"
        );
        assert_eq!(
            refusal_text(
                &err("task.not_open", &[("task_id", "t1"), ("agent", "x")]),
                &text
            ),
            "task-not_open task_id=t1"
        );
    }

    #[test]
    fn the_answer_says_sent_or_waits_for_the_turn_and_why_an_agent_cannot_take_it() {
        let queued = TaskDispatchResult {
            queued: true,
            ..Default::default()
        };
        assert_eq!(
            result_text(Some(&queued), "a", &text),
            "tui-give-queued agent=a"
        );
        assert_eq!(result_text(None, "a", &text), "tui-give-sent agent=a");
        // The words name both things a task waits for, and fit in one footer line.
        for (locale, both) in [
            ("en", ["busy", "unsent words"]),
            ("tr", ["Meşgulken", "yarım yazısı"]),
        ] {
            let catalog = agora_i18n::Catalog::for_locale(locale);
            let say = |id: &str, args: &[(&str, Arg)]| catalog.render(id, args).unwrap();
            let notice = result_text(Some(&queued), "claude · amber", &say);
            assert!(both.iter().all(|w| notice.contains(w)), "{notice}");
            let wide = footer("", &notice, String::new()).width();
            assert!(wide <= 80, "{wide}: {notice}");
        }
        let s = snapshot();
        let mut lacking = Lacking::default();
        assert_eq!(
            cannot_take_text(&s, "win/agent-1", &lacking, &text),
            "tui-give-refused-offline"
        );
        lacking.note(&s, "old");
        assert_eq!(
            cannot_take_text(&s, "old/agent-1", &lacking, &text),
            "tui-give-machine-unsupported"
        );
        assert_eq!(
            cannot_take_text(&s, "mac/agent-4", &lacking, &text),
            "tui-give-target-gone"
        );
        assert_eq!(
            cannot_take_text(&s, "gone", &lacking, &text),
            "tui-give-target-gone"
        );
    }

    #[test]
    fn agent_name_checks_shown_kind_for_twins() {
        let mk = |id: &str, kind: &str, runs_inside: &str| AgentSnapshot {
            agent_id: id.into(),
            kind: kind.into(),
            runs_inside: runs_inside.into(),
            running: true,
            ..Default::default()
        };
        // Pick two distinct ids that produce the same displayed name for "codex".
        let id_a = "m/agent-1";
        let same = crate::split::agent_name(id_a, "codex");
        let id_b = (2..200)
            .map(|n| format!("m/agent-{n}"))
            .find(|id| crate::split::agent_name(id, "codex") == same)
            .unwrap();
        let a = mk(id_a, "codex", "");
        let b = mk(&id_b, "shell", "codex");
        let s = Snapshot {
            agents: vec![a.clone(), b.clone()],
            ..Default::default()
        };
        let na = agent_name(&s, &a);
        let nb = agent_name(&s, &b);
        assert!(na.ends_with(" 1"), "expected numbered twin for a: {na:?}");
        assert!(
            nb.ends_with(&format!(" {}", id_b.rsplit('-').next().unwrap())),
            "expected numbered twin for b: {nb:?}"
        );
        // Negative control: plain shell of same colour is not a twin of codex.
        let plain_shell = mk(&id_b, "shell", "");
        let s_plain = Snapshot {
            agents: vec![a.clone(), plain_shell.clone()],
            ..Default::default()
        };
        assert_eq!(
            agent_name(&s_plain, &a),
            crate::split::agent_name(id_a, "codex")
        );
        assert_eq!(
            agent_name(&s_plain, &plain_shell),
            crate::split::agent_name(&id_b, "shell")
        );
    }
}
