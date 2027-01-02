//! Durable node-local task boards (ADR-0125 Amendment A).

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use agora_core::{AgentId, TaskId};
use agora_mesh::broker::{Limits, Mesh, ReviewReport, TaskEntry, TaskStatus};
use agora_protocol::v1::{
    event::Body, local_task_board_changed::Task, LocalTaskBoardChanged, LocalTaskBoardRow,
    LocalTaskBoardState, TaskAnchor, TaskFields, TaskReview, TaskReviewState,
};
use prost::Message;
use serde::{Deserialize, Serialize};

mod checkpoints;
pub(super) mod flow_notices;
pub(super) mod flows;
pub(super) mod history;
mod pauses;
mod promotion;
pub(super) mod request_keys;
pub(crate) mod rows_aside;
mod task_transfers;
pub(crate) mod team_aside;
#[cfg(test)]
mod team_aside_tests;
pub(super) mod teams;
pub(super) use checkpoints::CheckpointWrite;
use checkpoints::StoredCheckpoint;
use promotion::Transfer;
pub(super) use task_transfers::TransferStamp;
use task_transfers::{StoredReceipt, StoredTransferRecord};
#[cfg(test)]
use teams::TeamWrite;
use teams::{StoredHolders, StoredTeam};

const FILE: &str = "local-task-boards.json";
type PlainAside = Vec<(String, &'static str)>;
const VERSION: u32 = 1;
/// ADR-0155: the store's version once it holds anything an older node could not keep: a project adopted for its team without Review
/// (`review_off`), a team, or a card's review provenance (the task it reviews, the agents that held it). An older node refuses to open
/// it (it reads only [`VERSION`]) instead of turning Review on, dropping a team or forgetting who held a card; it sets the store aside,
/// and a release that reads it takes it back. With the team writer on, every write is at this version; a store holding none of them
/// written with it off stays at [`VERSION`].
const VERSION_2: u32 = 2;
/// ADR-0155 slice 2 (t-2128): the store's version once a team holds the leader's grant. A node that reads only [`VERSION_2`] sets the
/// store aside instead of reading the team without the grant it carries (and a release that reads it takes it back).
const VERSION_3: u32 = 3;
/// ADR-0156 slice 3 (t-3205): the store's version once a card holds its holder's checkpoint, its last transfer or a transfer receipt.
/// A node that reads only [`VERSION_3`] sets the store aside instead of dropping them (and a release that reads it takes it back). It
/// keeps grants too.
const VERSION_4: u32 = 4;
/// ADR-0169 (t-6003): the store's version once a team holds a flow the owner enabled. A node that reads only [`VERSION_4`] sets the store
/// aside instead of dropping the flow (and a release that reads it takes it back).
const VERSION_5: u32 = 5;
/// ADR-0163 Amendment A (t-6360): the store's version once a row holds a person-finished ownerless Done/Review card. A node that reads
/// only [`VERSION_5`] sets the store aside instead of dropping it (and a release that reads it takes it back).
const VERSION_6: u32 = 6;
/// Project specialists (ADR-0185). Older readers must set the file aside.
const VERSION_7: u32 = 7;
/// ADR-0169 Amendment D (t-11088): the store's version once a team holds several flows in force. A node that reads only [`VERSION_7`]
/// sets the store aside instead of keeping only the one enabled last (and a release that reads it takes it back). It keeps specialists
/// too.
const VERSION_8: u32 = 8;
/// ADR-0169 Amendment G (t-15782): the store's version while a flow has more than one card in hand, and only then: the commit that ends the
/// last run but one writes it at the version it had. A node that reads only [`VERSION_8`] sets such a store aside whole and leaves it as it
/// is, so nothing on it is lost; its projects have no board until the newer node is back.
const VERSION_9: u32 = 9;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TASKS: usize = 4096;
/// Node-local board retention (G020 (b); decisions.md, the maintainer 2026-12-11; t-6162): a project keeps its newest this many
/// done cards; older ones go when a card of the project changes, except one a card not done still needs.
const KEEP_DONE: usize = 500;
/// When the store's bound would refuse a change, the project's done cards are trimmed to these before `board.full` is said.
const KEEP_DONE_WHEN_FULL: [usize; 2] = [100, 0];
/// ADR-0155: the team writer is on, so a card's review provenance is kept on disk and the node offers `team.v1` (t-2125 slice 2b-3b).
/// From this release a board's store is written at [`VERSION_2`]: going back to a release before it sets the store aside (and a release
/// that reads it takes it back).
pub(super) const TEAM_WRITER: bool = true;

/// A write the disk refused, in the [`io::Error`] a commit returns. Of its own, because a full disk's own kind (`StorageFull`) is also what
/// a board past its bounds says.
#[derive(Debug)]
struct NotSaved(io::Error);

impl NotSaved {
    fn of(error: io::Error) -> io::Error {
        io::Error::other(Self(error))
    }
}

impl std::fmt::Display for NotSaved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for NotSaved {}

/// Kept under the broker lock for a transaction. The writer freezes after an
/// uncertain disk write so a later command cannot overwrite that outcome.
pub(super) struct LocalBoards {
    path: PathBuf,
    node: String,
    projects: BTreeSet<String>,
    revision: u64,
    failed: bool,
    #[cfg(test)]
    pub(super) fail_next_write: bool,
    /// t-18489: the node stops right after the store's write, before the file of the runs' reports follows it.
    #[cfg(test)]
    pub(super) stop_after_store: bool,
    /// t-18489: each write of the store fails, after the file of the runs' reports was written ahead of it.
    #[cfg(test)]
    pub(super) fail_store_write: bool,
    committed: Option<ring::digest::Digest>,
    committed_rows: BTreeMap<String, Row>,
    row_sizes: BTreeMap<String, usize>,
    row_bytes: usize,
    dirty_rows: BTreeSet<String>,
    /// Rows retention removed since the hub was last told (id, project), said as `remove_task_id`.
    removed_rows: BTreeMap<String, String>,
    transfers: Vec<Transfer>,
    transfer_bytes: usize,
    transfer_reserve: usize,
    transfer_states: BTreeMap<String, (LocalTaskBoardState, u64)>,
    /// t-15709: projects whose hand-over to the hub is being prepared: no give is started for them while what was given and not typed
    /// is taken back, until the board is frozen or the prepare ends. Memory only, and never longer than one prepare.
    handing_over: BTreeSet<String>,
    /// ADR-0155 (t-2931 slice 3d-3; t-3669): when this node first found each refused transfer (by id), on its own clock, so a refused
    /// team's backoff never waits on a hub clock running ahead. Kept in memory only: after a restart it counts from the first look.
    refusals_seen: BTreeMap<[u8; 16], u64>,
    dirty_projects: BTreeSet<String>,
    /// ADR-0155: projects this board writes because their team needed a durable writer, whose Review stays as it was (off).
    review_off: BTreeSet<String>,
    /// ADR-0155: the teams of this board's projects, as last written.
    teams: BTreeMap<String, agora_core::team::TeamState>,
    /// ADR-0169 (t-6003): what each project's flow (kept with its team) has done since it was enabled, as last written; Amendment D
    /// (t-11088 b4a): each flow in force, by its hash.
    flows: BTreeMap<String, flows::ProjectFlows>,
    /// t-6003 S3b-3c: what each card in a flow shows (`LocalTaskBoardRow.flow_run`), by task id, as of the last commit.
    flow_runs: BTreeMap<String, agora_protocol::v1::TaskFlowRun>,
    /// Amendment E: what the file of the paused runs' reasons holds ([`pauses`]); `None` when that is not known.
    pauses: Option<pauses::Reasons>,
    /// Amendment F: what the file of the runs' reports holds; `None` when that is not known.
    reports: Option<pauses::Reasons>,
    /// t-18489: the words of the runs' reports the store committed last needs ([`pauses::Beside::keep_ahead`]).
    reports_kept: pauses::Reasons,
    /// t-17166: owed flow notices kept beside the store until flushed to the recipients' inboxes.
    flow_notices: flow_notices::Pending,
    /// t-6661: the steps a flow took on each card, by task id ([`history`]), as last written.
    history: history::History,
    /// The history file could not be read yet: it is not written over ([`history::keep_read`]).
    history_unread: bool,
    /// Digest of the recipient file last read or successfully written; failures are retried.
    history_agents_saved: Option<[u8; 32]>,
    /// ADR-0208: the requests that made a card, kept beside the store.
    requests: request_keys::RequestKeys,
    /// ADR-0155: [`TEAM_WRITER`] as this board was opened with it.
    team_writer: bool,
    /// ADR-0155 (t-2125 slice 2b-3a): each team change written since the hub was last told, as the delta it states (in order, one
    /// version each), at most [`teams::MAX_TEAM_EVENTS`]; past that they are dropped and `team_restate` says each team in full instead.
    team_events: Vec<Body>,
    team_restate: bool,
    /// ADR-0176: what this board last told the hub of each flow in force's use ([`Self::tell_uses`]), and the projects whose flow is
    /// the hub's as the driver last saw them (no use of theirs is told).
    use_told: agora_mesh::flow_drive::UseTold,
    use_shared: BTreeSet<String>,
    /// t-6454: the cards this open set aside ([`rows_aside`]), until the server takes them ([`Self::take_set_aside`]).
    set_aside: Vec<Aside>,
}

/// t-6454: a card the store held that this node could not read, set aside with the reason why ([`rows_aside`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Aside {
    pub(super) id: String,
    pub(super) project: String,
    /// The agent that held it claimed, if one did: its claim ended with the card.
    pub(super) holder: Option<String>,
    /// One word: `project` (not one of the board's), `limits` (over this node's limits), `claim` (a claim revision past the store's),
    /// `anchor`, `number` (not a card number below the store's next), `duplicate` (another row has its id), `entry` (its state, owner or
    /// review do not go together), `link` (its parent or a card it depends on is not on the board, or was set aside).
    pub(super) reason: &'static str,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    node: String,
    revision: u64,
    next: u64,
    projects: BTreeSet<String>,
    tasks: Vec<Row>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    transfers: Vec<Transfer>,
    /// ADR-0155: written only at [`VERSION_2`].
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    review_off: BTreeSet<String>,
    /// ADR-0155: written only at [`VERSION_2`]; a team's project is one of `projects`, never a Promoted one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    teams: Vec<StoredTeam>,
    /// ADR-0169 (t-6003): written only at [`VERSION_5`]; one per team that holds a flow.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    flows: Vec<flows::StoredFlow>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Open,
    Claimed,
    Review,
    Done,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    id: String,
    project: String,
    title: String,
    detail: String,
    parents: Option<String>,
    dependencies: Vec<String>,
    state: State,
    owner: Option<String>,
    creator: Option<String>,
    summary: Option<String>,
    review: Option<Report>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    anchor: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assignment_revision: Option<u64>,
    // Stored.tasks carries completion order without adding a field older readers reject.
    #[serde(skip)]
    done_position: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fields: Option<Vec<u8>>,
    /// ADR-0155 (written only at [`VERSION_2`]): the task this one reviews, the agents that ever held this one, and for a review task
    /// the reviewed task's holders when the link was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reviews: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    holders: Option<StoredHolders>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authors: Option<StoredHolders>,
    /// ADR-0156 slice 3 (written only at [`VERSION_4`]): the holder's checkpoint, pinned to the claim (`assignment_revision`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checkpoint: Option<StoredCheckpoint>,
    /// ADR-0156 slice 3 (written only at [`VERSION_4`]): who handed this card on last, and the transfer ids it answered (at most
    /// 16, newest last), kept through later claims so a retried transfer replays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_transfer: Option<StoredTransferRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transfer_receipts: Option<Vec<StoredReceipt>>,
}

impl Row {
    pub(super) fn kept_id(&self) -> &str {
        &self.id
    }

    pub(super) fn kept_project(&self) -> &str {
        &self.project
    }

    pub(super) fn kept_done(&self) -> bool {
        self.state == State::Done
    }

    pub(super) fn kept_links(&self) -> impl Iterator<Item = &str> {
        self.parents
            .iter()
            .map(String::as_str)
            .chain(self.dependencies.iter().map(String::as_str))
            .chain(self.reviews.iter().map(String::as_str))
    }

    /// Whether the row holds what only a [`VERSION_4`] store keeps.
    fn has_transfer_state(&self) -> bool {
        self.checkpoint.is_some()
            || self.last_transfer.is_some()
            || self.transfer_receipts.is_some()
    }

    /// t-18374: whether the row is a review card a flow closed on this board: finished, and no agent reported it.
    pub(super) fn is_closed_review(&self) -> bool {
        self.state == State::Done
            && self.owner.is_none()
            && self.reviews.is_some()
            && self
                .task_fields()
                .is_ok_and(|f| f.is_some_and(|f| f.created_by == Mesh::FLOW_RELEASER))
    }

    /// t-18374: a review card a flow closed was written archived by a release before this one, which this board does not keep: it is read as
    /// this release writes it ([`Mesh::finish_closed_reviews`]), not set aside. Whether the row was one.
    fn finish_archived_review(&mut self) -> bool {
        if self.state != State::Open || self.reviews.is_none() {
            return false;
        }
        let Some(mut fields) = self
            .fields
            .as_ref()
            .and_then(|bytes| TaskFields::decode(bytes.as_slice()).ok())
            .filter(|f| f.archived && f.created_by == Mesh::FLOW_RELEASER)
        else {
            return false;
        };
        fields.archived = false;
        self.fields = Some(fields.encode_to_vec());
        self.state = State::Done;
        true
    }

    /// Whether the row holds what only a [`VERSION_6`] store keeps (person-finished ownerless Done/Review).
    fn has_person_finish(&self) -> bool {
        (matches!(self.state, State::Done | State::Review) && self.owner.is_none())
            || self.review.as_ref().is_some_and(|report| {
                TaskReview::decode(report.metadata.as_slice())
                    .is_ok_and(|metadata| metadata.reporting_agent_id.is_empty())
            })
    }
}

pub(super) enum AnchorEdit {
    Assign {
        task: String,
        owner: AgentId,
        anchor: Option<TaskAnchor>,
    },
    Restore {
        task: String,
        previous: Option<Vec<u8>>,
    },
    /// ADR-0156 slice 3 (t-3205 S5): the claim moved to `owner` by a transfer, as [`AnchorEdit::Assign`] does for a new claim, with
    /// the transfer's record and receipt.
    Transfer {
        task: String,
        owner: AgentId,
        anchor: Option<TaskAnchor>,
        stamp: Box<TransferStamp>,
    },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Report {
    metadata: Vec<u8>,
    refs: Vec<String>,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid local board")
}

/// t-6599: the store holds cards this node cannot read, and they could not be kept beside it ([`rows_aside::keep`]): the file is at
/// its limit or cannot be read as this node writes it, or writing failed (a full disk, a folder that cannot be written, EIO). The
/// store is not damaged, so it is never set aside: it stays as it was, and this run's board for `projects` (those it holds and those
/// the policy names) is refused until a start that can keep them. Carried in the [`io::Error`] `open` returns; its kind is the write's
/// own, or [`io::ErrorKind::FileTooLarge`] or [`io::ErrorKind::Other`], never [`io::ErrorKind::InvalidData`] (a damaged store).
#[derive(Debug)]
pub(crate) struct AsideNotKept {
    pub(crate) projects: BTreeSet<String>,
    cause: io::Error,
}

impl std::fmt::Display for AsideNotKept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "rows that cannot be read were not kept aside: {}",
            self.cause
        )
    }
}

impl std::error::Error for AsideNotKept {}

impl AsideNotKept {
    fn error(projects: BTreeSet<String>, cause: io::Error) -> io::Error {
        let kind = match cause.kind() {
            io::ErrorKind::InvalidData => io::ErrorKind::Other,
            kind => kind,
        };
        io::Error::new(kind, Self { projects, cause })
    }

    /// The refusal `error` carries, if it is one.
    pub(crate) fn of(error: &io::Error) -> Option<&Self> {
        error.get_ref()?.downcast_ref::<Self>()
    }
}

fn valid_anchor(writer: &str, bytes: &[u8]) -> bool {
    if bytes.len() > 1024 {
        return false;
    }
    let Ok(anchor) = TaskAnchor::decode(bytes) else {
        return false;
    };
    let owns_agent = anchor
        .agent_id
        .split_once('/')
        .is_some_and(|(node, agent)| {
            node == writer
                && !agent.is_empty()
                && agent.len() <= 256
                && !agent.contains('/')
                && !agent.chars().any(char::is_control)
        });
    owns_agent
        && anchor.context.is_some_and(|ctx| {
            let hex = |s: &str| {
                s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            };
            ctx.run_id.len() == 16
                && matches!(ctx.conversation_id.len(), 0 | 16)
                && (ctx.workspace_id.is_empty()
                    || (ctx.workspace_id.len() == 64 && hex(&ctx.workspace_id)))
                && ctx.branch.len() <= 256
                && !ctx.branch.chars().any(char::is_control)
                && (ctx.head.is_empty() || (matches!(ctx.head.len(), 40 | 64) && hex(&ctx.head)))
        })
}

fn task_number(id: &str) -> Option<u64> {
    let n: u64 = id.strip_prefix("t-")?.parse().ok()?;
    (n > 0 && id == format!("t-{n}")).then_some(n)
}

impl Row {
    fn task_fields(&self) -> io::Result<Option<TaskFields>> {
        let Some(bytes) = &self.fields else {
            return Ok(None);
        };
        if bytes.len() > 2048 {
            return Err(invalid());
        }
        let fields = TaskFields::decode(bytes.as_slice()).map_err(|_| invalid())?;
        // t-6186: the board's own person edits (stage, place, creator) are a machine board's to keep.
        if !agora_mesh::broker::valid_local_board_fields(&fields) {
            return Err(invalid());
        }
        Ok(Some(fields))
    }

    fn public(&self, writer: &str) -> LocalTaskBoardRow {
        let qualify = |agent: &str| format!("{writer}/{agent}");
        let title: String = self
            .title
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect();
        let title =
            title[..title.floor_char_boundary(Limits::default().max_title_bytes)].to_owned();
        let review = self.review.as_ref().and_then(|report| {
            let mut metadata = TaskReview::decode(report.metadata.as_slice()).ok()?;
            if !metadata.reporting_agent_id.is_empty() {
                metadata.reporting_agent_id = qualify(&metadata.reporting_agent_id);
            }
            Some(metadata)
        });
        LocalTaskBoardRow {
            fields: self
                .task_fields()
                .ok()
                .flatten()
                .and_then(|fields| agora_mesh::broker::local_board_row_fields(&fields, writer)),
            task_id: self.id.clone(),
            title,
            claimed_by_agent_id: self.owner.as_deref().map_or_else(String::new, qualify),
            done: matches!(self.state, State::Done),
            review,
            parent_task_id: self.parents.clone(),
            anchor: self
                .anchor
                .as_ref()
                .and_then(|bytes| TaskAnchor::decode(bytes.as_slice()).ok()),
            checkpoint: self.checkpoint.as_ref().map(|c| c.public(writer)),
            last_transfer: self.last_transfer.as_ref().map(|t| t.public(writer)),
            // ADR-0156 slice 3 (t-3205 S6b): what the owner's Take back and transfer name; a card claimed before revisions were kept
            // says 0 (not known), as transfer_view does.
            claim_revision: match self.state {
                State::Claimed => self.assignment_revision.unwrap_or(0),
                _ => 0,
            },
            // t-6003 S3b-3c: the board's own flows, filled by `LocalBoards::public_row`.
            flow_run: None,
            reviews: self.reviews.clone(),
        }
    }

    pub(super) fn from_entry(task: TaskEntry) -> Self {
        Self {
            id: task.id.as_str().into(),
            project: task.project,
            title: task.title,
            detail: task.detail,
            parents: task.parent_task_id.map(|id| id.as_str().into()),
            dependencies: task
                .depends_on
                .into_iter()
                .map(|id| id.as_str().into())
                .collect(),
            state: match task.status {
                TaskStatus::Open => State::Open,
                TaskStatus::Claimed => State::Claimed,
                TaskStatus::Review => State::Review,
                TaskStatus::Done => State::Done,
            },
            owner: task.owner.map(|id| id.as_str().into()),
            creator: task.creator.map(|id| id.as_str().into()),
            summary: task.summary,
            review: task.review.map(|r| Report {
                metadata: r.metadata.encode_to_vec(),
                refs: r.refs,
            }),
            fields: task.fields.map(|fields| fields.encode_to_vec()),
            anchor: None,
            assignment_revision: None,
            done_position: None,
            reviews: task.reviews.map(|id| id.as_str().into()),
            holders: StoredHolders::from_holders(&task.holders),
            authors: StoredHolders::from_holders(&task.authors),
            checkpoint: None,
            last_transfer: None,
            transfer_receipts: None,
        }
    }

    /// Whether the row says what only a [`VERSION_2`] store keeps.
    fn has_provenance(&self) -> bool {
        self.reviews.is_some() || self.holders.is_some() || self.authors.is_some()
    }

    pub(super) fn into_entry(self) -> io::Result<TaskEntry> {
        let status = match self.state {
            State::Open => TaskStatus::Open,
            State::Claimed => TaskStatus::Claimed,
            State::Review => TaskStatus::Review,
            State::Done => TaskStatus::Done,
        };
        let fields = self.task_fields()?;
        let report = self
            .review
            .map(|report| {
                let metadata =
                    TaskReview::decode(report.metadata.as_slice()).map_err(|_| invalid())?;
                // A report names its agent, or (ADR-0163 Amendment A) the person who sent the card to Review and no agent.
                if metadata.report_revision == 0
                    || (metadata.reporting_agent_id.is_empty()
                        && metadata.reported_by_user_id.is_empty())
                {
                    return Err(invalid());
                }
                // ADR-0125 Amendment E: words only with a Return, within their bounds; a store that says otherwise is not read.
                if !agora_protocol::local_review::kept_note_ok(&metadata) {
                    return Err(invalid());
                }
                let expected_reporter = (!metadata.reporting_agent_id.is_empty())
                    .then_some(metadata.reporting_agent_id.as_str());
                let reporter_holds = self.owner.as_deref() == expected_reporter;
                let decided = !metadata.reviewer_id.is_empty();
                // t-6485 (F2700, F2702): a decided report stays with its card as the person moves it on (Reopen and Mark done keep
                // it, protocol.md), so the store reads back what those edits and an agent's claim after them write.
                let valid = match metadata.state() {
                    TaskReviewState::Pending => status == TaskStatus::Review && reporter_holds,
                    TaskReviewState::Accepted => {
                        decided
                            && match status {
                                // With no owner, the person reopened it and marked it done.
                                TaskStatus::Done => reporter_holds || self.owner.is_none(),
                                TaskStatus::Open | TaskStatus::Claimed => true,
                                TaskStatus::Review => false,
                            }
                    }
                    TaskReviewState::Returned => decided && status != TaskStatus::Review,
                    TaskReviewState::Unspecified => false,
                };
                if !valid || self.summary.is_none() {
                    return Err(invalid());
                }
                Ok(ReviewReport {
                    metadata,
                    refs: report.refs,
                    parent: None,
                })
            })
            .transpose()?;
        let owner_ok = match status {
            TaskStatus::Open => self.owner.is_none(),
            TaskStatus::Claimed => self.owner.is_some(),
            TaskStatus::Review | TaskStatus::Done => true,
        };
        if !owner_ok || (status == TaskStatus::Review && report.is_none()) {
            return Err(invalid());
        }
        Ok(TaskEntry {
            id: TaskId::new(self.id),
            project: self.project,
            title: self.title,
            detail: self.detail,
            depends_on: self.dependencies.into_iter().map(TaskId::new).collect(),
            parent_task_id: self.parents.map(TaskId::new),
            status,
            owner: self.owner.map(AgentId::new),
            creator: self.creator.map(AgentId::new),
            summary: self.summary,
            review: report,
            fields,
            reviews: self.reviews.map(TaskId::new),
            holders: self
                .holders
                .map(StoredHolders::into_holders)
                .unwrap_or(Some(Default::default()))
                .ok_or_else(invalid)?,
            authors: self
                .authors
                .map(StoredHolders::into_holders)
                .unwrap_or(Some(Default::default()))
                .ok_or_else(invalid)?,
        })
    }
}

/// ADR-0189: folds the store's project keys as this node now names projects ([`agora_core::fold_project_id`]: a repository that moved,
/// or a case spelling): the project, its rows, its Review setting, its team, its flow and its waiting transfer, all under the folded id,
/// so the next commit writes them so. Nothing is merged. When two kept keys fold to one, the one that is already the folded id is kept
/// (else the first); another without a team, a flow, a Review setting or a transfer is no longer one of the board's projects, so its
/// cards are set aside (t-6454, reason `project`), never dropped. One that holds any of those stays exactly as it was kept, under its
/// own key, and is returned with the id it folds to, for the log and `agora doctor` ([`former_keys`]). The flag says whether anything
/// was folded or set aside (the store's next commit then rewrites it: [`keep_before_fold`] first).
fn fold_moved(stored: &mut Stored) -> (bool, Vec<(String, String)>) {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for kept in &stored.projects {
        groups
            .entry(agora_core::fold_project_id(kept).into_owned())
            .or_default()
            .push(kept.clone());
    }
    if groups
        .iter()
        .all(|(folded, keys)| keys.len() == 1 && keys[0] == *folded)
    {
        return (false, Vec::new());
    }
    let holds_state = |key: &str| {
        stored.review_off.contains(key)
            || stored.teams.iter().any(|t| t.project() == key)
            || stored.flows.iter().any(|f| f.project() == key)
            || stored.transfers.iter().any(|t| t.project == key)
    };
    let mut renamed: BTreeMap<String, String> = BTreeMap::new();
    let mut aside: BTreeSet<String> = BTreeSet::new();
    let mut left = Vec::new();
    for (folded, keys) in groups {
        let winner = if keys.contains(&folded) {
            folded.clone()
        } else {
            keys[0].clone()
        };
        for key in keys {
            if key == winner {
                if key != folded {
                    renamed.insert(key, folded.clone());
                }
            } else if holds_state(&key) {
                left.push((key, folded.clone()));
            } else {
                aside.insert(key);
            }
        }
    }
    let rename = |key: &mut String| {
        if let Some(folded) = renamed.get(key.as_str()) {
            key.clone_from(folded);
        }
    };
    stored.projects = std::mem::take(&mut stored.projects)
        .into_iter()
        .filter(|key| !aside.contains(key))
        .map(|mut key| {
            rename(&mut key);
            key
        })
        .collect();
    stored.review_off = std::mem::take(&mut stored.review_off)
        .into_iter()
        .map(|mut key| {
            rename(&mut key);
            key
        })
        .collect();
    for row in &mut stored.tasks {
        rename(&mut row.project);
    }
    for team in &mut stored.teams {
        rename(team.project_mut());
    }
    for flow in &mut stored.flows {
        rename(flow.project_mut());
    }
    for transfer in &mut stored.transfers {
        rename(&mut transfer.project);
    }
    (!renamed.is_empty() || !aside.is_empty(), left)
}

/// ADR-0189: the copy of the board's store as it was before its first fold, beside it.
pub(crate) const BEFORE_FOLD: &str = "local-task-boards.json.before-0189";

