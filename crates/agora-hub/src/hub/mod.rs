//! The hub: one place that owns the store and the live view, takes events from node sessions, and fans them
//! out to subscribers (clients). No sockets and no framing: the server layer authenticates a peer, runs a
//! [`NodeSession`] for it and hands payloads here; a client connection calls [`Hub::subscribe`].
//!
//! Guarantees:
//! - An event is applied to the store, folded into the view and offered to subscribers as one step under one lock,
//!   so a subscription that takes its snapshot (or backlog) and registers for live events in that same step sees
//!   every event exactly once, in order, however many nodes are ingesting at the same time.
//! - A subscriber that cannot keep up is dropped, not waited for: ingestion never blocks on a slow client. It
//!   reconnects with `after = last position seen` and gets the backlog (or a fresh snapshot if too far behind).
//! - Facts only the hub can know (a node's connection dropped) are recorded as events from producer `hub`, in the
//!   same log, so every client learns them the same way and a rebuilt view agrees with the live one.

use std::ops::Deref;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard};

use agora_protocol::v1::event::Body;
use agora_protocol::v1::TaskHandoffDeliveryState as DeliveryState;
use agora_protocol::v1::{self, Event, NodeLink, NodeLinkReason, NodeOffline};
use prost::Message;

use crate::ca::RESERVED_HUB_ID;
use crate::projection::View;
use crate::session::{Ingest, NodeSession, SessionError};
use crate::store::{Append, EventStore, SqliteStore, StoreError};

mod activity;
mod agent_notices;
mod board_join_repeat;
mod board_keys;
mod board_recover;
mod boards;
pub(crate) mod broadcast;
#[cfg(test)]
mod flow_faults_tests;
mod flow_owed;
mod flow_person;
mod flows;
mod github_drafts;
pub mod held_notices;
mod ingest;
pub(crate) use ingest::IngestRun;
pub(crate) mod leader_transfer;
pub(crate) mod replay_checkpoint;
pub(crate) use flows::{checked_of, refusal_text, GiveAnswer, FLOW_TICK};
pub(crate) use leader_transfer::moved_answer as leader_transfer_answer;
mod project_quota;
mod quota_view;
mod stream;
mod take_backs;
mod task_checkpoint;
mod task_give;
mod task_history;
pub(crate) mod task_transfer;
mod tasks;
pub(crate) mod team_chat;
mod teams;

/// Events a subscriber may have queued before it is considered too slow and dropped.
pub const SUBSCRIBER_BUFFER: usize = 1024;
/// How many missed events are held in memory at once while they are sent to a returning subscriber ([`Backlog`]).
const PAGE: usize = 250;
/// t-15158: how often one machine's claim of a newer epoch may add an audit row ([`Hub::note_superseded`]).
const EPOCH_CLAIM_EVERY_MS: u64 = 60_000;
/// A subscriber that resumes from a position replays at most this many events, or this many bytes of them; further behind, it gets
/// a fresh snapshot instead (architecture review R3): what a returning client costs must not grow with how long it was away. The
/// budget is checked under the hub lock; the events are read after it, a page at a time ([`Backlog`]).
pub const MAX_REPLAY_EVENTS: u64 = 10_000;
pub const MAX_REPLAY_BYTES: usize = 8 << 20;

/// Whether the agent that holds `task` keeps it: its run made the claim and runs, or is to go on. A forgotten agent (or one of a forgotten
/// machine) keeps nothing: its claims go back at the board's next look.
fn claim_kept(view: &View, project: &str, task: &crate::projection::TaskView, hub_ms: u64) -> bool {
    view.agents.get(&task.owner).is_some_and(|agent| {
        agent.project_id == project
            && agent.keeps_claims_from(task.board_position)
            && agent.paused.as_ref().is_none_or(|p| p.holds_tasks(hub_ms))
    })
}

#[derive(Default)]
struct BoardRuns {
    retained: std::collections::BTreeMap<agora_core::TaskId, agora_core::AgentId>,
    /// ADR-0124 Amendment B: the runs whose leases the board keeps while their agents are off it.
    kept_leases: std::collections::BTreeMap<agora_core::AgentId, u64>,
    lost: Vec<(String, agora_core::AgentId)>,
}

impl BoardRuns {
    /// `hub_ms` is this hub's own clock, whatever time an event says: how long a paused agent has kept what it holds.
    fn for_project(g: &Inner, project: &str, hub_ms: u64) -> Self {
        let mut runs = Self {
            kept_leases: crate::board::kept_lease_runs(&g.view, project),
            ..Self::default()
        };
        for pending in g.handoffs.values().filter(|p| p.board_project == project) {
            let id = &pending.delivery.task_id;
            let Some(task) = g.view.tasks.get(&format!("{project}/{id}")) else {
                continue;
            };
            if task.board_revision != Some(pending.task_revision) {
                continue;
            }
            let receiver = agora_core::AgentId::new(pending.receiver());
            // t-6322 (step 2b-2b): or the receiver resumed for mail since, its new run carrying what it was handed while dormant.
            let carried = || {
                g.view.agents.get(&pending.receiver()).is_some_and(|agent| {
                    agent.project_id == project
                        && agent.carried_since.is_some()
                        && agent.keeps_claims_from(task.board_position)
                })
            };
            if pending
                .receiver_run(&g.view)
                .is_some_and(|agent| agent.keeps_claims_from(task.board_position))
                || carried()
            {
                runs.retained.insert(agora_core::TaskId::new(id), receiver);
            } else {
                runs.lost.push((id.clone(), receiver));
            }
        }
        // The maintainer's decision of 2026-11-29 (ADR-0124 Amendment A): every other claim of the project is kept the same way while
        // its owner's run is the one that made it: running, or awaiting its start after its node said the holder kept that exact run
        // (`NodeOnline.retained_agent_runs`), since before the task's last board change. A run that ended, a run that another took the
        // agent's id over from, and a node without that evidence give it back as before.
        // Only this project's tasks: the view's keys are `<project>/<task>`, so they are one range of the map.
        let prefix = format!("{project}/");
        for (key, task) in g
            .view
            .tasks
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
        {
            let Some(id) = key.strip_prefix(&prefix) else {
                continue;
            };
            if task.done
                || task.owner.is_empty()
                || runs.retained.contains_key(&agora_core::TaskId::new(id))
            {
                continue;
            }
            if claim_kept(&g.view, project, task, hub_ms) {
                runs.retained.insert(
                    agora_core::TaskId::new(id),
                    agora_core::AgentId::new(task.owner.clone()),
                );
            }
        }
        runs
    }
}

/// One event with its place in the global log. The event is shared: the hub offers one copy to every subscriber (t-2887: a copy each,
/// made under the hub's lock, held up ingest at 50 windows).
#[derive(Debug, Clone, PartialEq)]
pub struct Delivered {
    pub pos: u64,
    pub event: Arc<Event>,
}

/// t-2887: a board refresh built for a legacy window (`Subscribe.local_review_boards` off, no project scope), kept so that the next such
/// window that refreshes at a position it has reached sends it instead of building its own: a removal on a busy board refreshes every
/// legacy window within the same second. Plain data, built and read by the server layer. It holds no view, so the hub never copies its
/// state for it. What it shows is as of its build: a window sent a kept one can see a standby machine's liveness up to one refresh
/// cadence old, so nothing time-critical may be read from it.
#[derive(Debug, Default)]
pub(crate) struct LegacyRefresh {
    /// The log position the snapshot is at.
    pub(crate) pos: u64,
    /// Built for the owner's window (it holds what only the owner sees).
    pub(crate) owner: bool,
    /// The machine the snapshot marks as the hub's own.
    pub(crate) hub_local: Option<String>,
    /// The snapshot as the frame every window it goes to sends, encoded once (t-5298: each window cloned and framed its 114–256 KiB
    /// again); `None` when it is over a frame's limit, which ends the window's connection as a frame it could not send would.
    pub(crate) frame: Option<Vec<u8>>,
    /// The events that follow the snapshot at its position, in order.
    pub(crate) after: Vec<Event>,
    /// The local board cards it shows: writer, then project, then task.
    pub(crate) cards: std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    >,
    /// The legacy writer of each hub task row it shows, by `project/task`.
    pub(crate) raw: std::collections::BTreeMap<String, String>,
}

/// What a new subscriber receives.
pub struct Subscription {
    /// Present when the subscriber asked from the start, or asked from a position the hub cannot serve.
    pub snapshot: Option<(View, u64)>,
    /// Events after the requested position, oldest first (empty with a snapshot).
    pub backlog: Backlog,
    /// Everything after the snapshot/backlog, live. Closed when the subscriber falls behind.
    pub live: Receiver<Delivered>,
}

/// The stored events a returning subscriber missed: a fixed range of the log, read a page at a time as they are taken, so a subscriber
/// that takes them slowly, and many that return at once, never hold more than a page each (t-13514). The log only grows, so what is
/// read later is what was there at the subscription.
pub struct Backlog {
    store: Arc<SqliteStore>,
    /// The position read so far, and the last one that belongs to the backlog.
    at: u64,
    to: u64,
    page: std::vec::IntoIter<crate::store::StoredEvent>,
}

impl Backlog {
    /// The events after `after`, up to and with `to`.
    fn new(store: &Arc<SqliteStore>, after: u64, to: u64) -> Self {
        Self {
            store: Arc::clone(store),
            at: after,
            to,
            page: Vec::new().into_iter(),
        }
    }

    /// Whether nothing is left to take.
    pub fn is_empty(&self) -> bool {
        self.page.len() == 0 && self.at >= self.to
    }

    /// Everything that is left, at once: for a caller that knows it is little.
    pub fn all(self) -> Result<Vec<Delivered>, StoreError> {
        self.collect()
    }
}

impl Iterator for Backlog {
    type Item = Result<Delivered, StoreError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            for stored in self.page.by_ref() {
                if stored.pos > self.to {
                    break;
                }
                // A payload that does not decode was stored by a newer build: skipped, as in a replay of the log.
                if let Some(event) = decode(&stored) {
                    return Some(Ok(event));
                }
            }
            if self.at >= self.to {
                self.page = Vec::new().into_iter();
                return None;
            }
            let left = usize::try_from(self.to - self.at).unwrap_or(PAGE);
            match self.store.events_after(self.at, PAGE.min(left)) {
                Ok(page) => {
                    self.at = page.last().map_or(self.to, |e| e.pos);
                    self.page = page.into_iter();
                }
                Err(e) => {
                    self.at = self.to;
                    return Some(Err(e));
                }
            }
        }
    }
}

/// The record a hub stepped down for, and when this process saw it.
type SteppedDown = (agora_protocol::v1::HubRecord, std::time::Instant);
/// [`SteppedDown`] as the hub caches it: the outer `None` until its settings were read.
type Superseded = Option<Option<SteppedDown>>;

const WINDOW_TAKEOVER_UNKNOWN: u8 = 0;
const WINDOW_TAKEOVER_SERVING: u8 = 1;
const WINDOW_TAKEOVER_DOWN: u8 = 2;

/// Test only: what [`Hub::at_between`] runs.
#[cfg(test)]
type Between = Box<dyn FnOnce() + Send>;

/// t-13635: why a node-local board's promotion was refused (see `Inner::promotion_refusals`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromotionRefusal {
    /// Only for its team: the shared board writes a team and this one came with roles. The version is the one the node sent.
    Team(u64),
    /// For anything else; a change of the node's team does not change it.
    Other,
}

/// The cards a board's rows hold, and which write left them so.
struct BoardRows {
    stamp: crate::board_cards::Stamp,
    cards: agora_mesh::broker::ProjectCards,
}

struct Inner {
    /// Test only: how many boards were written whole, and how many by what changed (t-19419).
    #[cfg(test)]
    board_writes: (u32, u32),
    /// Test only: each time the log said that a board's changes were not taken, and why.
    #[cfg(test)]
    board_whole_logs: Vec<crate::board_cards::NotTaken>,
    /// Test only: how many times the grant sweep said a team's end was not stored (t-3669).
    #[cfg(test)]
    grant_end_logs: u32,
    /// t-3669: each project whose expired grant's end the store refused since the hub last stored one, with that grant's team
    /// version, so the grant sweep says so once per grant, not every 5 s. Memory only, at most one entry per loaded board.
    grant_end_unstored: std::collections::BTreeMap<String, u64>,
    /// t-19419: what each loaded board's rows in the store were written from, by the board's key, so the next write is of what changed
    /// since. Set only by a write that was committed; a board without one is written whole.
    board_rows: std::collections::BTreeMap<String, BoardRows>,
    /// When the log last said that a board was written whole because its changes were not taken.
    board_whole_said_ms: Option<u64>,
    /// ADR-0169 Amendment A: what each card of a shared project's flow showed of its run in the last stored change of that board
    /// (`Hub::store_board`), so a card whose run shows otherwise is stated again. Memory only, read from the view at a board's first
    /// store after a restart.
    flow_runs: std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<String, agora_protocol::v1::TaskFlowRun>,
    >,
    view: View,
    /// t-13635: why each node-local board's last promotion was refused, by (node, project): its team alone (with the team version the
    /// node sent), or anything else. Memory only: a hub that restarted since the refusal does not know, and tries once more.
    promotion_refusals: std::collections::BTreeMap<(String, String), PromotionRefusal>,
    /// ADR-0161: the bell the windows' loops read for the agents' activity lines (the hub's `activity_bell`, shared).
    activity_bell: Arc<std::sync::atomic::AtomicU64>,
    /// t-4538: [`View::local_board_adopted_at`] as the projection last moved it (the hub's `local_board_adopted_at`, shared).
    local_board_adopted_at: Arc<std::sync::atomic::AtomicU64>,
    // Snapshot views never hold history rows. TaskRead reads this projection under the hub lock.
    task_history: task_history::History,
    take_backs: take_backs::Pending,
    pos: u64,
    hub_seq: u64,
    handoffs: crate::handoff::Queue,
    task_notices: crate::task_notice::Queue,
    /// A board restart transaction that must be retried before another board operation.
    board_restarts: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    subs: Vec<SyncSender<Delivered>>,
    /// Subscribers let go because their queue was full (a slow window) or closed (`GET /api/metrics`).
    subs_dropped: u64,
    /// How long an agent waited for a person's answer (`GET /api/metrics`).
    approval_wait: crate::metrics::Histogram,
    /// #996: presence facts about connections that ended while the store refused the write, oldest first, with the hub clock of
    /// the end. They are written before any later hub fact (so a node's next `NodeLink { up }` always comes after them) and by
    /// [`Hub::record_unrecorded`] once the store works again. Memory only: a hub that restarts records every node offline anyway.
    unrecorded: std::collections::VecDeque<(Body, u64)>,
    /// #1036: nodes a published fact took offline since board membership last looked ([`Hub::board_membership`]). Membership
    /// compares the online nodes with its last look, so a node that left and came back between two looks (its late end and its
    /// redial's `up` written together, #996) would otherwise look as if it never left.
    left: std::collections::BTreeSet<String>,
    /// ADR-0112 Amendment A: the machines whose latest link agreed on `mesh.fleet_status.v1`; only they and their agents are in the
    /// hub-wide view. Kept when the link ends (an offline machine is decided by its last link), memory only: after a hub restart a
    /// machine is left out until it connects again.
    fleet_agreed: std::collections::BTreeSet<String>,
    /// K14: the log position at which each agent's state last changed in the view, noted by live ingest only (`hub/stream.rs`, at its
    /// `apply_at`). Memory only: the startup rebuild (`View::rebuild`) does not fill it, so it starts empty, which is safe (an input finds
    /// position 0 and still waits [`crate::audit::STATE_SETTLE_MS`] before it rolls up). It holds one entry per agent the view holds,
    /// and the view never drops an agent (a forgotten one stays, marked), so it grows no further than the view does.
    /// [`Hub::audit_rollup_key`] settles on it and its answer checks it again.
    state_moved: std::collections::HashMap<String, u64>,
    /// ADR-0131: `task_take_next` requests of the current second (memory only).
    pickup_rate: crate::task_pickup::Rate,
    /// ADR-0130 Amendment C (t-6547): each run's last `project_notices` answer of the current second (memory only).
    notice_reads: agent_notices::Reads,
}