/// ADR-0189: keeps `bytes` (the store as read, so within [`MAX_BYTES`]) once, before the commit that rewrites the store under folded
/// ids, so a release before this one can be given its store back by hand. Never overwritten: the first copy is the one before any
/// fold. Written as the store is (owner-only, durable, replaced whole); an error when it cannot be, and then the store is not rewritten:
/// the open fails closed on purpose, as it does anyway when that condition (a full disk, a read-only data folder) keeps the store's own
/// commit at the end of the same open from being written. The store stays as it is, and the next open tries again.
fn keep_before_fold(dir: &Path, bytes: &[u8]) -> io::Result<()> {
    let path = dir.join(BEFORE_FOLD);
    match path.symlink_metadata() {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            agora_platform::write_private_durable(&path, bytes)
        }
        Err(e) => Err(e),
    }
}

/// ADR-0189: the projects the board's store in `dir` keeps under a key that is not the id this node now gives them, each with that id:
/// those [`fold_moved`] left because another key already holds the project. Empty when there is no store or it cannot be read (the
/// board's open says that itself).
pub(crate) fn former_keys(dir: &Path) -> Vec<(String, String)> {
    let Ok(bytes) = agora_platform::read_small_regular_file_no_follow(&dir.join(FILE), MAX_BYTES)
    else {
        return Vec::new();
    };
    let Ok(stored) = serde_json::from_slice::<Stored>(&bytes) else {
        return Vec::new();
    };
    stored
        .projects
        .iter()
        .filter_map(|kept| {
            let folded = agora_core::fold_project_id(kept);
            (folded != kept.as_str()).then(|| (kept.clone(), folded.into_owned()))
        })
        .collect()
}

impl LocalBoards {
    pub(super) fn open(
        dir: &Path,
        node: &str,
        configured: &BTreeSet<String>,
        mesh: &mut Mesh,
    ) -> io::Result<Option<Self>> {
        Self::open_with(dir, node, configured, mesh, TEAM_WRITER)
    }

    /// [`Self::open`] with the team writer on or off.
    fn open_with(
        dir: &Path,
        node: &str,
        configured: &BTreeSet<String>,
        mesh: &mut Mesh,
        team_writer: bool,
    ) -> io::Result<Option<Self>> {
        let path = dir.join(FILE);
        let aside = path.with_extension("json.corrupt");
        let missing =
            matches!(path.symlink_metadata(), Err(e) if e.kind() == io::ErrorKind::NotFound);
        if missing && aside.symlink_metadata().is_ok_and(|m| m.is_file()) {
            // ADR-0155: an older node sets aside a store it cannot read (a newer version) and then writes no board. Back on a release
            // that reads it, the store is taken back as it was; one that still cannot be read stays aside, and no board is written.
            std::fs::rename(&aside, &path)?;
            let mut candidate = mesh.clone();
            return match Self::open_present(dir, node, configured, &mut candidate, team_writer) {
                Ok(boards) => {
                    *mesh = candidate;
                    Ok(boards)
                }
                Err(e) => {
                    std::fs::rename(&path, &aside)?;
                    if e.kind() == io::ErrorKind::InvalidData {
                        Ok(None)
                    } else {
                        Err(e)
                    }
                }
            };
        }
        Self::open_present(dir, node, configured, mesh, team_writer)
    }

    fn empty(path: PathBuf, node: &str, projects: BTreeSet<String>) -> Self {
        Self {
            requests: request_keys::RequestKeys::none(&path),
            path,
            node: node.into(),
            projects,
            revision: 0,
            failed: false,
            #[cfg(test)]
            fail_next_write: false,
            #[cfg(test)]
            stop_after_store: false,
            #[cfg(test)]
            fail_store_write: false,
            committed: None,
            committed_rows: BTreeMap::new(),
            row_sizes: BTreeMap::new(),
            row_bytes: 0,
            dirty_rows: BTreeSet::new(),
            removed_rows: BTreeMap::new(),
            transfers: Vec::new(),
            transfer_bytes: 0,
            transfer_reserve: 0,
            transfer_states: BTreeMap::new(),
            handing_over: BTreeSet::new(),
            refusals_seen: BTreeMap::new(),
            dirty_projects: BTreeSet::new(),
            review_off: BTreeSet::new(),
            teams: BTreeMap::new(),
            flows: BTreeMap::new(),
            flow_runs: BTreeMap::new(),
            pauses: Some(pauses::Reasons::new()),
            reports: Some(pauses::Reasons::new()),
            reports_kept: pauses::Reasons::new(),
            flow_notices: flow_notices::Pending::default(),
            history: history::History::new(),
            history_unread: false,
            history_agents_saved: None,
            team_writer: TEAM_WRITER,
            team_events: Vec::new(),
            team_restate: false,
            use_told: agora_mesh::flow_drive::UseTold::default(),
            use_shared: BTreeSet::new(),
            set_aside: Vec::new(),
        }
    }

    /// t-6454: the cards this board's open set aside, said once.
    pub(super) fn take_set_aside(&mut self) -> Vec<Aside> {
        std::mem::take(&mut self.set_aside)
    }

    /// ADR-0155: the first project adopted for its team on a node that has no board starts one, empty and unwritten until the
    /// adoption commits. Never over a store that exists, nor over one an older node set aside (it is taken back at the next start).
    pub(super) fn start_empty(dir: &Path, node: &str) -> io::Result<Self> {
        let path = dir.join(FILE);
        for taken in [&path, &path.with_extension("json.corrupt")] {
            match taken.symlink_metadata() {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
                Err(e) => return Err(e),
            }
        }
        Ok(Self::empty(path, node, BTreeSet::new()))
    }