/// #1150: board notices for agents whose machine was not connected when they were made (a merge of an older hub's boards runs at
/// the first board call after a start, often before every machine is back) are kept in the hub's settings under this prefix and the
/// machine's id (`board-notices.<node>`, a JSON list of `{"agent", "body"}`, oldest first), stored with the merge that made them, so a
/// hub that restarts before the machine is back still has them. Given and removed when it connects ([`Hub::take_owed_notices`]);
/// dropped when the machine is forgotten.
const OWED_NOTICES_KEY: &str = "board-notices.";

/// A run id as hex (the limits' key).
fn tp_hex(run: &[u8; 16]) -> String {
    run.iter().map(|b| format!("{b:02x}")).collect()
}

/// The most board notices kept for one machine that is not connected (see [`OWED_NOTICES_KEY`]).
const OWED_NOTICES: usize = 1024;

/// What `board-notices.<node>` says is owed to `node`; a value the hub did not write reads as nothing.
fn owed_from(node: &str, bytes: &[u8]) -> Vec<crate::board::Notice> {
    let Ok(items) = serde_json::from_slice::<Vec<serde_json::Value>>(bytes) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|v| {
            Some(crate::board::Notice {
                to_node: node.to_string(),
                to_agent: v.get("agent")?.as_str()?.to_string(),
                body: v.get("body")?.as_str()?.to_string(),
            })
        })
        .collect()
}

fn owed_bytes(owed: &[crate::board::Notice]) -> Vec<u8> {
    let items: Vec<serde_json::Value> = owed
        .iter()
        .map(|n| serde_json::json!({"agent": n.to_agent, "body": n.body}))
        .collect();
    serde_json::Value::Array(items).to_string().into_bytes()
}

/// Whether `agent` (`<node>/<agent>`) runs in `project`, as the board's `sync` keeps an agent registered. An agent of a forgotten
/// machine does not (ADR-0073: nothing is owed to it, #1150), until the machine connects again.
fn runs_in(view: &View, agent: &str, project: &str) -> bool {
    view.agents
        .get(agent)
        .is_some_and(|a| a.running && !a.forgotten && a.project_id == project)
}

/// ADR-0019 Amendment A decision 9: reads `(node-id, cert.pem)` of the hub's own home, each whole, or `None`.
pub type LocalNodeSource = Box<dyn Fn() -> Option<(Vec<u8>, Vec<u8>)> + Send + Sync>;

/// The serial of a certificate file that holds exactly one certificate and nothing else (blank lines and line ends aside); `None` for
/// anything else: not text, no certificate, a chain, a key, a garbled one.
fn one_certificate_serial(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let begins = lines.iter().filter(|l| l.starts_with("-----BEGIN")).count();
    let ends = lines.iter().filter(|l| l.starts_with("-----END")).count();
    let whole = begins == 1
        && ends == 1
        && lines.first() == Some(&"-----BEGIN CERTIFICATE-----")
        && lines.last() == Some(&"-----END CERTIFICATE-----");
    // Parsed as the lines read, so surrounding blanks and line ends do not matter to the parser either.
    whole
        .then(|| crate::ca::cert_serial_hex(&(lines.join("\n") + "\n")).ok())
        .flatten()
}

/// ADR-0086 step 2: the hub's own facts for its record (name, the addresses it serves on, its CA), read when a record is drafted or
/// checked; `None` while the listener is not up.
pub type RecordFactsSource = Box<dyn Fn() -> Option<crate::hub_record::Facts> + Send + Sync>;

/// ADR-0067 Amendment A, A2 (t-6759): how this hub can be reached, as the machine's `agora remote status` knows it (the binary gives
/// it): one JSON object of fixed words, and short names the machine already checked. It may run bounded child programs, so it is
/// called off the async threads and at most once per [`REACH_TTL`].
pub type ReachSource = std::sync::Arc<dyn Fn() -> serde_json::Value + Send + Sync>;

/// How long a computed `GET /api/reach` answer is reused: one page open or a burst of them runs the probes once.
pub const REACH_TTL: std::time::Duration = std::time::Duration::from_secs(10);

/// Local evidence of audit writes retried or still missing. The hub's folder is owner-only.
pub const AUDIT_STATUS_FILE: &str = "audit-status";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditCounts {
    pub started_ms: u64,
    pub observed_ms: u64,
    pub pid: u64,
    pub process_start: u64,
    pub delayed: u64,
    pub lost: u64,
}

impl AuditCounts {
    fn encode(self) -> String {
        format!(
            "{} {} {} {} {} {}\n",
            self.started_ms,
            self.observed_ms,
            self.pid,
            self.process_start,
            self.delayed,
            self.lost
        )
    }

    pub fn read(dir: &std::path::Path) -> std::io::Result<Self> {
        let bytes = agora_platform::read_private_file(&dir.join(AUDIT_STATUS_FILE), 128)?;
        let text = std::str::from_utf8(&bytes).map_err(std::io::Error::other)?;
        let mut words = text.split_whitespace();
        let mut next = || {
            words
                .next()
                .and_then(|word| word.parse::<u64>().ok())
                .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidData))
        };
        let counts = Self {
            started_ms: next()?,
            observed_ms: next()?,
            pid: next()?,
            process_start: next()?,
            delayed: next()?,
            lost: next()?,
        };
        if words.next().is_some() || counts.observed_ms < counts.started_ms {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(counts)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod audit_status_tests {
    use super::*;

    #[test]
    fn a_private_status_file_is_whole_or_unknown() {
        let dir = std::env::temp_dir().join(format!(
            "agora-audit-status-{}-{}",
            std::process::id(),
            crate::server::now_ms()
        ));
        agora_platform::ensure_private_dir(&dir).unwrap();
        assert!(AuditCounts::read(&dir).is_err());
        let counts = AuditCounts {
            started_ms: 10,
            observed_ms: 20,
            pid: 123,
            process_start: 456,
            delayed: 2,
            lost: 1,
        };
        agora_platform::write_private_durable(
            &dir.join(AUDIT_STATUS_FILE),
            counts.encode().as_bytes(),
        )
        .unwrap();
        assert_eq!(AuditCounts::read(&dir).unwrap(), counts);
        agora_platform::write_private_durable(&dir.join(AUDIT_STATUS_FILE), b"garbled").unwrap();
        assert!(AuditCounts::read(&dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// F519191: an immediate write through `Audit::at_once` does not retry on the worker; `whole()` hands it over and counts it delayed.
    #[test]
    fn a_failed_at_once_whole_audit_is_handed_over_and_counted_delayed() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let target = crate::audit::Target::of_node("n1");
        hub.store().fail_next_audit_insert_for_test();
        let got = hub.ended_rows().whole(
            "test_whole",
            false,
            |audit| audit.record_target_immediate("", 1, "-", "test_whole", "ok", &target),
            || crate::audit::MissingRow::new(1, "-", "", "test_whole", "test_whole", &target),
            "ok",
        );
        assert_eq!(got, None);
        hub.ended_rows().write_queued();
        assert_eq!(hub.audit_rows_lost(), 0);
        assert_eq!(hub.audit_rows_delayed(), 1);
        assert_eq!(
            crate::audit::Audit::new(hub.store())
                .list(0, None, 10)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn a_refused_sign_in_does_not_retry_a_failed_audit_insert() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        hub.store().fail_next_audit_insert_for_test();
        hub.record_access_audit(
            "",
            1,
            "-",
            "sign_in",
            AuditDisposition::Once("signin.wrong_code"),
            &crate::audit::Target::of_node("code 127.0.0.1"),
        );
        assert_eq!(hub.audit_rows_delayed(), 0);
        assert_eq!(hub.audit_rows_lost(), 1);
        assert!(crate::audit::Audit::new(hub.store())
            .list(0, None, 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_failed_lease_change_audit_is_counted_without_retry() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        hub.store().fail_next_audit_insert_for_test();
        hub.record_lease_change(agora_core::auto_takeover::LeaseChange::Regained, 1);
        assert_eq!(hub.audit_rows_lost(), 1);
        assert!(crate::audit::Audit::new(hub.store())
            .list(0, None, 10)
            .unwrap()
            .is_empty());
        hub.record_lease_change(agora_core::auto_takeover::LeaseChange::Regained, 2);
        assert_eq!(hub.audit_rows_lost(), 1);
        assert_eq!(
            crate::audit::Audit::new(hub.store())
                .list(0, None, 10)
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn a_spawned_team_answer_counts_its_missing_audit_row() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (send, receive) = tokio::sync::oneshot::channel();
        hub.store().fail_next_audit_insert_for_test();
        hub.await_statement_answer("machine", "project", 1, receive, Vec::new());
        let refusal = agora_protocol::Error::new(agora_protocol::ErrorCode::TeamGrantRefused)
            .with("reason", "version")
            .with("kept_version", "2")
            .with("team_version", "1")
            .to_info();
        send.send(v1::CommandResponse {
            result: Some(v1::command_response::Result::Err(refusal)),
            ..Default::default()
        })
        .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while hub.audit_rows_lost() == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(hub.audit_rows_lost(), 1);
    }

    #[tokio::test]
    async fn audit_status_writer_retries_a_failed_write_and_skips_unchanged_counts() {
        let dir = std::env::temp_dir().join(format!(
            "agora-audit-writer-{}-{}",
            std::process::id(),
            crate::server::now_ms()
        ));
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        hub.set_hub_dir(dir.clone());
        let mut last = None;
        hub.publish_audit_status(&mut last).await;
        assert_eq!(last, None);
        agora_platform::ensure_private_dir(&dir).unwrap();
        hub.publish_audit_status(&mut last).await;
        assert_eq!(last, Some((0, 0)));
        let before = AuditCounts::read(&dir).unwrap();
        hub.publish_audit_status(&mut last).await;
        assert_eq!(AuditCounts::read(&dir).unwrap(), before);
        hub.note_delayed_audit("test");
        hub.publish_audit_status(&mut last).await;
        assert_eq!(last, Some((1, 0)));
        assert_eq!(AuditCounts::read(&dir).unwrap().delayed, 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Whether one failed access-audit write may be retried after the access decision.
pub(crate) enum AuditDisposition<'a> {
    Retry(&'a str),
    Once(&'a str),
}

/// Shared with short-lived reply tasks; only failed writes touch this counter and log gate.
#[derive(Default)]
pub(crate) struct AuditLoss {
    count: std::sync::atomic::AtomicU64,
    logged_ms: std::sync::atomic::AtomicU64,
    /// Rows that needed a second write.
    delayed: std::sync::atomic::AtomicU64,
    delayed_logged_ms: std::sync::atomic::AtomicU64,
}

impl AuditLoss {
    pub(crate) fn note_delayed(&self, action: &str) {
        let count = self
            .delayed
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            .saturating_add(1);
        let now = crate::server::now_ms();
        let last = self
            .delayed_logged_ms
            .load(std::sync::atomic::Ordering::Relaxed);
        if (last == 0 || now.saturating_sub(last) >= 60_000)
            && self
                .delayed_logged_ms
                .compare_exchange(
                    last,
                    now,
                    std::sync::atomic::Ordering::Relaxed,
                    std::sync::atomic::Ordering::Relaxed,
                )
                .is_ok()
        {
            crate::log_line!("audit.row_delayed[action={action},count={count}]");
        }
    }

    pub(crate) fn note(&self, action: &str, part: &str) {
        self.note_many(action, part, 1);
    }

    pub(crate) fn note_many(&self, action: &str, part: &str, missing: u64) {
        self.note_inner(action, part, missing, None);
    }

    pub(crate) fn note_error(&self, action: &str, part: &str, missing: u64, error: &StoreError) {
        self.note_inner(action, part, missing, Some(&error.0));
    }

    fn note_inner(&self, action: &str, part: &str, missing: u64, error: Option<&str>) {
        if missing == 0 {
            return;
        }
        use std::sync::atomic::Ordering;
        let count = self
            .count
            .fetch_add(missing, Ordering::Relaxed)
            .saturating_add(missing);
        let now = crate::server::now_ms();
        let last = self.logged_ms.load(Ordering::Relaxed);
        if (last == 0 || now.saturating_sub(last) >= 60_000)
            && self
                .logged_ms
                .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            if let Some(error) = error {
                crate::log_line!("audit.{part}[action={action},count={count},error={error}]");
            } else {
                crate::log_line!("audit.{part}[action={action},count={count}]");
            }
        }
    }
}

/// Every hub a test ends could be started again: none of its boards is behind the log (t-15684).
#[cfg(test)]
impl Drop for Hub {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let g = self.lock();
        for project in self.boards.loaded_projects() {
            self.assert_board_keeps_up(&g, &project);
        }
    }
}

pub struct Hub {
    /// ADR-0019 Amendment A decision 9: reads the node id and certificate the node of the hub's own home enrolled with (set once at start).
    local_node: std::sync::OnceLock<LocalNodeSource>,
    /// ADR-0086 step 2: set once by the program that runs the hub.
    record_facts: std::sync::OnceLock<RecordFactsSource>,
    /// ADR-0067 Amendment A, A2: where `GET /api/reach` reads, and its last answer (never keyed by who asked).
    reach_source: std::sync::OnceLock<ReachSource>,
    reach_cache: tokio::sync::Mutex<Option<(std::time::Instant, String)>>,
    /// ADR-0039 Amendment F (t-6750): the last verdict of "is this project's saved board refused" for a member's, a viewer's or a scoped
    /// owner's STATUS, by folded project id: when it was read (ms) and what it said. Only a project the asker's grant covers is ever
    /// stored, so it is bounded by what grants name; the unscoped owner's STATUS never reads it. See `board_recover.rs`.
    refused_notice: Mutex<std::collections::HashMap<String, (u64, bool)>>,
    /// ADR-0086 step 3: the record this hub stepped down for (read from its settings once: the outer `None` until then), and when this
    /// process saw it.
    superseded: Mutex<Superseded>,
    /// The window's yes/no verdict, published with the cache under its mutex, only after a successful read or durable step-down.
    window_takeover: std::sync::atomic::AtomicU8,
    /// Test only: run once between a hub record's check and its write (a step down, a publish), to show what a second one does there.
    #[cfg(test)]
    between: Mutex<Option<Between>>,
    /// ADR-0086 step 3: where a hub that steps down keeps its database as `superseded-<epoch>.db` (its folder; set by the program
    /// that runs it). Unset: nothing is written there.
    hub_dir: std::sync::OnceLock<std::path::PathBuf>,
    /// ADR-0086 Amendment E (t-3558 S4): the hub lease, set by the lease watch, read by the serve paths with no lock.
    lease: crate::lease_watch::LeaseGate,
    /// ADR-0086 step 3: the gated record fetch's limits and nonces.
    record_gate: crate::hub_record::RecordGate,
    /// K14: the open minutes of terminal input rolled up for the audit trail ([`crate::audit::Rollup`]).
    rollup: Mutex<crate::audit::Rollup>,
    /// Sign-ins refused while locked out, counted between their rows ([`crate::refused_signins`]).
    refused_signins: Mutex<crate::refused_signins::RefusedSignIns>,
    /// Whether the clock may be trusted to remove notices by age ([`Hub::notices_aged_ms`]).
    notices_clock: Mutex<agora_core::steady_clock::SteadyClock>,
    /// t-15158: for each machine that claimed a newer epoch in this run, the last epoch written and when ([`Hub::note_superseded`]).
    epoch_claims: Mutex<std::collections::HashMap<String, (u64, u64)>>,
    /// K14: each agent's last state change (its log position) as input first found it, and when (the hub's clock), for
    /// [`Hub::audit_rollup_key`].
    state_seen: Mutex<std::collections::HashMap<String, (u64, u64)>>,
    /// The node last marked in an owner's snapshot and the log position at which this hub process saw it change, if it did (the outer
    /// `None` until the first owner subscribes).
    local_mark: Mutex<Option<(Option<String>, Option<u64>)>>,
    /// t-2887: the last board refresh built for legacy windows ([`LegacyRefresh`]).
    legacy_refresh: Mutex<Option<Arc<LegacyRefresh>>>,
    /// The hub's own numbers (`GET /api/metrics`, when `--metrics` turned it on).
    pub(crate) metrics: crate::metrics::Metrics,
    metrics_on: std::sync::atomic::AtomicBool,
    boards: crate::board::Boards,
    /// ADR-0095: each person's recent task dispatches, across all their windows.
    dispatches: crate::dispatch::DispatchRates,
    /// ADR-0130 Amendment B: the references of routed dispatches waiting for their claim and answer (memory only).
    dispatch_refs: Arc<crate::dispatch_ref::DispatchRefs>,
    /// ADR-0169 Amendment A (t-6269 S3d-3b): the shared flows' gives in flight.
    flow_gives: flows::FlowGives,
    /// ADR-0155 slice 2 (t-2128 S7c): the leaders' gives on shared projects counted against the writer's rates (memory only).
    leader_gives: Mutex<task_give::GiveRates>,
    /// ADR-0155 Amendment B (t-10723): the refused carried gives said to the owner's windows lately (memory only).
    give_refusals: Mutex<task_give::GiveRefusals>,
    /// t-2128 S7b: the machines' answers to the hub's team statements it waits for, and the refusals it said.
    statement_answers: Arc<teams::StatementAnswers>,
    /// ADR-0130 Amendment B: a counter per person, raised when their own notices change; each of their windows compares it with the one
    /// it last saw and tells its window to read them again (`PersonalNoticesChanged`, never in the log).
    personal_hints: Mutex<std::collections::HashMap<String, u64>>,
    /// ADR-0171 (t-5890 step 2b): the clones followed for the window sessions that asked for them (memory only).
    clone_watch: crate::clone_watch::CloneWatch,
    /// Held while a record of who started an agent is written ([`Hub::note_starter`]); the records are in the store.
    starters: Mutex<()>,
    /// ADR-0113 step 4 and ADR-0114: each person's writes of their settings value and of their plugin grants.
    settings_writes: crate::dispatch::WriteRates,
    pub(crate) clipboard: crate::clipboard::Clipboard,
    pub(crate) spare_memory: crate::spare_memory::SpareMemory,
    grant_writes: crate::dispatch::WriteRates,
    pub(crate) github_people: crate::dispatch::WriteRates,
    pub(crate) github_bindings: crate::dispatch::WriteRates,
    pub(crate) github_tasks: crate::dispatch::WriteRates,
    /// t-3741: each person's Team chat posts, across all their windows and sessions.
    team_chat_writes: crate::dispatch::WriteRates,
    /// ADR-0169 Amendment B (t-6526): the flow messages to the person kept from each machine's events, per writer, project and step.
    flow_person_rates: crate::dispatch::WriteRates,
    /// t-3741: when the kept Team chat keys were last looked over (the hub's clock, 0 before the first).
    team_chat_pruned_ms: std::sync::atomic::AtomicU64,
    /// ADR-0208: when the kept keys of new tasks were last looked over.
    board_keys_pruned_ms: std::sync::atomic::AtomicU64,
    /// ADR-0192 (t-10593): each person's messages to every agent in the last hour, across all their windows and the CLI.
    broadcast_writes: broadcast::Rates,
    /// ADR-0192: when the kept broadcast keys were last looked over (the hub's clock, 0 before the first).
    broadcast_pruned_ms: std::sync::atomic::AtomicU64,
    /// ADR-0065: pairing sessions, in memory only.
    pairing: crate::pairing_net::Shared,
    /// ADR-0166 step 3: running updaters' output lines on their way to the owner's windows, in memory only.
    self_update_lines: crate::self_update_lines::Relay,
    /// ADR-0161: [`View::activity_version`] as the projection last moved it, read without the lock ([`crate::activity::Feed`]).
    activity_bell: Arc<std::sync::atomic::AtomicU64>,
    /// t-4538: [`View::local_board_adopted_at`] as the projection last moved it, read without the lock by every window for every
    /// board event ([`Hub::local_board_adopted_after`]): taking the lock there made 50 windows wait on ingest (t-803).
    local_board_adopted_at: Arc<std::sync::atomic::AtomicU64>,
    prices: std::sync::RwLock<(std::sync::Arc<crate::usage::Catalog>, u64)>,
    /// t-6184: each machine's kinds' providers, from its last `AgentKinds` answer (memory only).
    kind_providers: crate::usage::KindProviders,
    store: Arc<SqliteStore>,
    /// Audit rows or outcomes still missing after their permitted write attempts.
    audit_loss: Arc<AuditLoss>,
    /// The audit rows of routed commands that a runtime worker does not write itself.
    ended_rows: Arc<crate::ended_rows::EndedRows>,
    audit_started_ms: u64,
    audit_process_start: u64,
    /// Negative in-memory ids hold machine reports while a sent-row retry waits.
    missing_audit_id: std::sync::atomic::AtomicI64,
    /// At most one node event job is scheduled on the blocking pool per hub.
    pub(crate) event_writer: Arc<tokio::sync::Semaphore>,
    /// #996: whether a task is retrying the presence facts the store refused (at most one per hub).
    pub(crate) recording_later: std::sync::atomic::AtomicBool,
    router: std::sync::Arc<crate::router::Router>,
    /// ADR-0088 Amendment A: the preview origins (ports, tickets, tokens, relayed connections).
    previews: std::sync::Arc<crate::preview_net::PreviewNet>,
    /// K16: the connections still opening, per address, counted at the accept loop.
    opening: Arc<crate::opening::OpeningGate>,
    /// ADR-0108: the forgets owed to each node, kept in the store.
    forgets: Arc<crate::forgets::Forgets>,
    /// ADR-0086 step 4 (t-947 4d): what the attached standbys hold, for what waits for them.
    replication: crate::server::Replication,
    /// ADR-0119: the cross-machine helper starts this hub carries (chains, pending starts, per-machine limits), in memory only.
    helpers: std::sync::Mutex<crate::helpers::HelperBroker>,
    /// ADR-0019 Amendment A decision 3: the folder of the releases this hub keeps (`agora hub releases`) and how their files are
    /// opened, set once at its start.
    releases: std::sync::OnceLock<(std::path::PathBuf, crate::releases::Opener)>,
    /// ADR-0019 Amendment A (t-601): the nodes streaming a release binary now (`ReleaseFetch`).
    release_fetches: Arc<crate::releases::Fetching>,
    /// ADR-0019 Amendment C, C1 (t-5509): the hub's own check of the release host, woken by the owner's `ReleaseList`.
    release_check: crate::releases::Check,
    /// ADR-0019 Amendment C, C3 step 1 (t-5509): how a known release is kept (`ReleaseKeep`), set by the hub's command.
    release_keeper: std::sync::OnceLock<crate::releases::Keeper>,
    /// One keep at a time; the keep's own task clears it when its download ends.
    release_keeping: Arc<std::sync::atomic::AtomicBool>,
    /// ADR-0019 Amendment C, C3 step 3 (t-5509): how the hub checks and readies its restart into its machine's new release
    /// (`HubRestart`), set by the hub's command only under a supervisor that restarts into it.
    hub_restarter: std::sync::OnceLock<crate::releases::Restarter>,
    /// ADR-0019 Amendment D, D2 (t-6297): how the hub readies a restart into the program it runs (`HubRestartPlain`), set by the hub's
    /// command under the same supervisor.
    hub_plain_restarter: std::sync::OnceLock<crate::releases::Restarter>,
    /// One `HubRestart` at a time; cleared when its check refuses, kept once the hub restarts.
    hub_restarting: Arc<std::sync::atomic::AtomicBool>,
    /// Woken once the owner's `HubRestart` was answered: the hub's command then stops as on a stop request and ends with the update code.
    restart_wanted: Arc<tokio::sync::Notify>,
    inner: Mutex<Inner>,
}

fn decode(e: &crate::store::StoredEvent) -> Option<Delivered> {
    Event::decode(e.payload.as_slice())
        .ok()
        .map(|event| Delivered {
            pos: e.pos,
            event: Arc::new(event),
        })
}

/// K18: a signed decision the machine reports for a request the hub's view holds undecided (read before the event is folded in), as
/// its key (`<node>/<approval id>`) and what its row would say. Nothing for an unknown or already decided request, a decision nobody
/// signed (withdrawn, expired), or a request whose action has no decision row.
fn reported_decision(
    view: &crate::projection::View,
    event: &Event,
) -> Option<(String, crate::audit::ReportedDecision)> {
    let Some(Body::ApprovalResolved(r)) = event.body.as_ref() else {
        return None;
    };
    let node = event.producer_id.as_str();
    if r.signer_device_id.is_empty() || view.approval_decided(node, &r.approval_id) {
        return None;
    }
    let key = crate::projection::qualified(node, &r.approval_id);
    let asked = view.approvals.get(&key)?;
    let decision =
        crate::audit::ApprovalDecision::from_resolved(&asked.action, r.approved, r.scope)?;
    let agent_id = crate::projection::split_key(&asked.agent_id)
        .filter(|(producer, _)| *producer == node)
        .map(|(_, id)| id.to_string())
        .unwrap_or_default();
    let project_id = view
        .agents
        .get(&asked.agent_id)
        .map(|a| a.project_id.clone())
        .unwrap_or_default();
    Some((
        key,
        crate::audit::ReportedDecision {
            at_ms: event.at_ms,
            node: node.to_string(),
            decision,
            project_id,
            agent_id,
            signer_device_id: r.signer_device_id.clone(),
        },
    ))
}

/// t-5916: a refusal's audit outcome, `code` or `code:detail`. The detail is the node's word for a code's param, so only a word of
/// `a-z`, `0-9` and `_`, 1 to 32 bytes, is kept.
fn refusal_outcome(r: &v1::AgentStartRefused) -> String {
    let word = |d: &str| {
        (1..=32).contains(&d.len())
            && d.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    if word(&r.detail) {
        format!("{}:{}", r.code, r.detail)
    } else {
        r.code.clone()
    }
}

/// ADR-0057: the audit row an event about agents starting agents makes, as `(who, action, node, outcome, at_ms)`. `who` is the asking
/// agent as `<node>/<agent>`. A start is recorded once (an `AgentStarted` said again for an agent the hub knows is not a new start).
fn spawn_audit(
    view: &crate::projection::View,
    event: &Event,
) -> Option<(String, String, String, String, u64)> {
    let node = event.producer_id.clone();
    let q = |id: &str| format!("{node}/{id}");
    let row = |who: String, action: &str, outcome: String| {
        Some((who, action.to_string(), node.clone(), outcome, event.at_ms))
    };
    match event.body.as_ref()? {
        // #1150: a request stated after its decision (a late re-announcement) asks nothing again.
        Body::ApprovalRequested(a)
            if a.action == "agent.start" && !view.approval_decided(&node, &a.approval_id) =>
        {
            row(q(&a.agent_id), "agent.start.asked", a.approval_id.clone())
        }
        Body::ApprovalResolved(r) => {
            let asked = view.approvals.get(&q(&r.approval_id))?;
            if asked.action != "agent.start" {
                return None;
            }
            let outcome = match (r.approved, r.signer_device_id.is_empty()) {
                (true, _) => format!(
                    "approved:{}:grant={}:nested={}",
                    r.signer_device_id, r.helper_grant, r.helpers_may_start
                ),
                (false, false) => format!("denied:{}", r.signer_device_id),
                (false, true) => "withdrawn".to_string(),
            };
            // The view keeps the asking agent by its hub-wide key already.
            row(asked.agent_id.clone(), "agent.start.decided", outcome)
        }
        // t-5916: with the param that decided it, when it is a word (a code's param, at most 32 bytes); anything else is left out.
        Body::AgentStartRefused(r) => row(q(&r.agent_id), "agent.start", refusal_outcome(r)),
        Body::AgentStarted(s)
            if !s.parent_agent_id.is_empty() && !view.agents.contains_key(&q(&s.agent_id)) =>
        {
            row(
                q(&s.parent_agent_id),
                "agent.start",
                format!("ok:{}", q(&s.agent_id)),
            )
        }
        // ADR-0059: every start with an option that skips permissions is audited with its options, however it was started (through
        // the hub or at the machine). The node never gives a helper one.
        Body::AgentStarted(s)
            if s.skips_permissions && !view.agents.contains_key(&q(&s.agent_id)) =>
        {
            row(
                q(&s.agent_id),
                "agent.launch_options",
                format!("skips_permissions:{}", s.launch_options.join(",")),
            )
        }
        _ => None,
    }
}

/// ADR-0088 Amendment A: a preview token holds while the session it was asked from exists (every way a session ends ends it,
/// whichever process ended it) and the device that opened its forward is still the person's and not revoked.
fn preview_validity(store: Arc<SqliteStore>) -> crate::preview_net::Validity {
    Box::new(move |session: &str, creator: &str, user: &str| {
        let Some(hash) = (0..session.len())
            .step_by(2)
            .map(|i| {
                session
                    .get(i..i + 2)
                    .and_then(|b| u8::from_str_radix(b, 16).ok())
            })
            .collect::<Option<Vec<u8>>>()
        else {
            return false;
        };
        let Ok(conn) = store.lock() else {
            return false;
        };
        let Ok(tx) = conn.unchecked_transaction() else {
            return false;
        };
        let session_alive = tx
            .query_row(
                "SELECT 1 FROM sessions WHERE token_hash = ?1 AND expires_ms > ?2",
                rusqlite::params![
                    hash,
                    i64::try_from(crate::server::now_ms()).unwrap_or(i64::MAX)
                ],
                |_| Ok(()),
            )
            .is_ok();
        let device_theirs = tx
            .query_row(
                "SELECT 1 FROM user_devices WHERE device_id = ?1 AND user_id = ?2 AND revoked_ms = 0",
                [creator, user],
                |_| Ok(()),
            )
            .is_ok();
        session_alive && device_theirs
    })
}

/// Agents whose starter the hub remembers ([`Hub::note_starter`]).
const STARTERS: usize = 4096;
/// ADR-0088 Amendment A point 7: one setting for each agent a person started from a window, `<prefix><node>/<agent>`.
pub(crate) const STARTER_PREFIX: &str = "agent_starter.";

/// A starter's record: the person (`user`), and a number that grows with each record (`n`), so the oldest one is known.
fn starter_record(record: &[u8]) -> Option<(String, u64)> {
    let v: serde_json::Value = serde_json::from_slice(record).ok()?;
    let user = v.get("user")?.as_str().filter(|u| !u.is_empty())?;
    Some((user.to_string(), v.get("n")?.as_u64()?))
}

/// The person who sent an `AgentLaunch`, as they were when it was sent. A name given again after its person was removed is another person,
/// so the row's time goes with the id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Starter {
    user: String,
    /// When their row was made (`users.created_ms`); 0 for the owner, who has none.
    since: i64,
}

impl Hub {
    /// Who `user` is now, for [`Self::note_starter`]. `None` for someone who is not here (any more).
    pub fn starter(&self, user: &str) -> Option<Starter> {
        let since = if user == "owner" {
            0
        } else {
            let conn = self.store.lock().ok()?;
            conn.query_row("SELECT created_ms FROM users WHERE id = ?1", [user], |r| {
                r.get(0)
            })
            .ok()?
        };
        Some(Starter {
            user: user.to_string(),
            since,
        })
    }

    /// ADR-0088 Amendment A point 7: `user` started `agent` on `node` from a window (the node's answer to their `AgentLaunch`). Kept in
    /// the store, so a restarted hub still knows; at most [`STARTERS`], the oldest one makes room.
    /// An answer that comes after the person was removed writes nothing.
    pub fn note_starter(&self, node: &str, agent: &str, user: &Starter) {
        if agent.is_empty() {
            return;
        }
        let key = format!("{STARTER_PREFIX}{node}/{agent}");
        let _one = self.starters.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = self.keep_starter(&key, user, STARTERS) {
            // Operational log, not UI text: the agent's suggestions go to the owner alone.
            crate::log_line!("who started {node}/{agent} is not kept: {e}");
        }
    }

    /// One record, the oldest ones past `limit` gone.
    pub(crate) fn keep_starter(
        &self,
        key: &str,
        by: &Starter,
        limit: usize,
    ) -> Result<(), StoreError> {
        let mut kept: Vec<(u64, String)> = self
            .store
            .settings_with_prefix_keyed(STARTER_PREFIX)?
            .into_iter()
            .filter(|(k, _)| k != key)
            .map(|(k, v)| (starter_record(&v).map_or(0, |(_, n)| n), k))
            .collect();
        kept.sort_unstable();
        let n = kept.last().map_or(0, |(n, _)| n.saturating_add(1));
        let record = serde_json::json!({ "user": by.user, "n": n }).to_string();
        // One statement, so a person removed meanwhile (`Users::remove`) is either still here, and the record goes with them, or gone.
        let written = self.store.lock()?.execute(
            "INSERT INTO settings (key, value)
             SELECT ?1, ?2 WHERE ?3 = 'owner' OR EXISTS (SELECT 1 FROM users WHERE id = ?3 AND created_ms = ?4)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, record.as_bytes(), by.user, by.since],
        )?;
        if written == 0 {
            // Nor is whoever started an earlier agent of this id its starter.
            return self.store.remove_setting(key);
        }
        for (_, old) in kept.iter().take((kept.len() + 1).saturating_sub(limit)) {
            self.store.remove_setting(old)?;
        }
        Ok(())
    }

    /// Who started `agent` on `node` from a window, if the hub saw it ([`Self::note_starter`]).
    pub fn started_by(&self, node: &str, agent: &str) -> Option<String> {
        let record = self
            .store
            .setting(&format!("{STARTER_PREFIX}{node}/{agent}"))
            .ok()??;
        starter_record(&record).map(|(user, _)| user)
    }

    /// Forgets the starters of the agents (`node/agent`) `gone` names: a forgotten agent's id, or every agent of a forgotten machine.
    pub(crate) fn forget_starters(&self, gone: impl Fn(&str) -> bool) {
        let _one = self.starters.lock().unwrap_or_else(|e| e.into_inner());
        let forgotten = self
            .store
            .settings_with_prefix_keyed(STARTER_PREFIX)
            .and_then(|kept| {
                kept.iter()
                    .filter(|(k, _)| k.strip_prefix(STARTER_PREFIX).is_some_and(&gone))
                    .try_for_each(|(k, _)| self.store.remove_setting(k))
            });
        if let Err(e) = forgotten {
            // Operational log, not UI text.
            crate::log_line!("a forgotten agent's starter stays: {e}");
        }
    }

    /// Opens the hub on a store, rebuilding the view from the log. See [`Hub::open_at`].
    pub fn open(store: SqliteStore) -> Result<Self, StoreError> {
        Self::open_at(store, crate::server::now_ms())
    }

    /// Opens the hub on a store, rebuilding the view from the log, at `now_ms` (hub clock).
    ///
    /// ADR-0070: presence is the hub's fact about live connections, and a hub that has just opened has none. A node the rebuilt
    /// view shows online (its last presence fact says so: the hub stopped without recording the end of its connection, or the
    /// fact is an old `NodeOnline` from before ADR-0070) is recorded offline here, before any connection is accepted: `NodeOffline`
    /// for clients from before ADR-0070, then `NodeLink { up: false, reason: closed }` for the node's latest connection, with
    /// `last_heard_ms` the last time the log heard of the node (not now), so "last seen" stays true. Nothing is recorded for a node
    /// already offline, so opening again adds nothing.
    pub fn open_at(store: SqliteStore, now_ms: u64) -> Result<Self, StoreError> {
        // ADR-0086 Amendment B: what a program without the audit chain wrote meanwhile (an older Agora during an update) is linked first.
        store.link_late_audit()?;
        // F2414: a guard of the audit trail or its chain that is missing or out of date is put back, with a linked row saying so. Here
        // only: the hub's own database (a takeover's new hub too), never a standby's copy, which opens its store without a hub.
        store.restore_audit_guards(now_ms)?;
        // ADR-0135: from the newest usable replay checkpoint when there is one, else the whole log.
        let replay_checkpoint::Opened {
            view,
            history: task_history,
            pos,
        } = replay_checkpoint::open(&store)?;
        let hub_seq = store.acked(RESERVED_HUB_ID)?;
        let handoffs = crate::handoff::load(&store)?;
        let task_notices = crate::task_notice::load(&store)?;
        let number_floor = crate::store::number_floor::read(
            store.setting(crate::store::number_floor::KEY)?.as_deref(),
        );
        let store = Arc::new(store);
        let router = crate::router::Router::new();
        let previews = Arc::new(crate::preview_net::PreviewNet::with_validity(
            Arc::clone(&router),
            preview_validity(Arc::clone(&store)),
        ));
        let activity_bell = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let local_board_adopted_at = Arc::new(std::sync::atomic::AtomicU64::new(
            view.local_board_adopted_at,
        ));
        let audit_loss = Arc::new(AuditLoss::default());
        let hub = Self {
            metrics: crate::metrics::Metrics::default(),
            metrics_on: std::sync::atomic::AtomicBool::new(false),
            dispatches: crate::dispatch::DispatchRates::default(),
            dispatch_refs: Arc::default(),
            flow_gives: flows::FlowGives::default(),
            leader_gives: Mutex::default(),
            give_refusals: Mutex::default(),
            statement_answers: Arc::default(),
            personal_hints: Mutex::new(std::collections::HashMap::new()),
            clone_watch: crate::clone_watch::CloneWatch::default(),
            starters: Mutex::new(()),
            clipboard: crate::clipboard::Clipboard::default(),
            spare_memory: Default::default(),
            settings_writes: crate::dispatch::WriteRates::new(
                crate::dispatch::MAX_SETTINGS_WRITES,
                crate::dispatch::WRITE_WINDOW,
            ),
            grant_writes: crate::dispatch::WriteRates::new(
                crate::dispatch::MAX_GRANT_WRITES,
                crate::dispatch::WRITE_WINDOW,
            ),
            boards: crate::board::Boards::numbered_from(number_floor),
            github_people: crate::dispatch::WriteRates::new(1, std::time::Duration::from_secs(10)),
            github_bindings: crate::dispatch::WriteRates::new(
                1,
                std::time::Duration::from_secs(30),
            ),
            github_tasks: crate::dispatch::WriteRates::new(10, std::time::Duration::from_secs(60)),
            team_chat_writes: crate::dispatch::WriteRates::new(
                team_chat::MAX_POSTS,
                team_chat::RATE_WINDOW,
            ),
            team_chat_pruned_ms: std::sync::atomic::AtomicU64::new(0),
            board_keys_pruned_ms: std::sync::atomic::AtomicU64::new(0),
            broadcast_writes: broadcast::Rates::default(),
            broadcast_pruned_ms: std::sync::atomic::AtomicU64::new(0),
            flow_person_rates: crate::dispatch::WriteRates::new(
                flow_person::MAX_PER_STEP,
                flow_person::RATE_WINDOW,
            ),
            pairing: crate::pairing_net::Shared::new(),
            self_update_lines: crate::self_update_lines::Relay::default(),
            activity_bell: Arc::clone(&activity_bell),
            local_board_adopted_at: Arc::clone(&local_board_adopted_at),
            prices: std::sync::RwLock::new((crate::usage::Catalog::bundled(), 0)),
            kind_providers: crate::usage::KindProviders::default(),
            forgets: Arc::new(crate::forgets::Forgets::new(Arc::clone(&store))),
            replication: crate::server::Replication::default(),
            helpers: std::sync::Mutex::new(crate::helpers::HelperBroker::default()),
            ended_rows: crate::ended_rows::EndedRows::new(
                Arc::clone(&store),
                Arc::clone(&audit_loss),
            ),
            store,
            audit_loss,
            audit_started_ms: crate::server::now_ms(),
            audit_process_start: agora_platform::process_start_time(std::process::id())
                .unwrap_or(0),
            missing_audit_id: std::sync::atomic::AtomicI64::new(-1),
            event_writer: Arc::new(tokio::sync::Semaphore::new(1)),
            recording_later: std::sync::atomic::AtomicBool::new(false),
            previews,
            opening: Arc::new(crate::opening::OpeningGate::default()),
            router,
            releases: std::sync::OnceLock::new(),
            release_check: crate::releases::Check::default(),
            release_keeper: std::sync::OnceLock::new(),
            release_keeping: Arc::default(),
            hub_restarter: std::sync::OnceLock::new(),
            hub_plain_restarter: std::sync::OnceLock::new(),
            hub_restarting: Arc::default(),
            restart_wanted: Arc::default(),
            local_node: std::sync::OnceLock::new(),
            record_facts: std::sync::OnceLock::new(),
            reach_source: std::sync::OnceLock::new(),
            reach_cache: tokio::sync::Mutex::new(None),
            refused_notice: Mutex::new(std::collections::HashMap::new()),
            superseded: Mutex::new(None),
            window_takeover: std::sync::atomic::AtomicU8::new(WINDOW_TAKEOVER_UNKNOWN),
            #[cfg(test)]
            between: Mutex::new(None),
            hub_dir: std::sync::OnceLock::new(),
            lease: crate::lease_watch::LeaseGate::default(),
            record_gate: crate::hub_record::RecordGate::default(),
            rollup: Mutex::new(crate::audit::Rollup::default()),
            refused_signins: Mutex::default(),
            notices_clock: Mutex::default(),
            epoch_claims: Mutex::default(),
            state_seen: Mutex::new(std::collections::HashMap::new()),
            local_mark: Mutex::new(None),
            legacy_refresh: Mutex::new(None),
            release_fetches: Arc::default(),
            inner: Mutex::new(Inner {
                #[cfg(test)]
                grant_end_logs: 0,
                grant_end_unstored: std::collections::BTreeMap::new(),
                #[cfg(test)]
                board_writes: (0, 0),
                #[cfg(test)]
                board_whole_logs: Vec::new(),
                board_rows: std::collections::BTreeMap::new(),
                board_whole_said_ms: None,
                flow_runs: std::collections::BTreeMap::new(),
                promotion_refusals: std::collections::BTreeMap::new(),
                view,
                activity_bell,
                local_board_adopted_at,
                task_history,
                take_backs: Default::default(),
                pos,
                hub_seq,
                handoffs,
                task_notices,
                board_restarts: Default::default(),
                subs: Vec::new(),
                subs_dropped: 0,
                approval_wait: crate::metrics::Histogram::with_bounds(&crate::metrics::ANSWER_US),
                unrecorded: std::collections::VecDeque::new(),
                left: std::collections::BTreeSet::new(),
                fleet_agreed: std::collections::BTreeSet::new(),
                state_moved: std::collections::HashMap::new(),
                pickup_rate: crate::task_pickup::Rate::default(),
                notice_reads: agent_notices::Reads::default(),
            }),
        };
        {
            let mut g = hub.lock();
            let stale: Vec<(String, u64, u64)> = g
                .view
                .nodes
                .iter()
                .filter(|(_, n)| n.online)
                .map(|(id, n)| (id.clone(), n.link_generation, n.last_event_ms))
                .collect();
            for (node, generation, last_heard_ms) in stale {
                hub.emit(
                    &mut g,
                    Body::NodeOffline(NodeOffline {
                        node_id: node.clone(),
                    }),
                    now_ms,
                )?;
                hub.emit(
                    &mut g,
                    Body::NodeLink(NodeLink {
                        node_id: node,
                        up: false,
                        reason: NodeLinkReason::Closed as i32,
                        generation,
                        last_heard_ms,
                    }),
                    now_ms,
                )?;
            }
        }
        // Upgrade queues created before ADR-0121. The write also initializes expired rows.
        hub.refresh_handoff_statuses(now_ms, true, |_| false)?;
        hub.refresh_task_review_projects(now_ms)?;
        // t-19099: load the takeover verdict before serving anyone. A failed read leaves it unknown, with the old retry behavior.
        let _ = hub.superseded();
        Ok(hub)
    }

    /// Replaces the price table (overrides already applied) and says when it was refreshed (ms since the epoch; 0 for the
    /// table bundled with the release).
    pub fn set_prices(&self, catalog: crate::usage::Catalog, at_ms: u64) {
        if let Ok(mut p) = self.prices.write() {
            *p = (std::sync::Arc::new(catalog), at_ms);
        }
    }

    /// t-6184: each machine's kinds' providers, as its last `AgentKinds` answer said them ([`crate::usage::KindProviders`]).
    pub fn kind_providers(&self) -> &crate::usage::KindProviders {
        &self.kind_providers
    }

    /// Tokens and estimated cost per agent (ADR-0033). An agent whose model has no price has no estimate; an agent that reported its
    /// own cost in US dollars (ADR-0058) has that instead.
    pub fn usage_report(&self) -> agora_protocol::v1::UsageReportResult {
        use crate::usage::{Cost, Usage};
        let (catalog, prices_at_ms) = match self.prices.read() {
            Ok(p) => (std::sync::Arc::clone(&p.0), p.1),
            Err(_) => (crate::usage::Catalog::bundled(), 0),
        };
        let (view, _) = self.view();
        let mut total = 0u64;
        let agents = view
            .agents
            .iter()
            .map(|(id, a)| {
                let usage = Usage {
                    input_tokens: a.input_tokens,
                    output_tokens: a.output_tokens,
                    ..Usage::default()
                };
                // ADR-0058: a cost the agent reported itself in US dollars is what it cost; only without one is it estimated.
                let reported = a
                    .session
                    .cost_micros
                    .filter(|_| a.session.currency == "USD");
                // t-6184 (ADR-0033 "Model ids"): a bare id is also looked up under the provider its machine says its kind names.
                let provider = self.kind_providers.provider(&a.node_id, &a.kind);
                let micro_usd = reported.or_else(|| {
                    catalog
                        .cost_for(&a.model, provider.as_deref(), &usage, None)
                        .map(Cost::micro_usd)
                });
                total = total.saturating_add(micro_usd.unwrap_or(0));
                agora_protocol::v1::AgentUsage {
                    agent_id: id.clone(),
                    model: a.model.clone(),
                    input_tokens: a.input_tokens,
                    output_tokens: a.output_tokens,
                    micro_usd,
                }
            })
            .collect();
        agora_protocol::v1::UsageReportResult {
            agents,
            total_micro_usd: total,
            prices_at_ms,
        }
    }

    /// The pairing state (ADR-0065): the switch, the sessions, the limits. Memory only.
    pub fn pairing(&self) -> &crate::pairing_net::Shared {
        &self.pairing
    }

    /// ADR-0166 step 3: the relay of running updaters' output lines to the owner's windows. Memory only.
    pub fn self_update_lines(&self) -> &crate::self_update_lines::Relay {
        &self.self_update_lines
    }

    /// ADR-0095: the per-person dispatch counts (`task.dispatch_limited`).
    pub fn dispatches(&self) -> &crate::dispatch::DispatchRates {
        &self.dispatches
    }

    /// ADR-0130 Amendment B: writes a reference into `req` when it is a person's dispatch to a node whose link agreed on
    /// `task.dispatch_ref.v1` (a client's own value is always replaced); the reference, to settle when the node answers.
    pub fn issue_dispatch_ref(
        &self,
        who: &str,
        req: &mut agora_protocol::v1::CommandRequest,
    ) -> Option<Vec<u8>> {
        let Some(agora_protocol::v1::command_request::Command::TaskDispatch(d)) =
            req.command.as_mut()
        else {
            return None;
        };
        d.dispatch_ref.clear();
        let node = req.target_node.as_str();
        // ADR-0095 Amendment A: a dispatch bound to a node-local board's card claims nothing on the shared board, so it carries no
        // reference to that board's provenance.
        if node.is_empty()
            || !d.local_board_node_id.is_empty()
            || !self
                .router
                .has_capability(node, agora_protocol::handshake::TASK_DISPATCH_REF_V1)
        {
            return None;
        }
        let project = agora_core::fold_project_id(&d.project_id);
        let reference = self.dispatch_refs.issue(
            who,
            project.as_ref(),
            &d.task_id,
            node,
            &d.agent_id,
            std::time::Instant::now(),
        )?;
        self.dispatch_refs
            .set_replacement(&reference, d.replace_claim_revision);
        d.dispatch_ref.clone_from(&reference);
        Some(reference)
    }

    /// ADR-0130 Amendment B: the node answered the dispatch that carried `reference` (`done`: a `TaskDispatchResult`). The claim it made
    /// has its provenance verified, or forgotten when the dispatch did not happen.
    pub fn dispatch_answered(&self, reference: &[u8], done: bool) {
        crate::dispatch_ref::settle_answer(&self.dispatch_refs, self.store(), reference, done);
    }

    /// The same behind the audit rows, off the runtime's workers: the store is in use.
    pub(crate) fn dispatch_answered_later(&self, reference: Vec<u8>, done: bool) {
        let (refs, store) = (Arc::clone(&self.dispatch_refs), self.shared_store());
        self.ended_rows
            .push(crate::ended_rows::Row::Then(Box::new(move || {
                crate::dispatch_ref::settle_answer(&refs, &store, &reference, done);
            })));
    }

    /// ADR-0130 Amendment B: how many times `user`'s own notices changed (0 before any), for their windows to compare.
    pub fn personal_hint(&self, user: &str) -> u64 {
        self.personal_hints
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(user)
            .copied()
            .unwrap_or(0)
    }

    /// F518959: `now_ms` when what is old by it may be removed for good, `None` while this hub's clock has not run evenly for a while
    /// ([`agora_core::steady_clock`]): a clock that reads weeks ahead for a moment must not empty a project's notices.
    fn notices_aged_ms(&self, now_ms: u64) -> Option<u64> {
        self.notices_aged_ms_at(now_ms, std::time::Instant::now())
    }

    fn notices_aged_ms_at(&self, now_ms: u64, at: std::time::Instant) -> Option<u64> {
        self.notices_clock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .look_at(now_ms, at)
            .then_some(now_ms)
    }

    fn raise_personal_hint(&self, user: &str) {
        *self
            .personal_hints
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(user.to_string())
            .or_insert(0) += 1;
    }

    /// ADR-0130 Amendment B: a page of `user`'s own notices, each of a project they can read now (`projects`: `node/project` grants;
    /// `None`: all, the owner).
    pub fn personal_notices_page(
        &self,
        user: &str,
        projects: Option<&std::collections::BTreeSet<String>>,
        req: &agora_protocol::v1::PersonalNoticesPage,
        now_ms: u64,
    ) -> Result<agora_protocol::v1::PersonalNoticesPageResult, agora_protocol::Error> {
        let can_read = |project: &str| {
            projects.is_none_or(|grants| {
                grants.iter().any(|g| {
                    g.split_once('/')
                        .is_some_and(|(_, p)| agora_core::fold_project_id(p).as_ref() == project)
                })
            })
        };
        crate::project_notice::personal_page(self.store(), user, req, now_ms, can_read).map_err(
            |_| {
                agora_protocol::Error::new(agora_protocol::ErrorCode::Internal)
                    .with("incident_id", "personal_notices.page")
            },
        )
    }

    /// ADR-0113 step 4: each person's writes of their own settings value (`rate.limited`).
    pub fn settings_writes(&self) -> &crate::dispatch::WriteRates {
        &self.settings_writes
    }

    /// ADR-0114: each person's plugin grant changes (`rate.limited`).
    pub fn grant_writes(&self) -> &crate::dispatch::WriteRates {
        &self.grant_writes
    }

    /// Where connected nodes wait for commands (ADR-0029).
    /// ADR-0119: the cross-machine helper starts this hub carries.
    pub fn helpers(&self) -> std::sync::MutexGuard<'_, crate::helpers::HelperBroker> {
        self.helpers.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ADR-0171 (t-5890 step 2b): the clones followed for the window sessions that asked for them.
    pub fn clone_watch(&self) -> &crate::clone_watch::CloneWatch {
        &self.clone_watch
    }

    pub fn router(&self) -> &std::sync::Arc<crate::router::Router> {
        &self.router
    }

    /// ADR-0019 Amendment A decision 3: keeps the releases in `dir` (`<hub dir>/releases`, filled by `agora hub releases add`), said
    /// once at the hub's start; a hub never told keeps none and answers `ReleaseList` with `protocol.capability_missing`. Their files
    /// are opened with `open`: the hub's command passes `agora_platform::open_read_beneath_no_follow` (this crate has no platform code).
    pub fn keep_releases_in(&self, dir: std::path::PathBuf, open: crate::releases::Opener) {
        let _ = self.releases.set((dir, open));
    }

    /// The folder of the releases this hub keeps and how their files are opened, when it keeps any.
    pub fn kept_releases(&self) -> Option<(&std::path::Path, crate::releases::Opener)> {
        self.releases
            .get()
            .map(|(dir, open)| (dir.as_path(), *open))
    }

    /// The nodes streaming a release binary now.
    pub fn release_fetches(&self) -> &Arc<crate::releases::Fetching> {
        &self.release_fetches
    }

    /// ADR-0019 Amendment C, C1 (t-5509): the hub's own check of the release host (off until the hub's command starts it).
    pub fn release_check(&self) -> &crate::releases::Check {
        &self.release_check
    }

    /// ADR-0019 Amendment C, C3 step 1 (t-5509): keeps known releases with `keep`, said once at the hub's start (the hub's command
    /// passes `agora hub releases add`'s own download and checks). A hub never told answers `ReleaseKeep` with
    /// `protocol.capability_missing`.
    pub fn keep_known_releases_with(&self, keep: crate::releases::Keeper) {
        let _ = self.release_keeper.set(keep);
    }

    /// How a known release is kept, when the hub's command said so.
    pub fn release_keeper(&self) -> Option<crate::releases::Keeper> {
        self.release_keeper.get().cloned()
    }

    /// Whether a keep runs now (one at a time).
    pub fn release_keeping(&self) -> &Arc<std::sync::atomic::AtomicBool> {
        &self.release_keeping
    }

    /// ADR-0019 Amendment C, C3 step 3 (t-5509): restarts into its machine's new release with `restart`, said once at the hub's start
    /// by its command, and only under `agora supervise hub` of a release that restarts into it. A hub never told offers no
    /// `hub.restart.v1` and answers `HubRestart` with `protocol.capability_missing`.
    pub fn restart_with(&self, restart: crate::releases::Restarter) {
        let _ = self.hub_restarter.set(restart);
    }

    /// How the hub restarts into its machine's new release, when its command said so.
    pub fn restarter(&self) -> Option<crate::releases::Restarter> {
        self.hub_restarter.get().cloned()
    }

    /// ADR-0019 Amendment D, D2 (t-6297): restarts into the program it runs with `restart` (said once at the hub's start by its
    /// command, under the same supervisor as [`Self::restart_with`]). A hub never told offers no `hub.restart.plain.v1` and answers
    /// `HubRestartPlain` with `protocol.capability_missing`.
    pub fn restart_plain_with(&self, restart: crate::releases::Restarter) {
        let _ = self.hub_plain_restarter.set(restart);
    }

    /// How the hub restarts into the program it runs, when its command said so.
    pub fn plain_restarter(&self) -> Option<crate::releases::Restarter> {
        self.hub_plain_restarter.get().cloned()
    }

    /// Whether a `HubRestart` or `HubRestartPlain` runs now (one at a time).
    pub fn hub_restarting(&self) -> &Arc<std::sync::atomic::AtomicBool> {
        &self.hub_restarting
    }

    /// ADR-0019 Amendment C, C3 step 2 (t-5509): whether `req`, sent to `node`, is a `NodeUpdate` newer than this hub that may go ahead of
    /// it: `node` is the node of the hub's own home ([`Self::local_node`], its certificate checked), the release is kept here, and the
    /// hub restarts into it ([`Self::restarter`], under a supervisor that puts it back). Decision 9's cap holds for every other node,
    /// and for that node on a hub that does not restart.
    pub fn home_update_ahead(&self, node: &str, req: &v1::CommandRequest) -> bool {
        let Some(v1::command_request::Command::NodeUpdate(u)) = &req.command else {
            return false;
        };
        agora_protocol::release::newer(&u.version, env!("CARGO_PKG_VERSION"))
            && self.restarter().is_some()
            && self
                .kept_releases()
                .is_some_and(|(dir, open)| crate::releases::entry(dir, &u.version, open).is_some())
            && self.local_node().as_deref() == Some(node)
    }

    /// Asks the hub's command to stop and restart (after the owner's `HubRestart` was answered).
    pub fn request_restart(&self) {
        self.restart_wanted.notify_one();
    }

    /// What [`Self::request_restart`] wakes, for work that may outlive the connection that asked for the restart (t-6439 F2660).
    pub(crate) fn restart_wanted(&self) -> Arc<tokio::sync::Notify> {
        Arc::clone(&self.restart_wanted)
    }

    /// Resolves once [`Self::request_restart`] was called (also when that was before this waits).
    pub async fn restart_requested(&self) {
        self.restart_wanted.notified().await;
    }

    /// K16: the count of connections still opening, per address.
    pub fn opening_gate(&self) -> &Arc<crate::opening::OpeningGate> {
        &self.opening
    }

    /// K16 tests: a gate with other limits (their peers are all loopback, which the hub's own never counts).
    #[cfg(test)]
    pub(crate) fn with_opening_gate(mut self, gate: crate::opening::OpeningGate) -> Self {
        self.opening = Arc::new(gate);
        self
    }

    /// ADR-0088 Amendment A: the preview origins.
    pub fn previews(&self) -> &std::sync::Arc<crate::preview_net::PreviewNet> {
        &self.previews
    }

    pub fn store(&self) -> &SqliteStore {
        &self.store
    }

    /// Audit rows or outcomes the hub could not keep after their permitted write attempts.
    pub fn audit_rows_lost(&self) -> u64 {
        self.audit_loss
            .count
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Command audit writes that needed a retry.
    pub fn audit_rows_delayed(&self) -> u64 {
        self.audit_loss
            .delayed
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn note_delayed_audit(&self, action: &str) {
        self.audit_loss.note_delayed(action);
    }

    pub(crate) fn note_lost_audit(&self, action: &str, part: &str) {
        self.audit_loss.note(action, part);
    }

    pub(crate) fn audit_loss(&self) -> Arc<AuditLoss> {
        Arc::clone(&self.audit_loss)
    }

    /// Access changes have an immediate outcome. Refusals take a single write; a completed change gets one retry.
    pub(crate) fn record_access_audit(
        &self,
        session: &str,
        at_ms: u64,
        who: &str,
        action: &str,
        disposition: AuditDisposition<'_>,
        target: &crate::audit::Target<'_>,
    ) {
        let (outcome, retry) = match disposition {
            AuditDisposition::Retry(outcome) => (outcome, true),
            AuditDisposition::Once(outcome) => (outcome, false),
        };
        let audit = crate::audit::Audit::new(&self.store);
        if retry {
            let result =
                audit.record_target_immediate(session, at_ms, who, action, outcome, target);
            if result.delayed {
                self.note_delayed_audit(action);
            }
            if let Some(part) = result.missing {
                self.note_lost_audit(action, part);
            }
        } else if audit
            .record_target(session, at_ms, who, action, outcome, target)
            .is_err()
        {
            self.note_lost_audit(action, "row_missing");
        }
    }

    /// Publish only changed counts, at most once per minute, off the runtime workers. A failed write is retried next minute.
    pub fn start_audit_status_writer(self: &Arc<Self>) {
        self.start_audit_status_writer_every(std::time::Duration::from_secs(60));
    }

    fn start_audit_status_writer_every(self: &Arc<Self>, interval: std::time::Duration) {
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut last_written = None;
            loop {
                let Some(hub) = weak.upgrade() else { break };
                hub.publish_audit_status(&mut last_written).await;
                drop(hub);
                tokio::time::sleep(interval).await;
            }
        });
    }

    async fn publish_audit_status(&self, last_written: &mut Option<(u64, u64)>) {
        let Some(dir) = self.hub_dir.get().cloned() else {
            return;
        };
        let counts = AuditCounts {
            started_ms: self.audit_started_ms,
            observed_ms: crate::server::now_ms(),
            pid: u64::from(std::process::id()),
            process_start: self.audit_process_start,
            delayed: self.audit_rows_delayed(),
            lost: self.audit_rows_lost(),
        };
        let numbers = (counts.delayed, counts.lost);
        if *last_written == Some(numbers) {
            return;
        }
        let written = tokio::task::spawn_blocking(move || {
            agora_platform::write_private_durable(
                &dir.join(AUDIT_STATUS_FILE),
                counts.encode().as_bytes(),
            )
        })
        .await;
        if matches!(written, Ok(Ok(()))) {
            *last_written = Some(numbers);
        }
    }

    pub(crate) fn next_missing_audit_id(&self) -> i64 {
        self.missing_audit_id
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn ended_rows(&self) -> &Arc<crate::ended_rows::EndedRows> {
        &self.ended_rows
    }

    /// ADR-0108: the forgets owed to each node.
    pub fn forgets(&self) -> &Arc<crate::forgets::Forgets> {
        &self.forgets
    }

    /// ADR-0086 step 4 (t-947 4d): what the attached standbys hold.
    pub(crate) fn replication(&self) -> &crate::server::Replication {
        &self.replication
    }

    pub(crate) fn shared_store(&self) -> Arc<SqliteStore> {
        Arc::clone(&self.store)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock cannot leave the view half-applied (apply is the last step), so keep going.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Turns on `GET /api/metrics` (`agora hub run --metrics`). The numbers are counted either way; this only lets them be read.
    pub fn enable_metrics(&self) {
        self.metrics_on
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether `GET /api/metrics` was turned on.
    pub fn metrics_on(&self) -> bool {
        self.metrics_on.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The hub's numbers in the Prometheus text format, or `None` when they were not turned on.
    pub fn metrics_text(&self) -> Option<String> {
        if !self.metrics_on.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let gauges = {
            let g = self.lock();
            crate::metrics::Gauges {
                nodes_known: g.view.nodes.len(),
                nodes_online: g.view.nodes.values().filter(|n| n.online).count(),
                subscribers: g.subs.len(),
                subscribers_dropped: g.subs_dropped,
                approvals_waiting: g.view.approvals.len(),
                approval_wait: g.approval_wait.snapshot(),
                relays_dropped: self.router.relays_dropped(),
                terminal_bytes: self.router.terminal_bytes(),
                events_stored: g.pos,
                resyncs: 0,
                node_commands_queued: 0,
                node_commands_unanswered: 0,
                wal_uncopied_frames: 0,
            }
        };
        // The router's own lock, taken after the hub's is let go.
        let (node_commands_queued, node_commands_unanswered) = self.router.node_load();
        // Read outside the hub's lock: it is a query on the store.
        let resyncs = self.store.resync_count().unwrap_or(0);
        let wal = self.store.wal_stats();
        Some(self.metrics.render(&crate::metrics::Gauges {
            resyncs,
            wal_uncopied_frames: wal.uncopied.load(std::sync::atomic::Ordering::Relaxed),
            node_commands_queued,
            node_commands_unanswered,
            ..gauges
        }))
    }

    /// Whether any node by this id has ever been seen (online or not).
    pub fn node_known(&self, node: &str) -> bool {
        self.lock().view.nodes.contains_key(node)
    }

    /// Captures a command's shown target and whether the machine is known, under one projection lock.
    pub(crate) fn audit_target<'a>(
        &self,
        req: &'a agora_protocol::v1::CommandRequest,
    ) -> (crate::audit::Target<'a>, bool) {
        let g = self.lock();
        let target =
            crate::audit::Target::for_command(&req.target_node, req.command.as_ref(), &g.view);
        (target, g.view.nodes.contains_key(&req.target_node))
    }

    /// The agent and project of this machine's job, as held now. The requester never supplies either.
    pub(crate) fn job_reader(
        &self,
        node: &str,
        id: &[u8],
    ) -> Option<crate::projection::jobs::JobReader> {
        self.lock().view.job_reader(node, id)
    }

    pub(crate) fn has_agent(&self, node: &str, agent: &str) -> bool {
        self.lock()
            .view
            .agents
            .get(&crate::projection::qualified(node, agent))
            .is_some_and(|agent| !agent.forgotten)
    }

    /// ADR-0108: the project of `node`'s agent `agent` (its own id), for the audit row of a forget passed on to it; empty when not known.
    pub(crate) fn agent_project(&self, node: &str, agent: &str) -> String {
        self.lock()
            .view
            .agents
            .get(&crate::projection::qualified(node, agent))
            .map(|a| a.project_id.clone())
            .unwrap_or_default()
    }

    /// ADR-0086 step 2: where the hub reads its own facts for a record. Set once; a later call changes nothing.
    pub fn set_record_facts(&self, source: RecordFactsSource) {
        let _ = self.record_facts.set(source);
    }

    /// ADR-0067 Amendment A, A2: where the hub reads how it can be reached. Set once; a later call changes nothing.
    pub fn set_reach_source(&self, source: ReachSource) {
        let _ = self.reach_source.set(source);
    }

    /// ADR-0067 Amendment A, A2: the reach answer (JSON text), computed off the async threads at most once per [`REACH_TTL`], one
    /// computation at a time; a caller that waits gets the answer the first one made. `None` when no source was given or it failed.
    /// Call it only for a caller already known to be the owner: the answer is the same for everyone and holds nothing of the caller.
    pub async fn reach_json(&self) -> Option<String> {
        let source = std::sync::Arc::clone(self.reach_source.get()?);
        let mut cache = self.reach_cache.lock().await;
        let text = match cache.as_ref() {
            Some((at, text)) if at.elapsed() < REACH_TTL => text.clone(),
            _ => {
                let text = tokio::task::spawn_blocking(move || source().to_string())
                    .await
                    .ok()?;
                *cache = Some((std::time::Instant::now(), text.clone()));
                text
            }
        };
        drop(cache);
        // ADR-0067 Amendment A3 (t-6760 step 3): whether the window may offer the button now, read at each answer (a link, not a probe),
        // so it is never older than the node's own offer.
        let mut value: serde_json::Value = serde_json::from_str(&text).ok()?;
        value.as_object_mut()?.insert(
            "fromWindow".into(),
            serde_json::Value::Bool(self.remote_access_offered()),
        );
        // ADR-0067 Amendment B (t-15510): likewise for the public name of a proxy, by its own capability alone, never by `fromWindow`.
        value.as_object_mut()?.insert(
            "proxyFromWindow".into(),
            serde_json::Value::Bool(self.remote_proxy_offered()),
        );
        Some(value.to_string())
    }

    /// ADR-0067 Amendment B (t-15510): whether the node on this hub's own machine is connected and offers `remote.proxy.v1`.
    pub fn remote_proxy_offered(&self) -> bool {
        self.local_node().is_some_and(|node| {
            self.router
                .has_capability(&node, agora_protocol::handshake::REMOTE_PROXY_V1)
        })
    }

    /// ADR-0067 Amendment A3 (t-6760 step 3): whether the node on this hub's own machine is connected and offers `remote.access.v1`
    /// (it does while its policy `remote.from_window` is on), so a signed turn on or off of a way in has somewhere to go.
    pub fn remote_access_offered(&self) -> bool {
        self.local_node().is_some_and(|node| {
            self.router
                .has_capability(&node, agora_protocol::handshake::REMOTE_ACCESS_V1)
        })
    }

    /// ADR-0086 step 2: this hub's name, addresses and CA now; `None` before they are known.
    pub fn record_facts(&self) -> Option<crate::hub_record::Facts> {
        (self.record_facts.get()?)()
    }

    /// ADR-0086 step 2: this installation's group id, made once (at the first start, or the first time it is needed) and kept in its
    /// settings, so an export carries it.
    pub fn group_id(&self) -> Result<String, StoreError> {
        if let Some(v) = self.store.setting(crate::hub_record::GROUP_KEY)? {
            if let Ok(s) = String::from_utf8(v) {
                if crate::hub_record::is_group_id(&s) {
                    return Ok(s);
                }
            }
        }
        let id = crate::hub_record::new_group_id()
            .ok_or_else(|| StoreError("no randomness for a group id".into()))?;
        self.store
            .set_setting(crate::hub_record::GROUP_KEY, id.as_bytes())?;
        Ok(id)
    }

    /// ADR-0086 step 2: the hub record in force (from the log: the last `HubRecordPublished`).
    pub fn hub_record(&self) -> Option<agora_protocol::v1::HubRecord> {
        self.lock().view.hub_record.clone()
    }

    /// ADR-0086 Amendment E (t-3558 S4): the hub lease's gate, which the lease watch sets after each look.
    pub fn lease_gate(&self) -> &crate::lease_watch::LeaseGate {
        &self.lease
    }

    /// F2799 (ADR-0086): why this hub makes no new machine and starts no pairing, as the error to answer with: it stepped down
    /// (`hub.superseded`, the epoch of the record it stepped down for) or its enforced lease lapsed (`hub.lease_lapsed`). `None`:
    /// it is the hub.
    pub fn fenced(&self) -> Option<agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        match self.superseded() {
            Some(r) => Some(
                Error::new(ErrorCode::HubSuperseded).with("epoch", r.epoch.to_string().as_str()),
            ),
            None => self
                .lease_lapsed()
                .then(|| Error::new(ErrorCode::HubLeaseLapsed)),
        }
    }

    /// ADR-0086 Amendment E (t-3558 S4): the hub serves no window and no machine now (`hub.lease_lapsed`): its record's takeover
    /// part is in force and it hears less than a majority of the machines, or has not counted since it started or resumed. A standby's
    /// replication connection is never refused for it. No lock, no store read.
    pub fn lease_lapsed(&self) -> bool {
        self.lease.lapsed()
    }

    /// ADR-0086 Amendment E (t-3558 S4): a change of the enforced lease, `hub.lease_lapsed[heard=K,of=N]` or `hub.lease_regained`,
    /// in the audit trail and the log. Called by the lease watch, off the runtime.
    pub fn record_lease_change(&self, change: agora_core::auto_takeover::LeaseChange, now_ms: u64) {
        use agora_core::auto_takeover::LeaseChange;
        let (action, outcome) = match change {
            LeaseChange::Lapsed { heard, of } => {
                crate::log_line!(
                    "hub: paused: automatic takeover is on and this hub hears {heard} of its {of} machines; it serves windows and \
                     machines again once it hears {} (agents keep running)",
                    of / 2 + 1
                );
                (format!("hub.lease_lapsed[heard={heard},of={of}]"), "lapsed")
            }
            LeaseChange::Regained => {
                crate::log_line!("hub: serving again: it hears most of its machines, or automatic takeover is off");
                ("hub.lease_regained".to_string(), "regained")
            }
        };
        if crate::audit::Audit::new(&self.store)
            .record(now_ms, "hub", &action, "", outcome)
            .is_err()
        {
            self.note_lost_audit("hub.lease", "row_missing");
        }
    }

    /// ADR-0086 step 3: the hub's folder, where stepping down keeps the database as `superseded-<epoch>.db`. Set once.
    pub fn set_hub_dir(&self, dir: std::path::PathBuf) {
        let _ = self.hub_dir.set(dir);
    }

    /// The window's yes/no takeover check, without waiting for the cache mutex while a step-down is being written.
    /// Until that write succeeds the hub is still serving. Only a failed read at open leaves this unknown: retry it as before.
    pub(crate) fn superseded_for_window(&self) -> bool {
        match self
            .window_takeover
            .load(std::sync::atomic::Ordering::Acquire)
        {
            WINDOW_TAKEOVER_SERVING => false,
            WINDOW_TAKEOVER_DOWN => true,
            _ => self.superseded().is_some(),
        }
    }

    /// ADR-0086 step 3: the record this hub stepped down for, if it did (read from its settings once).
    pub fn superseded(&self) -> Option<agora_protocol::v1::HubRecord> {
        self.superseded_since().map(|(r, _)| r)
    }

    /// [`Hub::superseded`] and when this process saw it.
    pub fn superseded_since(&self) -> Option<(agora_protocol::v1::HubRecord, std::time::Instant)> {
        let mut g = self.superseded.lock().unwrap_or_else(|p| p.into_inner());
        self.superseded_in(&mut g).ok()?
    }

    /// [`Hub::superseded_since`] under its own lock, which the caller holds.
    fn superseded_in(&self, held: &mut Superseded) -> Result<Option<SteppedDown>, StoreError> {
        use prost::Message;
        if let Some(cached) = held.as_ref() {
            return Ok(cached.clone());
        }
        // Cache a value only after reading the store successfully, so a transient failure can be retried.
        let current = self
            .store
            .setting(crate::hub_record::SUPERSEDED_KEY)?
            .and_then(|b| agora_protocol::v1::HubRecord::decode(b.as_slice()).ok())
            .map(|r| (r, std::time::Instant::now()));
        *held = Some(current.clone());
        self.window_takeover.store(
            if current.is_some() {
                WINDOW_TAKEOVER_DOWN
            } else {
                WINDOW_TAKEOVER_SERVING
            },
            std::sync::atomic::Ordering::Release,
        );
        Ok(current)
    }

    /// ADR-0086 steps 2 and 3: the public key of one of the hub owner's own devices (the person `owner`), when `device_id` is one and is
    /// not revoked: the one set a hub record is signed with, for a publish and for a step down alike. It is the set the machines mark
    /// as the owner's (`agora node trust --from-hub` marks a device only when its person is `owner`, `trustcli.rs`), so the hub is never
    /// more permissive than its machines: a co-owner's, a member's or a viewer's device signs nothing here, as no machine would follow
    /// it. The hub has no limits per device (ADR-0049's are a node's, from a limited endorser or its policy file).
    pub fn owner_device_key(&self, device_id: &str) -> Option<Vec<u8>> {
        crate::devices::Devices::new(self.store())
            .list_for("owner")
            .ok()?
            .into_iter()
            .find(|d| d.device_id == device_id && d.revoked_ms == 0)
            .map(|d| d.public_key)
    }

    /// Test only: `f` runs once, between the next hub record's check and its write.
    #[cfg(test)]
    pub(crate) fn set_between(&self, f: Between) {
        *self.between.lock().unwrap_or_else(|p| p.into_inner()) = Some(f);
    }

    #[cfg(test)]
    pub(crate) fn at_between(&self) {
        let f = self
            .between
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some(f) = f {
            f();
        }
    }

    /// ADR-0086 step 3: a machine (`peer`) showed a takeover's record. When it holds ([`crate::hub_record::check_proof`]) this hub
    /// steps down: the record in its settings, an audit row `hub.superseded[epoch=N]` naming the machine, its database kept as
    /// `superseded-<epoch>.db` in its folder; from then on it serves nobody. Returns whether it stepped down now (false: it already had,
    /// for this record or a newer one). A record that does not hold changes nothing and its refusal is returned.
    pub fn step_down(
        &self,
        r: &agora_protocol::v1::HubRecord,
        peer: &str,
        now_ms: u64,
    ) -> Result<bool, agora_protocol::Error> {
        use prost::Message;
        if self.superseded().is_some_and(|s| s.epoch >= r.epoch) {
            return Ok(false);
        }
        let internal = |_| {
            agora_protocol::Error::new(agora_protocol::ErrorCode::Internal)
                .with("incident_id", "hub-step-down")
        };
        let group = self.group_id().map_err(internal)?;
        let key = self.owner_device_key(&r.signer_device_id);
        crate::hub_record::check_proof(r, &group, self.hub_epoch(), key.as_deref())?;
        {
            // Looked at again and written under one lock: of two step downs at once (two machines, each with another takeover's record)
            // the higher epoch stays, whichever comes first (t-12881). The hub's own lock is never taken in here.
            let mut held = self.superseded.lock().unwrap_or_else(|p| p.into_inner());
            let down = self.superseded_in(&mut held).map_err(internal)?;
            if down.is_some_and(|(s, _)| s.epoch >= r.epoch) {
                return Ok(false);
            }
            #[cfg(test)]
            self.at_between();
            self.store
                .set_setting(crate::hub_record::SUPERSEDED_KEY, &r.encode_to_vec())
                .map_err(internal)?;
            *held = Some(Some((r.clone(), std::time::Instant::now())));
            self.window_takeover
                .store(WINDOW_TAKEOVER_DOWN, std::sync::atomic::Ordering::Release);
        }
        // K14: the open minutes of terminal input go into the trail before it is kept (the copy below never misses them), and so do the
        // refused sign-ins counted so far.
        self.flush_audit_rollup(now_ms, true);
        self.flush_refused_sign_ins(std::time::Instant::now(), now_ms, true);
        if crate::audit::Audit::new(&self.store)
            .record(
                now_ms,
                "hub",
                &format!("hub.superseded[epoch={}]", r.epoch),
                peer,
                "stepped_down",
            )
            .is_err()
        {
            self.note_lost_audit("hub.superseded", "row_missing");
        }
        crate::log_line!(
            "hub: stepped down: machine {peer} showed the owner's record of epoch {}; this hub serves nobody now",
            r.epoch
        );
        if let Some(dir) = self.hub_dir.get() {
            let out = dir.join(format!("superseded-{}.db", r.epoch));
            if !out.exists() {
                if let Err(e) = self.store.export_to(&out) {
                    crate::log_line!("hub: the superseded database could not be kept: {}", e.0);
                }
            }
        }
        Ok(true)
    }

    /// ADR-0086 step 3: makes `r` (a takeover's record, [`crate::hub_record::check_takeover`]) the record in force on this hub, which
    /// holds the state imported from the hub it takes over from: the CA of the record before is kept (with the time) so that hub's
    /// machines' certificates are taken for a while as known (serial, key) pairs, an audit row `hub.takeover[epoch=N]` names the owner's
    /// device, and the record is published (an event of this hub, offered to its machines as they connect).
    pub fn take_over(
        &self,
        r: &agora_protocol::v1::HubRecord,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let internal = |_| Error::new(ErrorCode::Internal).with("incident_id", "hub-takeover");
        let current = self
            .hub_record()
            .ok_or_else(|| Error::new(ErrorCode::HubTakeoverNoRecord))?;
        let facts = self.record_facts().ok_or_else(|| {
            Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "hub.record")
        })?;
        let group = self.group_id().map_err(internal)?;
        let key = self.owner_device_key(&r.signer_device_id);
        crate::hub_record::check_takeover(r, &group, &facts, &current, key.as_deref())?;
        crate::devices::Devices::new(&self.store)
            .end_removed_sign_ins()
            .map_err(internal)?;
        self.store
            .set_setting(
                crate::hub_record::PREVIOUS_CA_KEY,
                current.ca_cert_pem.as_bytes(),
            )
            .map_err(internal)?;
        self.store
            .set_setting(
                crate::hub_record::TAKEOVER_AT_KEY,
                now_ms.to_string().as_bytes(),
            )
            .map_err(internal)?;
        self.publish_hub_record(r.clone(), now_ms)
            .map_err(internal)?;
        if crate::audit::Audit::new(&self.store)
            .record(
                now_ms,
                "hub",
                &format!("hub.takeover[epoch={}]", r.epoch),
                &r.signer_device_id,
                "took_over",
            )
            .is_err()
        {
            self.note_lost_audit("hub.takeover", "row_missing");
        }
        Ok(())
    }

    /// ADR-0086 step 3: the CA of the record this hub took over from (PEM), while its machines' certificates of it are still taken as
    /// known (serial, key) pairs: [`crate::hub_record::OLD_CA_TRUST_MS`] after the takeover. `None` before any takeover and after.
    pub fn previous_ca(&self, now_ms: u64) -> Option<String> {
        self.previous_ca_kept()
            .filter(|p| p.trusted_at(now_ms))
            .map(|p| p.pem)
    }

    /// ADR-0086 step 3: the CA of the record this hub took over from and when, whatever the time now: a certificate of it is told
    /// apart from one of this hub's own CA after the window too, so that it is refused then (white/agent-73's review of 6c7bdd0ab).
    /// `None` only before any takeover.
    pub fn previous_ca_kept(&self) -> Option<crate::hub_record::PreviousCa> {
        let pem = self
            .store
            .setting(crate::hub_record::PREVIOUS_CA_KEY)
            .ok()
            .flatten()
            .and_then(|b| String::from_utf8(b).ok())?;
        let takeover_at_ms = self
            .store
            .setting(crate::hub_record::TAKEOVER_AT_KEY)
            .ok()
            .flatten()
            .and_then(|b| String::from_utf8(b).ok()?.trim().parse::<u64>().ok());
        Some(crate::hub_record::PreviousCa {
            pem,
            takeover_at_ms,
        })
    }

    /// ADR-0086 step 3: the gated record fetch (`GET /.well-known/agora/hub-record/<nonce>/<tag>`): the record in force (after a step
    /// down, the one it stepped down for), or `None`, answered as a path that does not exist.
    pub fn record_for_path(&self, path: &str, source: Option<std::net::IpAddr>) -> Option<Vec<u8>> {
        if !path.starts_with(agora_protocol::hub_record::RECORD_PATH) {
            return None;
        }
        let group = self.group_id().ok()?;
        // A hub that stepped down answers with the record it stepped down for (the owner's, newer): it tells the asker where to go.
        let record = self.superseded().or_else(|| self.hub_record());
        crate::hub_record::record_for_path(
            path,
            &group,
            record.as_ref(),
            &self.record_gate,
            source,
            std::time::Instant::now(),
        )
    }

    /// ADR-0086 step 2: the epoch of the record in force, 0 without one.
    pub fn hub_epoch(&self) -> u64 {
        self.lock().view.hub_record.as_ref().map_or(0, |r| r.epoch)
    }

    /// ADR-0086 step 2: keeps `record` (already checked) as the one in force: an event of this hub, so the owner's windows see it and a
    /// rebuilt view and an export hold it.
    pub fn publish_hub_record(
        &self,
        record: agora_protocol::v1::HubRecord,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        let mut g = self.lock();
        self.emit(
            &mut g,
            Body::HubRecordPublished(agora_protocol::v1::HubRecordPublished {
                record: Some(record),
            }),
            now_ms,
        )
    }

    /// ADR-0086 step 2: `record` published when `check`, given the record in force, says it is new; `check`'s answer. Under the hub's
    /// lock from the check to the write, so of two records signed for the same serial only one is ever taken (t-12881). `check` never
    /// asks this hub anything.
    pub(crate) fn publish_checked(
        &self,
        record: &agora_protocol::v1::HubRecord,
        now_ms: u64,
        check: impl FnOnce(
            Option<&agora_protocol::v1::HubRecord>,
        ) -> Result<crate::hub_record::Publish, agora_protocol::Error>,
    ) -> Result<crate::hub_record::Publish, agora_protocol::Error> {
        let mut g = self.lock();
        let decided = check(g.view.hub_record.as_ref())?;
        if matches!(decided, crate::hub_record::Publish::New) {
            #[cfg(test)]
            self.at_between();
            self.emit(
                &mut g,
                Body::HubRecordPublished(agora_protocol::v1::HubRecordPublished {
                    record: Some(record.clone()),
                }),
                now_ms,
            )
            .map_err(|_| {
                agora_protocol::Error::new(agora_protocol::ErrorCode::Internal)
                    .with("incident_id", "hub-record")
            })?;
        }
        Ok(decided)
    }

    /// ADR-0086 Amendment B (t-947): the standby grant this hub would take next for `node_id`, for the owner's device to sign: refused
    /// for a machine this hub has not enrolled (or has revoked), and when no serial is left.
    pub fn standby_draft(
        &self,
        node_id: &str,
        allowed: bool,
        now_ms: u64,
    ) -> Result<agora_protocol::v1::StandbyGrant, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let internal = |_| Error::new(ErrorCode::Internal).with("incident_id", "hub-standby");
        if !crate::standby::enrolled(&self.store, node_id).map_err(internal)? {
            return Err(Error::new(ErrorCode::HubStandbyUnknownMachine).with("node_id", node_id));
        }
        let group = self.group_id().map_err(internal)?;
        let last = self.standby_kept(node_id).map(|k| k.grant);
        crate::standby::draft(&group, node_id, allowed, last.as_ref(), now_ms)
    }

    /// ADR-0086 Amendment B (t-947): takes a signed standby grant or withdrawal ([`crate::standby::check`]): one event of the hub's log
    /// (`StandbyGrantChanged`), so the grant is taken entirely or not at all, then an audit row `standby.allow[device=D]` or
    /// `standby.withdraw[device=D]` for the machine. Under the hub's lock, so two grants of the same serial never both pass.
    pub fn standby_set(
        &self,
        g: &agora_protocol::v1::StandbyGrant,
        who: &str,
        session: &str,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let internal = |_| Error::new(ErrorCode::Internal).with("incident_id", "hub-standby");
        let mut one = self.lock();
        let group = self.group_id().map_err(internal)?;
        let enrolled = crate::standby::enrolled(&self.store, &g.node_id).map_err(internal)?;
        let last = one
            .view
            .standby_grants
            .get(&g.node_id)
            .map(|k| k.grant.clone());
        let key = self.owner_device_key(&g.signer_device_id);
        crate::standby::check(g, &group, enrolled, last.as_ref(), key.as_deref())?;
        // The one write: the event, which the view (and so the owner's windows, an export, a standby later) takes the grant from. Not
        // applied (a store error, or the hub's own numbering refused) means not taken, and nothing is audited as taken.
        self.write_unrecorded(&mut one).map_err(internal)?;
        let applied = self
            .write(
                &mut one,
                Body::StandbyGrantChanged(agora_protocol::v1::StandbyGrantChanged {
                    grant: Some(g.clone()),
                }),
                now_ms,
            )
            .map_err(internal)?;
        if !applied {
            return Err(Error::new(ErrorCode::Internal).with("incident_id", "hub-standby"));
        }
        drop(one);
        // The machine as the row's node, the signing device in the action (checked: plain, at most 128 bytes), as a takeover's row names
        // its epoch.
        let action = format!(
            "standby.{}[device={}]",
            if g.allowed { "allow" } else { "withdraw" },
            g.signer_device_id
        );
        if crate::audit::Audit::new(&self.store)
            .record_in(session, now_ms, who, &action, &g.node_id, "ok")
            .is_err()
        {
            self.note_lost_audit("standby.grant", "row_missing");
        }
        Ok(())
    }

    /// ADR-0086 Amendment B (t-947): the grant the hub took last for `node_id` (from its log), if any.
    pub fn standby_kept(&self, node_id: &str) -> Option<crate::standby::Kept> {
        self.lock().view.standby_grants.get(node_id).cloned()
    }

    /// ADR-0086 Amendment B (t-947): every machine's taken grant (the newest grant or withdrawal of each).
    pub fn standby_grants(&self) -> Vec<crate::standby::Kept> {
        self.lock().view.standby_grants.values().cloned().collect()
    }

    /// ADR-0086 Amendment B (t-947): whether `node_id` may keep a standby copy at `now_ms` ([`crate::standby::in_force`]): a taken grant
    /// that allows, signed by one of the owner's own devices that is still not revoked, and the machine's certificates covering every
    /// moment since the hub took it.
    pub fn standby_in_force(&self, node_id: &str, now_ms: u64) -> bool {
        let Some(k) = self.standby_kept(node_id) else {
            return false;
        };
        let certificates = crate::standby::certificates(&self.store, node_id).unwrap_or_default();
        let key = self.owner_device_key(&k.grant.signer_device_id);
        crate::standby::in_force(&k, key.as_deref(), &certificates, now_ms)
    }

    /// K14: whether a routed command is terminal input that may roll up, with its target as the command's audit already worked it out:
    /// unsigned (no requested device), to a terminal of an agent the hub knows, with nothing of that agent waiting for an answer (not
    /// blocked, no request of its open: the view keeps only open requests, a handful at most), and in a state the hub has known for at
    /// least [`crate::audit::STATE_SETTLE_MS`] (a state that just changed may be a prompt that just appeared). `None`: the command is
    /// audited as its own row, as every other command.
    pub(crate) fn audit_rollup_key(
        &self,
        req: &agora_protocol::v1::CommandRequest,
        target: &crate::audit::Target<'_>,
        who: &str,
        session: &str,
        now_ms: u64,
    ) -> Option<crate::audit::RollupCandidate> {
        use agora_protocol::v1::command_request::Command as C;
        if !matches!(req.command, Some(C::TerminalInput(_))) || !target.rolls_up() {
            return None;
        }
        let agent = crate::projection::qualified(target.node, target.agent_id());
        let moved = {
            let g = self.lock();
            let state = g.view.agents.get(&agent)?.state;
            if state == agora_protocol::v1::AgentState::Blocked
                || g.view.approvals.values().any(|ap| ap.agent_id == agent)
            {
                return None;
            }
            g.state_moved.get(&agent).copied().unwrap_or(0)
        };
        if !self.state_settled(&agent, moved, now_ms) {
            return None;
        }
        Some(crate::audit::RollupCandidate {
            key: crate::audit::RollupKey::of(target, who, session, now_ms),
            moved,
        })
    }

    /// K14: whether `agent`'s state has stayed as it was at its change at log position `moved` for at least
    /// [`crate::audit::STATE_SETTLE_MS`] of the hub's clock since an input first found it so (any change in between, even one back to
    /// the same state, moves the position; at most [`crate::audit::ROLLUP_CAP`] agents are remembered).
    fn state_settled(&self, agent: &str, moved: u64, now_ms: u64) -> bool {
        let mut seen = self.state_seen.lock().unwrap_or_else(|p| p.into_inner());
        match seen.get(agent) {
            Some(&(m, since)) if m == moved => {
                now_ms.saturating_sub(since) >= crate::audit::STATE_SETTLE_MS
            }
            _ => {
                if seen.len() >= crate::audit::ROLLUP_CAP {
                    seen.clear();
                }
                seen.insert(agent.to_string(), (moved, now_ms));
                false
            }
        }
    }

    /// Tests: [`Self::audit_rollup_counted`], and the row of an input that is not counted written now.
    #[cfg(test)]
    pub(crate) fn audit_rollup_answered(
        &self,
        candidate: crate::audit::RollupCandidate,
        answer: Result<&agora_protocol::v1::CommandResponse, &str>,
        now_ms: u64,
    ) {
        let Some((key, outcome)) = self.audit_rollup_counted(candidate, answer) else {
            return;
        };
        if crate::audit::Audit::new(&self.store)
            .record_unrolled(&key, now_ms, &outcome)
            .is_err()
        {
            self.note_lost_audit("TerminalInput", "row_missing");
        }
    }

    /// K14: how an input that may roll up ended: an `ok` answer, with the agent still in the state it was in at the send, counts it in its
    /// minute; anything else (a refusal, an error, the machine gone or late, an answer without a result, the agent's state changed
    /// meanwhile) gives back what its own row says.
    pub(crate) fn audit_rollup_counted(
        &self,
        candidate: crate::audit::RollupCandidate,
        answer: Result<&agora_protocol::v1::CommandResponse, &str>,
    ) -> Option<(crate::audit::RollupKey, String)> {
        use agora_protocol::v1::command_response::Result as R;
        let outcome = match answer {
            Ok(r) => match &r.result {
                Some(R::Ok(_)) => "ok".to_string(),
                Some(R::Err(info)) => info.code.clone(),
                None => agora_protocol::ErrorCode::ProtocolInvalidMessage
                    .as_str()
                    .to_string(),
            },
            Err(code) => code.to_string(),
        };
        let key = candidate.key;
        let agent = crate::projection::qualified(&key.node, &key.agent_id);
        let unchanged = {
            let g = self.lock();
            g.view.agents.contains_key(&agent)
                && g.state_moved.get(&agent).copied().unwrap_or(0) == candidate.moved
        };
        if outcome == "ok" && unchanged {
            self.audit_rollup_add(key);
            None
        } else {
            Some((key, outcome))
        }
    }

    /// K14 (tests): the log position of `agent`'s last state change in the view.
    #[cfg(test)]
    pub(crate) fn state_moved_at(&self, agent: &str) -> u64 {
        self.lock().state_moved.get(agent).copied().unwrap_or(0)
    }

    /// K14: an input that rolled up was answered ok: counted in its minute (and, past the cap, the oldest minutes written at once).
    pub(crate) fn audit_rollup_add(&self, key: crate::audit::RollupKey) {
        let early = self
            .rollup
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .add(key);
        self.write_rollups(early);
    }

    /// A sign-in step refused because its address (or the hub) is locked out: a row at once for the first, a count for the ones after it
    /// ([`crate::refused_signins`]). `place` is what a row of its own names.
    pub(crate) fn sign_in_locked_out(
        &self,
        step: crate::refused_signins::Step,
        from: std::net::IpAddr,
        place: &str,
        now_ms: u64,
    ) {
        let now = std::time::Instant::now();
        if self.refused_sign_ins().refused(step.clone(), from, now) {
            self.write_refused_sign_in(step, from, place, now, now_ms);
        }
    }

    /// A passkey that proved nothing: a few rows a minute for the whole hub, a count for the ones after them.
    pub(crate) fn passkey_refused(
        &self,
        step: crate::refused_signins::Step,
        from: std::net::IpAddr,
        place: &str,
        now_ms: u64,
    ) {
        let now = std::time::Instant::now();
        if self
            .refused_sign_ins()
            .passkey_refused(step.clone(), from, now)
        {
            self.write_refused_sign_in(step, from, place, now, now_ms);
        }
    }

    fn refused_sign_ins(
        &self,
    ) -> std::sync::MutexGuard<'_, crate::refused_signins::RefusedSignIns> {
        self.refused_signins
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    /// One refusal's own row; one the store refuses is counted for the next row instead.
    fn write_refused_sign_in(
        &self,
        step: crate::refused_signins::Step,
        from: std::net::IpAddr,
        place: &str,
        now: std::time::Instant,
        now_ms: u64,
    ) {
        let written = crate::audit::Audit::new(&self.store).record_in(
            &step.session,
            now_ms,
            &step.who,
            step.action,
            place,
            step.outcome,
        );
        if written.is_err() {
            self.refused_sign_ins().add(
                crate::refused_signins::Key {
                    step,
                    from: Some(from),
                },
                1,
                now,
            );
        }
    }

    /// Whether any refused sign-in is being counted, so the tick has something to do.
    pub(crate) fn counts_refused_sign_ins(&self) -> bool {
        !self.refused_sign_ins().is_empty()
    }

    /// Writes the refused sign-ins counted for a minute (`all`: every count), one row for each address and step. A row the store
    /// refuses is counted again, for the next one. Returns how many rows.
    pub(crate) fn flush_refused_sign_ins(
        &self,
        now: std::time::Instant,
        now_ms: u64,
        all: bool,
    ) -> usize {
        let due = self.refused_sign_ins().take(now, all);
        let audit = crate::audit::Audit::new(&self.store);
        let mut written = 0;
        for (key, count) in due {
            let outcome = format!("{}[count={count}]", key.step.outcome);
            match audit.record_in(
                &key.step.session,
                now_ms,
                &key.step.who,
                key.step.action,
                &key.place(),
                &outcome,
            ) {
                Ok(_) => written += 1,
                Err(_) => self.refused_sign_ins().add(key, count, now),
            }
        }
        written
    }

    /// K14: writes the minutes that have closed by `now_ms` (`all`: every open one too), each as one row. Returns how many rows.
    pub fn flush_audit_rollup(&self, now_ms: u64, all: bool) -> usize {
        let groups = self
            .rollup
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take(now_ms, all);
        self.write_rollups(groups)
    }

    /// K14: how many minutes are open (for tests and the hub's own checks).
    /// K18: writes the reports of decisions the hub knew nothing about whose wait is over (`all`: every held one, at a stop), each
    /// "from the machine". Returns how many rows.
    pub fn flush_held_decisions(&self, now_ms: u64, all: bool) -> usize {
        match crate::audit::Audit::new(&self.store).flush_held(now_ms, all) {
            Ok(n) => n,
            Err((error, missing)) => {
                self.audit_loss.note_error(
                    "LateDecision",
                    "report_missing",
                    missing as u64,
                    &error,
                );
                0
            }
        }
    }

    /// K18: whether any decision report waits for [`Self::flush_held_decisions`].
    pub fn holds_decisions(&self) -> bool {
        self.store.late_decisions().holds()
    }

    pub fn audit_rollup_open(&self) -> usize {
        self.rollup.lock().unwrap_or_else(|p| p.into_inner()).len()
    }

    fn write_rollups(&self, groups: Vec<(crate::audit::RollupKey, u64)>) -> usize {
        let audit = crate::audit::Audit::new(&self.store);
        let mut written = 0;
        for (key, count) in groups {
            match audit.record_rollup(&key, count) {
                Ok(_) => written += 1,
                Err(error) => self
                    .audit_loss
                    .note_error("TerminalInput", "row_missing", 1, &error),
            }
        }
        written
    }

    /// ADR-0086 step 2: machine `peer` said it follows a newer epoch than this hub's. That is its claim, which the hub cannot check, so it
    /// is written as such (settings `hub.newer_epoch_claim`, `<epoch> <node>`, and an audit row `hub.newer_epoch_claimed[epoch=N]`
    /// naming the machine), and only when that machine's epoch differs from the last one written for it, at most once a minute for one
    /// machine: machines that keep dialling write one row each, not one per try, also when they do so in turn, and one that says
    /// another epoch each time cannot fill the audit trail (t-15158). The connection is refused by the caller.
    pub fn note_superseded(&self, peer: &str, epoch: u64, now_ms: u64) {
        let claim = format!("{epoch} {peer}");
        let last = self
            .store
            .setting(crate::hub_record::NEWER_EPOCH_CLAIM_KEY)
            .ok()
            .flatten();
        if last.as_deref() == Some(claim.as_bytes()) {
            return;
        }
        {
            let mut claims = self.epoch_claims.lock().unwrap_or_else(|p| p.into_inner());
            if claims.get(peer).is_some_and(|&(said, at_ms)| {
                said == epoch || now_ms.abs_diff(at_ms) < EPOCH_CLAIM_EVERY_MS
            }) {
                return;
            }
            claims.insert(peer.to_string(), (epoch, now_ms));
        }
        let _ = self
            .store
            .set_setting(crate::hub_record::NEWER_EPOCH_CLAIM_KEY, claim.as_bytes());
        if crate::audit::Audit::new(&self.store)
            .record(
                now_ms,
                "hub",
                &format!("hub.newer_epoch_claimed[epoch={epoch}]"),
                peer,
                "refused",
            )
            .is_err()
        {
            self.note_lost_audit("hub.newer_epoch_claimed", "row_missing");
        }
    }

    /// ADR-0019 Amendment A decision 9: where the hub finds the node of its own home. The hub's command gives a reader of
    /// `<home>/link/node-id` and `<home>/link/cert.pem` that never follows a link. Set once; a later call changes nothing.
    pub fn set_local_node_source(&self, source: LocalNodeSource) {
        let _ = self.local_node.set(source);
    }

    /// The node that runs from the hub's own home, read now (it may enroll after the hub started): its id, when the certificate in
    /// that home is the newest one not revoked for that id (by its serial, which the hub keeps for every certificate it issued). A join code can enroll any node id, and the newer certificate supersedes
    /// the old one, so the id alone could name another machine. Never taken from a node's address or from what a node says. Every
    /// unclear case (no source, no files, a garbled id or certificate, another certificate) is `None`.
    pub fn local_node(&self) -> Option<String> {
        let (id, cert) = (self.local_node.get()?)()?;
        let id = std::str::from_utf8(&id).ok()?.trim();
        if id.is_empty() || id.len() > 128 || !id.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        let current = crate::enroll::Enrollment::new(&self.store)
            .current_serial(id)
            .ok()??;
        (one_certificate_serial(&cert)? == current).then(|| id.to_string())
    }

    /// ADR-0019 Amendment A decision 9: the node to mark in an owner's snapshot ([`Self::local_node`], read now), and where that owner
    /// may resume from. The mark rides only snapshots, so once this hub process sees it change, a resume from that position or before
    /// takes a snapshot instead (as one from before `distrusted_until` does). Its first look counts as a change when it finds a node to
    /// mark (a window of an earlier process may hold another); finding none at first, nothing is forced, so a hub without a local node
    /// resumes as before. Otherwise a window keeps the mark of its last snapshot until its next one (connected, resuming after the change
    /// was seen, or of an earlier process): the mark only orders the fleet update and words the dialog.
    pub fn local_mark_for(&self, after: Option<u64>) -> (Option<String>, Option<u64>) {
        let now = self.local_node();
        let pos = self.lock().pos;
        let mut mark = self.local_mark.lock().unwrap_or_else(|e| e.into_inner());
        let since = match &*mark {
            Some((id, at)) if *id == now => *at,
            Some(_) => Some(pos),
            None => now.is_some().then_some(pos),
        };
        *mark = Some((now.clone(), since));
        (now, after.filter(|n| since.is_none_or(|at| *n > at)))
    }

    /// t-2887: the kept legacy refresh, when it is at or after `after` and was built for a window like this one.
    pub(crate) fn legacy_refresh(
        &self,
        after: u64,
        owner: bool,
        hub_local: Option<&str>,
    ) -> Option<Arc<LegacyRefresh>> {
        let kept = self
            .legacy_refresh
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        kept.as_ref()
            .filter(|r| r.pos >= after && r.owner == owner && r.hub_local.as_deref() == hub_local)
            .cloned()
    }

    /// t-2887: keeps `refresh` for the next legacy window, unless the one kept is newer.
    pub(crate) fn keep_legacy_refresh(&self, refresh: Arc<LegacyRefresh>) {
        let mut kept = self
            .legacy_refresh
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if kept.as_ref().is_none_or(|k| k.pos <= refresh.pos) {
            *kept = Some(refresh);
        }
    }

    /// The current view and the log position it reflects.
    pub fn view(&self) -> (View, u64) {
        let g = self.lock();
        (g.view.clone(), g.pos)
    }

    pub(crate) fn github_investigation_ready(&self, project: &str, now_ms: u64) -> bool {
        let mut guard = self.lock();
        // A persisted shared board can still own tasks while only one machine is online.
        let Ok((_, notices)) = self.restore_board(&mut guard, project, now_ms) else {
            return false;
        };
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        self.boards.github_board_ready(&guard.view, project, now_ms)
    }

    pub(crate) fn project_github(
        &self,
        project: &str,
        allowed: impl Fn(&str) -> bool,
    ) -> agora_protocol::v1::ProjectGitHubResult {
        self.lock().view.github_project(project, allowed)
    }

    pub(crate) fn shadows_local_task(&self, event: &Event) -> bool {
        event.producer_id != RESERVED_HUB_ID
            && matches!(event.body, Some(Body::TaskChanged(_)))
            && self.lock().view.shadows_local_task(event)
    }
}

/// The node a presence fact can take offline (the view decides whether it does): the one a hub's `NodeOffline` or `NodeLink` names,
/// or the sender of a node's own `NodeOffline` (see `View::apply`).
fn presence_of(event: &Event) -> Option<&str> {
    match &event.body {
        Some(Body::NodeOffline(e)) if event.producer_id == RESERVED_HUB_ID => Some(&e.node_id),
        Some(Body::NodeOffline(_)) => Some(&event.producer_id),
        Some(Body::NodeLink(e)) if !e.up => Some(&e.node_id),
        _ => None,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod superseded_window_tests;