    fn open_present(
        dir: &Path,
        node: &str,
        configured: &BTreeSet<String>,
        mesh: &mut Mesh,
        team_writer: bool,
    ) -> io::Result<Option<Self>> {
        // ADR-0189: the projects Review is on for, as this node names them now.
        let configured: &BTreeSet<String> = &configured
            .iter()
            .map(|p| agora_core::fold_project_id(p).into_owned())
            .collect();
        let mut boards = Self::empty(dir.join(FILE), node, configured.clone());
        boards.team_writer = team_writer;
        match agora_platform::read_small_regular_file_no_follow(&boards.path, MAX_BYTES) {
            Ok(bytes) => {
                // t-15500: a row of the team section this node cannot read is set aside, not the whole board.
                let (mut stored, team_aside) = team_aside::read(&bytes).ok_or_else(invalid)?;
                let (folded, left) = fold_moved(&mut stored);
                if folded {
                    keep_before_fold(dir, &bytes).map_err(|e| {
                        // Operational log, not UI text: says why the board is refused for this run.
                        crate::log_line!(
                            "local board: not opened: the copy of its store from before the project ids were folded ({BEFORE_FOLD}) could not be written ({e}); the board's folder is full or not writable. The store is kept as it is; the next start tries again"
                        );
                        // Never `InvalidData`, which would set a store that reads aside as damaged.
                        let kind = match e.kind() {
                            io::ErrorKind::InvalidData => io::ErrorKind::Other,
                            kind => kind,
                        };
                        io::Error::new(kind, format!("{BEFORE_FOLD} not written: {e}"))
                    })?;
                }
                for (kept, now) in left {
                    // Operational log, not UI text; `agora doctor` says it too (`board-project-former-id`).
                    crate::log_line!(
                        "local board: project {kept} is kept under that id: it is now {now}, which the board already holds"
                    );
                }
                let version_ok = match stored.version {
                    VERSION => {
                        stored.review_off.is_empty()
                            && stored.teams.is_empty()
                            && !stored.tasks.iter().any(Row::has_provenance)
                    }
                    VERSION_2 => stored.review_off.is_subset(&stored.projects),
                    VERSION_3 => {
                        stored.review_off.is_subset(&stored.projects)
                            && !stored.tasks.iter().any(Row::has_transfer_state)
                    }
                    VERSION_4 | VERSION_5 | VERSION_6 | VERSION_7 | VERSION_8 | VERSION_9 => {
                        stored.review_off.is_subset(&stored.projects)
                    }
                    _ => false,
                };
                if !version_ok || stored.node != node || stored.revision == 0 {
                    return Err(invalid());
                }
                boards.teams = teams::restore(stored.teams.clone())?;
                // A grant is kept only in a store at its version.
                if teams::any_grant(&boards.teams) && stored.version < VERSION_3 {
                    return Err(invalid());
                }
                // A flow, likewise (ADR-0169), with what it has done.
                if teams::any_flow(&boards.teams) && stored.version < VERSION_5 {
                    return Err(invalid());
                }
                // Specialists only at their version or later; at VERSION_7 always some.
                let specialists = boards
                    .teams
                    .values()
                    .any(|t| t.definitions().next().is_some());
                if (stored.version == VERSION_7 && !specialists)
                    || (specialists && stored.version < VERSION_7)
                {
                    return Err(invalid());
                }
                // Several flows (ADR-0169 Amendment D) only at their version, and that version only for them.
                let several_cards = stored.flows.iter().any(flows::StoredFlow::has_others);
                if (stored.version == VERSION_9) != several_cards
                    || (stored.version != VERSION_9
                        && (stored.version == VERSION_8) != teams::any_flows(&boards.teams))
                {
                    return Err(invalid());
                }
                boards.flows = flows::restore_keeping_check(stored.flows.clone(), &boards.teams)?;
                boards.pauses = pauses::WHY_REFUSED.restore(&boards.path, &mut boards.flows);
                boards.reports = pauses::OF_REPORTS.restore(&boards.path, &mut boards.flows);
                boards.reports_kept = pauses::OF_REPORTS.of(&boards.flows);
                boards.flow_notices = flow_notices::Pending::open(&boards.path, &stored.flows);
                if !boards.teams.keys().all(|p| stored.projects.contains(p)) {
                    return Err(invalid());
                }
                // A project the owner turned Review on for since is a Review board again.
                boards.review_off = stored.review_off.difference(configured).cloned().collect();
                // ADR-0156 slice 3 (agora-ac F1): a checkpoint is its holder's advisory record, not board state. One this release would
                // not have written (bounds since narrowed, a claim changed past it) is dropped, and the board opens as it would without
                // it; the commit at the end of opening writes the store without it. The row's own checks stay strict.
                for row in &mut stored.tasks {
                    if row
                        .checkpoint
                        .as_ref()
                        .is_some_and(|checkpoint| checkpoint.restore(row).is_err())
                    {
                        row.checkpoint = None;
                    }
                    // So is a transfer record or a receipt list this release would not have written: a receipt only makes a retry
                    // replay, and a retry without it is refused at the claim revision that moved on.
                    task_transfers::keep_valid(row);
                }
                // t-6454: a row this node cannot read is set aside, not the whole board.
                let (mut kept, mut tasks, aside) = Self::sort_rows(
                    stored.next,
                    &stored.projects,
                    std::mem::take(&mut stored.tasks),
                    node,
                    stored.revision,
                    stored.version,
                    mesh.limits(),
                    true,
                )?;
                // ADR-0155: a store written before the team writer was on does not say who held its cards. Once it is on, every such card
                // counts as held by every agent, so none may review it (fail closed, once: the next write keeps it so).
                if team_writer && stored.version == VERSION {
                    for task in &mut tasks {
                        task.holders = agora_mesh::broker::Holders::new([], true);
                    }
                }
                // Older writers did not record completion order. Use the order found on disk
                // as the best available starting point, including after a downgrade.
                for (position, row) in kept.iter_mut().enumerate() {
                    row.done_position = (row.state == State::Done).then_some(position);
                }
                boards.committed_rows = kept.into_iter().map(|row| (row.id.clone(), row)).collect();
                boards.flow_runs = boards.flow_runs_now();
                // A flow's steps in a card's history are in a file beside the store (t-6661), read only for a card that opened.
                let read = history::read(
                    &boards.path,
                    &boards.committed_rows,
                    &mut boards.history_agents_saved,
                );
                boards.history_unread = read.is_none();
                boards.history = read.unwrap_or_default();
                boards.committed = Some(ring::digest::digest(&ring::digest::SHA256, &bytes));
                boards.revision = stored.revision;
                // ADR-0208: before the commit below, so that no revision is reached twice.
                boards.requests = request_keys::RequestKeys::read(&boards.path, stored.revision);
                boards.projects.extend(stored.projects);
                boards.restore_transfers(stored.transfers, mesh)?;
                // A team is written where its board is: a project handed over has none here.
                if boards
                    .teams
                    .keys()
                    .any(|p| boards.board_state(p) == LocalTaskBoardState::Promoted)
                {
                    return Err(invalid());
                }
                mesh.import_tasks(stored.next, &tasks);
                boards.settle_restored_checks(&tasks, super::now_ms());
                for (project, team) in &boards.teams {
                    mesh.install_team(project, team.clone());
                }
                if !team_aside.is_empty() {
                    let copy = team_aside::keep(
                        dir,
                        stored.revision,
                        super::now_ms(),
                        &bytes,
                        &team_aside,
                    )
                    .map_err(|cause| {
                        let projects = boards.projects.union(configured).cloned().collect();
                        AsideNotKept::error(projects, cause)
                    })?;
                    for row in &team_aside {
                        // Operational log, not UI text; `agora doctor` says it too (`board-team-aside`).
                        crate::log_line!(
                            "local board: set aside a team row of project {} (member {:?}, field {:?}); the store as it was is kept in {copy}",
                            team_aside::shown(&row.project),
                            team_aside::shown(&row.member),
                            team_aside::shown(&row.field)
                        );
                    }
                }
                if !aside.is_empty() {
                    // Kept before the commit below writes the store without them; a crash in between sets the same rows aside again.
                    let rows = aside
                        .iter()
                        .map(|(row, reason)| {
                            serde_json::to_value(row)
                                .map(|row| (row, *reason))
                                .map_err(|_| invalid())
                        })
                        .collect::<io::Result<Vec<_>>>()?;
                    rows_aside::keep(dir, stored.revision, super::now_ms(), &rows, MAX_BYTES)
                        .map_err(|cause| {
                            let projects = boards.projects.union(configured).cloned().collect();
                            AsideNotKept::error(projects, cause)
                        })?;
                    for (row, reason) in aside {
                        boards
                            .removed_rows
                            .insert(row.id.clone(), row.project.clone());
                        boards.set_aside.push(Aside {
                            holder: (row.state == State::Claimed).then_some(row.owner).flatten(),
                            id: row.id,
                            project: row.project,
                            reason,
                        });
                    }
                }
            }
            Err(e)
                if e.kind() == io::ErrorKind::NotFound
                    && (configured.is_empty()
                        || boards.path.with_extension("json.corrupt").exists()) =>
            {
                return Ok(None);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        for project in &boards.projects {
            if boards.board_state(project) == LocalTaskBoardState::Promoted {
                continue;
            }
            if boards.review_off.contains(project) {
                mesh.enable_durable_board(project);
            } else {
                mesh.enable_review(project);
            }
        }
        boards.commit(mesh)?;
        Ok(Some(boards))
    }

    /// The store's rows, sorted (t-6454): those that open (as rows and as tasks) and those set aside with a reason word ([`Aside`]),
    /// each list in the store's order. Only what makes the whole store unreadable is an error: its next number or its count of rows.
    /// A row that fails its own checks is set aside, and so is every row whose parent or dependency is not among those that open, until
    /// none is left; no link is rewritten. Rows sharing an id are all set aside, as neither is known to be the right one.
    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    fn sort_rows(
        next: u64,
        projects: &BTreeSet<String>,
        mut rows: Vec<Row>,
        writer: &str,
        revision: u64,
        version: u32,
        limits: Limits,
        enforce_count: bool,
    ) -> io::Result<(Vec<Row>, Vec<TaskEntry>, Vec<(Row, &'static str)>)> {
        if next == 0 || next >= super::MAX_FIRST_ID || (enforce_count && rows.len() > MAX_TASKS) {
            return Err(invalid());
        }
        let closed: BTreeSet<String> = rows
            .iter_mut()
            .filter_map(|row| row.finish_archived_review().then(|| row.id.clone()))
            .collect();
        let mut seen = BTreeMap::<&str, usize>::new();
        for row in &rows {
            *seen.entry(row.id.as_str()).or_default() += 1;
        }
        let reasons: Vec<Option<&'static str>> = rows
            .iter()
            .map(|row| {
                if !projects.contains(&row.project) {
                    Some("project")
                } else if row.title.len() > limits.max_title_bytes
                    || row.detail.len() > limits.max_body_bytes
                    || row
                        .summary
                        .as_ref()
                        .is_some_and(|summary| summary.len() > limits.max_body_bytes)
                    || row.review.as_ref().is_some_and(|review| {
                        limits
                            .check_content(row.summary.as_deref().unwrap_or_default(), &review.refs)
                            .is_err()
                    })
                    || row.dependencies.len() > limits.max_depends_on
                {
                    Some("limits")
                } else if row
                    .assignment_revision
                    .is_some_and(|assigned| assigned == 0 || assigned > revision)
                {
                    Some("claim")
                } else if row
                    .anchor
                    .as_ref()
                    .is_some_and(|anchor| !valid_anchor(writer, anchor))
                {
                    Some("anchor")
                } else if task_number(&row.id).is_none_or(|id| id >= next) {
                    Some("number")
                } else if seen.get(row.id.as_str()).is_some_and(|n| *n > 1) {
                    Some("duplicate")
                } else if row.clone().into_entry().is_err() {
                    Some("entry")
                } else if version < VERSION_6
                    && row.has_person_finish()
                    && !closed.contains(&row.id)
                {
                    // A card a person finished is written only at VERSION_6 (t-6360): below it, such a row is damaged (t-6622).
                    Some("version")
                } else {
                    None
                }
            })
            .collect();
        let mut reasons = reasons;
        let present: BTreeSet<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        // A link must name a card that opens, of the same project and made before it; setting one aside may take others with it.
        loop {
            let open: BTreeMap<&str, &str> = rows
                .iter()
                .zip(&reasons)
                .filter(|(_, reason)| reason.is_none())
                .map(|(row, _)| (row.id.as_str(), row.project.as_str()))
                .collect();
            let mut changed = false;
            for (row, reason) in rows.iter().zip(reasons.iter_mut()) {
                if reason.is_some() {
                    continue;
                }
                let own = task_number(&row.id).ok_or_else(invalid)?;
                if row.parents.iter().chain(&row.dependencies).any(|linked| {
                    // A done card waits on nothing: the card it names may be one retention removed (the older done cards go once a
                    // project has more than `KEEP_DONE`), so a link to an id the store does not hold at all is kept for a done row, as
                    // the board kept it in memory; the id must still be an earlier one. A link to a card the store holds but sets aside
                    // is still a reason to set the row aside.
                    let removed = row.state == State::Done && !present.contains(linked.as_str());
                    if removed {
                        return task_number(linked).is_none_or(|id| id >= own);
                    }
                    open.get(linked.as_str()) != Some(&row.project.as_str())
                        || task_number(linked).is_none_or(|id| id >= own)
                }) {
                    *reason = Some("link");
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut kept = Vec::new();
        let mut entries = Vec::new();
        let mut aside = Vec::new();
        for (row, reason) in rows.into_iter().zip(reasons) {
            match reason {
                Some(reason) => aside.push((row, reason)),
                None => {
                    entries.push(row.clone().into_entry()?);
                    kept.push(row);
                }
            }
        }
        Ok((kept, entries, aside))
    }

    /// The plain board uses the same row format and bounds, but has no Review or team. A damaged
    /// kept-tasks file is set aside whole, so none of its rows may be silently dropped.
    pub(super) fn read_plain_rows(
        next: u64,
        rows: Vec<Row>,
        node: &str,
        revision: u64,
        limits: Limits,
    ) -> io::Result<Vec<TaskEntry>> {
        let projects = rows.iter().map(|row| row.project.clone()).collect();
        let (_, entries, aside) = Self::sort_rows(
            next, &projects, rows, node, revision, VERSION_8, limits, true,
        )?;
        if !aside.is_empty()
            || entries
                .iter()
                .any(|entry| entry.status == TaskStatus::Review || entry.review.is_some())
        {
            return Err(invalid());
        }
        Ok(entries)
    }

    /// The plain writer keeps every row its strict reader will open at the next start. A bad
    /// row and cards depending on it are left out with their IDs and reason words for the log.
    pub(super) fn writable_plain_rows(
        next: u64,
        rows: Vec<Row>,
        node: &str,
        revision: u64,
        limits: Limits,
    ) -> io::Result<(Vec<Row>, PlainAside)> {
        let (candidate, refused): (Vec<_>, Vec<_>) = rows
            .into_iter()
            .partition(|row| row.state != State::Review && row.review.is_none());
        let mut aside: Vec<_> = refused.into_iter().map(|row| (row.id, "review")).collect();
        let projects = candidate.iter().map(|row| row.project.clone()).collect();
        let (kept, _, damaged) = Self::sort_rows(
            next, &projects, candidate, node, revision, VERSION_8, limits, false,
        )?;
        aside.extend(damaged.into_iter().map(|(row, reason)| (row.id, reason)));
        aside.sort();
        Ok((kept, aside))
    }

    /// t-18156: the general release at departure can open the cards before the queue events
    /// are handled. Record only the claims it actually opens, with that same board write.
    pub(super) fn release_ending(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        agent: &AgentId,
        dropped: &BTreeMap<String, (crate::task_dispatch::DispatchAnchor, [u8; 32])>,
    ) -> Result<(), agora_protocol::Error> {
        self.mutate_and_commit(
            mesh,
            project,
            None,
            |m| {
                m.release_agent_claims(agent);
                Ok(())
            },
            |board, candidate| {
                let mut undo = Vec::new();
                for (task, (anchor, flow)) in dropped {
                    if anchor.project == project
                        && board.assignment_is_current(task, anchor.revision)
                        && board
                            .committed_rows
                            .get(task)
                            .and_then(|r| r.owner.as_deref())
                            == Some(agent.as_str())
                        && candidate
                            .board_task(project, task)
                            .is_ok_and(|t| t.status == TaskStatus::Open)
                    {
                        undo.extend(board.record_dropped_give(task, flow, crate::grants::now_ms()));
                    }
                }
                let mut result = board.commit_project(project, candidate, None);
                // After leave the in-memory claim is gone. Retry a transient refusal here while
                // this candidate and the exact claim still stand, never a frozen board.
                if result.is_err() && !undo.is_empty() && !board.failed {
                    result = board.commit_project(project, candidate, None);
                }
                if result.is_err() {
                    for lines in undo {
                        board.undo_history(lines);
                    }
                }
                result
            },
        )
    }

    pub(super) fn mutate<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        self.mutate_with_anchor(mesh, project, None, change)
    }

    /// ADR-0163 (t-6186): a person's edit of this node's own board, made only when every card it changes reads back as this store reads
    /// it at its next start ([`Row::into_entry`]). A shape the store cannot keep is refused here (`protocol.invalid_message`
    /// `field=edit`), never written for a restart to set the whole board aside.
    pub(super) fn mutate_readable<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        self.mutate(mesh, project, |m| {
            let answer = change(m)?;
            m.finish_closed_reviews(project);
            Self::check_readable(m)?;
            Ok(answer)
        })
    }

    fn check_readable(m: &Mesh) -> Result<(), agora_protocol::Error> {
        let (_, changed) = m.staged_task_rows();
        if changed
            .into_iter()
            .any(|task| Row::from_entry(task).into_entry().is_err())
        {
            return Err(agora_protocol::Error::new(
                agora_protocol::ErrorCode::ProtocolInvalidMessage,
            )
            .with("field", "edit"));
        }
        Ok(())
    }

    /// ADR-0208: the card `change` makes for `request` ([`request_keys::request_of`]), or the one it already made. As
    /// [`Self::mutate_readable`], with the request written before the card.
    pub(super) fn create_once(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        request: &str,
        now_ms: u64,
        change: impl FnOnce(&mut Mesh) -> Result<String, agora_protocol::Error>,
    ) -> Result<String, agora_protocol::Error> {
        if !self.project_writable(project) {
            return Err(super::board_unavailable(project));
        }
        if let Some(task) = self.requests.known(request, now_ms) {
            return Ok(task.to_owned());
        }
        let made = std::cell::RefCell::new(String::new());
        self.mutate_and_commit(
            mesh,
            project,
            None,
            |m| {
                let task = change(m)?;
                Self::check_readable(m)?;
                made.borrow_mut().clone_from(&task);
                Ok(task)
            },
            |board, candidate| {
                let revision = board.revision.checked_add(1).ok_or_else(invalid)?;
                board
                    .requests
                    .add(request, &made.borrow(), revision, now_ms)
                    .map_err(NotSaved::of)?;
                let committed = board.commit_project(project, candidate, None);
                // A frozen board does not know what its store holds: the next open reads the revision and decides.
                if committed.is_err() && !board.failed {
                    board.requests.drop_failed(request);
                }
                committed
            },
        )
    }

    pub(super) fn mutate_with_anchor<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        anchor: Option<&AnchorEdit>,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        self.mutate_and_commit(mesh, project, anchor, change, |board, candidate| {
            board.commit_project(project, candidate, anchor)
        })
    }

    fn mutate_and_commit<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        anchor: Option<&AnchorEdit>,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
        commit: impl FnOnce(&mut Self, &Mesh) -> io::Result<()>,
    ) -> Result<T, agora_protocol::Error> {
        if !self.project_writable(project) {
            return Err(super::board_unavailable(project));
        }
        let (candidate, answer) = {
            let mut active = mesh.lock().unwrap_or_else(|e| e.into_inner());
            let mut candidate = active.stage_project_tasks(project);
            let before = candidate.task_revision();
            let answer = change(&mut candidate)?;
            if candidate.task_revision() == before {
                return Ok(answer);
            }
            let (relocked, checked) =
                self.trim_and_check_or_make_room(mesh, active, project, &mut candidate, anchor);
            active = relocked;
            checked?;
            active.reserve_staged_task_ids(&candidate);
            (candidate, answer)
        };
        commit(self, &candidate).map_err(|e| self.unwritten(project, &e))?;
        mesh.lock()
            .unwrap_or_else(|e| e.into_inner())
            .publish_project_tasks(project, candidate);
        Ok(answer)
    }

    pub(super) fn mutate_handoff<T>(
        &mut self,
        mesh: &Mutex<Mesh>,
        project: &str,
        sender: &AgentId,
        anchor: Option<&AnchorEdit>,
        change: impl FnOnce(&mut Mesh) -> Result<T, agora_protocol::Error>,
    ) -> Result<T, agora_protocol::Error> {
        if !self.project_writable(project) {
            return Err(super::board_unavailable(project));
        }
        let (candidate, answer) = {
            let mut active = mesh.lock().unwrap_or_else(|e| e.into_inner());
            let mut candidate = active.stage_project_handoff(project, sender);
            let before = candidate.task_revision();
            let answer = change(&mut candidate)?;
            if candidate.task_revision() == before {
                return Ok(answer);
            }
            let (relocked, checked) =
                self.trim_and_check_or_make_room(mesh, active, project, &mut candidate, anchor);
            active = relocked;
            checked?;
            active
                .reserve_staged_handoff(&candidate, sender)
                .map_err(|error| error.to_error(&active.limits()))?;
            (candidate, answer)
        };
        let persisted = self.commit_project(project, &candidate, anchor);
        let mut active = mesh.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = persisted {
            active.release_staged_handoff();
            return Err(self.unwritten(project, &e));
        }
        active.publish_project_handoff(project, candidate);
        Ok(answer)
    }

    /// Retention, then the store's bound: the project's done cards beyond [`KEEP_DONE`] go, and when the bound would still refuse the
    /// change, fewer are kept ([`KEEP_DONE_WHEN_FULL`]) before `board.full` is said. Never removed: a card this change touched, a card
    /// the project's flow run names (its task or review task), and nothing at all while a promotion of the project waits for its
    /// outcome. A card that answered a transfer (its receipts, which make a retried transfer replay its result) is kept too, except
    /// at the last step (keep 0): a receipt is advisory, and without it a retry is refused at the claim revision that moved on.
    fn trim_and_check(
        &self,
        project: &str,
        candidate: &mut Mesh,
        anchor: Option<&AnchorEdit>,
    ) -> Result<(), agora_protocol::Error> {
        if self.transfer_pending(project) {
            return self.check_capacity(project, candidate, anchor);
        }
        let (_, changed) = candidate.staged_task_rows();
        let mut touched: BTreeSet<TaskId> = changed.into_iter().map(|t| t.id).collect();
        touched.extend(self.flow_run_cards(project));
        let protect = self.with_receipts(project, touched.clone());
        let done_at = |id: &TaskId| self.done_at(id);
        candidate.trim_done(project, KEEP_DONE, &protect, done_at);
        let mut checked = self.check_capacity(project, candidate, anchor);
        for keep in KEEP_DONE_WHEN_FULL {
            if checked.is_ok() {
                break;
            }
            let kept = if keep == 0 { &touched } else { &protect };
            candidate.trim_done(project, keep, kept, done_at);
            checked = self.check_capacity(project, candidate, anchor);
        }
        checked
    }

    /// The cards the project's flow runs name (each one's task and review task): retention never removes them.
    fn flow_run_cards(&self, project: &str) -> Vec<TaskId> {
        self.flows
            .get(project)
            .into_iter()
            .flat_map(|runs| runs.values())
            .flat_map(flows::FlowRuns::held)
            .map(|id| TaskId::new(id.as_str()))
            .collect()
    }

    /// `kept` and the project's cards that answered a transfer: their receipts make a retried transfer replay its result.
    fn with_receipts(&self, project: &str, mut kept: BTreeSet<TaskId>) -> BTreeSet<TaskId> {
        kept.extend(
            self.committed_rows
                .values()
                .filter(|row| row.project == project && row.transfer_receipts.is_some())
                .map(|row| TaskId::new(row.id.as_str())),
        );
        kept
    }

    /// The position in completion order (retention removes the oldest first).
    fn done_at(&self, id: &TaskId) -> u64 {
        self.committed_rows
            .get(id.as_str())
            .and_then(|row| row.done_position)
            .map_or(u64::MAX, |position| position as u64)
    }

    /// t-6718: `project`'s change would still refuse with `board.full` after its own done cards were trimmed, and the store is full of
    /// other projects' done cards. Each other project of this board (writable, no promotion waiting) is trimmed to `keep` done cards by
    /// the same rule (never a card its flow run names, one a card not done needs, or one with transfer receipts) in a commit of
    /// its own, said to the hub as `remove_task_id` like any retention. Whether any card went.
    fn trim_other_projects(&mut self, mesh: &Mutex<Mesh>, project: &str, keep: usize) -> bool {
        let others: Vec<String> = self
            .projects
            .iter()
            .filter(|other| {
                other.as_str() != project
                    && self.project_writable(other)
                    && !self.transfer_pending(other)
            })
            .cloned()
            .collect();
        let mut any = false;
        for other in others {
            let mut candidate = mesh
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .stage_project_tasks(&other);
            let protect =
                self.with_receipts(&other, self.flow_run_cards(&other).into_iter().collect());
            let gone = candidate.trim_done(&other, keep, &protect, |id| self.done_at(id));
            if gone.is_empty() || self.commit_project(&other, &candidate, None).is_err() {
                continue;
            }
            mesh.lock()
                .unwrap_or_else(|e| e.into_inner())
                .publish_project_tasks(&other, candidate);
            any = true;
        }
        any
    }

    /// [`Self::trim_and_check`], and when the store is still full for `project`, the other projects' done cards are trimmed once, to
    /// [`KEEP_DONE_WHEN_FULL`]`[0]` (what a project keeps), and the check is made again. Never to 0: wiping the done history of a
    /// project nobody touched is the maintainer's to decide (decisions.md item 42). The guard is let go while they are.
    fn trim_and_check_or_make_room<'a>(
        &mut self,
        mesh: &'a Mutex<Mesh>,
        mut active: std::sync::MutexGuard<'a, Mesh>,
        project: &str,
        candidate: &mut Mesh,
        anchor: Option<&AnchorEdit>,
    ) -> (
        std::sync::MutexGuard<'a, Mesh>,
        Result<(), agora_protocol::Error>,
    ) {
        candidate.finish_closed_reviews(project);
        let mut checked = self.trim_and_check(project, candidate, anchor);
        if matches!(&checked, Err(e) if e.code == agora_protocol::ErrorCode::BoardFull) {
            drop(active);
            let trimmed = self.trim_other_projects(mesh, project, KEEP_DONE_WHEN_FULL[0]);
            active = mesh.lock().unwrap_or_else(|e| e.into_inner());
            if trimmed {
                checked = self.trim_and_check(project, candidate, anchor);
            }
        }
        (active, checked)
    }

    /// Compute the encoded size from the existing rows and the few rows
    /// edited by this command, before claiming any ID or rate-window slot.
    fn check_capacity(
        &self,
        project: &str,
        candidate: &Mesh,
        anchor: Option<&AnchorEdit>,
    ) -> Result<(), agora_protocol::Error> {
        let (next, changed) = candidate.staged_task_rows();
        let unavailable = |_| super::board_unavailable(project);
        let mut count = self.row_sizes.len();
        let mut bytes = self.row_bytes;
        // Rows of this project that retention removed from the candidate leave the store.
        for row in self.committed_rows.values() {
            if row.project == project && !candidate.has_task(&row.id) {
                count = count.saturating_sub(1);
                bytes = bytes.saturating_sub(self.row_sizes.get(&row.id).copied().unwrap_or(0));
            }
        }
        for task in changed {
            if let Some(size) = self.row_sizes.get(task.id.as_str()) {
                bytes = bytes.saturating_sub(*size);
            } else {
                count += 1;
            }
            bytes += serde_json::to_vec(&self.row_with_anchor(task, anchor))
                .map_err(unavailable)?
                .len();
        }
        let header = Stored {
            version: VERSION_2,
            node: self.node.clone(),
            revision: self.revision.saturating_add(1),
            next,
            projects: self.projects.clone(),
            tasks: Vec::new(),
            transfers: Vec::new(),
            review_off: self.review_off.clone(),
            teams: teams::store(&self.teams),
            flows: flows::store(&self.flows),
        };
        let empty = serde_json::to_vec(&header).map_err(unavailable)?.len();
        // The header includes the two brackets delimiting the empty rows.
        let total =
            empty + bytes + count.saturating_sub(1) + self.transfer_bytes + self.transfer_reserve;
        if count > MAX_TASKS {
            Err(agora_protocol::Error::board_full(
                project,
                agora_protocol::board_limit::STORE_CARDS,
                count,
                MAX_TASKS,
            ))
        } else if total as u64 > MAX_BYTES {
            Err(agora_protocol::Error::board_full(
                project,
                agora_protocol::board_limit::STORE_BYTES,
                total,
                MAX_BYTES as usize,
            ))
        } else {
            Ok(())
        }
    }

    fn row_with_anchor(&self, task: TaskEntry, edit: Option<&AnchorEdit>) -> Row {
        let mut row = Row::from_entry(task);
        if !self.team_writer {
            row.reviews = None;
            row.holders = None;
            row.authors = None;
        }
        let before = self.committed_rows.get(&row.id);
        if let Some(before) = before {
            if row.state == State::Done {
                row.done_position = before.done_position;
            }
            // A card's last transfer and its receipts outlive its claims.
            row.last_transfer.clone_from(&before.last_transfer);
            row.transfer_receipts.clone_from(&before.transfer_receipts);
            let same_assignment = row.owner == before.owner && row.state == before.state;
            let review_transition = matches!(
                (before.state, row.state),
                (State::Claimed, State::Review)
                    | (State::Review, State::Done)
                    | (State::Review, State::Open)
            );
            if same_assignment || review_transition {
                row.anchor.clone_from(&before.anchor);
            }
            if same_assignment && row.state == State::Claimed {
                row.assignment_revision = before.assignment_revision;
                // A checkpoint stays while the claim it was written under does.
                row.checkpoint.clone_from(&before.checkpoint);
            }
            // A direct agent report on a board without Review keeps its assignment's revision. Reopen or another claimant clears it.
            if row.state == State::Done
                && row.owner.is_some()
                && row.owner == before.owner
                && matches!(before.state, State::Claimed | State::Done)
                && self.without_review(&row.project)
            {
                row.assignment_revision = before.assignment_revision;
            }
        }
        let (assign, stamp) = match edit {
            Some(AnchorEdit::Assign {
                task,
                owner,
                anchor,
            }) => (Some((task, owner, anchor)), None),
            Some(AnchorEdit::Transfer {
                task,
                owner,
                anchor,
                stamp,
            }) => (Some((task, owner, anchor)), Some(stamp)),
            _ => (None, None),
        };
        match (assign, edit) {
            (Some((task, owner, anchor)), _)
                if *task == row.id
                    && matches!(row.state, State::Claimed)
                    && row.owner.as_deref() == Some(owner.as_str())
                    && !before.is_some_and(|before| {
                        before.state == row.state && before.owner == row.owner
                    }) =>
            {
                row.anchor = anchor
                    .as_ref()
                    .filter(|anchor| anchor.agent_id == format!("{}/{}", self.node, owner.as_str()))
                    .map(Message::encode_to_vec)
                    .filter(|bytes| valid_anchor(&self.node, bytes));
                row.assignment_revision = Some(self.revision.saturating_add(1));
                if let Some(stamp) = stamp {
                    task_transfers::stamp(&mut row, stamp, self.revision.saturating_add(1));
                }
            }
            (_, Some(AnchorEdit::Restore { task, previous }))
                if *task == row.id && matches!(row.state, State::Open) =>
            {
                row.anchor.clone_from(previous);
                // agora-ac F1: a transfer whose claim is given back no longer stands. A retry is refused at the claim revision instead
                // of replaying a move the board no longer holds; its record stays as history.
                if let Some(given_back) = before.and_then(|b| b.assignment_revision) {
                    task_transfers::drop_receipt(&mut row, given_back);
                }
                row.assignment_revision = None;
            }
            _ => {}
        }
        row
    }

    /// The node that writes this board (ADR-0095 Amendment A: a dispatch bound to a local card names it).
    pub(super) fn writer(&self) -> &str {
        &self.node
    }

    pub(super) fn previous_assignment(&self, task: &str) -> (u64, Option<Vec<u8>>) {
        (
            self.revision.saturating_add(1),
            self.committed_rows
                .get(task)
                .and_then(|row| row.anchor.clone()),
        )
    }

    pub(super) fn assignment_is_current(&self, task: &str, revision: u64) -> bool {
        self.committed_rows.get(task).is_some_and(|row| {
            row.state == State::Claimed && row.assignment_revision == Some(revision)
        })
    }

    /// t-15681: the number of the claim that holds `task` now, or that it was reported under, if there is one.
    pub(super) fn claim_revision(&self, project: &str, task: &str) -> Option<u64> {
        self.committed_rows
            .get(task)
            .filter(|row| row.project == project && row.state != State::Open && row.owner.is_some())
            .and_then(|row| row.assignment_revision)
    }

    #[cfg(test)]
    pub(super) fn said_of_reports(&self, project: &str) -> Vec<String> {
        let flows = self.flows.get(project);
        flows
            .into_iter()
            .flat_map(BTreeMap::values)
            .flat_map(flows::FlowRuns::rows)
            .filter_map(|rt| rt.said_of_report())
            .collect()
    }

    /// The same claim this run assigned produced the card's report. In Review the board keeps no claim number: the report's own number
    /// says which it is (Amendment F, [`Mesh::flow_send_back`]), also when the run knows no number of the claim, of a card handed on and
    /// reported before it looked (t-17882).
    pub(super) fn flow_report_is_current(
        &self,
        project: &str,
        task: &str,
        revision: Option<u64>,
    ) -> bool {
        let review_on = !self.without_review(project);
        self.committed_rows.get(task).is_some_and(|row| {
            row.project == project
                && row.owner.is_some()
                && if review_on {
                    row.state == State::Review
                } else {
                    row.state == State::Done
                        && revision.is_some()
                        && row.assignment_revision == revision
                }
        })
    }

    fn commit_project(
        &mut self,
        project: &str,
        mesh: &Mesh,
        anchor: Option<&AnchorEdit>,
    ) -> io::Result<()> {
        let (next, entries) = mesh.export_tasks();
        let removed: Vec<String> = self
            .committed_rows
            .values()
            .filter(|row| row.project == project && !mesh.has_task(&row.id))
            .map(|row| row.id.clone())
            .collect();
        let rows = self
            .committed_rows
            .values()
            .filter(|row| row.project != project)
            .cloned()
            .chain(
                entries
                    .into_iter()
                    .map(|task| self.row_with_anchor(task, anchor)),
            )
            .collect();
        self.commit_rows(next, rows)?;
        let (_, changed) = mesh.staged_task_rows();
        self.dirty_rows
            .extend(changed.into_iter().map(|row| row.id.as_str().to_owned()));
        for id in removed {
            self.dirty_rows.remove(&id);
            self.removed_rows.insert(id, project.to_owned());
        }
        Ok(())
    }

    pub(super) fn take_public_events(&mut self, full: bool) -> Vec<Body> {
        if !full
            && self.dirty_rows.is_empty()
            && self.removed_rows.is_empty()
            && self.dirty_projects.is_empty()
            && self.team_events.is_empty()
            && !self.team_restate
        {
            return Vec::new();
        }
        let mut events = Vec::new();
        let review_off = &self.review_off;
        let event = |project: &str, revision: u64, state: LocalTaskBoardState, task| {
            Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
                // t-6238: a state statement says whether the board holds the project's team alone (adopted for its team, Review off,
                // ADR-0155), so the window shows it as the project's one board; a card's change carries no flag.
                team_only: state != LocalTaskBoardState::Unspecified
                    && review_off.contains(project),
                project_id: project.to_owned(),
                revision,
                state: state as i32,
                task,
            })
        };
        for project in &self.projects {
            if !full && !self.dirty_projects.contains(project) {
                continue;
            }
            let (state, revision) = self
                .transfer_states
                .get(project)
                .copied()
                .unwrap_or((LocalTaskBoardState::Writable, self.revision));
            if state == LocalTaskBoardState::Frozen {
                // A frozen board can only restate cards that were committed
                // before the freeze. Send those at the preceding revision.
                events.extend(
                    self.committed_rows
                        .values()
                        .filter(|row| row.project == *project)
                        .map(|row| {
                            event(
                                project,
                                revision - 1,
                                LocalTaskBoardState::Unspecified,
                                Some(Task::Upsert(self.public_row(row))),
                            )
                        }),
                );
            }
            events.push(event(project, revision, state, None));
        }
        let first = events.len();
        events.extend(
            self.committed_rows
                .values()
                .filter(|row| {
                    self.board_state(&row.project) == LocalTaskBoardState::Writable
                        && (full
                            || self.dirty_projects.contains(&row.project)
                            || self.dirty_rows.contains(&row.id))
                })
                .map(|row| {
                    event(
                        &row.project,
                        self.revision,
                        LocalTaskBoardState::Unspecified,
                        Some(Task::Upsert(self.public_row(row))),
                    )
                }),
        );
        // A decision closes the flow report and updates the work together. Keep that order on the wire too,
        // so even a window that draws between the two rows never asks for a second decision.
        events[first..].sort_by_key(|event| !matches!(event,
            Body::LocalTaskBoardChanged(LocalTaskBoardChanged {task: Some(Task::Upsert(row)), ..})
                if row.done && row.reviews.is_some() && row.fields.as_ref().is_some_and(|f| f.created_by == Mesh::FLOW_RELEASER)
        ));
        // Retention's removals, said once each (a full restate sends only the rows that are there).
        let removed = std::mem::take(&mut self.removed_rows);
        events.extend(
            removed
                .into_iter()
                .filter(|(_, project)| self.board_state(project) == LocalTaskBoardState::Writable)
                .map(|(id, project)| {
                    event(
                        &project,
                        self.revision,
                        LocalTaskBoardState::Unspecified,
                        Some(Task::RemoveTaskId(id)),
                    )
                }),
        );
        self.dirty_rows.clear();
        self.dirty_projects.clear();
        // ADR-0155 (t-2125 slice 2b-3a): each team as a delta per change, or in full when the hub is told everything again (a new
        // link's announcement, a failed write's retry) or deltas were dropped. A hub that did not agree `team.v1` gets them without
        // their body (`agora_protocol::gated_events`).
        if full || self.team_restate {
            // ADR-0169 Amendment B: a flow's message to the person is no state the restate says again: it is kept through it.
            let person: Vec<Body> = self
                .team_events
                .drain(..)
                .filter(|e| matches!(e, Body::FlowPersonMessage(_)))
                .collect();
            self.team_restate = false;
            events.extend(
                self.teams
                    .iter()
                    .filter(|(_, team)| team.version() > 0)
                    .map(|(project, team)| teams::team_event(project, &self.node, None, team)),
            );
            // t-6003 S3b-3c: each kept flow as it stands, after the teams (a flow's change was told with them, and may be dropped).
            events.extend(self.flows_stated());
            // ADR-0176: and each flow in force's use now, zero included, right after it: the hub starts a flow's count again on each
            // enable it is told.
            events.extend(self.uses_restated(super::now_ms()));
            events.extend(person);
        } else {
            events.append(&mut self.team_events);
        }
        events
    }

    /// ADR-0212: the ids of the finished cards, and of the flows no longer in force ([`super::flow_id`]).
    pub(super) fn finished(&self) -> Vec<String> {
        let done = self
            .committed_rows
            .values()
            .filter(|r| r.state == State::Done);
        done.map(|r| r.id.clone())
            .chain(self.flow_ids_over())
            .collect()
    }

    /// Whether a project on this board has its Review on (one adopted for its team has it off, ADR-0155).
    pub(super) fn offers_review(&self) -> bool {
        self.projects.iter().any(|p| !self.review_off.contains(p))
    }

    pub(super) fn projects(&self) -> impl Iterator<Item = &str> {
        self.projects.iter().map(String::as_str)
    }

    pub(super) fn quarantine(dir: &Path) -> io::Result<()> {
        let path = dir.join(FILE);
        let aside = path.with_extension("json.corrupt");
        if aside.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "local board quarantine exists",
            ));
        }
        std::fs::rename(path, aside)
    }

    /// Whether `error` says that the disk took no write and the store is as it was ([`NotSaved`]).
    fn not_saved(&self, error: &io::Error) -> bool {
        !self.failed && error.get_ref().is_some_and(|e| e.is::<NotSaved>())
    }

    /// What a commit's error tells the one who asked: `board.not_saved` when the change was not made because the disk took no write (a
    /// full disk, most often), so waiting for a link helps nothing; `board.unavailable` else, a frozen board's unknown outcome included.
    fn unwritten(&self, project: &str, error: &io::Error) -> agora_protocol::Error {
        if self.not_saved(error) {
            super::board_not_saved(project)
        } else {
            super::board_unavailable(project)
        }
    }

    fn keep_previous_on_error(&mut self) {
        let unchanged =
            match agora_platform::read_small_regular_file_no_follow(&self.path, MAX_BYTES) {
                Ok(bytes) => self.committed.as_ref().is_some_and(|before| {
                    before.as_ref() == ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref()
                }),
                Err(error) => {
                    if error.kind() == io::ErrorKind::NotFound {
                        self.committed.is_none()
                    } else {
                        // An existing directory cannot have replaced the file as part of this write.
                        self.path
                            .symlink_metadata()
                            .is_ok_and(|metadata| metadata.is_dir())
                    }
                }
            };
        self.failed = !unchanged;
    }

    fn store_version(&self, rows: &[Row]) -> u32 {
        // With the team writer on, every write says version 2, so a version 1 store on disk only ever means one written before the
        // switch (whose cards' holders are unknown), never a board whose cards nobody held yet.
        if flows::several_cards(&self.flows) {
            VERSION_9
        } else if teams::any_flows(&self.teams) {
            VERSION_8
        } else if self
            .teams
            .values()
            .any(|t| t.definitions().next().is_some())
        {
            VERSION_7
        } else if rows.iter().any(Row::has_person_finish) {
            VERSION_6
        } else if teams::any_flow(&self.teams) {
            VERSION_5
        } else if rows.iter().any(Row::has_transfer_state) {
            VERSION_4
        } else if teams::any_grant(&self.teams) {
            VERSION_3
        } else if self.team_writer
            || !self.review_off.is_empty()
            || !self.teams.is_empty()
            || rows.iter().any(Row::has_provenance)
        {
            VERSION_2
        } else {
            VERSION
        }
    }

    /// ADR-0155 decision 8: a one-machine project whose team needs a durable writer gets this board, with its tasks as the broker has
    /// them (rows and owners kept) and its Review left as it was (off). Committed before it counts: on a failed write the project stays
    /// with the broker alone, as before, and nothing about it changes. A project already on this board (Review, Promoted) or on the
    /// hub's (`shared`, asked under the mesh lock, where a legacy join decides too) is refused, never answered as adopted.
    ///
    /// The durable write runs outside the mesh lock: the project's rows are snapshot, written, and the board takes over only if the
    /// broker still has the same rows. A few rounds of agents changing them meanwhile end in one round that holds the lock.
    pub(super) fn adopt_without_review(
        &mut self,
        project: &str,
        mesh: &Mutex<Mesh>,
        shared: impl Fn() -> bool,
    ) -> io::Result<()> {
        const ROUNDS: usize = 3;
        if self.projects.contains(project) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        if self.failed {
            return Err(io::Error::other("local board is frozen"));
        }
        for round in 0..=ROUNDS {
            let last = round == ROUNDS;
            let active = mesh.lock().unwrap_or_else(|e| e.into_inner());
            let (snapshot, next) = (active.stage_project_tasks(project), active.next_id());
            let mut held = Some(active);
            if shared() {
                drop(held);
                return self.withdraw(project, next);
            }
            if !last {
                held = None;
            }
            self.projects.insert(project.to_string());
            self.review_off.insert(project.to_string());
            if let Err(error) = self.commit_project(project, &snapshot, None) {
                if round > 0 {
                    // An earlier round wrote the project: the file must lose it again (or the board freezes).
                    let _ = self.withdraw(project, snapshot.next_id());
                } else if !self.failed {
                    self.projects.remove(project);
                    self.review_off.remove(project);
                }
                return Err(error);
            }
            let mut active = match held {
                Some(active) => active,
                None => mesh.lock().unwrap_or_else(|e| e.into_inner()),
            };
            if shared() {
                let next = active.next_id();
                drop(active);
                return self.withdraw(project, next);
            }
            if last
                || active.stage_project_tasks(project).export_tasks().1 == snapshot.export_tasks().1
            {
                active.enable_durable_board(project);
                self.dirty_projects.insert(project.to_string());
                self.dirty_rows.extend(
                    snapshot
                        .export_tasks()
                        .1
                        .into_iter()
                        .map(|task| task.id.as_str().to_owned()),
                );
                return Ok(());
            }
        }
        unreachable!("the last round holds the mesh lock and returns")
    }

    /// Takes a project written in an adoption that lost back off this board, so the file holds it no longer. A failed write freezes the
    /// board, as every failed commit does.
    fn withdraw(&mut self, project: &str, next: u64) -> io::Result<()> {
        let refused = Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "project is shared",
        ));
        if !self.projects.remove(project) {
            return refused;
        }
        self.review_off.remove(project);
        self.teams.remove(project);
        // Its flows, if any were enabled, leave with its team (ADR-0169: a shared project's flow is the hub's).
        self.flows.remove(project);
        let rows: Vec<Row> = self
            .committed_rows
            .values()
            .filter(|row| row.project != project)
            .cloned()
            .collect();
        self.commit_rows(next, rows)?;
        refused
    }

    /// Whether `project` is on this board without Review (ADR-0155).
    pub(super) fn without_review(&self, project: &str) -> bool {
        self.review_off.contains(project)
    }

    fn commit(&mut self, mesh: &Mesh) -> io::Result<()> {
        let (next, tasks) = mesh.export_tasks();
        let rows = tasks
            .into_iter()
            .filter(|task| self.projects.contains(&task.project))
            .map(|task| self.row_with_anchor(task, None))
            .collect();
        self.commit_rows(next, rows)
    }

    // Keep Done rows first, oldest completion first. A linear pass recovers their
    // previous order even if some were removed. Only simultaneous finishes need
    // the same numeric tie-break as trim_done. Move rows in place without cloning.
    fn order_done(&self, rows: &mut [Row]) {
        let mut previous = vec![None; self.committed_rows.len()];
        let mut new = Vec::new();
        for (i, row) in rows.iter_mut().enumerate() {
            let position = row.done_position.take();
            if row.state != State::Done {
                continue;
            }
            if let Some(slot) = position
                .and_then(|p| previous.get_mut(p))
                .filter(|s| s.is_none())
            {
                *slot = Some(i);
            } else {
                new.push((task_number(&row.id), i));
            }
        }
        new.sort_unstable();
        let order = previous
            .into_iter()
            .flatten()
            .chain(new.into_iter().map(|(_, i)| i));
        for (position, i) in order.enumerate() {
            rows[i].done_position = Some(position);
        }
        for i in 0..rows.len() {
            while let Some(position) = rows[i].done_position {
                if position == i {
                    break;
                }
                rows.swap(i, position);
            }
        }
    }

    fn commit_rows(&mut self, next: u64, mut rows: Vec<Row>) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other("local board is frozen"));
        }
        #[cfg(test)]
        if std::mem::take(&mut self.fail_next_write) {
            return Err(NotSaved::of(io::Error::other("first board write refused")));
        }
        self.requests.settle().map_err(NotSaved::of)?;
        let revision = self.revision.checked_add(1).ok_or_else(invalid)?;
        self.order_done(&mut rows);
        let stored = Stored {
            version: self.store_version(&rows),
            node: self.node.clone(),
            revision,
            next,
            projects: self.projects.clone(),
            tasks: rows,
            transfers: self.transfers.clone(),
            review_off: self.review_off.clone(),
            teams: teams::store(&self.teams),
            flows: flows::store(&self.flows),
        };
        let full = || io::Error::new(io::ErrorKind::StorageFull, "local board is full");
        if stored.tasks.len() > MAX_TASKS {
            return Err(full());
        }
        let bytes = serde_json::to_vec(&stored).map_err(io::Error::other)?;
        if (bytes.len() + self.transfer_reserve) as u64 > MAX_BYTES {
            return Err(full());
        }
        let row_sizes: BTreeMap<_, _> = stored
            .tasks
            .iter()
            .map(|row| serde_json::to_vec(row).map(|bytes| (row.id.clone(), bytes.len())))
            .collect::<Result<_, _>>()
            .map_err(io::Error::other)?;
        // t-18489: what the runs know of their reports is in the file beside before the store says it, so that a stop between the two
        // writes loses no word of the store that is left.
        pauses::OF_REPORTS.read_late(
            &self.path,
            &mut self.flows,
            &mut self.reports,
            &mut self.reports_kept,
        );
        pauses::OF_REPORTS.keep_ahead(
            &self.path,
            &self.flows,
            &mut self.reports,
            &self.reports_kept,
        );
        #[cfg(test)]
        if self.fail_store_write {
            self.keep_previous_on_error();
            return Err(NotSaved::of(io::Error::other(
                "store write refused after the file beside",
            )));
        }
        if let Err(e) = agora_platform::write_private_durable(&self.path, &bytes) {
            self.keep_previous_on_error();
            return Err(NotSaved::of(e));
        }
        self.committed = Some(ring::digest::digest(&ring::digest::SHA256, &bytes));
        self.revision = revision;
        self.reports_kept = pauses::OF_REPORTS.of(&self.flows);
        pauses::WHY_REFUSED.keep(&self.path, &self.flows, &mut self.pauses);
        #[cfg(test)]
        let stopped = self.stop_after_store;
        #[cfg(not(test))]
        let stopped = false;
        // Unreadable, the file is not written over (t-18489).
        if !stopped && self.reports.is_some() {
            pauses::OF_REPORTS.keep(&self.path, &self.flows, &mut self.reports);
        }
        self.row_bytes = row_sizes.values().sum();
        self.row_sizes = row_sizes;
        self.committed_rows = stored
            .tasks
            .into_iter()
            .map(|row| (row.id.clone(), row))
            .collect();
        self.note_flow_runs();
        // The lines of a card that is gone (retention removed it) go with it; the file beside the store follows, best effort.
        history::keep_read(
            &self.path,
            &mut self.history,
            &mut self.history_unread,
            &self.committed_rows,
            &mut self.history_agents_saved,
        );
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../agora-mesh/support/card_walk.rs"]
mod card_walk;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_mesh::broker::AgentInfo;
    use serde_json::json;

    /// t-18384: no card a person, an agent or a flow can bring about on a machine's own board is one its store does not read back: such a
    /// step is refused to the person (`check_readable`), and the card would be set aside.
    #[test]
    fn every_card_the_board_can_come_to_is_read_back() {
        for (flow, steps, least) in [(false, usize::MAX, 50), (true, 6, 200)] {
            let walk = card_walk::Walk {
                agents: ["a", "b"],
                flow,
                steps,
                // This board keeps no archive: a review the flow closed is finished (t-18374).
                settle: |m| m.finish_closed_reviews("p"),
            };
            let mut lost = Vec::new();
            let states = walk.each(|way, mesh| {
                for card in mesh.export_tasks().1 {
                    // The person's Archive is refused here before it reaches the store.
                    if card.fields.as_ref().is_some_and(|f| f.archived) {
                        continue;
                    }
                    let back = Row::from_entry(card.clone()).into_entry().ok();
                    if back.as_ref() != Some(&card) {
                        lost.push((way.to_vec(), card, back));
                    }
                }
            });
            assert!(
                lost.is_empty(),
                "{} cards of {states} states are not read back as they were; the first: {:#?}",
                lost.len(),
                lost[0]
            );
            println!("flow {flow}: {states} states");
            assert!(states > least, "the walk went nowhere: {states}");
        }
    }

    pub(super) fn agent_in(id: &str, project: &str) -> AgentInfo {
        AgentInfo {
            id: AgentId::new(id),
            kind: "codex".into(),
            node: "n".into(),
            project: project.into(),
            label: id.into(),
            worktree: String::new(),
            state: "idle".into(),
        }
    }

    /// Adopts with the broker behind a lock, as the server holds it, and no hub share.
    fn adopt(board: &mut LocalBoards, project: &str, active: &mut Mesh) -> io::Result<()> {
        adopt_shared(board, project, active, || false)
    }

    fn adopt_shared(
        board: &mut LocalBoards,
        project: &str,
        active: &mut Mesh,
        shared: impl Fn() -> bool,
    ) -> io::Result<()> {
        let mesh = Mutex::new(std::mem::replace(active, Mesh::new(Limits::default())));
        let result = board.adopt_without_review(project, &mesh, shared);
        *active = mesh.into_inner().unwrap();
        result
    }

    /// ADR-0155: a project the hub's board writes (a legacy share, decided under the mesh lock) is never adopted. A share that wins
    /// while the adoption writes takes the project back off the file, so only one board ever writes it.
    #[test]
    fn a_shared_project_is_never_adopted_even_when_the_share_wins_during_the_write() {
        let dir = fresh_dir("adopt-shared");
        let mut active = Mesh::new(Limits::default());
        active.register(agent_in("b", "q"));
        active
            .task_create(&AgentId::new("b"), "on the hub", "", &[])
            .unwrap();
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, false)
            .unwrap()
            .unwrap();
        let file = dir.join(FILE);
        let before = std::fs::read(&file).unwrap();
        let refused = adopt_shared(&mut board, "q", &mut active, || true)
            .err()
            .unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert!(!active.durable_board("q") && !board.projects().any(|p| p == "q"));
        // Shared only once the rows are written: the next write drops the project again.
        let asked = std::cell::Cell::new(0);
        let refused = adopt_shared(&mut board, "q", &mut active, || {
            asked.set(asked.get() + 1);
            asked.get() > 1
        })
        .err()
        .unwrap();
        assert_eq!(
            (refused.kind(), asked.get()),
            (io::ErrorKind::AlreadyExists, 2)
        );
        assert!(!active.durable_board("q") && !board.projects().any(|p| p == "q"));
        assert!(!board.failed);
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(stored["projects"], json!(["p"]));
        assert!(stored.get("review_off").is_none() && stored["tasks"] == json!([]));
        assert_eq!(stored["version"], 1);
    }

    /// ADR-0155: agents changing the project's cards while its rows are written outside the mesh lock never leave the file behind the
    /// broker: the board takes over only once the rows it wrote are the broker's.
    #[test]
    fn cards_changed_during_the_adoption_write_are_on_the_board() {
        let dir = fresh_dir("adopt-race");
        let mut active = Mesh::new(Limits::default());
        active.register(agent_in("b", "q"));
        let agent = AgentId::new("b");
        let task = active.task_create(&agent, "busy", "", &[]).unwrap();
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        let mesh = std::sync::Arc::new(Mutex::new(active));
        let changes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let busy = {
            let (mesh, changes) = (mesh.clone(), changes.clone());
            std::thread::spawn(move || loop {
                let mut active = mesh.lock().unwrap();
                // From the takeover on, its cards are written through the board, which this test does not do.
                if active.durable_board("q") {
                    return;
                }
                // A new card each time, so no two moments have the same rows (bounded well under the board's capacity).
                if changes.load(std::sync::atomic::Ordering::Relaxed) < 2000 {
                    active.task_create(&agent, "more", "", &[]).unwrap();
                }
                changes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                drop(active);
                std::thread::yield_now();
            })
        };
        while changes.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            std::thread::yield_now();
        }
        board.adopt_without_review("q", &mesh, || false).unwrap();
        busy.join().unwrap();
        let active = mesh.lock().unwrap();
        let mut live: Vec<String> = active
            .export_tasks()
            .1
            .into_iter()
            .map(|t| t.id.as_str().to_owned())
            .collect();
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        let mut written: Vec<String> = stored["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap().to_owned())
            .collect();
        live.sort();
        written.sort();
        assert!(live.iter().any(|id| id == task.as_str()));
        assert_eq!(written, live);
    }

    /// A test's folder, removed when the test ends (before, every run left an lb-* folder in the temp folder). Bind it before what is
    /// started or opened in it, so that has ended by then.
    pub(super) struct Tmp(std::path::PathBuf);

    impl std::ops::Deref for Tmp {
        type Target = std::path::PathBuf;
        fn deref(&self) -> &std::path::PathBuf {
            &self.0
        }
    }

    impl AsRef<std::path::Path> for Tmp {
        fn as_ref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl AsRef<std::ffi::OsStr> for Tmp {
        fn as_ref(&self) -> &std::ffi::OsStr {
            self.0.as_os_str()
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(super) fn fresh_dir(name: &str) -> Tmp {
        let dir = std::env::temp_dir().join(format!("lb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        Tmp(dir)
    }

    /// ADR-0155: a project adopted for its team keeps its rows and owners and stays without Review, through a restart; only then is the
    /// store written at version 2, which an older node (reading version 1 only) refuses instead of turning Review on.
    #[test]
    fn a_project_adopted_for_its_team_keeps_its_rows_and_stays_without_review() {
        let dir = fresh_dir("adopt");
        let mut active = Mesh::new(Limits::default());
        active.register(agent_in("a", "p"));
        active.register(agent_in("b", "q"));
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, false)
            .unwrap()
            .unwrap();
        let file = dir.join(FILE);
        let v1: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(v1["version"], 1);
        assert!(v1.get("review_off").is_none());
        let task = active
            .task_create(&AgentId::new("b"), "team work", "", &[])
            .unwrap();
        active
            .task_claim(&AgentId::new("b"), task.as_str())
            .unwrap();
        assert!(!active.review_enabled("q"));
        adopt(&mut board, "q", &mut active).unwrap();
        assert!(
            board.without_review("q") && !active.review_enabled("q") && active.durable_board("q")
        );
        let v2: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            (v2["version"].clone(), v2["review_off"].clone()),
            (json!(2), json!(["q"]))
        );
        // Adopting again is refused, never answered as adopted, and changes nothing; so is a project on the board with Review.
        let before = std::fs::read(&file).unwrap();
        for project in ["q", "p"] {
            let refused = adopt(&mut board, project, &mut active).err().unwrap();
            assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        }
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert!(active.review_enabled("p"));
        drop(board);
        let mut again = Mesh::new(Limits::default());
        let board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut again)
            .unwrap()
            .unwrap();
        assert!(board.without_review("q"));
        assert!(
            again.review_enabled("p") && !again.review_enabled("q") && again.durable_board("q")
        );
        let row = again
            .export_tasks()
            .1
            .into_iter()
            .find(|t| t.id == task)
            .unwrap();
        assert_eq!(
            (row.project.as_str(), row.status, row.owner),
            ("q", TaskStatus::Claimed, Some(AgentId::new("b")))
        );
        drop(board);
        // The owner turning Review on for it makes it a Review board again.
        let mut review = Mesh::new(Limits::default());
        let board = LocalBoards::open(&dir, "n", &["p".into(), "q".into()].into(), &mut review)
            .unwrap()
            .unwrap();
        assert!(!board.without_review("q") && review.review_enabled("q"));
    }

    /// t-6238: the board's state statements say which projects it holds for their teams alone (Review off); a card's change says
    /// nothing; the owner turning Review on for one makes its next full statement say it is a Review board again.
    #[test]
    fn a_state_statement_says_whether_the_board_holds_its_team_alone() {
        let dir = fresh_dir("team-only-flag");
        let mut active = Mesh::new(Limits::default());
        active.register(agent_in("a", "p"));
        active.register(agent_in("b", "q"));
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, false)
            .unwrap()
            .unwrap();
        active
            .task_create(&AgentId::new("b"), "team work", "", &[])
            .unwrap();
        adopt(&mut board, "q", &mut active).unwrap();
        let flags = |events: Vec<Body>| {
            let mut flags: Vec<_> = events
                .into_iter()
                .filter_map(|body| match body {
                    Body::LocalTaskBoardChanged(change) => {
                        Some((change.project_id, change.task.is_some(), change.team_only))
                    }
                    _ => None,
                })
                .collect();
            flags.sort();
            flags.dedup();
            flags
        };
        assert_eq!(
            flags(board.take_public_events(true)),
            [
                ("p".to_string(), false, false),
                ("q".to_string(), false, true),
                ("q".to_string(), true, false),
            ]
        );
        drop(board);
        let mut review = Mesh::new(Limits::default());
        let mut board = LocalBoards::open(&dir, "n", &["p".into(), "q".into()].into(), &mut review)
            .unwrap()
            .unwrap();
        assert!(flags(board.take_public_events(true))
            .iter()
            .all(|(_, _, team_only)| !team_only));
    }

    /// ADR-0155: a board that holds only projects adopted for their teams offers no Review, when it is started and when it is opened
    /// again; a project with Review on makes it offer Review.
    #[test]
    fn a_board_of_adopted_projects_only_offers_no_review() {
        let dir = fresh_dir("adopted-only");
        let mut active = Mesh::new(Limits::default());
        let mut board = LocalBoards::start_empty(&dir, "n").unwrap();
        adopt(&mut board, "q", &mut active).unwrap();
        assert!(board.without_review("q") && !board.offers_review());
        drop(board);
        let mut again = Mesh::new(Limits::default());
        let board = LocalBoards::open(&dir, "n", &Default::default(), &mut again)
            .unwrap()
            .unwrap();
        assert!(board.without_review("q") && !board.offers_review());
        drop(board);
        let mut review = Mesh::new(Limits::default());
        let board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut review)
            .unwrap()
            .unwrap();
        assert!(board.without_review("q") && board.offers_review());
    }

    /// ADR-0155: a store a node cannot read (here a later version than any it knows) is set aside and no board is written in its place;
    /// a release that reads it takes it back as it was, with its rows and its projects without Review.
    #[test]
    fn a_store_set_aside_by_an_older_node_is_taken_back_and_never_replaced() {
        let dir = fresh_dir("aside");
        let mut active = Mesh::new(Limits::default());
        active.register(agent_in("b", "q"));
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        let task = active
            .task_create(&AgentId::new("b"), "kept", "", &[])
            .unwrap();
        adopt(&mut board, "q", &mut active).unwrap();
        drop(board);
        let file = dir.join(FILE);
        let aside = file.with_extension("json.corrupt");
        let v2 = std::fs::read(&file).unwrap();
        // What an older node does with it: refuse, set it aside, and from then on write no board.
        let later = String::from_utf8(v2.clone())
            .unwrap()
            .replace("\"version\":2", "\"version\":8");
        std::fs::write(&file, &later).unwrap();
        let mut m = Mesh::new(Limits::default());
        let refused = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
            .err()
            .unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
        LocalBoards::quarantine(&dir).unwrap();
        for _ in 0..2 {
            let mut m = Mesh::new(Limits::default());
            assert!(LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
                .unwrap()
                .is_none());
            assert!(
                !file.exists(),
                "no board is written in place of the one set aside"
            );
            assert_eq!(std::fs::read(&aside).unwrap(), later.as_bytes());
            assert!(m.export_tasks().1.is_empty());
        }
        // The version this node reads, set aside by an older node, comes back whole.
        std::fs::write(&aside, &v2).unwrap();
        let mut back = Mesh::new(Limits::default());
        let board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut back)
            .unwrap()
            .unwrap();
        assert!(file.exists() && !aside.exists());
        assert!(board.without_review("q") && !back.review_enabled("q"));
        assert!(back
            .export_tasks()
            .1
            .iter()
            .any(|t| t.id == task && t.project == "q"));
    }

    const ROOT: &str = "0123456789abcdef0123456789abcdef01234567";

    /// ADR-0189: a project's id before and after its repository moved.
    fn moved_ids() -> (String, String) {
        (
            format!("github.com/ersinkoc/agora#{ROOT}"),
            format!("github.com/agorawing/agora#{ROOT}"),
        )
    }

    /// ADR-0189: a board stored under `project` with two cards, the first claimed by agent `a`, as a node before the fold wrote it (made
    /// under `p`, then named `project` in the store); the store's JSON.
    fn stored_under(dir: &Path, project: &str) -> serde_json::Value {
        let mut active = Mesh::new(Limits::default());
        active.register(agent_in("a", "p"));
        let mut board = LocalBoards::open(dir, "n", &["p".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        let one = active
            .task_create(&AgentId::new("a"), "one", "", &[])
            .unwrap();
        active
            .task_create(&AgentId::new("a"), "two", "", &[])
            .unwrap();
        active.task_claim(&AgentId::new("a"), one.as_str()).unwrap();
        board.commit(&active).unwrap();
        let mut stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        stored["projects"] = json!([project]);
        for row in stored["tasks"].as_array_mut().unwrap() {
            row["project"] = json!(project);
        }
        std::fs::write(dir.join(FILE), stored.to_string()).unwrap();
        stored
    }

    /// The board in `dir` opened with Review on for `configured`, and the mesh it filled.
    fn reopened(dir: &Path, configured: &str) -> (LocalBoards, Mesh) {
        let mut m = Mesh::new(Limits::default());
        let board = LocalBoards::open(dir, "n", &[configured.to_string()].into(), &mut m)
            .unwrap()
            .unwrap();
        (board, m)
    }

    /// ADR-0189: a board stored under a moved repository's old id opens under the new one: projects, cards and claims, the store is
    /// written so at the version it had (an older node reads it as it always did), what the board holds is what its digest names, and
    /// nothing is left for `agora doctor` to name.
    #[test]
    fn a_board_kept_under_a_moved_projects_old_id_opens_under_its_new_one() {
        let (old, new) = moved_ids();
        let dir = fresh_dir("moved");
        let before = stored_under(&dir, &old);
        let (board, m) = reopened(&dir, &old);
        let tasks = m.export_tasks().1;
        assert_eq!(tasks.len(), 2);
        assert!(tasks.iter().all(|t| t.project == new));
        assert!(tasks
            .iter()
            .any(|t| t.owner.as_ref().is_some_and(|o| o.as_str() == "a")));
        assert!(m.review_enabled(&new) && !m.review_enabled(&old));
        let bytes = std::fs::read(dir.join(FILE)).unwrap();
        let after: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("ersinkoc"));
        assert_eq!(after["projects"], json!([new]));
        assert_eq!(after["version"], before["version"]);
        let keys =
            |v: &serde_json::Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(
            keys(&after),
            keys(&before),
            "no field an older node does not know"
        );
        assert_eq!(
            board.committed.unwrap().as_ref(),
            ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref()
        );
        assert!(former_keys(&dir).is_empty());
        // S3: the store as it was before the fold is kept once beside it, for a release before this one.
        let kept = std::fs::read(dir.join(BEFORE_FOLD)).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&kept).unwrap(),
            before
        );
        drop(board);
        // Opened again (a restart, or a node of this release after a downgrade wrote nothing): the same board.
        let (_, again) = reopened(&dir, &new);
        assert_eq!(again.export_tasks().1, tasks);
        // Never overwritten: a later fold (another store under the old id) keeps the first copy.
        stored_under(&dir, &old);
        let _ = reopened(&dir, &old);
        assert_eq!(std::fs::read(dir.join(BEFORE_FOLD)).unwrap(), kept);
        // A store with nothing to fold keeps no copy.
        let plain = fresh_dir("moved-none");
        stored_under(&plain, &new);
        let _ = reopened(&plain, &new);
        assert!(!plain.join(BEFORE_FOLD).exists());
    }

    /// ADR-0189: when the copy of the store from before the fold cannot be written (here, a folder this user may not write), the board
    /// is not opened, the error is not one that sets the store aside as damaged, and the store is left as it was; once the folder can be
    /// written, the next open folds it.
    #[cfg(unix)]
    #[test]
    fn a_fold_whose_copy_cannot_be_kept_leaves_the_store_and_refuses_the_board() {
        use std::os::unix::fs::PermissionsExt;
        let (old, new) = moved_ids();
        let dir = fresh_dir("moved-readonly");
        stored_under(&dir, &old);
        let before = std::fs::read(dir.join(FILE)).unwrap();
        std::fs::set_permissions(&*dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let mut m = Mesh::new(Limits::default());
        let refused = LocalBoards::open(&dir, "n", &[old.clone()].into(), &mut m);
        std::fs::set_permissions(&*dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        // Root may write anyway; the case is then not reachable here.
        if dir.join(BEFORE_FOLD).exists() {
            return;
        }
        let error = refused.err().unwrap();
        assert_ne!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains(BEFORE_FOLD), "{error}");
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), before);
        let (_, again) = reopened(&dir, &new);
        assert!(again.export_tasks().1.iter().all(|t| t.project == new));
        assert!(dir.join(BEFORE_FOLD).exists());
    }

    /// ADR-0189: a project adopted for its team under the old id keeps its Review setting under the new one (`review_off` stays one of
    /// the projects).
    #[test]
    fn a_projects_review_setting_and_board_move_together() {
        let (old, new) = moved_ids();
        let dir = fresh_dir("moved-review");
        let mut active = Mesh::new(Limits::default());
        active.register(agent_in("a", "p"));
        active.register(agent_in("b", &old));
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        active
            .task_create(&AgentId::new("b"), "team work", "", &[])
            .unwrap();
        adopt(&mut board, &old, &mut active).unwrap();
        drop(board);
        let (board, m) = reopened(&dir, "p");
        assert!(board.without_review(&new) && !board.without_review(&old));
        assert!(!m.review_enabled(&new) && m.durable_board(&new));
        let after: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(after["review_off"], json!([new]));
    }

    /// ADR-0189: a store holding a project under both ids (a node of this release, a downgrade, and back) never merges them. The old
    /// key holding nothing but cards is no longer one of the board's projects: its cards are set aside, kept beside the store, and their
    /// holders told; the new key's cards stay.
    #[test]
    fn a_board_holding_both_ids_sets_the_old_ids_cards_aside_and_merges_nothing() {
        let (old, new) = moved_ids();
        let dir = fresh_dir("moved-clash");
        let mut stored = stored_under(&dir, &old);
        stored["projects"] = json!([new, old]);
        stored["tasks"][1]["project"] = json!(new);
        std::fs::write(dir.join(FILE), stored.to_string()).unwrap();
        let (mut board, m) = reopened(&dir, &new);
        let tasks = m.export_tasks().1;
        assert_eq!(
            tasks
                .iter()
                .map(|t| (t.title.as_str(), t.project.as_str()))
                .collect::<Vec<_>>(),
            [("two", new.as_str())]
        );
        let aside = board.take_set_aside();
        assert_eq!(
            aside
                .iter()
                .map(|a| (a.project.as_str(), a.reason, a.holder.as_deref()))
                .collect::<Vec<_>>(),
            [(old.as_str(), "project", Some("a"))]
        );
        assert_eq!(rows_aside::count(&dir).unwrap(), 1);
        assert!(former_keys(&dir).is_empty());
    }

    /// ADR-0189: an old key that also holds a project's state (here its Review setting) is kept exactly as it was, beside the new key;
    /// nothing is merged or dropped, and `agora doctor` names it.
    #[test]
    fn an_old_id_holding_state_beside_the_new_one_is_kept_as_it_was_and_named() {
        let (old, new) = moved_ids();
        let dir = fresh_dir("moved-clash-state");
        let mut stored = stored_under(&dir, &old);
        stored["projects"] = json!([new, old]);
        stored["tasks"][1]["project"] = json!(new);
        stored["review_off"] = json!([old]);
        stored["version"] = json!(VERSION_2);
        std::fs::write(dir.join(FILE), stored.to_string()).unwrap();
        let (mut board, m) = reopened(&dir, &new);
        assert!(board.take_set_aside().is_empty());
        let mut tasks: Vec<(String, String)> = m
            .export_tasks()
            .1
            .into_iter()
            .map(|t| (t.title, t.project))
            .collect();
        tasks.sort();
        assert_eq!(
            tasks,
            [("one".into(), old.clone()), ("two".into(), new.clone())]
        );
        assert!(board.without_review(&old));
        assert_eq!(former_keys(&dir), [(old.clone(), new.clone())]);
        let checks = crate::doctor::board_project_former_id(&dir);
        assert_eq!(
            checks
                .iter()
                .map(|c| (c.id, c.detail.as_str(), c.args.clone()))
                .collect::<Vec<_>>(),
            [(
                "board-project-former-id",
                old.as_str(),
                vec![("now", new.clone())]
            )]
        );
    }

    /// t-6454: a board whose store holds `cards` (title, depends on the card at that index), the card at `claimed` claimed by agent `a`.
    fn board_of(dir: &Path, cards: &[(&str, Option<usize>)], claimed: usize) -> Vec<TaskId> {
        let mut active = Mesh::new(Limits::default());
        active.register(agent_in("a", "p"));
        let mut board = LocalBoards::open(dir, "n", &["p".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        let mut ids: Vec<TaskId> = Vec::new();
        for (title, after) in cards {
            let deps: Vec<String> = after.iter().map(|i| ids[*i].as_str().to_owned()).collect();
            ids.push(
                active
                    .task_create(&AgentId::new("a"), title, "", &deps)
                    .unwrap(),
            );
        }
        active
            .task_claim(&AgentId::new("a"), ids[claimed].as_str())
            .unwrap();
        board.commit(&active).unwrap();
        ids
    }

    /// t-6661: the lines of a flow's steps are kept in a file beside the store and never in it, so a node before this release reads the
    /// store as it always did (it holds no field to refuse); they come back through a restart for a card that is still there, a file
    /// that is not ours is no history and no reason to refuse the board, and a card's lines go with the card.
    #[test]
    fn a_cards_flow_steps_live_beside_the_store_and_never_in_it() {
        use history::{StepsTaken, FILE as HISTORY};
        let dir = fresh_dir("history-file");
        let ids = board_of(&dir, &[("one", None), ("two", None)], 0);
        let step = |task: &TaskId| {
            [agora_mesh::flow_drive::Taken {
                task: task.as_str().to_owned(),
                step_id: "take".into(),
                why: agora_mesh::flow_word::StepWord::Taken,
                went_back: 0,
            }]
        };
        let open = || {
            let mut m = Mesh::new(Limits::default());
            let board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
                .unwrap()
                .unwrap();
            (board, m)
        };
        let (mut board, mesh) = open();
        for id in &ids {
            let taken = step(id);
            board.record_steps(&StepsTaken {
                flow: "triage",
                taken: &taken,
                now_ms: 7,
            });
        }
        board.commit(&mesh).unwrap();
        let store: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        assert!(store.get("history").is_none(), "{store}");
        let file = dir.join(HISTORY);
        assert!(file.exists());
        drop(board);
        let (board, _) = open();
        assert_eq!(board.history_of(ids[0].as_str()).len(), 1);
        assert_eq!(board.history_of(ids[1].as_str()).len(), 1);
        drop(board);
        // A file that is not ours, or a later shape of it, is no history; the board opens.
        std::fs::write(&file, b"{\"history\":[],\"later\":1}").unwrap();
        let (mut board, _) = open();
        assert!(board.history_of(ids[0].as_str()).is_empty());
        // A card that is gone takes its lines; with none left the file goes.
        let taken = step(&ids[0]);
        board.record_steps(&StepsTaken {
            flow: "triage",
            taken: &taken,
            now_ms: 8,
        });
        history::keep(
            &board.path,
            &mut board.history,
            &board.committed_rows,
            &mut board.history_agents_saved,
        );
        assert!(file.exists());
        let mut gone = board.committed_rows.clone();
        gone.clear();
        history::keep(
            &board.path,
            &mut board.history,
            &gone,
            &mut board.history_agents_saved,
        );
        assert!(!file.exists() && board.history.is_empty());
    }

    /// A card given through the actual flow writer, with one Given history line.
    fn given_history(name: &str) -> (Tmp, LocalBoards, Mutex<Mesh>, TaskId) {
        given_history_in(fresh_dir(name))
    }

    fn given_history_in(dir: Tmp) -> (Tmp, LocalBoards, Mutex<Mesh>, TaskId) {
        use agora_mesh::flow_drive::Taken;
        use agora_mesh::flow_word::StepWord;
        use history::StepsTaken;

        let (mut board, mesh) = reopen(&dir);
        let a = AgentId::new("a");
        for id in ["a", "b"] {
            mesh.lock().unwrap().register(agent_in(id, "p"));
        }
        let task = board
            .mutate(&mesh, "p", |m| {
                m.task_create(&a, "work", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        let flow = b"history-recipient".to_vec();
        let kept = crate::mesh_server::team_writer::flow_of(&agora_protocol::v1::FlowStatement {
            project_id: "p".into(),
            name: "triage".into(),
            team_version: 1,
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            expires_at_ms: u64::MAX,
            ..Default::default()
        })
        .unwrap();
        assert!(board.add_flow_for_test(&mesh, "p", 0, kept.clone()));
        let (_, before) = board.flow_by("p", &kept.sha256).unwrap();
        let mut after = before.clone();
        after.task = Some(task.as_str().into());
        after.given_agent = Some("a".into());
        let taken = [Taken {
            task: task.as_str().into(),
            step_id: "give".into(),
            why: StepWord::Given,
            went_back: 0,
        }];
        board
            .give_flow_claim(
                &mesh,
                "p",
                &before,
                after,
                None,
                Some(&StepsTaken {
                    flow: "triage",
                    taken: &taken,
                    now_ms: 77,
                }),
                |m| {
                    m.task_claim(&a, task.as_str())
                        .map_err(|e| e.to_error(&m.limits()))
                },
            )
            .unwrap();
        (dir, board, mesh, task)
    }

    /// t-17308: the actual give records its recipient, independently of the card's later owner and a restart.
    #[test]
    fn a_local_flow_history_keeps_the_given_agent_after_reassignment_and_restart() {
        let (dir, mut board, mesh, task) = given_history("hist-assignee-restart");
        let a = AgentId::new("a");
        let b = AgentId::new("b");
        let given = board.own_task_read("p", task.as_str()).unwrap();
        assert_eq!(given.history.len(), 1);
        assert_eq!(given.history[0].at_ms, 77);
        assert_eq!(given.history[0].assignee_agent_id, "n/a");

        board
            .mutate(&mesh, "p", |m| {
                assert!(m.task_release(&a, task.as_str()));
                m.task_claim(&b, task.as_str())
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        assert_eq!(
            board.committed_rows[task.as_str()].owner.as_deref(),
            Some("b")
        );
        assert_eq!(
            board.own_task_read("p", task.as_str()).unwrap().history,
            given.history
        );
        drop(board);
        drop(mesh);
        let (board, _) = reopen(&dir);
        assert_eq!(
            board.own_task_read("p", task.as_str()).unwrap().history,
            given.history
        );
    }

    /// t-17308: an older strict reader can still read every line; missing recipient metadata never guesses from the current owner.
    #[test]
    fn local_flow_history_remains_readable_by_the_older_history_reader() {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct OldLine {
            at_ms: u64,
            flow: String,
            text: String,
            #[serde(default)]
            reopened: bool,
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct OldCard {
            task: String,
            lines: Vec<OldLine>,
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct OldHistory {
            history: Vec<OldCard>,
        }
        let (dir, board, mesh, task) = given_history("hist-assignee-legacy");
        let bytes = std::fs::read(dir.join(history::FILE)).unwrap();
        let old: OldHistory = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(old.history.len(), 1);
        assert_eq!(old.history[0].task, task.as_str());
        assert_eq!(old.history[0].lines.len(), 1);
        let line = &old.history[0].lines[0];
        assert_eq!((line.at_ms, line.flow.as_str()), (77, "triage"));
        assert_eq!(line.text, "give · given · went back 0");
        assert!(!line.reopened);
        let _ = std::fs::remove_file(dir.join("local-task-board-history-agents.json"));
        drop(board);
        drop(mesh);
        let (board, _) = reopen(&dir);
        let read = board.own_task_read("p", task.as_str()).unwrap();
        assert_eq!(read.history.len(), 1);
        assert!(read.history[0].assignee_agent_id.is_empty());
        assert_eq!(
            board.committed_rows[task.as_str()].owner.as_deref(),
            Some("a")
        );
    }

    /// t-17308: corrupt or unreadable recipient metadata cannot hide a valid history or prevent its board from opening.
    #[test]
    fn local_flow_history_survives_corrupt_or_unreadable_recipient_metadata() {
        for directory in [false, true] {
            let (dir, board, mesh, task) = given_history(&format!("hist-assignee-bad-{directory}"));
            let file = dir.join("local-task-board-history-agents.json");
            let _ = std::fs::remove_file(&file);
            if directory {
                std::fs::create_dir(&file).unwrap();
            } else {
                std::fs::write(&file, b"{broken").unwrap();
            }
            drop(board);
            drop(mesh);
            let (board, _) = reopen(&dir);
            let read = board.own_task_read("p", task.as_str()).unwrap();
            assert_eq!(read.history.len(), 1);
            assert_eq!(read.history[0].at_ms, 77);
            assert!(read.history[0].assignee_agent_id.is_empty());
        }
    }

    /// t-17308: a failed metadata write is advisory; the actual claim and its legacy history still commit.
    #[test]
    fn local_flow_history_still_commits_when_recipient_metadata_cannot_be_written() {
        let dir = fresh_dir("hist-assignee-write-fail");
        std::fs::create_dir(dir.join("local-task-board-history-agents.json")).unwrap();
        let (dir, board, mesh, task) = given_history_in(dir);
        let history = board.own_task_read("p", task.as_str()).unwrap().history;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].assignee_agent_id, "n/a");
        assert_eq!(
            board.committed_rows[task.as_str()].owner.as_deref(),
            Some("a")
        );
        assert!(dir.join(history::FILE).is_file());
        drop(board);
        drop(mesh);
        let (board, _) = reopen(&dir);
        let history = board.own_task_read("p", task.as_str()).unwrap().history;
        assert_eq!(history.len(), 1);
        assert!(history[0].assignee_agent_id.is_empty());
        assert_eq!(
            board.committed_rows[task.as_str()].owner.as_deref(),
            Some("a")
        );
    }

    /// t-17308: a board-only old write keeps the same historical identity; changed history cannot reuse it.
    #[test]
    fn local_flow_history_keeps_names_across_board_only_changes_but_not_changed_history() {
        for change_history in [false, true] {
            let (dir, board, mesh, task) =
                given_history(&format!("hist-assignee-stale-{change_history}"));
            let file = dir.join(if change_history { history::FILE } else { FILE });
            let mut value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            if change_history {
                value["history"][0]["lines"][0]["at_ms"] = json!(88);
            } else {
                let revision = value["revision"].as_u64().unwrap();
                value["revision"] = json!(revision + 1);
            }
            std::fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
            drop(board);
            drop(mesh);
            let (board, _) = reopen(&dir);
            let read = board.own_task_read("p", task.as_str()).unwrap();
            assert_eq!(read.history.len(), 1);
            assert_eq!(
                read.history[0].assignee_agent_id,
                if change_history { "" } else { "n/a" }
            );
        }
    }

    /// t-17308: unrelated board commits and a restart do not rewrite an unchanged recipient file.
    #[test]
    fn unchanged_local_flow_recipients_are_not_written_again_even_after_restart() {
        let (dir, mut board, mesh, task) = given_history("hist-assignee-same-write");
        let file = dir.join("local-task-board-history-agents.json");
        let expected = std::fs::read(&file).unwrap();
        let stamp = std::time::UNIX_EPOCH + std::time::Duration::from_secs(86_400);
        for restart in [false, true] {
            if restart {
                drop(board);
                drop(mesh);
                let (mut reopened, reopened_mesh) = reopen(&dir);
                reopened_mesh.lock().unwrap().register(agent_in("a", "p"));
                std::fs::File::options()
                    .write(true)
                    .open(&file)
                    .unwrap()
                    .set_times(std::fs::FileTimes::new().set_modified(stamp))
                    .unwrap();
                reopened
                    .mutate(&reopened_mesh, "p", |m| {
                        m.task_create(&AgentId::new("a"), "another after restart", "", &[])
                            .map_err(|e| e.to_error(&m.limits()))
                    })
                    .unwrap();
                assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), stamp);
                assert_eq!(std::fs::read(&file).unwrap(), expected);
                assert_eq!(
                    reopened.own_task_read("p", task.as_str()).unwrap().history[0]
                        .assignee_agent_id,
                    "n/a"
                );
                break;
            }
            std::fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(stamp))
                .unwrap();
            let before = board.revision;
            board
                .mutate(&mesh, "p", |m| {
                    m.task_create(&AgentId::new("a"), "another", "", &[])
                        .map_err(|e| e.to_error(&m.limits()))
                })
                .unwrap();
            assert!(board.revision > before);
            assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), stamp);
            assert_eq!(std::fs::read(&file).unwrap(), expected);
        }
    }

    /// t-17308: an advisory write failure is not remembered as successful; a later commit retries it.
    #[test]
    fn a_failed_local_flow_recipient_write_is_retried_on_the_next_board_commit() {
        let dir = fresh_dir("hist-assignee-write-retry");
        let file = dir.join("local-task-board-history-agents.json");
        std::fs::create_dir(&file).unwrap();
        let (dir, mut board, mesh, task) = given_history_in(dir);
        assert!(file.is_dir());
        assert!(board.history_agents_saved.is_none());
        std::fs::remove_dir(&file).unwrap();
        board
            .mutate(&mesh, "p", |m| {
                m.task_create(&AgentId::new("a"), "retry", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        assert!(file.is_file());
        assert!(board.history_agents_saved.is_some());
        drop(board);
        drop(mesh);
        let (board, _) = reopen(&dir);
        assert_eq!(
            board.own_task_read("p", task.as_str()).unwrap().history[0].assignee_agent_id,
            "n/a"
        );
    }

    /// t-17308: a failed give restores the earlier recipient and never persists a name for a claim that did not happen.
    #[test]
    fn a_failed_local_flow_give_keeps_the_previous_history() {
        use agora_mesh::flow_drive::Taken;
        use agora_mesh::flow_word::StepWord;
        let (dir, mut board, mesh, task) = given_history("hist-assignee-rollback");
        let history = board.own_task_read("p", task.as_str()).unwrap().history;
        let (kept, before) = board.flow("p").unwrap();
        let mut after = before.clone();
        after.given_agent = Some("b".into());
        let taken = [Taken {
            task: task.as_str().into(),
            step_id: "give".into(),
            why: StepWord::Given,
            went_back: 0,
        }];
        let b = AgentId::new("b");
        let failed = board.give_flow_claim(
            &mesh,
            "p",
            &before,
            after,
            None,
            Some(&history::StepsTaken {
                flow: "triage",
                taken: &taken,
                now_ms: 88,
            }),
            |m| {
                m.task_claim(&b, task.as_str())
                    .map_err(|e| e.to_error(&m.limits()))
            },
        );
        assert!(failed.is_err());
        assert_eq!(board.flow_by("p", &kept.sha256).unwrap().1, before);
        assert_eq!(
            board.own_task_read("p", task.as_str()).unwrap().history,
            history
        );
        drop(board);
        drop(mesh);
        let (board, _) = reopen(&dir);
        assert_eq!(
            board.own_task_read("p", task.as_str()).unwrap().history,
            history
        );
    }

    /// t-6454: `change` applied to the stored row of card `id`.
    fn spoil(dir: &Path, id: &TaskId, change: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let file = dir.join(FILE);
        let mut stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let row = stored["tasks"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["id"] == id.as_str())
            .unwrap();
        change(row);
        let bytes = serde_json::to_vec(&stored).unwrap();
        std::fs::write(&file, &bytes).unwrap();
        bytes
    }

    fn titles(mesh: &Mesh) -> Vec<String> {
        mesh.export_tasks().1.into_iter().map(|t| t.title).collect()
    }

    /// t-18374: a review card a flow closed, as releases before this one wrote it (open and archived, here in a store below VERSION_6): it
    /// opens as a finished card and is written so, nothing is set aside, and a hand-over to the shared board leaves it out.
    #[test]
    fn a_closed_review_an_earlier_release_wrote_opens_as_finished() {
        let dir = fresh_dir("closed-review");
        let ids = board_of(&dir, &[("work", None), ("review", None), ("held", None)], 2);
        let fields = TaskFields {
            created_by: Mesh::FLOW_RELEASER.into(),
            stage: agora_protocol::v1::TaskStage::Todo as i32,
            release_reason: "line 4 is wrong".into(),
            released_by: "a".into(),
            archived: true,
            ..Default::default()
        };
        spoil(&dir, &ids[1], |row| {
            row["creator"] = json!(null);
            row["reviews"] = json!(ids[0].as_str());
            row["fields"] = json!(fields.encode_to_vec());
        });
        let file = dir.join(FILE);
        let read = || -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap()
        };
        let mut stored = read();
        stored["version"] = json!(VERSION_2);
        std::fs::write(&file, serde_json::to_vec(&stored).unwrap()).unwrap();
        let (mut board, mesh) = reopen(&dir);
        assert!(board.take_set_aside().is_empty());
        {
            let m = mesh.lock().unwrap();
            let review = m.board_task("p", ids[1].as_str()).unwrap();
            assert_eq!((review.status, review.owner), (TaskStatus::Done, None));
            let kept = review.fields.unwrap();
            assert!(!kept.archived);
            assert_eq!(kept.release_reason, "line 4 is wrong");
        }
        let after = read();
        let rows = after["tasks"].as_array().unwrap();
        let row = rows.iter().find(|r| r["id"] == ids[1].as_str()).unwrap();
        assert_eq!((&row["state"], rows.len()), (&json!("done"), 3));
        assert_eq!(after["version"], VERSION_6);
        let request = agora_protocol::v1::BoardJoinV2 {
            project_id: "p".into(),
            transfer_id: vec![7; 16],
        };
        let snapshot = board
            .prepare_transfer(&request, [9; 32], true, &mesh, |_| Ok(None), |_, _| {}, 1)
            .unwrap();
        let sent: Vec<&str> = snapshot.tasks.iter().map(|t| t.task_id.as_str()).collect();
        assert_eq!(sent, [ids[0].as_str(), ids[2].as_str()]);
    }

    /// t-6454: one row the node cannot read is set aside with the rows that link to it, kept beside the store (owner-only, never
    /// doubled or dropped), and the rest of the board opens, through a restart and through a crash before the store was rewritten.
    #[test]
    fn one_unreadable_row_is_set_aside_and_the_rest_of_the_board_opens() {
        let dir = fresh_dir("rows-aside");
        let ids = board_of(
            &dir,
            &[
                ("kept", None),
                ("broken", None),
                ("after it", Some(1)),
                ("also kept", Some(0)),
            ],
            1,
        );
        // A claimed card that says it is open with an owner: its state and owner do not go together.
        let spoiled = spoil(&dir, &ids[1], |row| row["state"] = json!("open"));
        let mut m = Mesh::new(Limits::default());
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
            .unwrap()
            .unwrap();
        assert_eq!(titles(&m), ["kept", "also kept"]);
        let aside = board.take_set_aside();
        assert_eq!(
            aside,
            [
                Aside {
                    id: ids[1].as_str().into(),
                    project: "p".into(),
                    holder: None,
                    reason: "entry"
                },
                Aside {
                    id: ids[2].as_str().into(),
                    project: "p".into(),
                    holder: None,
                    reason: "link"
                },
            ]
        );
        assert!(board.take_set_aside().is_empty(), "said once");
        // The hub is told they are gone.
        assert_eq!(
            board.removed_rows.keys().cloned().collect::<Vec<_>>(),
            [ids[1].as_str(), ids[2].as_str()]
        );
        let kept: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(rows_aside::FILE)).unwrap()).unwrap();
        assert_eq!(kept["rows"].as_array().unwrap().len(), 2);
        assert_eq!(kept["rows"][0]["reason"], "entry");
        assert_eq!(kept["rows"][0]["row"]["title"], "broken");
        assert_eq!(kept["rows"][1]["row"]["title"], "after it");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(rows_aside::FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0, "owner-only: {mode:o}");
        }
        let store = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(
            !store.contains("broken") && !store.contains("after it") && store.contains("also kept"),
            "{store}"
        );
        // A new card never takes a number set aside.
        m.register(agent_in("a", "p"));
        let fresh = m.task_create(&AgentId::new("a"), "new", "", &[]);
        drop(board);
        assert!(
            task_number(fresh.as_ref().map_or("", |t| t.as_str())).unwrap()
                > task_number(ids[3].as_str()).unwrap()
        );
        // A restart reads the rewritten store: the same cards, nothing more set aside, the kept rows as they were.
        let mut again = Mesh::new(Limits::default());
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut again)
            .unwrap()
            .unwrap();
        assert_eq!(titles(&again), ["kept", "also kept"]);
        assert!(board.take_set_aside().is_empty());
        assert_eq!(rows_aside::count(&dir).unwrap(), 2);
        drop(board);
        // A crash after the rows were kept but before the store was rewritten: the same rows are set aside again, kept once.
        std::fs::write(dir.join(FILE), &spoiled).unwrap();
        let mut crashed = Mesh::new(Limits::default());
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut crashed)
            .unwrap()
            .unwrap();
        assert_eq!(titles(&crashed), ["kept", "also kept"]);
        assert_eq!(board.take_set_aside().len(), 2);
        assert_eq!(rows_aside::count(&dir).unwrap(), 2);
        // Another card set aside later is added; what was kept stays.
        drop(board);
        let mut later = Mesh::new(Limits::default());
        let board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut later)
            .unwrap()
            .unwrap();
        drop(board);
        spoil(&dir, &ids[0], |row| row["project"] = json!("elsewhere"));
        let mut m = Mesh::new(Limits::default());
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
            .unwrap()
            .unwrap();
        // "also kept" depended on "kept": it goes with it.
        assert!(titles(&m).is_empty());
        assert_eq!(
            board
                .take_set_aside()
                .iter()
                .map(|a| a.reason)
                .collect::<Vec<_>>(),
            ["project", "link"]
        );
        assert_eq!(rows_aside::count(&dir).unwrap(), 4);
    }

    /// t-6454: the card an agent held claimed is said with its holder, whose claim ends with it.
    /// t-6718: a done row's link to a card the store no longer holds is kept (retention removed it), but one to a card the store holds
    /// and sets aside still sets the done row aside: only a card that is gone, not a damaged one, is a link a done card may lose.
    #[test]
    fn a_done_card_linked_to_a_card_set_aside_is_set_aside_with_it() {
        let dir = fresh_dir("rows-aside-done-link");
        let ids = board_of(
            &dir,
            &[("kept", None), ("broken", None), ("done after it", None)],
            2,
        );
        // A card that says claimed with no owner is unreadable; the claimed card is finished by its holder.
        spoil(&dir, &ids[1], |row| row["state"] = json!("claimed"));
        let broken = ids[1].as_str().to_owned();
        spoil(&dir, &ids[2], |row| {
            row["state"] = json!("done");
            row["dependencies"] = json!([broken]);
        });
        let mut m = Mesh::new(Limits::default());
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
            .unwrap()
            .unwrap();
        assert_eq!(titles(&m), ["kept"]);
        let aside: Vec<(String, &str)> = board
            .take_set_aside()
            .into_iter()
            .map(|a| (a.id, a.reason))
            .collect();
        assert_eq!(
            aside,
            [
                (ids[1].as_str().to_owned(), "entry"),
                (ids[2].as_str().to_owned(), "link")
            ]
        );
    }

    #[test]
    fn a_claimed_card_set_aside_names_its_holder() {
        let dir = fresh_dir("rows-aside-claimed");
        let ids = board_of(&dir, &[("held", None), ("open", None)], 0);
        spoil(&dir, &ids[0], |row| {
            row["assignment_revision"] = json!(u64::MAX)
        });
        let mut m = Mesh::new(Limits::default());
        m.register(agent_in("a", "p"));
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
            .unwrap()
            .unwrap();
        assert_eq!(
            board.take_set_aside(),
            [Aside {
                id: ids[0].as_str().into(),
                project: "p".into(),
                holder: Some("a".into()),
                reason: "claim"
            }]
        );
        assert_eq!(titles(&m), ["open"]);
        assert!(m
            .task_complete(&AgentId::new("a"), ids[0].as_str(), "done")
            .is_err());
        // A flow on the card finds it gone, as any card no longer on the board, and ends its run (`EndWhy::TaskGone`).
        assert_eq!(
            agora_mesh::flow_drive::fact_of(&m, "p", ids[0].as_str(), Some("a"), false, true),
            agora_core::flow_run::TaskFact::Gone
        );
        assert_eq!(
            agora_mesh::flow_drive::fact_of(&m, "p", ids[1].as_str(), None, false, true),
            agora_core::flow_run::TaskFact::Open
        );
    }

    /// t-6454: what makes the whole store unreadable still sets it aside whole, with nothing kept beside it; and a row is never dropped
    /// without being kept: when the rows set aside cannot be written, the whole store is refused and left as it was. t-6599: that
    /// refusal is not a damaged store (never `InvalidData`, which sets it aside): it names the board's projects, and keeps the write's
    /// own error, a folder that cannot be written included.
    #[test]
    fn a_store_unreadable_as_a_whole_or_rows_that_cannot_be_kept_set_the_board_aside_whole() {
        let dir = fresh_dir("rows-aside-whole");
        let ids = board_of(&dir, &[("one", None), ("two", None)], 0);
        let good = std::fs::read(dir.join(FILE)).unwrap();
        let later = String::from_utf8(good.clone())
            .unwrap()
            .replace("\"version\":2", "\"version\":99");
        assert_ne!(later.as_bytes(), good.as_slice());
        for whole in [b"not a store".to_vec(), later.into_bytes()] {
            std::fs::write(dir.join(FILE), &whole).unwrap();
            let mut m = Mesh::new(Limits::default());
            let refused = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
                .err()
                .unwrap();
            assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
            assert!(!dir.join(rows_aside::FILE).exists());
            assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), whole);
        }
        std::fs::write(dir.join(FILE), &good).unwrap();
        // A card said claimed by nobody.
        let spoiled = spoil(&dir, &ids[1], |row| row["state"] = json!("claimed"));
        // Something that is not the file this node writes stands where the rows would be kept.
        for blocking in [true, false] {
            if blocking {
                std::fs::create_dir(dir.join(rows_aside::FILE)).unwrap();
            } else {
                std::fs::remove_dir(dir.join(rows_aside::FILE)).unwrap();
                std::fs::write(dir.join(rows_aside::FILE), b"{\"version\":9,\"rows\":[]}").unwrap();
            }
            let mut m = Mesh::new(Limits::default());
            let refused = LocalBoards::open(&dir, "n", &["p".into(), "q".into()].into(), &mut m)
                .err()
                .unwrap();
            assert_ne!(refused.kind(), io::ErrorKind::InvalidData);
            assert_eq!(
                AsideNotKept::of(&refused).map(|r| r.projects.clone()),
                Some(["p".to_owned(), "q".to_owned()].into())
            );
            assert_eq!(
                std::fs::read(dir.join(FILE)).unwrap(),
                spoiled,
                "the store is left as it was"
            );
        }
        assert!(rows_aside::count(&dir).is_err());
        std::fs::remove_file(dir.join(rows_aside::FILE)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |m: u32| {
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap()
            };
            mode(0o500);
            // Root writes through the mode: nothing to prove there.
            if std::fs::write(dir.join("probe"), b"").is_err() {
                let mut m = Mesh::new(Limits::default());
                let refused = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
                    .err()
                    .unwrap();
                assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied, "{refused}");
                assert!(AsideNotKept::of(&refused).is_some());
            }
            mode(0o700);
            let _ = std::fs::remove_file(dir.join("probe"));
            assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), spoiled);
        }
    }

    /// ADR-0155: a version and `review_off` that do not go together are not a store this node wrote.
    #[test]
    fn a_review_off_store_must_say_its_version() {
        let dir = fresh_dir("adopt-version");
        let mut active = Mesh::new(Limits::default());
        active.register(agent_in("b", "q"));
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        adopt(&mut board, "q", &mut active).unwrap();
        drop(board);
        let file = dir.join(FILE);
        let good = String::from_utf8(std::fs::read(&file).unwrap()).unwrap();
        for bad in [
            good.replace("\"version\":2", "\"version\":1"),
            good.replace("\"review_off\":[\"q\"]", "\"review_off\":[\"r\"]"),
        ] {
            assert_ne!(bad, good);
            std::fs::write(&file, &bad).unwrap();
            let mut m = Mesh::new(Limits::default());
            assert_eq!(
                LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
                    .err()
                    .map(|e| e.kind()),
                Some(io::ErrorKind::InvalidData),
                "{bad}"
            );
        }
    }

    fn who(agent: &str, first: u8) -> agora_core::team::AgentIdentity {
        agora_core::team::AgentIdentity {
            node: agora_core::NodeId::new("n"),
            agent: AgentId::new(agent),
            first_run: agora_core::RunId::new([first; 16]),
        }
    }

    fn proven(
        identity: &agora_core::team::AgentIdentity,
        run: u8,
    ) -> agora_mesh::broker::ProvenRun {
        agora_mesh::broker::ProvenRun {
            identity: identity.clone(),
            run: agora_core::RunId::new([run; 16]),
        }
    }

    fn reopen(dir: &Path) -> (LocalBoards, Mutex<Mesh>) {
        let mut mesh = Mesh::new(Limits::default());
        let board = LocalBoards::open_with(dir, "n", &["p".into()].into(), &mut mesh, true)
            .unwrap()
            .unwrap();
        (board, Mutex::new(mesh))
    }

    #[test]
    fn a_flow_review_settles_before_its_work_in_the_public_rows() {
        for choice in [Some(false), Some(true), None] {
            let dir = fresh_dir("review-pair");
            let (mut board, mesh) = reopen(&dir);
            let a = AgentId::new("a");
            let b = AgentId::new("b");
            for name in ["a", "b"] {
                mesh.lock().unwrap().register(agent_in(name, "p"));
            }
            let (work, review) = board
                .mutate(&mesh, "p", |m| {
                    let limits = m.limits();
                    let work = m
                        .task_create(&a, "work", "", &[])
                        .map_err(|e| e.to_error(&limits))?;
                    m.task_claim(&a, work.as_str())
                        .map_err(|e| e.to_error(&limits))?;
                    m.task_complete(&a, work.as_str(), "done")
                        .map_err(|e| e.to_error(&limits))?;
                    let review = m.flow_create_review("p", work.as_str(), 0)?;
                    m.task_claim(&b, review.as_str())
                        .map_err(|e| e.to_error(&limits))?;
                    m.task_complete(&b, review.as_str(), "review")
                        .map_err(|e| e.to_error(&limits))?;
                    Ok((work, review))
                })
                .unwrap();
            board.take_public_events(false);
            board
                .mutate(&mesh, "p", |m| {
                    match choice {
                        Some(accept) => m.review_decide("p", work.as_str(), 1, "owner", accept, 1),
                        None => m.flow_send_back("p", work.as_str(), 1, "checks", 1),
                    }
                    .map_err(|e| e.to_error(&m.limits()))
                })
                .unwrap();
            let rows: Vec<_> = board
                .take_public_events(false)
                .into_iter()
                .filter_map(|event| match event {
                    Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
                        task: Some(Task::Upsert(row)),
                        ..
                    }) => Some(row),
                    _ => None,
                })
                .collect();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].task_id, review.as_str());
            assert_eq!(rows[0].reviews.as_deref(), Some(work.as_str()));
            assert!(rows[0].done);
            assert_eq!(rows[1].task_id, work.as_str());
        }
    }

    /// t-6186: a card a person's edit or a flow made on this board names its creator (`TaskFields.created_by`: the flow's review task is
    /// created by `flow`). The store is read again after a restart with that row, and the hub is told who created it.
    #[test]
    fn a_flows_review_card_survives_a_restart_with_its_creator() {
        let dir = fresh_dir("flow-review-restart");
        let (mut board, mesh) = reopen(&dir);
        let a = AgentId::new("a");
        mesh.lock().unwrap().register(agent_in("a", "p"));
        let review = board
            .mutate(&mesh, "p", |m| {
                let limits = m.limits();
                let id = m
                    .task_create(&a, "work", "", &[])
                    .map_err(|e| e.to_error(&limits))?;
                m.task_claim(&a, id.as_str())
                    .map_err(|e| e.to_error(&limits))?;
                m.task_complete(&a, id.as_str(), "done")
                    .map_err(|e| e.to_error(&limits))?;
                m.flow_create_review("p", id.as_str(), 0)
            })
            .unwrap();
        drop(board);
        // Read again from the store (`reopen` refuses a store it cannot read).
        let (board, _mesh) = reopen(&dir);
        let shown = board.committed_rows[review.as_str()].public("n").fields;
        assert_eq!(
            shown.map(|f| f.created_by).as_deref(),
            Some(agora_mesh::broker::Mesh::FLOW_RELEASER)
        );
    }

    /// t-15815: on a machine's own board too, the person's move to To do gives a card the flow parked back to it, also after a restart.
    #[test]
    fn a_card_the_flow_parked_is_the_flows_again_after_the_persons_to_do() {
        use agora_protocol::v1;
        let dir = fresh_dir("parked-to-do");
        let (mut board, mesh) = reopen(&dir);
        let a = AgentId::new("a");
        mesh.lock().unwrap().register(agent_in("a", "p"));
        let to_do = |task_id: &str| {
            v1::board_edit::Edit::Change(v1::BoardTaskChange {
                task_id: task_id.into(),
                stage: Some(v1::TaskStage::Todo as i32),
                ..Default::default()
            })
        };
        let id = board
            .mutate(&mesh, "p", |m| {
                let limits = m.limits();
                let id = m
                    .task_create(&a, "work", "", &[])
                    .map_err(|e| e.to_error(&limits))?;
                m.edit_board("p", "", to_do(id.as_str()), 1)?;
                m.flow_set_aside("p", id.as_str(), Some("blocked"))?;
                Ok(id)
            })
            .unwrap();
        drop(board);
        let (mut board, mesh) = reopen(&dir);
        let next = |mesh: &Mutex<Mesh>| mesh.lock().unwrap().flow_next_task("p", false, None);
        assert_eq!(next(&mesh), None);
        board
            .mutate(&mesh, "p", |m| m.edit_board("p", "", to_do(id.as_str()), 2))
            .unwrap();
        drop(board);
        let (_board, mesh) = reopen(&dir);
        assert_eq!(next(&mesh), Some(id));
    }

    /// t-6675: the review of work the person sent back is done, with their decision on it, also after a restart.
    #[test]
    fn a_review_of_returned_work_is_still_done_after_a_restart() {
        let dir = fresh_dir("review-returned");
        let (mut board, mesh) = reopen(&dir);
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        for agent in ["a", "b"] {
            mesh.lock().unwrap().register(agent_in(agent, "p"));
        }
        let review = board
            .mutate(&mesh, "p", |m| {
                let limits = m.limits();
                let wire = |e: agora_mesh::broker::MeshError| e.to_error(&limits);
                let work = m.task_create(&a, "work", "", &[]).map_err(wire)?;
                m.task_claim(&a, work.as_str()).map_err(wire)?;
                m.task_complete(&a, work.as_str(), "done").map_err(wire)?;
                let review = m.flow_create_review("p", work.as_str(), 0)?;
                m.task_claim(&b, review.as_str()).map_err(wire)?;
                m.task_complete(&b, review.as_str(), "read").map_err(wire)?;
                m.review_decide("p", work.as_str(), 1, "owner", false, 5)
                    .map_err(wire)?;
                Ok(review)
            })
            .unwrap();
        drop(board);
        let (_board, mesh) = reopen(&dir);
        let card = mesh
            .lock()
            .unwrap()
            .board_task("p", review.as_str())
            .unwrap();
        assert_eq!(card.status, TaskStatus::Done);
        let report = card.review.unwrap().metadata;
        assert_eq!(report.state(), TaskReviewState::Returned);
        assert_eq!(report.reviewer_id, "owner");
    }

    /// ADR-0155 (agent-113's condition): with the team writer off, as long as the node does not offer `team.v1`, a Review board whose
    /// cards are claimed and handed on stays at version 1, which an older release reads.
    #[test]
    fn with_the_team_writer_off_a_claimed_card_leaves_the_store_at_version_1() {
        let dir = fresh_dir("writer-off");
        let mut active = Mesh::new(Limits::default());
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, false)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        let a = AgentId::new("a");
        mesh.lock().unwrap().register(agent_in("a", "p"));
        board
            .mutate(&mesh, "p", |m| {
                let id = m
                    .task_create(&a, "work", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))?;
                m.task_claim(&a, id.as_str())
                    .map_err(|e| e.to_error(&m.limits()))?;
                m.task_release(&a, id.as_str());
                Ok(())
            })
            .unwrap();
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(stored["version"], 1);
        assert!(stored["tasks"][0].get("holders").is_none(), "{stored}");
    }

    /// ADR-0155: a version 1 store does not say who held its cards. Read with the team writer on, every card it holds counts as held by
    /// every agent, so no agent may review it, and the next write keeps that (version 2, overflow).
    #[test]
    fn a_version_1_store_read_with_the_team_writer_on_lets_no_agent_review_its_cards() {
        let dir = fresh_dir("writer-on");
        let a = AgentId::new("a");
        let c = AgentId::new("c");
        let work = {
            let mut active = Mesh::new(Limits::default());
            let mut board =
                LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, false)
                    .unwrap()
                    .unwrap();
            let mesh = Mutex::new(active);
            mesh.lock().unwrap().register(agent_in("a", "p"));
            board
                .mutate(&mesh, "p", |m| {
                    m.task_create(&a, "work", "", &[])
                        .map_err(|e| e.to_error(&m.limits()))
                })
                .unwrap()
        };
        let (mut board, mesh) = reopen(&dir);
        for agent in ["a", "c"] {
            mesh.lock().unwrap().register(agent_in(agent, "p"));
        }
        let review = board
            .mutate(&mesh, "p", |m| {
                m.task_create_reviewing(&a, "review", "", &[], work.as_str())
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        assert!(matches!(
            mesh.lock().unwrap().task_claim(&c, review.as_str()),
            Err(agora_mesh::broker::MeshError::ReviewerIsAuthor { .. })
        ));
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(stored["version"], 2);
        let row = stored["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == work.as_str())
            .unwrap();
        assert_eq!(row["holders"]["overflow"], true, "{stored}");
        // Read back from disk, it is still so.
        drop((board, mesh));
        let (_board, mesh) = reopen(&dir);
        let mut m = mesh.lock().unwrap();
        m.register(agent_in("c", "p"));
        assert!(matches!(
            m.task_claim(&c, review.as_str()),
            Err(agora_mesh::broker::MeshError::ReviewerIsAuthor { .. })
        ));
    }

    /// ADR-0155: with the team writer on, a card nobody ever held stays reviewable through restarts: the store is written at version 2
    /// from the first write, so it is never read as one from before the switch.
    #[test]
    fn with_the_team_writer_on_a_card_nobody_held_stays_reviewable_through_restarts() {
        let dir = fresh_dir("writer-on-fresh");
        let (a, c) = (AgentId::new("a"), AgentId::new("c"));
        let work = {
            let (mut board, mesh) = reopen(&dir);
            mesh.lock().unwrap().register(agent_in("a", "p"));
            board
                .mutate(&mesh, "p", |m| {
                    m.task_create(&a, "work", "", &[])
                        .map_err(|e| e.to_error(&m.limits()))
                })
                .unwrap()
        };
        drop(reopen(&dir));
        let (mut board, mesh) = reopen(&dir);
        for agent in ["a", "c"] {
            mesh.lock().unwrap().register(agent_in(agent, "p"));
        }
        let review = board
            .mutate(&mesh, "p", |m| {
                m.task_create_reviewing(&a, "review", "", &[], work.as_str())
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        mesh.lock()
            .unwrap()
            .task_claim(&c, review.as_str())
            .unwrap();
    }

    #[test]
    fn specialists_survive_restart_and_block_lossy_handover() {
        use agora_core::team::specialists::{Change, Definition};
        let dir = fresh_dir("specialists");
        let (mut board, mesh) = reopen(&dir);
        board
            .change_team(&mesh, "p", |t| {
                t.apply_specialist(
                    0,
                    Change::Create(Definition {
                        name: "UX".into(),
                        icon: "palette".into(),
                        base: agora_core::team::Role::Developer,
                        instructions: "Test keyboard access".into(),
                    }),
                )
            })
            .unwrap();
        let mut stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(stored["version"], 7);
        let (mut restored, mesh) = reopen(&dir);
        assert_eq!(restored.team("p"), board.team("p"));
        let request = agora_protocol::v1::BoardJoinV2 {
            project_id: "p".into(),
            transfer_id: vec![1; 16],
        };
        assert!(restored
            .prepare_transfer(&request, [9; 32], true, &mesh, |_| Ok(None), |_, _| {}, 1)
            .is_err());
        assert_eq!(restored.board_state("p"), LocalTaskBoardState::Writable);
        stored["teams"][0]
            .as_object_mut()
            .unwrap()
            .remove("specialists");
        std::fs::write(dir.join(FILE), serde_json::to_vec(&stored).unwrap()).unwrap();
        let mut mesh = Mesh::new(Limits::default());
        assert!(LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut mesh, true).is_err());
    }

    /// ADR-0169 Amendment G (t-15782): a flow's cards beside its oldest are written beside it, at [`VERSION_9`], and read back in their order;
    /// the commit that ends the last run but one writes the store at the version it had, byte for byte as with that card alone. A store with
    /// cards no flow could have, or at a version that does not say what is in it, is not read.
    #[test]
    fn several_cards_of_a_flow_are_kept_at_their_own_version() {
        use agora_core::team::TeamChange;
        let flow = b"bugs".to_vec();
        let kept = crate::mesh_server::team_writer::flow_of(&agora_protocol::v1::FlowStatement {
            project_id: "p".into(),
            name: "bugs".into(),
            team_version: 1,
            flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                .as_ref()
                .to_vec(),
            flow,
            expires_at_ms: u64::MAX,
            ..Default::default()
        })
        .unwrap();
        let sha256 = kept.sha256;
        let dir = fresh_dir("several-cards");
        let bytes = || std::fs::read(dir.join(FILE)).unwrap();
        let read = || -> serde_json::Value { serde_json::from_slice(&bytes()).unwrap() };
        let (mut board, mesh) = reopen(&dir);
        let runs = board.flows.entry("p".into()).or_default();
        runs.insert(sha256, flows::FlowRuns::enabled(sha256));
        let add = TeamChange::FlowAdd {
            flow: kept,
            ended: Vec::new(),
        };
        board.change_team(&mesh, "p", |t| t.apply(0, &add)).unwrap();
        let card = |n: usize| {
            let mut rt = flows::FlowRuntime::enabled(sha256);
            rt.used.tasks_taken = 16;
            rt.task = Some(format!("t-{n}"));
            rt.given_agent = Some(format!("agent-{n}"));
            rt.review_task = n.is_multiple_of(2).then(|| format!("t-{}", 100 + n));
            rt.run = Some(agora_core::flow_run::RunState {
                step: n,
                phase: agora_core::flow_run::Phase::Waiting { since_ms: 5 },
                paused: (n == 2).then_some(agora_core::flow_run::Pause::Refused),
                loops: Default::default(),
                loop_count: 0,
                steps_used: 1,
                last_note: None,
                tail: None,
                carried: None,
                sent_back: false,
                given_to: agora_core::flow_run::Holder::Task,
                task_claim_revision: Some(n as u64),
                report: n as u64,
                refused: n.is_multiple_of(2),
                seen: 2 * n as u64,
            });
            // What is kept beside the stored run comes back to its own card.
            rt.refused_why = (n == 2).then_some(agora_mesh::flow_drive::CheckRefusal::Checkout);
            rt
        };
        let write = |board: &mut LocalBoards, cards: &[flows::FlowRuntime]| {
            let runs = flows::FlowRuns::of_cards(cards[0].clone(), &cards[1..]).unwrap();
            let flows = board.flows.get_mut("p").unwrap();
            flows.insert(sha256, runs);
            let rows = board.committed_rows.values().cloned().collect();
            let next = mesh.lock().unwrap().next_id();
            board.commit_rows(next, rows).unwrap();
        };
        write(&mut board, &[card(1)]);
        let mut alone = read();
        assert_eq!(alone["version"], VERSION_5);
        for n in [2, 16] {
            let cards: Vec<_> = (1..=n).map(card).collect();
            write(&mut board, &cards);
            let stored = read();
            assert_eq!(stored["version"], VERSION_9);
            assert_eq!(stored["flows"][0]["task"], "t-1", "the oldest where it was");
            assert_eq!(
                stored["flows"][0]["others"].as_array().unwrap().len(),
                n - 1
            );
            drop(board);
            let (back, _mesh) = reopen(&dir);
            let rows: Vec<_> = back.flows_of("p").into_iter().map(|(_, rt)| rt).collect();
            assert_eq!(rows, cards);
            board = back;
        }
        write(&mut board, &[card(1), card(2)]);
        let two = read();
        // The first ends: the next oldest stands in its place, at the version the store had.
        write(&mut board, &[card(2)]);
        let mut last = read();
        assert_eq!(last["version"], VERSION_5);
        assert_eq!(last["flows"][0]["task"], "t-2");
        write(&mut board, &[card(1)]);
        let mut again = read();
        for store in [&mut alone, &mut last, &mut again] {
            store.as_object_mut().unwrap().remove("revision");
        }
        assert_eq!(again, alone);
        drop(board);
        let opens = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut stored = two.clone();
            change(&mut stored);
            let read = serde_json::from_value::<Stored>(stored).ok()?;
            let teams = teams::restore(read.teams).ok()?;
            flows::restore(read.flows, &teams).ok().map(|_| ())
        };
        assert_eq!(opens(&|_| ()), Some(()));
        for task in ["t-1", "t-0", "x"] {
            assert_eq!(
                opens(&|s| s["flows"][0]["others"][0]["task"] = json!(task)),
                None
            );
        }
        assert_eq!(
            opens(&|s| s["flows"][0]["others"][0]["later"] = json!(1)),
            None
        );
        assert_eq!(
            opens(&|s| {
                s["flows"][0].as_object_mut().unwrap().remove("task");
            }),
            None
        );
        // At a version that says there is one card only, this node did not write it.
        let mut older = two.clone();
        older["version"] = json!(VERSION_5);
        std::fs::write(dir.join(FILE), serde_json::to_vec(&older).unwrap()).unwrap();
        let mut mesh = Mesh::new(Limits::default());
        assert!(LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut mesh, true).is_err());
    }

    /// ADR-0169 Amendment D (t-11088): several flows in force are written beside the one enabled last, at [`VERSION_8`], and read back in
    /// the order enabled through a restart; one flow alone is written as before. A store that is not as this node writes it is not read.
    #[test]
    fn several_flows_are_kept_at_their_own_version_and_read_back_in_order() {
        use agora_core::team::TeamChange;
        let kept = |version: u64, name: &str| {
            let flow = name.as_bytes().to_vec();
            crate::mesh_server::team_writer::flow_of(&agora_protocol::v1::FlowStatement {
                project_id: "p".into(),
                name: name.into(),
                team_version: version,
                flow_sha256: ring::digest::digest(&ring::digest::SHA256, &flow)
                    .as_ref()
                    .to_vec(),
                flow,
                expires_at_ms: u64::MAX,
                ..Default::default()
            })
            .unwrap()
        };
        let add = |version: u64, name: &str| TeamChange::FlowAdd {
            flow: kept(version, name),
            ended: Vec::new(),
        };
        let dir = fresh_dir("several-flows");
        let read = || -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap()
        };
        let versions = |board: &LocalBoards| {
            board
                .team("p")
                .flows()
                .iter()
                .map(|f| f.version)
                .collect::<Vec<_>>()
        };
        let (mut board, mesh) = reopen(&dir);
        // As adding does: the board keeps a runtime for each flow in force (t-11088 b4a).
        let mut enable = |version: u64, name: &str| {
            let sha256 = kept(version, name).sha256;
            board
                .flows
                .entry("p".into())
                .or_default()
                .insert(sha256, flows::FlowRuns::enabled(sha256));
            board
                .change_team(&mesh, "p", |t| t.apply(version - 1, &add(version, name)))
                .unwrap();
        };
        enable(1, "bugs");
        let one = read();
        assert_eq!(one["version"], VERSION_5);
        assert!(
            one["teams"][0].get("flows").is_none(),
            "one flow is written as before"
        );
        enable(2, "features");
        enable(3, "given back");
        let stored = read();
        assert_eq!(stored["version"], VERSION_8);
        assert_eq!(stored["teams"][0]["flows"].as_array().unwrap().len(), 2);
        assert_eq!(stored["flows"].as_array().unwrap().len(), 3, "a run each");
        assert_eq!(versions(&board), [1, 2, 3]);
        drop(board);
        let (restored, _mesh) = reopen(&dir);
        assert_eq!(versions(&restored), [1, 2, 3]);
        assert_eq!(restored.team("p").flow().map(|f| f.version), Some(3));
        assert_eq!(restored.flows_of("p").len(), 3, "each with its run");
        drop(restored);
        // The versions of the flows left in force, each with its run; `None` when the store is refused.
        let opens = |stored: &serde_json::Value| {
            std::fs::write(dir.join(FILE), serde_json::to_vec(stored).unwrap()).unwrap();
            let mut mesh = Mesh::new(Limits::default());
            let board =
                LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut mesh, true).ok()??;
            assert_eq!(board.flows_of("p").len(), versions(&board).len());
            Some(versions(&board))
        };
        let changed = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut s = stored.clone();
            change(&mut s);
            s
        };
        // Several flows at an older version: the store is not one this node wrote.
        let older = changed(&|s| s["version"] = json!(VERSION_7));
        assert_eq!(opens(&older), None);
        // t-15500: flows this node did not write so are set aside, and the board opens. The others out of order, or the last one written
        // among the others: none is known to be in force.
        let reversed = changed(&|s| s["teams"][0]["flows"].as_array_mut().unwrap().reverse());
        assert_eq!(opens(&reversed), Some(vec![]));
        let among = changed(&|s| {
            let t = &mut s["teams"][0];
            let last = t["flow"].clone();
            t["flow"] = t["flows"][1].clone();
            t["flows"][1] = last;
        });
        assert_eq!(opens(&among), Some(vec![]));
        // Without the one enabled last, or without the others: what is there stays.
        let no_last = changed(&|s| drop(s["teams"][0].as_object_mut().unwrap().remove("flow")));
        assert_eq!(opens(&no_last), Some(vec![1, 2]));
        let no_others = changed(&|s| drop(s["teams"][0].as_object_mut().unwrap().remove("flows")));
        assert_eq!(opens(&no_others), Some(vec![3]));
        // t-11088 b4a: a flow in force without its run; a run twice; a run of a flow not in force: that flow alone goes.
        let no_run = changed(&|s| drop(s["flows"].as_array_mut().unwrap().remove(0)));
        let run_twice = changed(&|s| {
            let mut first = s["flows"][0].clone();
            first["tasks_taken"] = json!(7);
            s["flows"].as_array_mut().unwrap().push(first);
        });
        let of_none = changed(&|s| s["flows"][0]["sha256"] = json!("ab".repeat(32)));
        for one_less in [no_run, run_twice, of_none] {
            assert_eq!(opens(&one_less).map(|left| left.len()), Some(2));
        }
        assert_eq!(
            opens(&stored),
            Some(vec![1, 2, 3]),
            "and as written, it opens"
        );
    }

    /// ADR-0155 decision 8: a team is written in the board's own file (version 2), answered only once durable, and read back at its
    /// version through a restart, also once every role is cleared, so a statement made against an older version stays refused.
    #[test]
    fn a_team_is_written_with_its_board_and_keeps_its_version_through_a_restart() {
        use agora_core::team::{Role, TeamError};
        use agora_mesh::broker::{team, TeamRefusal};
        let dir = fresh_dir("team");
        let (a, b) = (who("agent-1", 1), who("agent-2", 2));
        {
            let (mut board, mesh) = reopen(&dir);
            board
                .change_team(&mesh, "p", |t| {
                    team::set_role(t, 0, &a, Some(Role::Leader), Some(&proven(&a, 1)))
                })
                .unwrap();
            board
                .change_team(&mesh, "p", |t| {
                    team::set_role(t, 1, &b, Some(Role::Reviewer), None)
                })
                .unwrap();
            assert_eq!(mesh.lock().unwrap().team("p"), board.team("p"));
            // A project that is not on this board has no team written here.
            assert_eq!(
                board.change_team(&mesh, "elsewhere", |t| team::set_role(
                    t,
                    0,
                    &a,
                    Some(Role::Developer),
                    None
                )),
                Err(TeamWrite::Unavailable)
            );
        }
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(stored["version"], 2);
        assert_eq!(stored["teams"][0]["project"], "p");
        assert_eq!(stored["teams"][0]["version"], 2);
        let (mut board, mesh) = reopen(&dir);
        let team = mesh.lock().unwrap().team("p");
        assert_eq!(team.version(), 2);
        assert_eq!(
            team.leader().map(|(i, m)| (i.clone(), m.binding)),
            Some((a.clone(), Some(agora_core::RunId::new([1; 16]))))
        );
        for (expected, who) in [(2, &a), (3, &b)] {
            board
                .change_team(&mesh, "p", |t| team::set_role(t, expected, who, None, None))
                .unwrap();
        }
        drop(board);
        let (mut board, mesh) = reopen(&dir);
        assert_eq!(
            (board.team("p").version(), board.team("p").members().count()),
            (4, 0)
        );
        assert_eq!(mesh.lock().unwrap().team("p").version(), 4);
        assert_eq!(
            board.change_team(&mesh, "p", |t| team::set_role(
                t,
                0,
                &a,
                Some(Role::Developer),
                None
            )),
            Err(TeamWrite::Refused(TeamRefusal::Team(
                TeamError::StaleVersion { current: 4 }
            )))
        );
    }

    /// ADR-0155: a refused statement writes nothing; one that does not fit the store's budget is refused as full and writes nothing,
    /// and the board goes on writing.
    #[test]
    fn a_refused_or_oversized_team_statement_writes_nothing() {
        use agora_core::team::Role;
        use agora_mesh::broker::{team, TeamRefusal};
        let dir = fresh_dir("team-refused");
        let (mut board, mesh) = reopen(&dir);
        let a = who("agent-1", 1);
        board
            .change_team(&mesh, "p", |t| {
                team::set_role(t, 0, &a, Some(Role::Developer), None)
            })
            .unwrap();
        let before = std::fs::read(dir.join(FILE)).unwrap();
        assert_eq!(
            board.change_team(&mesh, "p", |t| team::set_role(
                t,
                1,
                &a,
                Some(Role::Leader),
                Some(&proven(&who("agent-1", 9), 9)),
            )),
            Err(TeamWrite::Refused(TeamRefusal::RunUnproven))
        );
        let reserve = std::mem::replace(&mut board.transfer_reserve, MAX_BYTES as usize);
        assert_eq!(
            board.change_team(&mesh, "p", |t| team::set_role(
                t,
                1,
                &a,
                Some(Role::Reviewer),
                None
            )),
            Err(TeamWrite::Full)
        );
        board.transfer_reserve = reserve;
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), before);
        assert_eq!(mesh.lock().unwrap().team("p").version(), 1);
        assert_eq!(board.team("p").version(), 1);
        assert!(!board.failed);
        board
            .change_team(&mesh, "p", |t| {
                team::set_role(t, 1, &a, Some(Role::Reviewer), None)
            })
            .unwrap();
    }

    /// A disk that takes no write (here, a folder this user may not write): nothing changes, the one who asked is told so and not that the
    /// board cannot be reached, and once the disk takes writes the same request is made.
    #[cfg(unix)]
    #[test]
    fn a_write_the_disk_refused_is_said_and_the_board_goes_on() {
        use agora_core::team::Role;
        use agora_mesh::broker::team;
        use std::os::unix::fs::PermissionsExt;
        let dir = fresh_dir("not-saved");
        let (mut board, mesh) = reopen(&dir);
        mesh.lock().unwrap().register(agent_in("agent-1", "p"));
        let role = |board: &mut LocalBoards| {
            let a = who("agent-1", 1);
            board.change_team(&mesh, "p", |t| {
                team::set_role(t, 0, &a, Some(Role::Developer), None)
            })
        };
        let make = |m: &mut Mesh| {
            m.task_create(&AgentId::new("agent-1"), "one", "", &[])
                .map(|id| id.as_str().to_string())
                .map_err(|e| e.to_error(&m.limits()))
        };
        let before = std::fs::read(dir.join(FILE)).ok();
        let mode = |m| std::fs::set_permissions(&*dir, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o500);
        // Root may write anyway; the case is then not reachable here.
        if std::fs::write(dir.join("probe"), "x").is_ok() {
            return;
        }
        let said = [
            board.mutate_readable(&mesh, "p", make),
            board.create_once(&mesh, "p", "k", 1, make),
        ];
        let team = role(&mut board);
        mode(0o700);
        for refused in said {
            assert_eq!(refused, Err(super::super::board_not_saved("p")));
        }
        assert_eq!(team, Err(TeamWrite::NotSaved));
        assert_eq!(std::fs::read(dir.join(FILE)).ok(), before);
        assert!(mesh.lock().unwrap().export_tasks().1.is_empty() && !board.failed);
        board.create_once(&mesh, "p", "k", 1, make).unwrap();
        role(&mut board).unwrap();
        assert_eq!(mesh.lock().unwrap().export_tasks().1.len(), 1);
        // A write whose outcome is unknown froze the board: that is another matter.
        std::fs::remove_dir_all(&dir).unwrap();
        for _ in 0..2 {
            let refused = board.mutate_readable(&mesh, "p", make);
            assert_eq!(refused, Err(super::super::board_unavailable("p")));
        }
    }

    /// ADR-0155: after a write whose outcome is unknown, the board freezes: no team change is written or shown, and the team stays as
    /// it was in the broker.
    #[test]
    fn after_a_failed_team_write_nothing_more_is_written_or_shown() {
        use agora_core::team::Role;
        use agora_mesh::broker::team;
        let dir = fresh_dir("team-failed");
        let (mut board, mesh) = reopen(&dir);
        let a = who("agent-1", 1);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            board.change_team(&mesh, "p", |t| team::set_role(
                t,
                0,
                &a,
                Some(Role::Developer),
                None
            )),
            Err(TeamWrite::Unavailable)
        );
        assert_eq!(mesh.lock().unwrap().team("p").version(), 0);
        assert_eq!(board.team("p").version(), 0);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            board.change_team(&mesh, "p", |t| team::set_role(
                t,
                0,
                &a,
                Some(Role::Developer),
                None
            )),
            Err(TeamWrite::Unavailable)
        );
        assert!(!dir.join(FILE).exists());
    }

    /// ADR-0155: teams are read only as this node writes them: a team's project is on the board, its version is positive, its roles
    /// are known, and a store holding one says version 2. A store that says another version is refused, not replaced; a team row that is not
    /// so is set aside, and the board opens without it (t-15500).
    #[test]
    fn a_team_this_node_did_not_write_is_never_taken_as_a_team() {
        use agora_core::team::Role;
        use agora_mesh::broker::team;
        let dir = fresh_dir("team-foreign");
        {
            let (mut board, mesh) = reopen(&dir);
            board
                .change_team(&mesh, "p", |t| {
                    team::set_role(t, 0, &who("agent-1", 1), Some(Role::Developer), None)
                })
                .unwrap();
        }
        let file = dir.join(FILE);
        let good = String::from_utf8(std::fs::read(&file).unwrap()).unwrap();
        let older = good.replace("\"version\":2,\"node\"", "\"version\":1,\"node\"");
        assert_ne!(older, good);
        std::fs::write(&file, &older).unwrap();
        let mut m = Mesh::new(Limits::default());
        assert_eq!(
            LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
                .err()
                .map(|e| e.kind()),
            Some(io::ErrorKind::InvalidData)
        );
        assert_eq!(std::fs::read(&file).unwrap(), older.as_bytes());
        for (bad, field) in [
            (
                good.replace("\"project\":\"p\"", "\"project\":\"r\""),
                "project",
            ),
            (good.replace("developer", "owner"), "role"),
            (
                good.replace("\"version\":1,\"members\"", "\"version\":0,\"members\""),
                "version",
            ),
        ] {
            assert_ne!(bad, good);
            std::fs::write(&file, &bad).unwrap();
            let mut m = Mesh::new(Limits::default());
            let board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut m)
                .unwrap()
                .unwrap();
            assert_eq!(board.team("p").members().count(), 0, "{bad}");
            assert_eq!(m.team("p").members().count(), 0, "{bad}");
            let (row, copy) = team_aside::kept(&dir).unwrap().pop().unwrap();
            assert_eq!(row.field, field);
            assert_eq!(std::fs::read(dir.join(copy)).unwrap(), bad.as_bytes());
        }
    }

    /// ADR-0155 decision 5: a card's review provenance (the task it reviews, the agents that held either) is on disk, so a restart
    /// never lets an author review its own work; it makes the store version 2.
    #[test]
    fn review_provenance_survives_a_restart() {
        let dir = fresh_dir("provenance");
        let (mut board, mesh) = reopen(&dir);
        let (a, b, c) = (AgentId::new("a"), AgentId::new("b"), AgentId::new("c"));
        for agent in ["a", "b", "c"] {
            mesh.lock().unwrap().register(agent_in(agent, "p"));
        }
        let work = board
            .mutate(&mesh, "p", |m| {
                let id = m
                    .task_create(&a, "work", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))?;
                m.task_claim(&a, id.as_str())
                    .map_err(|e| e.to_error(&m.limits()))?;
                Ok(id)
            })
            .unwrap();
        board
            .mutate(&mesh, "p", |m| {
                m.task_release(&a, work.as_str());
                Ok(())
            })
            .unwrap();
        let review = board
            .mutate(&mesh, "p", |m| {
                m.task_create_reviewing(&c, "review", "", &[], work.as_str())
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        board
            .mutate(&mesh, "p", |m| {
                m.task_claim(&b, work.as_str())
                    .map_err(|e| e.to_error(&m.limits()))?;
                // Held after the link was made, and given back: only the card's own holders remember b.
                m.task_release(&b, work.as_str());
                Ok(())
            })
            .unwrap();
        drop((board, mesh));
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(stored["version"], 2);
        let (_board, mesh) = reopen(&dir);
        let mut m = mesh.lock().unwrap();
        for agent in ["a", "b", "c"] {
            m.register(agent_in(agent, "p"));
        }
        for author in [&a, &b] {
            assert!(
                matches!(
                    m.task_claim(author, review.as_str()),
                    Err(agora_mesh::broker::MeshError::ReviewerIsAuthor { .. })
                ),
                "{author:?}"
            );
        }
        m.task_claim(&c, review.as_str()).unwrap();
    }

    /// ADR-0155: a project with a team, also one whose roles are all cleared, or with a review link is never prepared for a hub that
    /// did not agree on `team.v1`: the join waits, and its cards never leave without the team or the link. To one that did, the
    /// links go with the cards (t-2931 slice 3d-3).
    #[test]
    fn a_project_with_a_team_or_a_review_link_waits_for_a_hub_that_takes_them() {
        use agora_core::team::Role;
        use agora_mesh::broker::team;
        use agora_protocol::v1::BoardJoinV2;
        let prepare_for = |board: &mut LocalBoards, mesh: &Mutex<Mesh>, id: u8, hub_teams: bool| {
            let request = BoardJoinV2 {
                project_id: "p".into(),
                transfer_id: vec![id; 16],
            };
            board.prepare_transfer(
                &request,
                [9; 32],
                hub_teams,
                mesh,
                |_| Ok(None),
                |_, _| {},
                1,
            )
        };
        let prepare = |board: &mut LocalBoards, mesh: &Mutex<Mesh>, id: u8| {
            prepare_for(board, mesh, id, false)
        };
        let a = who("agent-1", 1);
        let dir = fresh_dir("team-join");
        let (mut board, mesh) = reopen(&dir);
        board
            .change_team(&mesh, "p", |t| {
                team::set_role(t, 0, &a, Some(Role::Developer), None)
            })
            .unwrap();
        board
            .change_team(&mesh, "p", |t| team::set_role(t, 1, &a, None, None))
            .unwrap();
        assert!(prepare(&mut board, &mesh, 1).is_err());
        assert_eq!(board.board_state("p"), LocalTaskBoardState::Writable);

        let dir = fresh_dir("link-join");
        let (mut board, mesh) = reopen(&dir);
        mesh.lock().unwrap().register(agent_in("a", "p"));
        let by = AgentId::new("a");
        let work = board
            .mutate(&mesh, "p", |m| {
                m.task_create(&by, "work", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        assert!(
            prepare(&mut board, &mesh, 2).is_ok(),
            "a board without either goes"
        );
        let dir = fresh_dir("link-join-2");
        let (mut board, mesh) = reopen(&dir);
        mesh.lock().unwrap().register(agent_in("a", "p"));
        board
            .mutate(&mesh, "p", |m| {
                let work = m
                    .task_create(&by, "work", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))?;
                m.task_create_reviewing(&by, "review", "", &[], work.as_str())
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
        let _ = work;
        assert!(prepare(&mut board, &mesh, 3).is_err());
        assert_eq!(board.board_state("p"), LocalTaskBoardState::Writable);
        let taken = prepare_for(&mut board, &mesh, 4, true).unwrap();
        let id_of = |title: &str| {
            taken
                .tasks
                .iter()
                .find(|t| t.title == title)
                .unwrap()
                .task_id
                .clone()
        };
        let review = taken.tasks.iter().find(|t| t.title == "review").unwrap();
        assert_eq!(
            review.reviews,
            Some(id_of("work")),
            "the link, by its id here"
        );
        assert!(taken.team.is_none());
    }

    /// ADR-0155 (t-2931 slice 3d-3, agora-ac's crash cases): the team is frozen with the board and handed over at its version; a
    /// retried prepare gets the same snapshot; a refusal unfreezes it, and the same team is not offered again until it changes; an
    /// accepted commit against a team store that no longer holds the frozen team is refused and the board stays frozen; the accepted
    /// one drops the team here (on disk, in the broker, and its queued changes) in the same write as the cards.
    #[test]
    fn a_team_is_frozen_with_its_board_and_leaves_with_the_accepted_join() {
        use agora_core::team::Role;
        use agora_mesh::broker::team;
        use agora_protocol::v1::{BoardJoinCommit, BoardJoinOutcome, BoardJoinV2};
        use LocalTaskBoardState::{Frozen, Promoted, Writable};
        let prepare_at =
            |board: &mut LocalBoards, mesh: &Mutex<Mesh>, id: u8, hub_teams: bool, now: u64| {
                let request = BoardJoinV2 {
                    project_id: "p".into(),
                    transfer_id: vec![id; 16],
                };
                board.prepare_transfer(
                    &request,
                    [9; 32],
                    hub_teams,
                    mesh,
                    |_| Ok(None),
                    |_, _| {},
                    now,
                )
            };
        let prepare = |board: &mut LocalBoards, mesh: &Mutex<Mesh>, id: u8, hub_teams: bool| {
            prepare_at(board, mesh, id, hub_teams, 1)
        };
        let decide = |id: u8, outcome: BoardJoinOutcome| BoardJoinCommit {
            project_id: "p".into(),
            transfer_id: vec![id; 16],
            outcome: outcome as i32,
            decided_at_ms: 5,
            ..Default::default()
        };
        let a = who("agent-1", 1);
        let dir = fresh_dir("team-handover");
        let (mut board, mesh) = reopen(&dir);
        board
            .change_team(&mesh, "p", |t| {
                team::set_role(t, 0, &a, Some(Role::Developer), None)
            })
            .unwrap();
        assert!(prepare(&mut board, &mesh, 1, false).is_err(), "no team.v1");
        assert_eq!(board.board_state("p"), Writable);
        // (a) The change written before the prepare is in the frozen snapshot, and the team cannot change under it.
        let first = prepare(&mut board, &mesh, 1, true).unwrap();
        let frozen = first.team.clone().unwrap();
        assert_eq!(
            (
                frozen.team_version,
                frozen.members.len(),
                frozen.local_board_node_id.as_str()
            ),
            (1, 1, "n")
        );
        assert_eq!(board.board_state("p"), Frozen);
        assert!(matches!(
            board.change_team(&mesh, "p", |t| team::set_role(
                t,
                1,
                &a,
                Some(Role::Reviewer),
                None
            )),
            Err(TeamWrite::Joining)
        ));
        // (b) A retried prepare (a lost reply) gets the identical snapshot.
        assert_eq!(prepare(&mut board, &mesh, 1, true).unwrap(), first);
        // (d) A refusal unfreezes the team; the same team is not offered again, a changed one is.
        board
            .commit_transfer(&decide(1, BoardJoinOutcome::Refused), [9; 32], &mesh)
            .unwrap();
        assert_eq!(board.board_state("p"), Writable);
        assert!(prepare(&mut board, &mesh, 2, true).is_err());
        assert_eq!(board.board_state("p"), Writable);
        // agora-ac's P2: a refusal may have passed (a lease conflict, the other machine gone): after the backoff the same team is
        // offered once more; refused again, it waits again. The backoff counts from this node's first look at the refusal (1), before
        // the hub's time of it (5) (t-3669).
        let backoff = 1 + promotion::REFUSED_TEAM_BACKOFF_MS;
        assert!(prepare_at(&mut board, &mesh, 2, true, backoff - 1).is_err());
        prepare_at(&mut board, &mesh, 2, true, backoff).unwrap();
        board
            .commit_transfer(&decide(2, BoardJoinOutcome::Refused), [9; 32], &mesh)
            .unwrap();
        assert!(prepare(&mut board, &mesh, 3, true).is_err());
        board
            .change_team(&mesh, "p", |t| {
                team::set_role(t, 1, &a, Some(Role::Reviewer), None)
            })
            .unwrap();
        // ADR-0169 (t-6003): a flow enabled on the team leaves with it.
        let statement = agora_protocol::v1::FlowStatement {
            project_id: "p".into(),
            name: "f".into(),
            team_version: 3,
            ..Default::default()
        };
        board
            .enable_flow(
                &mesh,
                "p",
                2,
                agora_core::team::KeptFlow {
                    sha256: [7; 32],
                    version: 3,
                    expires_at_ms: u64::MAX,
                    statement: prost::Message::encode_to_vec(&statement),
                },
                agora_protocol::flow::Enables::ReplacesAll,
            )
            .unwrap();
        assert!(board.flow("p").is_some());
        let second = prepare(&mut board, &mesh, 3, true).unwrap();
        assert_eq!(second.team.as_ref().unwrap().team_version, 3);
        // (c) A team store that no longer holds the frozen team (a restored file) refuses the accepted commit; the board stays frozen.
        let kept = board.teams["p"].clone();
        let older = agora_core::team::TeamState::restore(
            1,
            [(
                a.clone(),
                agora_core::team::TeamMember {
                    role: Role::Developer,
                    binding: None,
                },
            )],
        )
        .unwrap();
        board.teams.insert("p".into(), older);
        assert!(board
            .commit_transfer(&decide(3, BoardJoinOutcome::Accepted), [9; 32], &mesh)
            .is_err());
        assert_eq!(board.board_state("p"), Frozen);
        board.teams.insert("p".into(), kept);
        board
            .commit_transfer(&decide(3, BoardJoinOutcome::Accepted), [9; 32], &mesh)
            .unwrap();
        assert_eq!(board.board_state("p"), Promoted);
        assert_eq!(board.team("p").version(), 0);
        assert_eq!(mesh.lock().unwrap().team("p").version(), 0);
        assert!(
            !board.team_events.iter().any(|e| matches!(e,
                Body::TeamChanged(c) if c.project_id == "p")
                || matches!(e,
                Body::FlowChanged(c) if c.project_id == "p")),
            "no queued change of a handed-over team or its flow is sent"
        );
        assert_eq!(board.flow("p"), None);
        drop(board);
        let (board, _mesh) = reopen(&dir);
        assert_eq!(board.board_state("p"), Promoted);
        assert_eq!(board.team("p").version(), 0, "gone on disk too");
        assert_eq!(board.flow("p"), None, "and its flow");
    }

    /// follow-ups (t-2931 slice 3d-3, agora-ac's nit): the backoff after a refused team counts on this node's clock. A hub running a
    /// day ahead stamps its refusal a day ahead; the same team is still offered again one backoff after this node saw the refusal.
    #[test]
    fn a_refused_teams_backoff_counts_on_the_nodes_clock_not_the_hubs() {
        use agora_core::team::Role;
        use agora_mesh::broker::team;
        use agora_protocol::v1::{BoardJoinCommit, BoardJoinOutcome, BoardJoinV2};
        const DAY: u64 = 24 * 60 * 60 * 1000;
        let prepare_at = |board: &mut LocalBoards, mesh: &Mutex<Mesh>, id: u8, now: u64| {
            let request = BoardJoinV2 {
                project_id: "p".into(),
                transfer_id: vec![id; 16],
            };
            board.prepare_transfer(&request, [9; 32], true, mesh, |_| Ok(None), |_, _| {}, now)
        };
        let a = who("agent-1", 1);
        let dir = fresh_dir("team-refused-skew");
        let (mut board, mesh) = reopen(&dir);
        board
            .change_team(&mesh, "p", |t| {
                team::set_role(t, 0, &a, Some(Role::Developer), None)
            })
            .unwrap();
        let now = 1_000;
        prepare_at(&mut board, &mesh, 1, now).unwrap();
        let refusal = BoardJoinCommit {
            project_id: "p".into(),
            transfer_id: vec![1; 16],
            outcome: BoardJoinOutcome::Refused as i32,
            decided_at_ms: now + DAY,
            ..Default::default()
        };
        board.commit_transfer(&refusal, [9; 32], &mesh).unwrap();
        assert!(
            prepare_at(&mut board, &mesh, 2, now + 1).is_err(),
            "within the backoff"
        );
        let backoff = now + 1 + promotion::REFUSED_TEAM_BACKOFF_MS;
        assert!(prepare_at(&mut board, &mesh, 2, backoff - 1).is_err());
        // One backoff on this node's clock, not the hub's day ahead.
        prepare_at(&mut board, &mesh, 2, backoff).unwrap();
    }

    /// ADR-0155: an adoption that cannot be written leaves the project with the broker alone, and the board as it was.
    #[test]
    fn an_adoption_that_cannot_be_written_changes_nothing() {
        let dir = fresh_dir("adopt-full");
        let mut active = Mesh::new(Limits::default());
        active.register(agent_in("b", "q"));
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        let rows: Vec<TaskEntry> = (1..=MAX_TASKS + 1)
            .map(|n| TaskEntry {
                id: TaskId::new(format!("t-{n}")),
                project: "q".into(),
                title: "x".into(),
                detail: String::new(),
                depends_on: Vec::new(),
                parent_task_id: None,
                status: TaskStatus::Open,
                owner: None,
                creator: None,
                summary: None,
                review: None,
                fields: None,
                reviews: None,
                holders: Default::default(),
                authors: Default::default(),
            })
            .collect();
        active.import_tasks((MAX_TASKS + 2) as u64, &rows);
        let before = std::fs::read(dir.join(FILE)).unwrap();
        assert!(adopt(&mut board, "q", &mut active).is_err());
        assert!(!board.without_review("q") && !board.failed && !active.durable_board("q"));
        assert!(!board.projects().any(|p| p == "q"));
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), before);
        // The board still writes its own project.
        let mesh = Mutex::new(active);
        mesh.lock().unwrap().register(agent_in("a", "p"));
        board
            .mutate(&mesh, "p", |m| {
                m.task_create(&AgentId::new("a"), "still works", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap();
    }

    #[test]
    fn local_review_capacity_refuses_without_allocating_a_task_id() {
        let dir = std::env::temp_dir().join(format!("lb-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let id = AgentId::new("agent");
        let mut active = Mesh::new(Limits::default());
        active.register(AgentInfo {
            id: id.clone(),
            kind: "fixture".into(),
            node: "n".into(),
            project: "p".into(),
            label: "a".into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        let mut board = LocalBoards::open(&dir, "n", &["p".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        let next = active.next_id();
        let mesh = Mutex::new(active);
        let create = |m: &mut Mesh| {
            m.task_create(&id, "task", "", &[])
                .map_err(|e| e.to_error(&m.limits()))
        };
        board.row_sizes = (1..=MAX_TASKS)
            .map(|id| (format!("existing-{id}"), 1))
            .collect();
        let refused = board.mutate(&mesh, "p", create).unwrap_err();
        assert_eq!(refused.code, agora_protocol::ErrorCode::BoardFull);
        // ADR-0177 (c): the refusal says which limit, how many cards and the most.
        assert!(
            matches!(refused.params.get("limit"), Some(agora_protocol::ParamValue::Str(l)) if l == "store_cards")
        );
        assert!(
            matches!(refused.params.get("max"), Some(agora_protocol::ParamValue::Int(m)) if *m == MAX_TASKS as i64)
        );
        assert!(
            matches!(refused.params.get("count"), Some(agora_protocol::ParamValue::Int(c)) if *c > MAX_TASKS as i64)
        );
        assert_eq!(mesh.lock().unwrap().next_id(), next);
        board.row_sizes.clear();
        board.row_bytes = MAX_BYTES as usize;
        let refused = board.mutate(&mesh, "p", create).unwrap_err();
        assert_eq!(refused.code, agora_protocol::ErrorCode::BoardFull);
        assert!(
            matches!(refused.params.get("limit"), Some(agora_protocol::ParamValue::Str(l)) if l == "store_bytes")
        );
        assert_eq!(mesh.lock().unwrap().next_id(), next);
        assert!(mesh
            .lock()
            .unwrap()
            .task_list(&id, None)
            .unwrap()
            .is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn local_review_handoff_rejects_one_byte_over_capacity_without_charging() {
        let dir = std::env::temp_dir().join(format!("lb-hand-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let mut active = Mesh::new(Limits {
            messages_per_window: 1,
            ..Limits::default()
        });
        let sender = AgentId::new("a");
        for id in [&sender, &AgentId::new("longer-recipient")] {
            active.register(AgentInfo {
                id: id.clone(),
                kind: "fixture".into(),
                node: "n".into(),
                project: "p".into(),
                label: id.as_str().into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        }
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, false)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        let id = board
            .mutate(&mesh, "p", |m| {
                let id = m.task_create(&sender, "task", "", &[]).unwrap();
                m.task_claim(&sender, id.as_str()).unwrap();
                Ok(id)
            })
            .unwrap();
        let handoff = |m: &mut Mesh| {
            m.handoff(
                &sender,
                "longer-recipient",
                Some(id.as_str()),
                "summary",
                &[],
                10,
            )
            .map_err(|error| error.to_error(&m.limits()))
        };
        let (next_before, mut staged) = {
            let active = mesh.lock().unwrap();
            (active.next_id(), active.stage_project_handoff("p", &sender))
        };
        handoff(&mut staged).unwrap();
        let (next, tasks) = staged.export_tasks();
        let candidate = Stored {
            version: VERSION,
            node: "n".into(),
            revision: board.revision + 1,
            next,
            projects: ["p".into()].into(),
            // As the board writes them: with the team writer off, without review provenance.
            tasks: tasks
                .into_iter()
                .map(|task| Row {
                    reviews: None,
                    holders: None,
                    authors: None,
                    ..Row::from_entry(task)
                })
                .collect(),
            transfers: Vec::new(),
            review_off: BTreeSet::new(),
            teams: Vec::new(),
            flows: Vec::new(),
        };
        let canonical_bytes = board.row_bytes;
        // Model already-encoded rows of the rest of the board taking nearly
        // all the budget. The same handoff is admitted at the exact limit.
        board.row_bytes += MAX_BYTES as usize - serde_json::to_vec(&candidate).unwrap().len();
        assert!(board.check_capacity("p", &staged, None).is_ok());
        board.row_bytes += 1;
        assert_eq!(
            board
                .mutate_handoff(&mesh, "p", &sender, None, handoff)
                .unwrap_err()
                .code,
            agora_protocol::ErrorCode::BoardFull
        );
        assert_eq!(mesh.lock().unwrap().next_id(), next_before);
        board.row_bytes = canonical_bytes;
        board
            .mutate_handoff(&mesh, "p", &sender, None, handoff)
            .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn local_review_commit_does_not_hold_the_mesh_lock_or_overwrite_other_projects() {
        let dir = std::env::temp_dir().join(format!("lb-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let mut active = Mesh::new(Limits::default());
        let a = AgentId::new("a");
        let b = AgentId::new("b");
        for (agent, project) in [(&a, "p"), (&b, "q")] {
            active.register(AgentInfo {
                id: agent.clone(),
                kind: "fixture".into(),
                node: "n".into(),
                project: project.into(),
                label: agent.as_str().into(),
                worktree: String::new(),
                state: "idle".into(),
            });
        }
        let mut board = LocalBoards::open(&dir, "n", &["p".into(), "q".into()].into(), &mut active)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        board
            .mutate(&mesh, "q", |mesh| {
                mesh.task_create(&b, "already durable", "", &[]).unwrap();
                Ok(())
            })
            .unwrap();
        board
            .mutate_and_commit(
                &mesh,
                "p",
                None,
                |mesh| {
                    mesh.task_create(&a, "first", "", &[]).unwrap();
                    Ok(())
                },
                |board, candidate| {
                    let mut active = mesh.try_lock().unwrap();
                    assert!(active.task_list(&a, None).unwrap().is_empty());
                    assert_eq!(active.task_list(&b, None).unwrap().len(), 1);
                    active.set_state(&b, "working");
                    drop(active);
                    board.commit_project("p", candidate, None)
                },
            )
            .unwrap();
        let active = mesh.lock().unwrap();
        assert_eq!(active.task_list(&a, None).unwrap()[0].title, "first");
        assert_eq!(
            active.task_list(&b, None).unwrap()[0].title,
            "already durable"
        );
        assert_eq!(active.agent_info(&b).unwrap().state, "working");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// t-10607: a project that holds [`KEEP_DONE`] done cards and a few open ones has more cards than a join takes
    /// (`MAX_HANDOVER_TASKS`), and used to be refused every time. The join now carries every open card, the done card an open one
    /// needs, and the newest of the other done cards up to the cap; the older done cards are left out and a kept done card's link to
    /// one of them is dropped.
    #[test]
    fn a_board_with_500_done_cards_and_open_ones_is_handed_over_with_the_newest_done_cards() {
        let dir = fresh_dir("handover-cap");
        let limits = Limits {
            tasks_per_window: 100_000,
            ..Limits::default()
        };
        let mut active = Mesh::new(limits);
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, true)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        let a = AgentId::new("a");
        mesh.lock().unwrap().register(agent_in("a", "p"));
        let ids = board
            .mutate(&mesh, "p", |m| {
                let mut ids: Vec<TaskId> = Vec::new();
                for i in 0..KEEP_DONE {
                    // The sixth done card depends on the second one, which the join leaves out.
                    let deps = if i == 5 {
                        vec![ids[1].as_str().to_owned()]
                    } else {
                        vec![]
                    };
                    let id = m
                        .task_create(&a, &format!("done {i}"), "", &deps)
                        .map_err(|e| e.to_error(&m.limits()))?;
                    m.task_claim(&a, id.as_str())
                        .map_err(|e| e.to_error(&m.limits()))?;
                    m.task_complete(&a, id.as_str(), "ok")
                        .map_err(|e| e.to_error(&m.limits()))?;
                    if m.review_enabled("p") {
                        m.review_decide("p", id.as_str(), 1, "owner", true, 1)
                            .map_err(|e| e.to_error(&m.limits()))?;
                    }
                    ids.push(id);
                }
                // Three open cards; one needs the first done card.
                for (title, deps) in [
                    ("open 0", vec![ids[0].as_str().to_owned()]),
                    ("open 1", vec![]),
                    ("open 2", vec![]),
                ] {
                    m.task_create(&a, title, "", &deps)
                        .map_err(|e| e.to_error(&m.limits()))?;
                }
                Ok(ids)
            })
            .unwrap();
        // The third done card answered a transfer: retention keeps it, and so does the join (its receipts replay a retried transfer).
        board
            .committed_rows
            .get_mut(ids[2].as_str())
            .unwrap()
            .transfer_receipts = Some(Vec::new());
        let request = agora_protocol::v1::BoardJoinV2 {
            project_id: "p".into(),
            transfer_id: vec![1; 16],
        };
        let snapshot = board
            .prepare_transfer(&request, [9; 32], true, &mesh, |_| Ok(None), |_, _| {}, 1)
            .unwrap(); // a join over the cap of cards is carried with the newest done ones
        assert_eq!(snapshot.tasks.len(), agora_mesh::broker::MAX_HANDOVER_TASKS);
        let sent: BTreeSet<&str> = snapshot.tasks.iter().map(|t| t.task_id.as_str()).collect();
        // Every open card, and the done card the first one needs.
        assert_eq!(
            snapshot
                .tasks
                .iter()
                .filter(|t| t.state == agora_protocol::v1::BoardJoinTaskState::Open as i32)
                .count(),
            3
        );
        assert!(sent.contains(ids[0].as_str()));
        // The oldest of the other done cards are the ones left out: three of them (not the third, which keeps its receipts).
        let left: Vec<&str> = ids
            .iter()
            .map(TaskId::as_str)
            .filter(|id| !sent.contains(id))
            .collect();
        assert_eq!(left, [ids[1].as_str(), ids[3].as_str(), ids[4].as_str()]);
        // The kept done card that depended on a card left out keeps no dangling link (the hub refuses one it cannot map).
        let sixth = snapshot
            .tasks
            .iter()
            .find(|t| t.task_id == ids[5].as_str())
            .unwrap();
        assert!(sixth.depends_on.is_empty(), "{:?}", sixth.depends_on);
        for task in &snapshot.tasks {
            assert!(
                task.depends_on
                    .iter()
                    .chain(task.parent_task_id.iter())
                    .all(|id| sent.contains(id.as_str())),
                "{}",
                task.task_id
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Node-local board retention (G020 (b), t-6162): a project keeps its newest [`KEEP_DONE`] done cards. The
    /// older ones go at the next change of the project, never one a card not done still needs nor one the change itself touched; the
    /// hub is told each removal once (`remove_task_id`), and the store keeps them gone through a restart.
    #[test]
    fn a_projects_oldest_done_cards_beyond_the_kept_ones_are_removed_and_said() {
        let dir = fresh_dir("retention");
        let limits = Limits {
            tasks_per_window: 100_000,
            ..Limits::default()
        };
        let mut active = Mesh::new(limits);
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, true)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        let a = AgentId::new("a");
        mesh.lock().unwrap().register(agent_in("a", "p"));
        let ids = board
            .mutate(&mesh, "p", |m| {
                let mut ids = Vec::new();
                for i in 0..KEEP_DONE + 4 {
                    let id = m
                        .task_create(&a, &format!("done {i}"), "", &[])
                        .map_err(|e| e.to_error(&m.limits()))?;
                    m.task_claim(&a, id.as_str())
                        .map_err(|e| e.to_error(&m.limits()))?;
                    m.task_complete(&a, id.as_str(), "ok")
                        .map_err(|e| e.to_error(&m.limits()))?;
                    // The owner accepts it (this board has Review).
                    if m.review_enabled("p") {
                        m.review_decide("p", id.as_str(), 1, "owner", true, 1)
                            .map_err(|e| e.to_error(&m.limits()))?;
                    }
                    ids.push(id);
                }
                // A card not done that needs the first one.
                m.task_create(&a, "needs the first", "", &[ids[0].as_str().to_owned()])
                    .map_err(|e| e.to_error(&m.limits()))?;
                Ok(ids)
            })
            .unwrap();
        let done = |mesh: &Mutex<Mesh>| {
            mesh.lock()
                .unwrap()
                .export_tasks()
                .1
                .iter()
                .filter(|t| t.status == TaskStatus::Done)
                .count()
        };
        assert_eq!(
            done(&mesh),
            KEEP_DONE + 4,
            "the change that made them keeps them"
        );
        let _ = board.take_public_events(false);
        // The next change of the project trims the oldest done cards past the kept ones, keeping the one still needed.
        board
            .mutate(&mesh, "p", |m| {
                m.task_create(&a, "next", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))?;
                Ok(())
            })
            .unwrap();
        let gone: Vec<&str> = ids[1..=4].iter().map(TaskId::as_str).collect();
        assert_eq!(done(&mesh), KEEP_DONE);
        for id in &gone {
            assert!(!mesh.lock().unwrap().has_task(id), "{id}");
            assert!(!board.committed_rows.contains_key(*id), "{id}");
        }
        assert!(
            mesh.lock().unwrap().has_task(ids[0].as_str()),
            "still needed"
        );
        assert!(mesh.lock().unwrap().has_task(ids[5].as_str()));
        let said: Vec<String> = board
            .take_public_events(false)
            .into_iter()
            .filter_map(|e| match e {
                Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
                    task: Some(Task::RemoveTaskId(id)),
                    project_id,
                    ..
                }) if project_id == "p" => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(said, gone, "each removal said once");
        assert!(board.take_public_events(false).iter().all(|e| !matches!(
            e,
            Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
                task: Some(Task::RemoveTaskId(_)),
                ..
            })
        )));
        drop(board);
        let (_, mesh) = reopen(&dir);
        assert_eq!(done(&mesh), KEEP_DONE, "gone through a restart");
        assert!(!mesh.lock().unwrap().has_task(gone[0]));
    }

    /// t-6718 (review card): the trim and a finished child's parent. A removed card's done children keep the parent id (both are done,
    /// so nothing waits on it; `docs/specs/mesh-tools.md`), the board and its store go on loading with a parent that is gone, and a
    /// parent that a card not done still points at is not trimmed.
    #[test]
    fn a_trimmed_done_parent_leaves_its_done_child_whole_and_one_with_an_open_child_stays() {
        let dir = fresh_dir("retention-parent");
        let limits = Limits {
            tasks_per_window: 100_000,
            ..Limits::default()
        };
        let mut active = Mesh::new(limits);
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, true)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        let a = AgentId::new("a");
        mesh.lock().unwrap().register(agent_in("a", "p"));
        let finish = |m: &mut Mesh, id: &TaskId| -> Result<(), agora_protocol::Error> {
            m.task_claim(&a, id.as_str())
                .map_err(|e| e.to_error(&m.limits()))?;
            m.task_complete(&a, id.as_str(), "ok")
                .map_err(|e| e.to_error(&m.limits()))?;
            if m.review_enabled("p") {
                m.review_decide("p", id.as_str(), 1, "owner", true, 1)
                    .map_err(|e| e.to_error(&m.limits()))?;
            }
            Ok(())
        };
        let (done_parent, done_child, held_parent, open_child) = board
            .mutate(&mesh, "p", |m| {
                m.enable_review("p");
                let lim = |m: &Mesh| m.limits();
                let done_parent = m
                    .task_create(&a, "done parent", "", &[])
                    .map_err(|e| e.to_error(&lim(m)))?;
                let done_child = m
                    .task_create_subtask(&a, "done child", "", &[], done_parent.as_str())
                    .map_err(|e| e.to_error(&lim(m)))?;
                let held_parent = m
                    .task_create(&a, "held parent", "", &[])
                    .map_err(|e| e.to_error(&lim(m)))?;
                let open_child = m
                    .task_create_subtask(&a, "open child", "", &[], held_parent.as_str())
                    .map_err(|e| e.to_error(&lim(m)))?;
                // Done, oldest first: the parent an open child points at, the other parent, its child; then fillers up to one card
                // past the kept ones, so the trim has one card to take: the oldest it may, which is not the held parent.
                finish(m, &held_parent)?;
                finish(m, &done_parent)?;
                finish(m, &done_child)?;
                for i in 0..KEEP_DONE - 2 {
                    let id = m
                        .task_create(&a, &format!("filler {i}"), "", &[])
                        .map_err(|e| e.to_error(&lim(m)))?;
                    finish(m, &id)?;
                }
                Ok((done_parent, done_child, held_parent, open_child))
            })
            .unwrap();
        // The next change trims the oldest done cards past the kept ones.
        board
            .mutate(&mesh, "p", |m| {
                m.task_create(&a, "next", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))?;
                Ok(())
            })
            .unwrap();
        let state = |mesh: &Mutex<Mesh>| {
            let rows = mesh.lock().unwrap().export_tasks().1;
            let find = |id: &TaskId| rows.iter().find(|r| r.id == *id).cloned();
            (
                find(&done_parent),
                find(&done_child),
                find(&held_parent),
                find(&open_child),
            )
        };
        let check = |mesh: &Mutex<Mesh>, when: &str| {
            let (dp, dc, hp, oc) = state(mesh);
            assert!(dp.is_none(), "{when}: the done parent was trimmed");
            let dc = dc.unwrap_or_else(|| panic!("{when}: the done child went with its parent"));
            assert_eq!(
                dc.parent_task_id.as_ref(),
                Some(&done_parent),
                "{when}: the child keeps the parent id"
            );
            assert_eq!(dc.status, TaskStatus::Done, "{when}");
            assert!(
                hp.is_some(),
                "{when}: a parent an open child points at stays"
            );
            assert_eq!(
                oc.unwrap().parent_task_id.as_ref(),
                Some(&held_parent),
                "{when}"
            );
        };
        check(&mesh, "after the trim");
        drop(board);
        let (_, mesh) = reopen(&dir);
        check(&mesh, "after a restart");
    }

    /// t-6162 follow-up: a promotion never sends a link to a card it does not bring, which the hub refuses the whole join for. A done
    /// card whose parent and dependency retention removed (gone from the store, as the trim leaves it) goes without those links; a
    /// card's links to cards the join brings stay.
    #[test]
    fn a_promotion_leaves_out_a_done_cards_links_to_cards_retention_removed() {
        let dir = fresh_dir("promotion-gone-links");
        // The card that will be done is the one claimed, so it has its holder as a finished card does.
        let ids = board_of(
            &dir,
            &[
                ("kept", None),
                ("trimmed parent", None),
                ("trimmed dependency", None),
                ("after it", Some(0)),
                ("done", None),
            ],
            4,
        );
        spoil(&dir, &ids[4], |row| {
            row["state"] = json!("done");
            row["parents"] = json!(ids[1].as_str());
            row["dependencies"] = json!([ids[2].as_str(), ids[0].as_str()]);
        });
        // As retention leaves the store: the parent's and the dependency's rows are gone.
        let file = dir.join(FILE);
        let mut stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        stored["tasks"]
            .as_array_mut()
            .unwrap()
            .retain(|row| row["id"] != ids[1].as_str() && row["id"] != ids[2].as_str());
        std::fs::write(&file, serde_json::to_vec(&stored).unwrap()).unwrap();
        let (mut board, mesh) = reopen(&dir);
        let request = agora_protocol::v1::BoardJoinV2 {
            project_id: "p".into(),
            transfer_id: vec![7; 16],
        };
        let snapshot = board
            .prepare_transfer(&request, [9; 32], true, &mesh, |_| Ok(None), |_, _| {}, 1)
            .unwrap();
        let sent = |id: &TaskId| {
            snapshot
                .tasks
                .iter()
                .find(|t| t.task_id == id.as_str())
                .unwrap()
                .clone()
        };
        let done = sent(&ids[4]);
        assert_eq!(
            done.parent_task_id, None,
            "a trimmed parent's id is left out"
        );
        assert_eq!(
            done.depends_on,
            [ids[0].as_str()],
            "only the dependency the join brings"
        );
        assert_eq!(
            sent(&ids[3]).depends_on,
            [ids[0].as_str()],
            "an open card's link stays"
        );
        let all: std::collections::BTreeSet<&str> =
            snapshot.tasks.iter().map(|t| t.task_id.as_str()).collect();
        for task in &snapshot.tasks {
            for link in task
                .parent_task_id
                .iter()
                .chain(&task.depends_on)
                .chain(&task.reviews)
            {
                assert!(all.contains(link.as_str()), "{} links {link}", task.task_id);
            }
        }
    }

    /// t-6718 (review card): the same for a dependency. A done card waits on nothing, so the trim may take a done card a newer done card
    /// depended on; that newer card must still be on the board after a restart, as it was before it.
    #[test]
    fn a_done_card_whose_dependency_was_trimmed_is_still_there_after_a_restart() {
        let dir = fresh_dir("retention-dependency");
        let limits = Limits {
            tasks_per_window: 100_000,
            ..Limits::default()
        };
        let mut active = Mesh::new(limits);
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, true)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        let a = AgentId::new("a");
        mesh.lock().unwrap().register(agent_in("a", "p"));
        let (first, second) = board
            .mutate(&mesh, "p", |m| {
                let lim = |m: &Mesh| m.limits();
                let first = m
                    .task_create(&a, "first", "", &[])
                    .map_err(|e| e.to_error(&lim(m)))?;
                let second = m
                    .task_create(&a, "second", "", &[first.as_str().to_owned()])
                    .map_err(|e| e.to_error(&lim(m)))?;
                let finish = |m: &mut Mesh, id: &TaskId| -> Result<(), agora_protocol::Error> {
                    m.task_claim(&a, id.as_str())
                        .map_err(|e| e.to_error(&lim(m)))?;
                    m.task_complete(&a, id.as_str(), "ok")
                        .map_err(|e| e.to_error(&lim(m)))?;
                    if m.review_enabled("p") {
                        m.review_decide("p", id.as_str(), 1, "owner", true, 1)
                            .map_err(|e| e.to_error(&lim(m)))?;
                    }
                    Ok(())
                };
                finish(m, &first)?;
                finish(m, &second)?;
                for i in 0..KEEP_DONE - 1 {
                    let id = m
                        .task_create(&a, &format!("filler {i}"), "", &[])
                        .map_err(|e| e.to_error(&lim(m)))?;
                    finish(m, &id)?;
                }
                Ok((first, second))
            })
            .unwrap();
        board
            .mutate(&mesh, "p", |m| {
                m.task_create(&a, "next", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))?;
                Ok(())
            })
            .unwrap();
        let has = |mesh: &Mutex<Mesh>, id: &TaskId| mesh.lock().unwrap().has_task(id.as_str());
        assert!(!has(&mesh, &first), "the oldest done card was trimmed");
        assert!(has(&mesh, &second), "its dependent stays");
        drop(board);
        let (_, mesh) = reopen(&dir);
        assert!(!has(&mesh, &first));
        assert!(
            has(&mesh, &second),
            "after a restart the dependent card was set aside"
        );
    }

    /// t-6162: at the store's bound a change does not fail while the project has done cards to spare; they are trimmed to
    /// fewer than [`KEEP_DONE`] first, and `board.full` is said only when none is left to trim.
    #[test]
    fn at_the_stores_bound_done_cards_are_trimmed_before_board_full() {
        let dir = fresh_dir("retention-full");
        let limits = Limits {
            tasks_per_window: 100_000,
            ..Limits::default()
        };
        let mut active = Mesh::new(limits);
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, true)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        let a = AgentId::new("a");
        mesh.lock().unwrap().register(agent_in("a", "p"));
        board
            .mutate(&mesh, "p", |m| {
                for i in 0..MAX_TASKS {
                    let id = m
                        .task_create(&a, &format!("card {i}"), "", &[])
                        .map_err(|e| e.to_error(&m.limits()))?;
                    if i < KEEP_DONE {
                        m.task_claim(&a, id.as_str())
                            .map_err(|e| e.to_error(&m.limits()))?;
                        m.task_complete(&a, id.as_str(), "ok")
                            .map_err(|e| e.to_error(&m.limits()))?;
                        if m.review_enabled("p") {
                            m.review_decide("p", id.as_str(), 1, "owner", true, 1)
                                .map_err(|e| e.to_error(&m.limits()))?;
                        }
                    }
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(board.committed_rows.len(), MAX_TASKS);
        let create = |board: &mut LocalBoards| {
            board.mutate(&mesh, "p", |m| {
                m.task_create(&a, "one more", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
        };
        assert!(
            create(&mut board).is_ok(),
            "done cards were trimmed to make room"
        );
        let done = mesh
            .lock()
            .unwrap()
            .export_tasks()
            .1
            .iter()
            .filter(|t| t.status == TaskStatus::Done)
            .count();
        assert_eq!(done, KEEP_DONE_WHEN_FULL[0]);
        assert_eq!(
            board.committed_rows.len(),
            MAX_TASKS - (KEEP_DONE - KEEP_DONE_WHEN_FULL[0]) + 1
        );
    }

    /// t-6718: a store full of another project's done cards no longer refuses this project's add: when its own trim is not enough, the
    /// other project's done cards are trimmed by the same rule (to [`KEEP_DONE_WHEN_FULL`]`[0]`, never to 0), in a commit of its own, said to the hub as
    /// removed; a card its flow run names stays, and a project whose promotion waits is not touched.
    #[test]
    fn a_store_full_of_another_projects_done_cards_makes_room_for_this_ones_add() {
        let dir = fresh_dir("retention-others");
        let limits = Limits {
            tasks_per_window: 100_000,
            ..Limits::default()
        };
        let mut active = Mesh::new(limits);
        let mut board = LocalBoards::open_with(
            &dir,
            "n",
            &["p".into(), "q".into()].into(),
            &mut active,
            true,
        )
        .unwrap()
        .unwrap();
        let mesh = Mutex::new(active);
        let (a, b) = (AgentId::new("a"), AgentId::new("b"));
        mesh.lock().unwrap().register(agent_in("a", "p"));
        mesh.lock().unwrap().register(agent_in("b", "q"));
        // q: KEEP_DONE done cards (all it keeps); p: open cards up to the store's bound.
        board
            .mutate(&mesh, "q", |m| {
                for i in 0..KEEP_DONE {
                    let id = m
                        .task_create(&b, &format!("q {i}"), "", &[])
                        .map_err(|e| e.to_error(&m.limits()))?;
                    m.task_claim(&b, id.as_str())
                        .map_err(|e| e.to_error(&m.limits()))?;
                    m.task_complete(&b, id.as_str(), "ok")
                        .map_err(|e| e.to_error(&m.limits()))?;
                    if m.review_enabled("q") {
                        m.review_decide("q", id.as_str(), 1, "owner", true, 1)
                            .map_err(|e| e.to_error(&m.limits()))?;
                    }
                }
                Ok(())
            })
            .unwrap();
        board
            .mutate(&mesh, "p", |m| {
                for i in 0..MAX_TASKS - KEEP_DONE {
                    m.task_create(&a, &format!("p {i}"), "", &[])
                        .map_err(|e| e.to_error(&m.limits()))?;
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(board.committed_rows.len(), MAX_TASKS);
        let done_of = |project: &str| {
            mesh.lock()
                .unwrap()
                .export_tasks()
                .1
                .iter()
                .filter(|t| t.project == project && t.status == TaskStatus::Done)
                .count()
        };
        assert_eq!(done_of("q"), KEEP_DONE);
        board
            .mutate(&mesh, "p", |m| {
                m.task_create(&a, "one more", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap(); // q's done cards were trimmed to make room for p's add
        assert_eq!(done_of("q"), KEEP_DONE_WHEN_FULL[0]);
        assert_eq!(
            board.committed_rows.len(),
            MAX_TASKS - (KEEP_DONE - KEEP_DONE_WHEN_FULL[0]) + 1
        );
        assert_eq!(
            board.removed_rows.values().filter(|p| *p == "q").count(),
            KEEP_DONE - KEEP_DONE_WHEN_FULL[0],
            "the hub is told of each, as for any retention"
        );
        // q is down to what a project keeps: a still fuller store is refused, q's done history is never wiped to make room (item 42).
        board
            .mutate(&mesh, "p", |m| {
                for i in 0..KEEP_DONE - KEEP_DONE_WHEN_FULL[0] - 1 {
                    m.task_create(&a, &format!("p more {i}"), "", &[])
                        .map_err(|e| e.to_error(&m.limits()))?;
                }
                Ok(())
            })
            .unwrap();
        let refused = board
            .mutate(&mesh, "p", |m| {
                m.task_create(&a, "one too many", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))
            })
            .unwrap_err();
        assert_eq!(refused.code, agora_protocol::ErrorCode::BoardFull);
        assert_eq!(
            done_of("q"),
            KEEP_DONE_WHEN_FULL[0],
            "q keeps what a project keeps"
        );
    }

    fn finish_in_reverse(name: &str) -> (Tmp, Vec<TaskId>) {
        let (dir, mut board, mesh, _) = board_with_done(name, 0);
        let a = AgentId::new("a");
        let ids = board
            .mutate(&mesh, "p", |m| {
                let mut ids = Vec::new();
                for i in 0..2 {
                    let id = m.task_create(&a, &format!("card {i}"), "", &[]).unwrap();
                    m.task_claim(&a, id.as_str()).unwrap();
                    m.task_complete(&a, id.as_str(), "ok").unwrap();
                    if i != 0 {
                        m.review_decide("p", id.as_str(), 1, "owner", true, 1)
                            .unwrap();
                    }
                    ids.push(id);
                }
                Ok(ids)
            })
            .unwrap();
        board
            .mutate(&mesh, "p", |m| {
                m.review_decide("p", ids[0].as_str(), 1, "owner", true, 2)
                    .unwrap();
                Ok(())
            })
            .unwrap();
        (dir, ids)
    }

    // docs/specs/mesh-tools.md: retention orders Done cards by when they became done.
    #[test]
    fn retention_remembers_completion_order_across_restart() {
        let (dir, ids) = finish_in_reverse("completion-order");
        let (board, active) = reopened(&dir, "p");
        let mut candidate = active.stage_project_tasks("p");
        candidate.trim_done("p", 1, &BTreeSet::new(), |id| board.done_at(id));
        assert!(candidate.has_task(ids[0].as_str()));
        assert!(!candidate.has_task(ids[1].as_str()));
    }

    #[test]
    fn later_completions_preserve_the_old_order_after_two_restarts() {
        let (dir, ids) = finish_in_reverse("two-restarts");
        let (mut board, mut active) = reopened(&dir, "p");
        active.register(agent_in("a", "p"));
        let mesh = Mutex::new(active);
        let a = AgentId::new("a");
        let last = board
            .mutate(&mesh, "p", |m| {
                let id = m.task_create(&a, "last", "", &[]).unwrap();
                m.task_claim(&a, id.as_str()).unwrap();
                m.task_complete(&a, id.as_str(), "ok").unwrap();
                m.review_decide("p", id.as_str(), 1, "owner", true, 3)
                    .unwrap();
                Ok(id)
            })
            .unwrap();
        drop(board);
        let (board, active) = reopened(&dir, "p");
        let mut candidate = active.stage_project_tasks("p");
        assert_eq!(
            candidate.trim_done("p", 2, &BTreeSet::new(), |id| board.done_at(id)),
            vec![ids[1].clone()]
        );
        assert!(board.done_at(&ids[0]) < board.done_at(&last));
    }

    #[test]
    fn reopening_then_finishing_moves_a_card_to_the_end() {
        use agora_protocol::v1::{board_edit::Edit, BoardTaskReopen, TaskStage};
        let (dir, ids) = finish_in_reverse("finish-again");
        let (mut board, mut active) = reopened(&dir, "p");
        active.register(agent_in("a", "p"));
        let mesh = Mutex::new(active);
        let id = ids[1].as_str();
        board
            .mutate(&mesh, "p", |m| {
                m.edit_board(
                    "p",
                    "owner",
                    Edit::Reopen(BoardTaskReopen {
                        task_id: id.into(),
                        stage: TaskStage::Todo as i32,
                    }),
                    3,
                )
            })
            .unwrap();
        assert_eq!(board.committed_rows[id].done_position, None);
        board
            .mutate(&mesh, "p", |m| {
                let a = AgentId::new("a");
                m.task_claim(&a, id).unwrap();
                m.task_complete(&a, id, "again").unwrap();
                m.review_decide("p", id, 2, "owner", true, 4).unwrap();
                Ok(())
            })
            .unwrap();
        assert!(board.done_at(&ids[0]) < board.done_at(&ids[1]));
    }

    #[test]
    fn legacy_row_order_survives_a_promotion_prepare() {
        let (dir, ids) = finish_in_reverse("legacy-order");
        let path = dir.join(FILE);
        let mut stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let rows = stored["tasks"].as_array_mut().unwrap();
        assert!(rows.iter().all(|row| row.get("done_position").is_none()));
        rows[0]["assignment_revision"] = json!(2);
        rows[1]["assignment_revision"] = json!(1);
        std::fs::write(path, serde_json::to_vec(&stored).unwrap()).unwrap();
        let (mut board, active) = reopened(&dir, "p");
        assert!(board.take_set_aside().is_empty());
        assert_eq!(board.committed_rows.len(), 2);
        let request = agora_protocol::v1::BoardJoinV2 {
            project_id: "p".into(),
            transfer_id: vec![1; 16],
        };
        board
            .prepare_transfer(
                &request,
                [9; 32],
                true,
                &Mutex::new(active),
                |_| Ok(None),
                |_, _| {},
                5,
            )
            .unwrap();
        assert!(board.done_at(&ids[1]) < board.done_at(&ids[0]));
    }

    /// t-6162: a board of project `p` with `n` done cards (accepted, as Review is on), oldest first.
    fn board_with_done(name: &str, n: usize) -> (Tmp, LocalBoards, Mutex<Mesh>, Vec<TaskId>) {
        let dir = fresh_dir(name);
        let limits = Limits {
            tasks_per_window: 100_000,
            ..Limits::default()
        };
        let mut active = Mesh::new(limits);
        let mut board = LocalBoards::open_with(&dir, "n", &["p".into()].into(), &mut active, true)
            .unwrap()
            .unwrap();
        let mesh = Mutex::new(active);
        let a = AgentId::new("a");
        mesh.lock().unwrap().register(agent_in("a", "p"));
        let ids = board
            .mutate(&mesh, "p", |m| {
                let mut ids = Vec::new();
                for i in 0..n {
                    let id = m
                        .task_create(&a, &format!("done {i}"), "", &[])
                        .map_err(|e| e.to_error(&m.limits()))?;
                    m.task_claim(&a, id.as_str())
                        .map_err(|e| e.to_error(&m.limits()))?;
                    m.task_complete(&a, id.as_str(), "ok")
                        .map_err(|e| e.to_error(&m.limits()))?;
                    if m.review_enabled("p") {
                        m.review_decide("p", id.as_str(), 1, "owner", true, 1)
                            .map_err(|e| e.to_error(&m.limits()))?;
                    }
                    ids.push(id);
                }
                Ok(ids)
            })
            .unwrap();
        // The folder lives as long as the board's test: `Tmp` removes it when dropped.
        (dir, board, mesh, ids)
    }

    fn one_more(board: &mut LocalBoards, mesh: &Mutex<Mesh>) {
        let a = AgentId::new("a");
        board
            .mutate(mesh, "p", |m| {
                m.task_create(&a, "next", "", &[])
                    .map_err(|e| e.to_error(&m.limits()))?;
                Ok(())
            })
            .unwrap();
    }

    /// t-6162 (agent-224's review): the cards a project's flow run names, its task and its review task, are kept past [`KEEP_DONE`]
    /// however old, so a run at its end or waiting on a done task still finds them.
    #[test]
    fn retention_keeps_the_cards_a_flow_run_names() {
        let (_dir, mut board, mesh, ids) = board_with_done("retention-flow", KEEP_DONE + 3);
        board.flows.entry("p".into()).or_default().insert(
            [1; 32],
            flows::FlowRuntime {
                sha256: [1; 32],
                state: agora_protocol::v1::FlowState::Enabled,
                used: Default::default(),
                task: Some(ids[0].as_str().to_owned()),
                run: None,
                given_agent: None,
                review_task: Some(ids[1].as_str().to_owned()),
                stopped: Vec::new(),
                refused_why: None,
            }
            .into(),
        );
        one_more(&mut board, &mesh);
        let has = |id: &TaskId| mesh.lock().unwrap().has_task(id.as_str());
        assert!(
            has(&ids[0]) && has(&ids[1]),
            "the flow's task and review task"
        );
        assert!(
            !has(&ids[2]) && !has(&ids[3]) && !has(&ids[4]),
            "the oldest others go"
        );
        assert!(has(&ids[5]));
    }

    /// t-6162 (agent-224's review): while a promotion of the project waits for its outcome, retention removes nothing; once it has none
    /// pending, the next change trims as usual.
    #[test]
    fn retention_removes_nothing_while_a_promotion_waits() {
        let (_dir, mut board, mesh, ids) = board_with_done("retention-transfer", KEEP_DONE + 2);
        board
            .transfers
            .push(promotion::Transfer::pending_for_test("p"));
        one_more(&mut board, &mesh);
        let has = |id: &TaskId| mesh.lock().unwrap().has_task(id.as_str());
        assert!(ids.iter().all(has), "nothing removed while it waits");
        board.transfers.clear();
        one_more(&mut board, &mesh);
        assert!(!has(&ids[0]) && !has(&ids[1]) && has(&ids[2]));
    }

    /// t-6162: a card that answered a transfer (its receipts make a retry replay) is kept by the ordinary trim.
    #[test]
    fn retention_keeps_a_card_with_transfer_receipts() {
        let (_dir, mut board, mesh, ids) = board_with_done("retention-receipts", KEEP_DONE + 2);
        board
            .committed_rows
            .get_mut(ids[0].as_str())
            .unwrap()
            .transfer_receipts = Some(Vec::new());
        one_more(&mut board, &mesh);
        let has = |id: &TaskId| mesh.lock().unwrap().has_task(id.as_str());
        assert!(has(&ids[0]), "the card with receipts");
        assert!(!has(&ids[1]) && !has(&ids[2]) && has(&ids[3]));
    }
}
