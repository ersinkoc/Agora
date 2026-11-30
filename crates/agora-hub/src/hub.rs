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

/// Events a subscriber may have queued before it is considered too slow and dropped.
pub const SUBSCRIBER_BUFFER: usize = 1024;
const PAGE: usize = 1000;
/// A subscriber that resumes from a position replays at most this many events, or this many bytes of them; further behind, it gets
/// a fresh snapshot instead (architecture review R3). Replay runs under the hub lock, so its cost must not grow with how long a
/// client was away: every node's ingest and every other client waits while it runs.
pub const MAX_REPLAY_EVENTS: u64 = 10_000;
pub const MAX_REPLAY_BYTES: usize = 8 << 20;

#[derive(Default)]
struct BoardRuns {
    retained: std::collections::BTreeMap<agora_core::TaskId, agora_core::AgentId>,
    lost: Vec<(String, agora_core::AgentId)>,
}

impl BoardRuns {
    fn for_project(g: &Inner, project: &str) -> Self {
        let mut runs = Self::default();
        for pending in g.handoffs.values().filter(|p| p.board_project == project) {
            let id = &pending.delivery.task_id;
            let Some(task) = g.view.tasks.get(&format!("{project}/{id}")) else {
                continue;
            };
            if task.board_revision != Some(pending.task_revision) {
                continue;
            }
            let receiver = agora_core::AgentId::new(pending.receiver());
            if pending.receiver_run(&g.view).is_some_and(|agent| {
                (agent.running || agent.awaiting_restart_start)
                    && !agent.forgotten
                    && agent.run_since <= task.board_position
            }) {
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
            // A forgotten agent (or one of a forgotten machine) keeps nothing: its claims go back at the board's next look.
            if g.view.agents.get(&task.owner).is_some_and(|agent| {
                agent.project_id == project
                    && (agent.running || agent.awaiting_restart_start)
                    && !agent.forgotten
                    && agent.run_since <= task.board_position
            }) {
                runs.retained.insert(
                    agora_core::TaskId::new(id),
                    agora_core::AgentId::new(task.owner.clone()),
                );
            }
        }
        runs
    }
}

/// One event with its place in the global log.
#[derive(Debug, Clone, PartialEq)]
pub struct Delivered {
    pub pos: u64,
    pub event: Event,
}

/// What a new subscriber receives.
pub struct Subscription {
    /// Present when the subscriber asked from the start, or asked from a position the hub cannot serve.
    pub snapshot: Option<(View, u64)>,
    /// Events after the requested position, oldest first (empty with a snapshot).
    pub backlog: Vec<Delivered>,
    /// Everything after the snapshot/backlog, live. Closed when the subscriber falls behind.
    pub live: Receiver<Delivered>,
}

struct Inner {
    view: View,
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
    /// ADR-0131: `task_take_next` requests of the current second (memory only).
    pickup_rate: crate::task_pickup::Rate,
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

pub struct Hub {
    /// The hub's own numbers (`GET /api/metrics`, when `--metrics` turned it on).
    metrics: crate::metrics::Metrics,
    metrics_on: std::sync::atomic::AtomicBool,
    boards: crate::board::Boards,
    /// ADR-0095: each person's recent task dispatches, across all their windows.
    dispatches: crate::dispatch::DispatchRates,
    /// ADR-0130 Amendment B: the references of routed dispatches waiting for their claim and answer (memory only).
    dispatch_refs: crate::dispatch_ref::DispatchRefs,
    /// ADR-0130 Amendment B: a counter per person, raised when their own notices change; each of their windows compares it with the one
    /// it last saw and tells its window to read them again (`PersonalNoticesChanged`, never in the log).
    personal_hints: Mutex<std::collections::HashMap<String, u64>>,
    /// ADR-0113 step 4 and ADR-0114: each person's writes of their settings value and of their plugin grants.
    settings_writes: crate::dispatch::WriteRates,
    grant_writes: crate::dispatch::WriteRates,
    /// ADR-0065: pairing sessions, in memory only.
    pairing: crate::pairing_net::Shared,
    prices: std::sync::RwLock<(std::sync::Arc<crate::usage::Catalog>, u64)>,
    store: Arc<SqliteStore>,
    /// At most one node event job is scheduled on the blocking pool per hub.
    pub(crate) event_writer: Arc<tokio::sync::Semaphore>,
    /// #996: whether a task is retrying the presence facts the store refused (at most one per hub).
    pub(crate) recording_later: std::sync::atomic::AtomicBool,
    router: std::sync::Arc<crate::router::Router>,
    /// ADR-0088 Amendment A: the preview origins (ports, tickets, tokens, relayed connections).
    previews: std::sync::Arc<crate::preview_net::PreviewNet>,
    /// ADR-0108: the forgets owed to each node, kept in the store.
    forgets: Arc<crate::forgets::Forgets>,
    /// ADR-0119: the cross-machine helper starts this hub carries (chains, pending starts, per-machine limits), in memory only.
    helpers: std::sync::Mutex<crate::helpers::HelperBroker>,
    inner: Mutex<Inner>,
}

fn decode(e: &crate::store::StoredEvent) -> Option<Delivered> {
    Event::decode(e.payload.as_slice())
        .ok()
        .map(|event| Delivered { pos: e.pos, event })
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
        Body::AgentStartRefused(r) => row(q(&r.agent_id), "agent.start", r.code.clone()),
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
        let session_alive = conn
            .query_row(
                "SELECT 1 FROM sessions WHERE token_hash = ?1 AND expires_ms > ?2",
                rusqlite::params![
                    hash,
                    i64::try_from(crate::server::now_ms()).unwrap_or(i64::MAX)
                ],
                |_| Ok(()),
            )
            .is_ok();
        let device_theirs = conn
            .query_row(
                "SELECT 1 FROM user_devices WHERE device_id = ?1 AND user_id = ?2 AND revoked_ms = 0",
                [creator, user],
                |_| Ok(()),
            )
            .is_ok();
        session_alive && device_theirs
    })
}

impl Hub {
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
        let (view, pos) = View::rebuild(&store)?;
        let hub_seq = store.acked(RESERVED_HUB_ID)?;
        let handoffs = crate::handoff::load(&store)?;
        let task_notices = crate::task_notice::load(&store)?;
        let store = Arc::new(store);
        let router = crate::router::Router::new();
        let previews = Arc::new(crate::preview_net::PreviewNet::with_validity(
            Arc::clone(&router),
            preview_validity(Arc::clone(&store)),
        ));
        let hub = Self {
            metrics: crate::metrics::Metrics::default(),
            metrics_on: std::sync::atomic::AtomicBool::new(false),
            dispatches: crate::dispatch::DispatchRates::default(),
            dispatch_refs: crate::dispatch_ref::DispatchRefs::default(),
            personal_hints: Mutex::new(std::collections::HashMap::new()),
            settings_writes: crate::dispatch::WriteRates::new(
                crate::dispatch::MAX_SETTINGS_WRITES,
                crate::dispatch::WRITE_WINDOW,
            ),
            grant_writes: crate::dispatch::WriteRates::new(
                crate::dispatch::MAX_GRANT_WRITES,
                crate::dispatch::WRITE_WINDOW,
            ),
            boards: crate::board::Boards::new(),
            pairing: crate::pairing_net::Shared::new(),
            prices: std::sync::RwLock::new((crate::usage::Catalog::bundled(), 0)),
            forgets: Arc::new(crate::forgets::Forgets::new(Arc::clone(&store))),
            helpers: std::sync::Mutex::new(crate::helpers::HelperBroker::default()),
            store,
            event_writer: Arc::new(tokio::sync::Semaphore::new(1)),
            recording_later: std::sync::atomic::AtomicBool::new(false),
            previews,
            router,
            inner: Mutex::new(Inner {
                view,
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
                pickup_rate: crate::task_pickup::Rate::default(),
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
        Ok(hub)
    }

    /// Replaces the price table (overrides already applied) and says when it was refreshed (ms since the epoch; 0 for the
    /// table bundled with the release).
    pub fn set_prices(&self, catalog: crate::usage::Catalog, at_ms: u64) {
        if let Ok(mut p) = self.prices.write() {
            *p = (std::sync::Arc::new(catalog), at_ms);
        }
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
                let micro_usd =
                    reported.or_else(|| catalog.cost(&a.model, &usage, None).map(Cost::micro_usd));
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
        if node.is_empty()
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
        d.dispatch_ref.clone_from(&reference);
        Some(reference)
    }

    /// ADR-0130 Amendment B: the node answered the dispatch that carried `reference` (`done`: a `TaskDispatchResult`). The claim it made
    /// has its provenance verified, or forgotten when the dispatch did not happen.
    pub fn dispatch_answered(&self, reference: &[u8], done: bool) {
        let outcome = match self.dispatch_refs.answered(reference, done) {
            crate::dispatch_ref::Answered::Nothing => Ok(()),
            crate::dispatch_ref::Answered::Verify { project, task } => {
                crate::dispatch_ref::verify(self.store(), &project, &task)
            }
            crate::dispatch_ref::Answered::Drop { project, task } => {
                crate::dispatch_ref::forget(self.store(), &project, &task)
            }
        };
        if let Err(e) = outcome {
            crate::log_line!("dispatch provenance not settled: {e:?}");
        }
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

    pub fn router(&self) -> &std::sync::Arc<crate::router::Router> {
        &self.router
    }

    /// ADR-0088 Amendment A: the preview origins.
    pub fn previews(&self) -> &std::sync::Arc<crate::preview_net::PreviewNet> {
        &self.previews
    }

    pub fn store(&self) -> &SqliteStore {
        &self.store
    }

    /// ADR-0108: the forgets owed to each node.
    pub fn forgets(&self) -> &Arc<crate::forgets::Forgets> {
        &self.forgets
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
            }
        };
        // The router's own lock, taken after the hub's is let go.
        let (node_commands_queued, node_commands_unanswered) = self.router.node_load();
        // Read outside the hub's lock: it is a query on the store.
        let resyncs = self.store.resync_count().unwrap_or(0);
        Some(self.metrics.render(&crate::metrics::Gauges {
            resyncs,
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

    /// ADR-0108: the project of `node`'s agent `agent` (its own id), for the audit row of a forget passed on to it; empty when not known.
    pub(crate) fn agent_project(&self, node: &str, agent: &str) -> String {
        self.lock()
            .view
            .agents
            .get(&crate::projection::qualified(node, agent))
            .map(|a| a.project_id.clone())
            .unwrap_or_default()
    }

    /// The current view and the log position it reflects.
    pub fn view(&self) -> (View, u64) {
        let g = self.lock();
        (g.view.clone(), g.pos)
    }

    pub(crate) fn shadows_local_task(&self, event: &Event) -> bool {
        event.producer_id != RESERVED_HUB_ID
            && matches!(event.body, Some(Body::TaskChanged(_)))
            && self.lock().view.shadows_local_task(event)
    }

    /// Passes one payload from a node's session through the store, the view and the subscribers.
    pub fn ingest(
        &self,
        session: &mut NodeSession<impl Deref<Target = SqliteStore>>,
        payload: &[u8],
    ) -> Result<Ingest, SessionError> {
        let asked = std::time::Instant::now();
        let mut g = self.lock();
        let held = std::time::Instant::now();
        self.metrics.lock_wait.observe(held - asked);
        let outcome = self.ingest_locked(&mut g, session, payload);
        self.metrics.ingest.observe(held.elapsed());
        outcome
    }

    fn ingest_locked(
        &self,
        g: &mut MutexGuard<'_, Inner>,
        session: &mut NodeSession<impl Deref<Target = SqliteStore>>,
        payload: &[u8],
    ) -> Result<Ingest, SessionError> {
        let (outcome, stored) = session.event_stored(payload)?;
        if let Ingest::Applied { pos, .. } | Ingest::Resynced { pos, .. } = outcome {
            crate::metrics::saturating_add(&self.metrics.events_ingested, 1);
            // The session already decoded it successfully, so this cannot fail; stay defensive anyway.
            if let Ok(event) = Event::decode(stored.as_deref().unwrap_or(payload)) {
                let at_ms = event.at_ms;
                let (restarted, changed_agent) = match &event.body {
                    Some(Body::NodeOnline(_)) => (Some(event.producer_id.clone()), None),
                    Some(Body::AgentStarted(a)) => (
                        None,
                        Some(crate::projection::qualified(
                            &event.producer_id,
                            &a.agent_id,
                        )),
                    ),
                    Some(Body::AgentExited(a)) => (
                        None,
                        Some(crate::projection::qualified(
                            &event.producer_id,
                            &a.agent_id,
                        )),
                    ),
                    Some(Body::AgentInterrupted(a)) => (
                        None,
                        Some(crate::projection::qualified(
                            &event.producer_id,
                            &a.agent_id,
                        )),
                    ),
                    _ => (None, None),
                };
                // Read before the event is folded in: whether an agent is new, and what a decision was about.
                let audit = spawn_audit(&g.view, &event);
                // ADR-0088 Amendment A: a forward opened or ended; one that ended takes its port, tokens and connections with it.
                if let Some(Body::PreviewChanged(c)) = &event.body {
                    if let Some(f) = &c.forward {
                        self.previews.changed(&event.producer_id, f);
                    }
                }
                // ADR-0122: a machine that will not give a shared item to its agents says so; kept against that item's version.
                if let Some(Body::ShareItemRefused(r)) = &event.body {
                    if r.node_id == event.producer_id {
                        if let Err(e) = crate::shares::Shares::new(&self.store).refusal(
                            &event.producer_id,
                            r,
                            at_ms,
                        ) {
                            crate::log_line!(
                                "share: refusal from {} not kept: {e:?}",
                                event.producer_id
                            );
                        }
                    }
                }
                // ADR-0119 (review of step 3, finding 2): a helper with a parent on another machine joins that machine's chain only when
                // the hub sees it start new here under exactly the parent a carried start named.
                if let Some(Body::AgentStarted(st)) = &event.body {
                    if !st.parent_node_id.is_empty() {
                        let new = !g
                            .view
                            .agents
                            .contains_key(&format!("{}/{}", event.producer_id, st.agent_id));
                        let verified = self.helpers().agent_started(
                            &event.producer_id,
                            &st.agent_id,
                            &st.parent_node_id,
                            &st.parent_node_agent_id,
                            (new, &st.run_id, &st.project_id),
                            crate::server::now_ms(),
                        );
                        self.remember_task_notice_parent(verified);
                    }
                }
                Self::publish(g, Delivered { pos, event });
                if let Some((who, action, node, outcome, at_ms)) = audit {
                    let _ = crate::audit::Audit::new(self.store())
                        .record(at_ms, &who, &action, &node, &outcome);
                }
                if let Some(node) = restarted.as_deref() {
                    self.boards.note_restart(node);
                    for project in self.boards.loaded_projects() {
                        g.board_restarts
                            .entry(project.clone())
                            .or_default()
                            .insert(node.to_string());
                        self.reconcile_after_agent_event(g, &project, at_ms);
                    }
                } else if let Some(agent) = changed_agent {
                    // The boards where this agent waits for a handoff or holds a claim: a claim kept across a restart is given back
                    // once the agent's events say that run ended (ADR-0124 decision 3, Amendment A).
                    let projects: std::collections::BTreeSet<_> = g
                        .handoffs
                        .values()
                        .filter(|pending| {
                            pending.receiver() == agent && self.boards.has(&pending.board_project)
                        })
                        .map(|pending| pending.board_project.clone())
                        .chain(
                            g.view
                                .agents
                                .get(&agent)
                                .map(|a| a.project_id.clone())
                                .filter(|project| {
                                    self.boards.has(project) && {
                                        let prefix = format!("{project}/");
                                        g.view
                                            .tasks
                                            .range(prefix.clone()..)
                                            .take_while(|(k, _)| k.starts_with(&prefix))
                                            .any(|(_, t)| t.owner == agent && !t.done)
                                    }
                                }),
                        )
                        .collect();
                    for project in projects {
                        self.reconcile_after_agent_event(g, &project, at_ms);
                    }
                }
            }
        }
        Ok(outcome)
    }

    fn reconcile_after_agent_event(&self, g: &mut Inner, project: &str, now_ms: u64) {
        if let Err(error) =
            self.reconcile_board_runs(g, project, &format!("board.{project}"), now_ms)
        {
            crate::log_line!("board restart reconciliation: {project}: {error}");
        }
    }

    fn reconcile_board_runs(
        &self,
        g: &mut Inner,
        project: &str,
        key: &str,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        let runs = BoardRuns::for_project(g, project);
        // A claim kept until now that is kept no more may be given back here, which changes the board too.
        let may_change = g.board_restarts.contains_key(project)
            || !runs.lost.is_empty()
            || self.boards.has_events(project)
            || self.boards.retain_would_drop(project, &runs.retained);
        let before = may_change.then(|| self.boards.checkpoint(project));
        let events = self.board_run_changes(g, project, runs, now_ms);
        if !events.is_empty() {
            if let Err(error) = self.store_board(g, project, key, events, (&[], None), now_ms) {
                if let Some(before) = before {
                    self.boards.restore(project, before);
                }
                return Err(error);
            }
        }
        g.board_restarts.remove(project);
        Ok(())
    }

    fn board_run_changes(
        &self,
        g: &Inner,
        project: &str,
        runs: BoardRuns,
        now_ms: u64,
    ) -> Vec<Body> {
        self.boards.reconcile_runs(
            project,
            runs.retained,
            &runs.lost,
            g.board_restarts.get(project).into_iter().flatten(),
            now_ms,
        )
    }

    // Join results and legacy reverts have already happened on the node. Keep accepting them in
    // memory if the store refuses, and retry their events with the board on the next operation.
    fn record_accepted_board_changes(
        &self,
        g: &mut Inner,
        project: &str,
        key: &str,
        events: Vec<Body>,
        now_ms: u64,
    ) {
        if !events.is_empty()
            && self
                .store_board(g, project, key, events.clone(), (&[], None), now_ms)
                .is_err()
        {
            self.boards.defer_events(project, events);
        }
    }

    /// ADR-0053: the hub stops listing a closed agent. `agent` is the hub-wide key. Refused while it runs; its earlier events stay in
    /// the store, and its tokens and cost still count.
    ///
    /// ADR-0108: the forget is then owed to the agent's node (also for an agent forgotten before, so a forget the node refused while
    /// the agent still ran there can be made again), which removes the saved conversation and the Resume offer once it hears of it
    /// (`server.rs` sends it). Returns the node and the node's own id of the agent.
    pub fn forget_agent(
        &self,
        agent: &str,
        now_ms: u64,
    ) -> Result<(String, String), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let mut g = self.lock();
        let forgotten = match g.view.agents.get(agent) {
            None => return Err(Error::new(ErrorCode::AgentNotFound).with("agent_id", agent)),
            Some(a) if a.running => {
                return Err(Error::new(ErrorCode::AgentRunning).with("agent_id", agent))
            }
            Some(a) => a.forgotten,
        };
        if !forgotten {
            self.emit(
                &mut g,
                Body::AgentForgotten(agora_protocol::v1::AgentForgotten {
                    agent_id: agent.to_string(),
                }),
                now_ms,
            )
            .map_err(|_| Error::new(ErrorCode::Internal))?;
        }
        drop(g);
        let (node, local) = agent.split_once('/').unwrap_or((agent, ""));
        if !local.is_empty() {
            if let Err(e) = self.forgets.add(node, local) {
                // Operational log, not UI text: the hub has forgotten the agent; its node keeps the file until retention removes it.
                crate::log_line!("agent.forget: {agent}: not owed to its node: {e}");
            }
        }
        Ok((node.to_string(), local.to_string()))
    }

    /// ADR-0122: announces a shared item's change (written by the hub, no content) to every subscriber the scope lets see it.
    pub fn share_item_changed(
        &self,
        changed: agora_protocol::v1::ShareItemChanged,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        let mut g = self.lock();
        self.emit(&mut g, Body::ShareItemChanged(changed), now_ms)
            .map_err(|_| agora_protocol::Error::new(agora_protocol::ErrorCode::Internal))
    }

    /// ADR-0073: the hub stops listing an offline machine and what it ran. With `refuse_return`, every certificate enrolled under it
    /// is revoked first, so its next connection is refused until it enrolls again. History stays, and usage still counts.
    pub fn forget_node(
        &self,
        node: &str,
        refuse_return: bool,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let mut g = self.lock();
        // #996: a machine that left while the store refused the record is offline; it is written first so the check sees it.
        self.write_unrecorded(&mut g)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "node.forget"))?;
        match g.view.nodes.get(node) {
            None => return Err(Error::new(ErrorCode::NodeUnknown).with("node_id", node)),
            Some(n) if n.online => {
                return Err(Error::new(ErrorCode::NodeOnline).with("node_id", node))
            }
            Some(n) if n.forgotten && !refuse_return => return Ok(()),
            Some(_) => {}
        }
        if refuse_return {
            crate::enroll::Enrollment::new(self.store())
                .revoke(node, now_ms)
                .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "node.forget"))?;
        }
        self.emit(
            &mut g,
            Body::NodeForgotten(agora_protocol::v1::NodeForgotten {
                node_id: node.to_string(),
                refused_return: refuse_return,
            }),
            now_ms,
        )
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "node.forget"))?;
        // #1150: nor are its board notices.
        if let Err(e) = self
            .store
            .remove_setting(&format!("{OWED_NOTICES_KEY}{node}"))
        {
            // Operational log, not UI text.
            crate::log_line!("node.forget: {node}: its board notices stay: {e}");
        }
        drop(g);
        self.previews.end_node(node);
        // ADR-0108: nothing is owed to a machine the owner forgot (its files go by retention, as before).
        if let Err(e) = self.forgets.drop_node(node) {
            // Operational log, not UI text.
            crate::log_line!("node.forget: {node}: its pending forgets stay: {e}");
        }
        Ok(())
    }

    /// A node's connection ended without it saying goodbye: record that it is offline.
    pub fn node_disconnected(&self, node: &str, now_ms: u64) -> Result<(), StoreError> {
        let mut g = self.lock();
        self.emit(
            &mut g,
            Body::NodeOffline(NodeOffline {
                node_id: node.to_string(),
            }),
            now_ms,
        )
    }

    /// ADR-0070: a node's connection is open after the handshake. Records `NodeLink { up }` and registers it with the router
    /// (commands reach it from now on) under one lock, so the log's order of presence facts is the order the connections really
    /// took turns in. Returns the registration, the node's commands and this connection's generation. Nothing the node runs is
    /// touched: a reconnect is not a process start.
    ///
    /// #957: when the fact cannot be stored, the connection is not registered and the error is returned, so the caller ends it and
    /// the node dials again (within seconds) and is recorded then. Before, the router took the node and the failure was dropped: the
    /// machine stayed connected and healthy but offline in every view, and nothing ever corrected it.
    pub fn node_link_opened(
        &self,
        node: &str,
        capabilities: Vec<String>,
        now_ms: u64,
    ) -> Result<
        (
            crate::router::Registration,
            tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
            u64,
        ),
        StoreError,
    > {
        let mut g = self.lock();
        let generation = g
            .view
            .nodes
            .get(node)
            .map_or(0, |n| n.link_generation)
            .saturating_add(1);
        // ADR-0112 Amendment A: a machine is in the hub-wide view only while its latest link agreed on it. A link whose opening the
        // store refuses is not registered, and the agreement of the link before it does not stay: the machine is left out until a
        // link is recorded (review of #1205).
        let agreed = capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::FLEET_STATUS_V1);
        let opened = self.emit(
            &mut g,
            Body::NodeLink(NodeLink {
                node_id: node.to_string(),
                up: true,
                reason: NodeLinkReason::Opened as i32,
                generation,
                last_heard_ms: now_ms,
            }),
            now_ms,
        );
        if agreed && opened.is_ok() {
            g.fleet_agreed.insert(node.to_string());
        } else {
            g.fleet_agreed.remove(node);
        }
        opened?;
        // ADR-0132: what this link negotiated, of the capabilities the hub publishes. A failure to store it leaves the windows not knowing
        // (they keep their behaviour from before), never a past link's word.
        let _published = self.emit(
            &mut g,
            Body::NodeCapabilitiesChanged(agora_protocol::v1::NodeCapabilitiesChanged {
                node_id: node.to_string(),
                generation,
                capabilities: Some(agora_protocol::v1::NodeCapabilities {
                    names: crate::projection::published_capabilities(&capabilities),
                }),
            }),
            now_ms,
        );
        let (registration, commands) = self.router.register_with_capabilities(node, capabilities);
        Ok((registration, commands, generation))
    }

    /// ADR-0070: a node's connection ended (`silent`: the hub closed it after its deadline). Unregisters it and records
    /// `NodeLink { up: false }` under one lock. When a newer connection of the node had already replaced this one, the fact says
    /// `replaced` and the node stays online; otherwise the hub also records `NodeOffline`, which clients from before ADR-0070
    /// understand. `last_heard_ms` is when the hub last received anything on this connection. Returns whether this was the node's
    /// current connection (the node is offline once the facts are stored).
    ///
    /// #996: facts the store refuses are not dropped. They are kept in order and written before any later hub fact (a node that
    /// dials again is recorded down, then up) and by [`Hub::record_unrecorded`], which the server retries until the store works
    /// ([`Hub::has_unrecorded`]). Before, the failure was dropped: the router had let the node go, but every view kept the machine
    /// online until it came back or the hub restarted.
    pub fn node_link_closed(
        &self,
        registration: crate::router::Registration,
        generation: u64,
        silent: bool,
        last_heard_ms: u64,
        now_ms: u64,
    ) -> bool {
        let mut g = self.lock();
        let node = registration.node().to_string();
        let current = registration.end();
        let reason = match (current, silent) {
            (false, _) => NodeLinkReason::Replaced,
            (true, true) => NodeLinkReason::Silent,
            (true, false) => NodeLinkReason::Closed,
        };
        if current {
            g.unrecorded.push_back((
                Body::NodeOffline(NodeOffline {
                    node_id: node.clone(),
                }),
                now_ms,
            ));
        }
        g.unrecorded.push_back((
            Body::NodeLink(NodeLink {
                node_id: node,
                up: false,
                reason: reason as i32,
                generation,
                last_heard_ms,
            }),
            now_ms,
        ));
        // What the store refuses stays in `unrecorded` (see above); the caller checks `has_unrecorded`.
        let _kept = self.write_unrecorded(&mut g);
        current
    }

    /// #996: writes the presence facts the store refused before, oldest first. `Ok` when none is left.
    pub fn record_unrecorded(&self) -> Result<(), StoreError> {
        let mut g = self.lock();
        self.write_unrecorded(&mut g)
    }

    /// #996: whether presence facts the store refused are still waiting to be written.
    pub fn has_unrecorded(&self) -> bool {
        !self.lock().unrecorded.is_empty()
    }

    /// Writes the facts in `unrecorded` in order, stopping at the first the store refuses (it and the ones after it stay).
    ///
    /// A fact the store does not apply (its number is already taken, or is not the next: the hub's count of its own facts no longer
    /// matches the store's) is an error too, never dropped: it stays, the count is read again from the store, and the next
    /// attempt numbers it from there.
    fn write_unrecorded(&self, g: &mut Inner) -> Result<(), StoreError> {
        while let Some((body, at_ms)) = g.unrecorded.front().cloned() {
            if !self.write(g, body, at_ms)? {
                let seq = g.hub_seq + 1;
                g.hub_seq = self.store.acked(RESERVED_HUB_ID)?;
                return Err(StoreError(format!(
                    "the hub's fact {seq} was not applied; the store holds {}",
                    g.hub_seq
                )));
            }
            g.unrecorded.pop_front();
        }
        Ok(())
    }

    /// Records an event the hub itself produced (as the reserved hub producer). Facts the store refused before are written first
    /// (#996), so the log keeps the order things happened in: a node's late `NodeOffline` can never land after its next `up`.
    fn emit(&self, g: &mut Inner, body: Body, now_ms: u64) -> Result<(), StoreError> {
        self.write_unrecorded(g)?;
        self.write(g, body, now_ms).map(|_| ())
    }

    /// Appends one hub fact and publishes it. Returns whether the store applied it (not a duplicate or a gap).
    fn write(&self, g: &mut Inner, body: Body, now_ms: u64) -> Result<bool, StoreError> {
        let seq = g.hub_seq + 1;
        let event = Event {
            producer_id: RESERVED_HUB_ID.to_string(),
            seq,
            at_ms: now_ms,
            body: Some(body),
        };
        if let Append::Applied { pos } =
            self.store
                .append(RESERVED_HUB_ID, seq, now_ms, &event.encode_to_vec())?
        {
            g.hub_seq = seq;
            Self::publish(g, Delivered { pos, event });
            return Ok(true);
        }
        Ok(false)
    }

    /// ADR-0039 amendment B: the `(node, project)` pairs that must hand over their local work now (see `Boards::membership`).
    ///
    /// #1036: a node the log took offline since the last look is no longer a remembered member, even if it is online again now
    /// (its end and its next `up` written in one step), so it is asked as after any other return.
    pub fn board_membership(&self, now_ms: u64) -> Vec<(String, String)> {
        let mut g = self.lock();
        let left = std::mem::take(&mut g.left);
        self.boards.forget_members(&left);
        self.boards.membership(&g.view, now_ms)
    }

    /// #1150: whether `producer`'s approval `approval_id` was already decided (see [`View::approval_decided`]).
    pub fn approval_decided(&self, producer: &str, approval_id: &str) -> bool {
        self.lock().view.approval_decided(producer, approval_id)
    }

    /// #1150: the board notices kept for `node` while it was not connected (see [`OWED_NOTICES_KEY`]), for the connection that
    /// just opened to send; each is given once. If the store refuses to remove them they are still given (a notice given twice is
    /// better than one never given), and may be given again at the next connection.
    pub fn take_owed_notices(&self, node: &str) -> Vec<crate::board::Notice> {
        let _g = self.lock();
        let owed = self.owed_notices(node);
        if !owed.is_empty() {
            if let Err(e) = self
                .store
                .remove_setting(&format!("{OWED_NOTICES_KEY}{node}"))
            {
                // Operational log, not UI text.
                crate::log_line!("board notices: {node}: given but still stored: {e}");
            }
        }
        owed
    }

    /// The board notices stored for `node` (see [`OWED_NOTICES_KEY`]). Callers hold the hub lock, so no merge adds to them meanwhile.
    fn owed_notices(&self, node: &str) -> Vec<crate::board::Notice> {
        match self.store.setting(&format!("{OWED_NOTICES_KEY}{node}")) {
            Ok(Some(bytes)) => owed_from(node, &bytes),
            _ => Vec::new(),
        }
    }

    /// A node will not answer its `BoardJoin`: board calls stop waiting for it.
    pub fn board_join_settled(&self, node: &str, project: &str) {
        self.boards.join_settled(node, project);
    }

    /// Puts what `node` handed over for `project` on the board, publishes the board's events and returns the notices for agents.
    pub fn board_joined(
        &self,
        node: &str,
        project: &str,
        work: &agora_protocol::v1::BoardJoinResult,
        now_ms: u64,
    ) -> Vec<crate::board::Notice> {
        let mut g = self.lock();
        let (key, mut notices) = self.restore_board(&mut g, project, now_ms);
        let mut changes =
            self.board_run_changes(&g, project, BoardRuns::for_project(&g, project), now_ms);
        g.board_restarts.remove(project);
        let (events, joined) = self.boards.joined(&g.view, node, project, work, now_ms);
        changes.extend(events);
        self.record_accepted_board_changes(&mut g, project, &key, changes, now_ms);
        notices.extend(joined);
        notices
    }

    /// A handoff could not be delivered after the board accepted it: give the task back to the giver.
    pub fn board_revert(&self, h: &crate::board::Handoff, now_ms: u64) {
        let mut g = self.lock();
        let project = &h.project_id;
        let key = format!("board.{project}");
        let mut changes =
            self.board_run_changes(&g, project, BoardRuns::for_project(&g, project), now_ms);
        g.board_restarts.remove(project);
        changes.extend(self.boards.revert_handoff(h));
        self.record_accepted_board_changes(&mut g, project, &key, changes, now_ms);
    }

    /// A board tool call from `node` (ADR-0039). The caller's identity is the connection's, never the call's. Events the
    /// board produced are published here; a handoff to pass on to another node is returned for the caller to forward.
    pub fn board_call(
        &self,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
        now_ms: u64,
    ) -> crate::board::Answer {
        let refused = || crate::board::Answer {
            verdict: crate::board::Verdict::Invalid(
                agora_protocol::Error::new(agora_protocol::ErrorCode::Internal)
                    .with("incident_id", "board.store"),
            ),
            events: Vec::new(),
            handoff: None,
            fanout: None,
            notices: Vec::new(),
        };
        let mut g = self.lock();
        // #996: a machine that left while the store refused the record is offline before the board decides anything (a handoff
        // to it is refused), and the board's events come after that record in the log.
        if self.write_unrecorded(&mut g).is_err() {
            return refused();
        }
        // ADR-0112: the hub-wide view for agents is read only and belongs to no project's board.
        if call.tool == "fleet_status" {
            return self.fleet_call(&g.view, &g.fleet_agreed, node, call);
        }
        // ADR-0115: an older node names a repository on a case-insensitive host in its own case; the board is the folded project's.
        let project = agora_core::fold_project_id(&call.project_id);
        let project = project.as_ref();
        let subtask = call.tool == agora_mesh::mcp::SUBTASK_TOOL;
        if subtask
            && (!g.view.review_projects.contains(project)
                || !self
                    .router
                    .has_capability(node, agora_protocol::handshake::BOARD_SUBTASKS_V1))
        {
            return crate::board::subtasks_unavailable(project);
        }
        let (key, notices) = self.restore_board(&mut g, project, now_ms);
        if self
            .reconcile_board_runs(&mut g, project, &key, now_ms)
            .is_err()
        {
            let mut answer = refused();
            answer.notices = notices;
            return answer;
        }
        // ADR-0131: an idle agent's automatic pickup, answered by the hub alone (never by a node's own board).
        if call.tool == crate::task_pickup::TOOL {
            let mut a = self.take_next(&mut g, node, call, project, &key, now_ms);
            a.notices.extend(notices);
            return a;
        }
        // A change is answered as done only once it is stored, and the board with its audit events is stored in one transaction:
        // all of it or none (#517 review: a partly written change published one grant of a refused lease batch, and a failed undo
        // brought a refused claim back after a restart). Until then the board as it was is kept aside, to be put back.
        let before =
            crate::board::changes_board(&call.tool).then(|| self.boards.checkpoint(project));
        let mut a = self.boards.call(
            &g.view,
            node,
            &call.from_agent,
            project,
            &call.tool,
            &call.arguments_json,
            now_ms,
        );
        a.notices.extend(notices);
        if subtask
            && !matches!(
                a.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            )
        {
            if let Some(board) = before {
                self.boards.restore(project, board);
            }
            a.events.clear();
            return a;
        }
        if a.events.is_empty() {
            if !matches!(
                a.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ) {
                if let Some(board) = before {
                    self.boards.restore(project, board);
                }
            }
            return a;
        }
        let mut events = std::mem::take(&mut a.events);
        if self
            .bind_parent_for_report(&g, node, call, &events)
            .is_err()
        {
            if let Some(board) = before {
                self.boards.restore(project, board);
            }
            let mut answer = refused();
            answer.notices = a.notices;
            return answer;
        }
        let pending = match self.prepare_handoff(&g, a.handoff.as_ref(), &events, now_ms) {
            Ok(pending) => pending,
            Err(error) => {
                if let Some(board) = before {
                    self.boards.restore(project, board);
                }
                let mut r = refused();
                r.verdict = crate::board::Verdict::Invalid(error);
                r.notices = a.notices;
                return r;
            }
        };
        let mut settings: Vec<(String, Vec<u8>)> = pending
            .as_ref()
            .map(|p| {
                events.push(p.status(DeliveryState::Pending, now_ms, ""));
                (p.key(), p.encode_to_vec())
            })
            .into_iter()
            .collect();
        // ADR-0130 Amendment B: a dispatch's claim records who gave the task, in the claim's own transaction; a task that changes hands
        // (another owner, or none: back to Backlog, a handoff) loses what an earlier claim recorded.
        let (provenance, forgotten) =
            self.dispatch_provenance(&g, node, call, project, &a, &events);
        settings.extend(provenance);
        // Only once stored does anyone hear of it: the view, the windows and the nodes.
        match self.store_board(
            &mut g,
            project,
            &key,
            events,
            (settings.as_slice(), None),
            now_ms,
        ) {
            Ok(()) => {
                for task in forgotten {
                    if let Err(e) = crate::dispatch_ref::forget(self.store(), project, &task) {
                        crate::log_line!("dispatch provenance not forgotten: {e:?}");
                    }
                }
                if let Some(pending) = pending {
                    g.handoffs
                        .insert(pending.delivery.delivery_id.clone(), pending);
                    // The durable queue owns delivery from now on, including if the giver disconnects.
                    a.handoff = None;
                }
                a
            }
            Err(_) => {
                if let Some(board) = before {
                    self.boards.restore(project, board);
                }
                let mut r = refused();
                r.notices = a.notices;
                r
            }
        }
    }

    /// ADR-0130 Amendment B: the person to tell that `task` of `project` was accepted: the owner turned the dispatcher's notices on,
    /// and the task's provenance is verified and names the task's owner now and that agent's current run.
    fn dispatcher_of(&self, g: &Inner, project: &str, task: &str) -> Option<String> {
        let on = crate::project_notice::settings(self.store(), project)
            .ok()?
            .dispatcher;
        let p = crate::dispatch_ref::get(self.store(), project, task)
            .ok()
            .flatten()?;
        let owner = g
            .view
            .tasks
            .get(&format!("{project}/{task}"))?
            .owner
            .clone();
        let run_now = g.view.agents.get(&p.agent).and_then(|a| a.run_id);
        (on && p.verified && owner == p.agent && run_now == Some(p.run)).then_some(p.user)
    }

    /// ADR-0130 Amendment B: what this board call does to dispatch provenance: the row to keep when it is a successful `task_claim`
    /// carrying a reference that fits (issued for this person's dispatch of this task to this agent of this node, and the run is the
    /// agent's current one in the hub's view: the node's word alone never names it), and the tasks of `events` whose owner is now
    /// another agent or none, whose earlier provenance goes. A reference that does not fit records nothing; the claim stands.
    fn dispatch_provenance(
        &self,
        g: &Inner,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
        project: &str,
        answer: &crate::board::Answer,
        events: &[Body],
    ) -> (Option<(String, Vec<u8>)>, Vec<String>) {
        let caller = crate::projection::qualified(node, &call.from_agent);
        let claimed = (call.tool == "task_claim"
            && matches!(
                answer.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ))
        .then(|| serde_json::from_str::<serde_json::Value>(&call.arguments_json).ok())
        .flatten()
        .and_then(|v| v["task_id"].as_str().map(str::to_string));
        let mut row = None;
        if let (Some(task), false) = (&claimed, call.dispatch_ref.is_empty()) {
            let run = <[u8; 16]>::try_from(call.from_run_id.as_slice())
                .ok()
                .filter(|run| {
                    g.view.agents.get(&caller).is_some_and(|a| {
                        a.running && !a.forgotten && a.node_id == node && a.run_id == Some(*run)
                    })
                });
            let user = run.and_then(|_| {
                self.dispatch_refs.consume(
                    &call.dispatch_ref,
                    node,
                    project,
                    task,
                    &call.from_agent,
                    std::time::Instant::now(),
                )
            });
            if let (Some(run), Some(user)) = (run, user) {
                row = Some(crate::dispatch_ref::row(
                    project,
                    task,
                    &crate::dispatch_ref::Provenance {
                        user,
                        agent: caller.clone(),
                        run,
                        verified: false,
                    },
                ));
            }
        }
        let forgotten = events
            .iter()
            .filter_map(|b| match b {
                Body::TaskChanged(e) if e.project_id == project => Some(e),
                _ => None,
            })
            .filter(|e| row.is_none() || claimed.as_deref() != Some(e.task_id.as_str()))
            .filter(|e| {
                crate::dispatch_ref::get(self.store(), project, &e.task_id)
                    .ok()
                    .flatten()
                    .is_some_and(|p| p.agent != e.claimed_by_agent_id)
            })
            .map(|e| e.task_id.clone())
            .collect();
        (row, forgotten)
    }

    /// ADR-0131 Amendment A: `task_take_next` for the run `call.from_run_id` of agent `call.from_agent` of `node`, under the hub's
    /// lock (the board, the view's marks and the outcome rows cannot move meanwhile). In order: the link's capability, the limits, the
    /// run (running on this node, in this project), the owner's settings and allow-lists, the board's join; then the run's sequence
    /// (0 recovers, an older one is stale, the same one is answered again); then a claim the run already holds; then the first marked
    /// open task in the board's creation order (ties by id) the board lets it claim. A claim, its `TaskPickedUp` and the outcome row
    /// are stored in one transaction.
    fn take_next(
        &self,
        g: &mut Inner,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
        project: &str,
        key: &str,
        now_ms: u64,
    ) -> crate::board::Answer {
        use crate::board::{answer, tool_error, Verdict};
        use crate::task_pickup as tp;
        use agora_protocol::ErrorCode;
        use serde_json::json;
        let fail = |code: ErrorCode, k: &str, v: &str| {
            answer(Verdict::Done {
                result: tool_error(code, k, v),
                is_error: true,
            })
        };
        let off = |reason: &str| fail(ErrorCode::TaskPickupOff, "reason", reason);
        let internal = || fail(ErrorCode::Internal, "incident_id", "task_pickup.take");
        let ok = |v: &serde_json::Value| {
            answer(Verdict::Done {
                result: json!({"content": [{"type": "text", "text": v.to_string()}], "isError": false}),
                is_error: false,
            })
        };
        let cap = agora_protocol::handshake::BOARD_TAKE_NEXT_V1;
        if !self.router.has_capability(node, cap) {
            return fail(ErrorCode::ProtocolCapabilityMissing, "capability", cap);
        }
        if let Err(limit) = g.pickup_rate.admit_node(now_ms, node) {
            return fail(ErrorCode::RateLimited, "limit", &limit.to_string());
        }
        let Ok(run) = <[u8; 16]>::try_from(call.from_run_id.as_slice()) else {
            return off("unknown_run");
        };
        let caller = crate::projection::qualified(node, &call.from_agent);
        let Some(agent) = g.view.agents.get(&caller).filter(|a| {
            a.running
                && !a.forgotten
                && !a.awaiting_restart_start
                && a.node_id == node
                && a.run_id == Some(run)
                && agora_core::fold_project_id(&a.project_id) == project
        }) else {
            return off("unknown_run");
        };
        let (kind, skips) = (agent.kind.clone(), agent.skips_permissions);
        // A recovery (sequence 0) claims nothing and is followed at once by the node's real request, so only the node's limit counts it.
        if call.request_seq != 0 {
            if let Err(limit) = g
                .pickup_rate
                .admit_run(now_ms, project, node, &tp_hex(&run))
            {
                return fail(ErrorCode::RateLimited, "limit", &limit.to_string());
            }
        }
        let Ok(settings) = tp::settings(self.store(), project) else {
            return internal();
        };
        if !settings.enabled {
            return off("owner_off");
        }
        if !g.view.review_projects.contains(project) {
            return off("review_off");
        }
        if crate::board::nodes_with(&g.view, project).len() < 2 {
            return off("not_shared");
        }
        if !settings.node_ids.iter().any(|n| n == node) {
            return off("node");
        }
        if !settings.agent_kinds.contains(&kind) {
            return off("kind");
        }
        // The node says this before it asks; the hub, which recorded the run's start, says it too.
        if skips {
            return off("skips_permissions");
        }
        if self.boards.joining(project, now_ms) {
            return fail(ErrorCode::BoardUnavailable, "project_id", project);
        }
        // Rows of runs that ended go first, so the rows are bounded by the running runs.
        let view = &g.view;
        if tp::prune(self.store(), project, |n, a, r| {
            view.agents
                .get(&crate::projection::qualified(n, a))
                .is_some_and(|x| x.running && x.node_id == n && x.run_id == Some(*r))
        })
        .is_err()
        {
            return internal();
        }
        let row_key = tp::outcome_key(project, node, &run);
        let Ok(stored) = tp::outcome(self.store(), &row_key) else {
            return internal();
        };
        let seq = call.request_seq;
        match &stored {
            _ if seq == 0 => {
                return ok(&stored.map_or_else(
                    || json!({"outcome": "empty", "request_seq": 0}),
                    |o| o.result,
                ));
            }
            Some(o) if seq < o.seq => {
                return fail(
                    ErrorCode::TaskPickupStale,
                    "committed_seq",
                    &o.seq.to_string(),
                );
            }
            Some(o) if seq == o.seq => return ok(&o.result),
            _ => {}
        }
        let row = |result: serde_json::Value| tp::Outcome {
            project: project.to_string(),
            node: node.to_string(),
            agent: call.from_agent.clone(),
            run,
            seq,
            result,
        };
        // Every board call's own events (a released orphan's claim, say) are kept and stored with the answer, as for any board call.
        let mut kept: Vec<Body> = Vec::new();
        let mut board = |tool: &str, args: serde_json::Value| {
            let a = self.boards.call(
                &g.view,
                node,
                &call.from_agent,
                project,
                tool,
                &args.to_string(),
                now_ms,
            );
            kept.extend(a.events);
            match a.verdict {
                Verdict::Done {
                    result,
                    is_error: false,
                } => Some(agora_mesh::mcp::tool_result_value(&result)),
                _ => None,
            }
        };
        let before = self.boards.checkpoint(project);
        // A claim the run already holds is answered as it is; nothing new is claimed. A task in Review holds no slot.
        let Some(Some(claimed)) = board("task_list", json!({"status": "claimed"})) else {
            self.boards.restore(project, before);
            return internal();
        };
        let mut result = None;
        let mut picked = None;
        if let Some(task) = claimed.as_array().and_then(|ts| {
            ts.iter()
                .find(|t| t["owner"].as_str() == Some(caller.as_str()))
        }) {
            result = Some(json!({"outcome": "existing", "request_seq": seq, "task": task}));
        } else {
            let mut candidates: Vec<(u64, String)> = g
                .view
                .tasks
                .iter()
                .filter(|(_, t)| {
                    t.project_id == project && t.pickup_eligible && !t.done && t.owner.is_empty()
                })
                .filter_map(|(k, t)| {
                    k.strip_prefix(&format!("{project}/"))
                        .map(|id| (t.board_position, id.to_string()))
                })
                .collect();
            candidates.sort();
            for (_, task_id) in candidates {
                if board("task_claim", json!({"task_id": task_id})).is_none() {
                    continue;
                }
                let task = board("task_list", json!({"task_id": task_id}))
                    .flatten()
                    .and_then(|v| v.as_array().and_then(|ts| ts.first().cloned()))
                    .unwrap_or_else(|| json!({"task_id": task_id}));
                result = Some(json!({"outcome": "claimed", "request_seq": seq, "task": task}));
                picked = Some(task_id);
                break;
            }
        }
        let result = result.unwrap_or_else(|| json!({"outcome": "empty", "request_seq": seq}));
        let mut bodies = kept;
        if let Some(task_id) = picked {
            bodies.push(Body::TaskPickedUp(agora_protocol::v1::TaskPickedUp {
                project_id: project.to_string(),
                task_id,
                node_id: node.to_string(),
                agent_id: caller.clone(),
                run_id: run.to_vec(),
                at_ms: now_ms,
                rule: tp::RULE.into(),
            }));
        }
        let settings = [(row_key, row(result.clone()).encode())];
        let stored = if bodies.is_empty() {
            self.store().set_setting(&settings[0].0, &settings[0].1)
        } else {
            self.store_board(g, project, key, bodies, (&settings, None), now_ms)
        };
        match stored {
            Ok(()) => ok(&result),
            Err(_) => {
                self.boards.restore(project, before);
                internal()
            }
        }
    }

    pub(crate) fn helper_notice_parent(
        &self,
        node: &str,
        agent: &str,
        run: &[u8],
    ) -> Option<agora_mesh::broker::ReviewParent> {
        let g = self.lock();
        let parent = g
            .view
            .agents
            .get(&crate::projection::qualified(node, agent))?;
        let run_id = parent.run_id?;
        if !parent.running || parent.forgotten || run_id.as_slice() != run {
            return None;
        }
        Some(agora_mesh::broker::ReviewParent {
            node_id: node.into(),
            agent_id: agent.into(),
            run_id,
            project_id: parent.project_id.clone(),
        })
    }

    pub(crate) fn remember_task_notice_parent(
        &self,
        verified: Option<crate::helpers::VerifiedParent>,
    ) {
        if let Some(parent) = verified {
            if let Err(error) = crate::task_notice::remember(self.store(), &parent) {
                crate::log_line!("task notice parent binding: {error}");
            }
        }
    }

    fn bind_parent_for_report(
        &self,
        g: &Inner,
        node: &str,
        call: &v1::BoardCall,
        events: &[Body],
    ) -> Result<(), StoreError> {
        if call.tool != "task_complete" {
            return Ok(());
        }
        let Some(change) = events.iter().find_map(|body| match body {
            Body::TaskReviewChanged(change) => Some(change),
            _ => None,
        }) else {
            return Ok(());
        };
        let Some(revision) = change
            .review
            .as_ref()
            .filter(|report| {
                report.state() == v1::TaskReviewState::Pending
                    && report.reporting_agent_id
                        == crate::projection::qualified(node, &call.from_agent)
            })
            .map(|report| report.report_revision)
        else {
            return Ok(());
        };
        let agent_key = crate::projection::qualified(node, &call.from_agent);
        let Some(run) = g
            .view
            .agents
            .get(&agent_key)
            .filter(|agent| agent.running && agent.project_id == change.project_id)
            .and_then(|agent| agent.run_id)
        else {
            return Ok(());
        };
        if let Some(parent) =
            crate::task_notice::verified_parent(self.store(), node, &call.from_agent, run)?
                .filter(|parent| parent.project_id == change.project_id && parent.node_id != node)
        {
            self.boards
                .bind_review_parent(&change.project_id, &change.task_id, revision, parent);
        }
        Ok(())
    }

    pub(crate) fn task_notice_pending(&self, id: &[u8]) -> bool {
        self.lock().task_notices.contains_key(id)
    }

    pub(crate) fn task_notice_batch(
        &self,
        now: u64,
        receipts: &std::collections::BTreeSet<Vec<u8>>,
        retry: &std::collections::BTreeMap<Vec<u8>, (u64, u64)>,
    ) -> Result<Vec<crate::task_notice::Pending>, StoreError> {
        let mut g = self.lock();
        let expired: Vec<_> = g
            .task_notices
            .values()
            .filter(|p| {
                p.notice.valid_until_ms <= now
                    || receipts.contains(&p.notice.delivery_id)
                    || p.receiver(&g.view) == Some(false)
            })
            .map(|p| (p.notice.delivery_id.clone(), p.key()))
            .collect();
        for (id, key) in expired {
            self.store.remove_setting(&key)?;
            g.task_notices.remove(&id);
        }
        let mut nodes = std::collections::BTreeSet::new();
        Ok(g.task_notices
            .values()
            .filter(|p| {
                p.ready(&g.view)
                    && retry
                        .get(&p.notice.delivery_id)
                        .is_none_or(|(at, _)| now >= *at)
                    && self.router.has_capability(
                        &p.node,
                        agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1,
                    )
                    && nodes.insert(p.node.clone())
            })
            .take(16)
            .cloned()
            .collect())
    }

    fn prepare_handoff(
        &self,
        g: &Inner,
        handoff: Option<&crate::board::Handoff>,
        events: &[Body],
        now_ms: u64,
    ) -> Result<Option<crate::handoff::Pending>, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let Some(h) = handoff.filter(|h| h.task_id.is_some() && h.to_node != h.from_node) else {
            return Ok(None);
        };
        if !self.router.is_connected(&h.to_node) {
            return Err(Error::new(ErrorCode::NodeOffline).with("node_id", h.to_node.as_str()));
        }
        if !self
            .router
            .has_capability(&h.to_node, agora_protocol::handshake::TASK_HANDOFF_V1)
        {
            return Ok(None);
        }

        let receiver = format!("{}/{}", h.to_node, h.to_agent);
        let run = g
            .view
            .agents
            .get(&receiver)
            .filter(|agent| agent.running && agent.project_id == h.project_id)
            .and_then(|agent| agent.run_id)
            .ok_or_else(|| {
                Error::new(ErrorCode::MeshRecipientUnknown).with("to", receiver.as_str())
            })?;
        let internal = || Error::new(ErrorCode::Internal).with("incident_id", "board.handoff");
        let (revision, task) = events
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, body)| {
                if let Body::TaskChanged(task) = body {
                    if task.project_id == h.project_id && task.claimed_by_agent_id == receiver {
                        return Some((g.hub_seq + index as u64 + 1, task.task_id.clone()));
                    }
                }
                None
            })
            .ok_or_else(internal)?;
        let mut delivery_id = vec![0; 16];
        getrandom::getrandom(&mut delivery_id).map_err(|_| internal())?;
        if g.handoffs.contains_key(&delivery_id) {
            return Err(internal());
        }
        let giver = g
            .view
            .agents
            .get(&format!("{}/{}", h.from_node, h.from_agent));
        let giver_run = giver
            .and_then(|agent| agent.run_id)
            .map_or_else(Vec::new, |run| run.to_vec());
        let giver_started_seq = giver.map_or(0, |agent| agent.started_seq);
        let pending = crate::handoff::Pending {
            delivery: agora_protocol::v1::DeliverTaskHandoff {
                delivery_id,
                receiver_run_id: run.to_vec(),
                agent_id: h.to_agent.clone(),
                project_id: g.view.spelled_for(&h.to_node, &h.project_id).to_string(),
                task_id: task,
                summary: h.body.clone(),
                refs: h.refs.clone(),
                valid_until_ms: now_ms.saturating_add(crate::handoff::WINDOW_MS),
                sender_node: h.from_node.clone(),
                sender_agent_id: h.from_agent.clone(),
            },
            receiver_node: h.to_node.clone(),
            board_project: h.project_id.clone(),
            task_revision: revision,
            giver_run,
            giver_started_seq,
            attempted: false,
            acknowledged_while_reattaching: false,
        };
        crate::handoff::reserve(&g.handoffs, &pending)?;
        Ok(Some(pending))
    }

    pub(crate) fn pending_handoffs(
        &self,
        now_ms: u64,
        mut ready: impl FnMut(&crate::handoff::Pending) -> bool,
        limit: usize,
    ) -> Vec<crate::handoff::Pending> {
        let g = self.lock();
        g.handoffs
            .values()
            .filter(|p| Self::handoff_can_send(&g.view, p, now_ms) && ready(p))
            .take(limit)
            .cloned()
            .collect()
    }

    pub(crate) fn handoff_is_pending(&self, id: &[u8], now_ms: u64) -> bool {
        let g = self.lock();
        g.handoffs
            .get(id)
            .is_some_and(|p| Self::handoff_can_send(&g.view, p, now_ms))
    }

    fn handoff_can_send(view: &View, pending: &crate::handoff::Pending, now_ms: u64) -> bool {
        pending.delivery.valid_until_ms > now_ms
            && !pending.acknowledged_while_reattaching
            && !pending.awaiting_restart_start(view)
            && view
                .handoff_deliveries
                .get(&pending.id())
                .is_some_and(|(_, status)| status.state() == DeliveryState::Pending)
    }

    /// ADR-0131: drops the outcome rows of runs that are not running any more, in every project (called from the hub's periodic work).
    pub(crate) fn prune_pickup_outcomes(&self) -> Result<(), StoreError> {
        let g = self.lock();
        crate::task_pickup::prune_all(self.store(), |project, node, agent, run| {
            g.view
                .agents
                .get(&crate::projection::qualified(node, agent))
                .is_some_and(|a| {
                    a.running
                        && a.node_id == node
                        && a.run_id == Some(*run)
                        && agora_core::fold_project_id(&a.project_id) == project
                })
        })
    }

    pub(crate) fn expire_handoffs(
        &self,
        now_ms: u64,
        settling: impl Fn(&[u8]) -> bool,
    ) -> Result<(), StoreError> {
        self.refresh_handoff_statuses(now_ms, false, settling)
    }

    fn refresh_handoff_statuses(
        &self,
        now_ms: u64,
        initialize: bool,
        settling: impl Fn(&[u8]) -> bool,
    ) -> Result<(), StoreError> {
        let mut g = self.lock();
        // An owner can acknowledge in the reannouncement gap. The queue entry still protects the
        // claim until the node confirms the run or its loss, even if the status has been evicted.
        let acknowledged: Vec<_> = g
            .handoffs
            .values()
            .filter(|p| p.acknowledged_while_reattaching && !p.awaiting_restart_start(&g.view))
            .cloned()
            .collect();
        for pending in acknowledged {
            let board_key = self.reconcile_handoff_board(&mut g, &pending, now_ms)?;
            self.store_handoff_result(&mut g, &pending, board_key.as_deref(), Vec::new(), now_ms)?;
            g.handoffs.remove(&pending.delivery.delivery_id);
        }
        let events: Vec<_> = g
            .handoffs
            .values()
            .filter_map(|pending| {
                let deadline = pending.delivery.valid_until_ms;
                if pending.acknowledged_while_reattaching
                    || (!initialize
                        && (deadline > now_ms || settling(&pending.delivery.delivery_id)))
                {
                    return None;
                }
                let existing = g.view.handoff_deliveries.get(&pending.id());
                if deadline <= now_ms {
                    if existing
                        .is_some_and(|(_, status)| status.state() == DeliveryState::Unresolved)
                    {
                        return None;
                    }
                    Some(pending.status(DeliveryState::Unresolved, deadline, ""))
                } else if initialize && existing.is_none() {
                    Some(pending.status(
                        DeliveryState::Pending,
                        deadline.saturating_sub(crate::handoff::WINDOW_MS),
                        "",
                    ))
                } else {
                    None
                }
            })
            .collect();
        if events.is_empty() {
            return Ok(());
        }
        self.write_unrecorded(&mut g)?;
        self.store_hub_events(&mut g, events, &[], None, now_ms)
    }

    pub(crate) fn acknowledge_task_handoff(
        &self,
        id: &str,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let invalid = || Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "delivery_id");
        let mut g = self.lock();
        let Some((_, status)) = g.view.handoff_deliveries.get(id) else {
            return Err(invalid());
        };
        if status.state() != DeliveryState::Unresolved {
            return Err(invalid());
        }
        if status.acknowledged {
            return Ok(());
        }
        let mut updated = status.clone();
        updated.acknowledged = true;
        updated.changed_at_ms = now_ms;
        let mut delivery_id = Vec::with_capacity(16);
        let (pairs, remainder) = id.as_bytes().as_chunks::<2>();
        if !remainder.is_empty() || pairs.len() != 16 {
            return Err(invalid());
        }
        for chunk in pairs {
            let text = std::str::from_utf8(chunk).map_err(|_| invalid())?;
            delivery_id.push(u8::from_str_radix(text, 16).map_err(|_| invalid())?);
        }
        let internal = || Error::new(ErrorCode::Internal).with("incident_id", "board.handoff");
        let mut pending = g.handoffs.get(&delivery_id).cloned().ok_or_else(invalid)?;
        let key = pending.key();
        self.write_unrecorded(&mut g).map_err(|_| internal())?;
        let deferred = pending.awaiting_restart_start(&g.view);
        let events = vec![Body::TaskHandoffDeliveryChanged(updated)];
        if deferred {
            pending.acknowledged_while_reattaching = true;
            self.store_hub_events(
                &mut g,
                events,
                &[(key.as_str(), &pending.encode_to_vec())],
                None,
                now_ms,
            )
            .map_err(|_| internal())?;
        } else {
            let board_key = self
                .reconcile_handoff_board(&mut g, &pending, now_ms)
                .map_err(|_| internal())?;
            self.store_handoff_result(&mut g, &pending, board_key.as_deref(), events, now_ms)
                .map_err(|_| internal())?;
        }
        if deferred {
            g.handoffs.insert(delivery_id, pending);
        } else {
            g.handoffs.remove(&delivery_id);
        }
        Ok(())
    }

    /// Persist intent before the wire write. After a lost response or a restart, a later error can
    /// be less trustworthy than a receipt (an older receiver may fail to read its receipt file).
    pub(crate) fn begin_handoff_attempt(
        &self,
        pending: &crate::handoff::Pending,
        now_ms: u64,
    ) -> Result<bool, StoreError> {
        let mut g = self.lock();
        let record = g
            .handoffs
            .get(&pending.delivery.delivery_id)
            .filter(|record| Self::handoff_can_send(&g.view, record, now_ms))
            .ok_or_else(|| StoreError("task handoff is no longer pending".into()))?;
        if record.attempted {
            return Ok(true);
        }
        let mut started = record.clone();
        started.attempted = true;
        self.store
            .set_setting(&started.key(), &started.encode_to_vec())?;
        g.handoffs
            .insert(started.delivery.delivery_id.clone(), started);
        Ok(false)
    }

    pub(crate) fn settle_handoff(
        &self,
        pending: &crate::handoff::Pending,
        outcome: &crate::handoff::Attempt,
        now_ms: u64,
    ) -> Result<bool, StoreError> {
        use crate::handoff::Attempt;
        let id = &pending.delivery.delivery_id;
        let mut g = self.lock();
        if *outcome == Attempt::Retry
            || g.handoffs
                .get(id)
                .is_none_or(|p| p.acknowledged_while_reattaching)
        {
            return Ok(true);
        }
        if pending.awaiting_restart_start(&g.view) {
            return Ok(false);
        }
        self.write_unrecorded(&mut g)?;
        let board_key = self.reconcile_handoff_board(&mut g, pending, now_ms)?;
        let key = pending.key();
        let status = match outcome {
            Attempt::Delivered => pending.status(DeliveryState::Delivered, now_ms, ""),
            Attempt::Rejected(code) => pending.status(DeliveryState::Failed, now_ms, code.as_str()),
            Attempt::Retry => return Ok(true),
        };
        if let (Attempt::Rejected(_), Some(board_key)) = (outcome, board_key.as_deref()) {
            let project = &pending.board_project;
            let before = self.boards.checkpoint(project);
            let mut events = self.boards.revert_tracked(pending, &g.view, now_ms);
            if !events.is_empty() {
                events.push(status);
                if let Err(error) = self.store_board(
                    &mut g,
                    project,
                    board_key,
                    events,
                    (&[], Some(&key)),
                    now_ms,
                ) {
                    self.boards.restore(project, before);
                    return Err(error);
                }
                g.handoffs.remove(id);
                return Ok(true);
            }
        }
        self.store_handoff_result(&mut g, pending, board_key.as_deref(), vec![status], now_ms)?;
        g.handoffs.remove(id);
        Ok(true)
    }

    /// A removed reservation no longer protects a retained claim during replay. Store the board
    /// through this startup together with the result, even if reconciliation produced no events.
    fn store_handoff_result(
        &self,
        g: &mut Inner,
        pending: &crate::handoff::Pending,
        board_key: Option<&str>,
        bodies: Vec<Body>,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        let key = pending.key();
        match board_key {
            Some(board_key) => self.store_board(
                g,
                &pending.board_project,
                board_key,
                bodies,
                (&[], Some(&key)),
                now_ms,
            ),
            None => self.store_hub_events(g, bodies, &[], Some(&key), now_ms),
        }
    }

    // A receipt or acknowledgement can remove the only record that identifies the recipient run.
    // Reconcile that claim while the record is still available, including when the board is unloaded.
    fn reconcile_handoff_board(
        &self,
        g: &mut Inner,
        pending: &crate::handoff::Pending,
        now_ms: u64,
    ) -> Result<Option<String>, StoreError> {
        let project = &pending.board_project;
        let task = format!("{project}/{}", pending.delivery.task_id);
        let still_current = |g: &Inner| {
            g.view
                .tasks
                .get(&task)
                .is_some_and(|t| t.board_revision == Some(pending.task_revision))
        };
        if !still_current(g) {
            return Ok(None);
        }
        let (key, notices) = self.restore_board(g, project, now_ms);
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        self.reconcile_board_runs(g, project, &key, now_ms)?;
        Ok((still_current(g) && self.boards.has(project)).then_some(key))
    }

    /// Publishes local administrative opt-ins once a project has a shared board.
    pub(crate) fn refresh_task_review_projects(&self, now_ms: u64) -> Result<(), StoreError> {
        let projects = self.store.requested_review_projects()?;
        if projects.is_empty() {
            return Ok(());
        }
        let mut g = self.lock();
        for project in projects {
            if g.view.review_projects.contains(&project) {
                continue;
            }
            if crate::board::nodes_with(&g.view, &project).len() >= 2 {
                self.emit(
                    &mut g,
                    Body::TaskReviewEnabled(agora_protocol::v1::TaskReviewEnabled {
                        project_id: project,
                    }),
                    now_ms,
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn task_review_read(
        &self,
        read: &agora_protocol::v1::TaskReviewRead,
        now_ms: u64,
    ) -> Result<agora_protocol::v1::TaskReviewReport, agora_protocol::Error> {
        let project = agora_core::fold_project_id(&read.project_id);
        let mut g = self.lock();
        Self::review_available(&g, &project, &read.task_id, read.report_revision)?;
        let (_, notices) = self.restore_board(&mut g, &project, now_ms);
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        self.boards
            .review_report(&project, &read.task_id, read.report_revision)
    }

    pub(crate) fn task_review_decide(
        &self,
        reviewer: &str,
        decision: &agora_protocol::v1::TaskReviewDecide,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::v1::TaskReviewDecision;
        use agora_protocol::{Error, ErrorCode};
        let accept = match decision.decision() {
            TaskReviewDecision::Accept => true,
            TaskReviewDecision::Return => false,
            TaskReviewDecision::Unspecified => {
                return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "decision"))
            }
        };
        let project = agora_core::fold_project_id(&decision.project_id);
        let mut g = self.lock();
        Self::review_available(&g, &project, &decision.task_id, decision.report_revision)?;
        let internal = || Error::new(ErrorCode::Internal).with("incident_id", "board.review");
        self.write_unrecorded(&mut g).map_err(|_| internal())?;
        let (key, notices) = self.restore_board(&mut g, &project, now_ms);
        for notice in &notices {
            crate::server::board_notice(self, notice);
        }
        self.reconcile_board_runs(&mut g, &project, &key, now_ms)
            .map_err(|_| internal())?;
        let notify = accept
            && crate::task_notice::enabled(self.store(), &project).map_err(|_| internal())?;
        // ADR-0130 Amendment B: who gave the task, when the owner turned the dispatcher's notices on and the claim's provenance is
        // verified and still names the task's owner and that agent's current run (read before the decision moves the task).
        let dispatcher = if accept {
            self.dispatcher_of(&g, &project, &decision.task_id)
        } else {
            None
        };
        let before = self.boards.checkpoint(&project);
        let events = self.boards.review_decide(
            &project,
            &decision.task_id,
            decision.report_revision,
            reviewer,
            accept,
            now_ms,
        )?;
        if events.is_empty() {
            return Ok(());
        }
        let mut pending = notify
            .then(|| {
                let parent = self.boards.review_parent(
                    &project,
                    &decision.task_id,
                    decision.report_revision,
                )?;
                let pending = crate::task_notice::Pending::new(
                    &parent,
                    &decision.task_id,
                    decision.report_revision,
                    now_ms,
                );
                (parent.project_id == project && pending.receiver(&g.view) == Some(true))
                    .then_some(pending)
            })
            .flatten();
        if pending
            .as_ref()
            .is_some_and(|notice| !crate::task_notice::room_for(&g.task_notices, notice))
        {
            crate::log_line!("task acceptance notice skipped: queue full");
            pending = None;
        }
        let mut settings: Vec<(String, Vec<u8>)> = pending
            .as_ref()
            .map(|queued| (queued.key(), queued.encode_to_vec()))
            .into_iter()
            .collect();
        // ADR-0130: the channel notice, kept in the acceptance's own transaction with a hint for windows to read again.
        let mut events = events;
        // Review, once on, stays on: the project must still be shared (on two machines or more) for a notice.
        let shared = crate::board::nodes_with(&g.view, &project).len() >= 2;
        let channel = if accept && shared {
            match crate::project_notice::pending(
                self.store(),
                &project,
                &decision.task_id,
                decision.report_revision,
                now_ms,
            ) {
                Ok(channel) => channel,
                Err(_) => {
                    self.boards.restore(&project, before);
                    return Err(internal());
                }
            }
        } else {
            None
        };
        let personal = dispatcher.filter(|_| shared).map(|user| {
            let row = crate::project_notice::personal_pending(
                &project,
                &decision.task_id,
                decision.report_revision,
                now_ms,
                &user,
            );
            (user, row)
        });
        if let Some((_, row)) = personal.clone() {
            settings.push(row);
        }
        if let Some(notice) = channel.clone() {
            settings.push(notice);
            events.push(Body::ProjectNoticesChanged(
                agora_protocol::v1::ProjectNoticesChanged {
                    project_id: project.to_string(),
                },
            ));
        }
        if self
            .store_board(
                &mut g,
                &project,
                &key,
                events,
                (settings.as_slice(), None),
                now_ms,
            )
            .is_err()
        {
            self.boards.restore(&project, before);
            return Err(internal());
        }
        if channel.is_some() {
            if let Err(e) = crate::project_notice::prune(self.store(), &project, now_ms) {
                crate::log_line!("project notices not pruned: {e:?}");
            }
        }
        // ADR-0130 Amendment B: the claim's provenance is spent (accepted) or no longer the task's (returned to the Backlog).
        if let Err(e) = crate::dispatch_ref::forget(self.store(), &project, &decision.task_id) {
            crate::log_line!("dispatch provenance not forgotten: {e:?}");
        }
        if let Some((user, _)) = personal {
            if let Err(e) = crate::project_notice::personal_prune(self.store(), &user, now_ms) {
                crate::log_line!("personal notices not pruned: {e:?}");
            }
            self.raise_personal_hint(&user);
        }
        if let Some(pending) = pending {
            g.task_notices
                .insert(pending.notice.delivery_id.clone(), pending);
        }
        Ok(())
    }

    /// ADR-0130: the owner saves a project's channel-notice settings. A channel that is not one is refused (`protocol.invalid_message`,
    /// field `channel`).
    pub(crate) fn project_notices_set(
        &self,
        set: &agora_protocol::v1::ProjectNoticesSettingsSet,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(&set.project_id).into_owned();
        if project.is_empty() {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "project_id"));
        }
        match crate::project_notice::set_settings(self.store(), set, &project) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(field)) => {
                Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field))
            }
            Err(_) => {
                Err(Error::new(ErrorCode::Internal).with("incident_id", "project_notices.set"))
            }
        }
    }

    /// ADR-0130: a project's channel-notice settings, and whether notices are written now (`review_off` while Review is off there).
    pub(crate) fn project_notices_get(
        &self,
        project_id: &str,
    ) -> Result<agora_protocol::v1::ProjectNoticesSettings, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(project_id).into_owned();
        let mut s = crate::project_notice::settings(self.store(), &project).map_err(|_| {
            Error::new(ErrorCode::Internal).with("incident_id", "project_notices.get")
        })?;
        let (review, shared) = {
            let g = self.lock();
            (
                g.view.review_projects.contains(&project),
                crate::board::nodes_with(&g.view, &project).len() >= 2,
            )
        };
        s.active = review && shared && !s.channel.is_empty();
        if !review {
            s.inactive_reason = "review_off".into();
        } else if !shared {
            s.inactive_reason = "not_shared".into();
        }
        Ok(s)
    }

    /// ADR-0131: the owner saves a project's automatic-pickup settings. A list that is too long or holds an entry that is not a node id
    /// or kind is refused (`protocol.invalid_message`, field `node_ids` or `agent_kinds`).
    pub fn task_pickup_set(
        &self,
        set: &agora_protocol::v1::TaskPickupSettingsSet,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(&set.project_id).into_owned();
        if project.is_empty() {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "project_id"));
        }
        match crate::task_pickup::set_settings(self.store(), set, &project) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(field)) => {
                Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field))
            }
            Err(_) => Err(Error::new(ErrorCode::Internal).with("incident_id", "task_pickup.set")),
        }
    }

    /// ADR-0131: a project's automatic-pickup settings, and whether pickups happen now (`review_off`, `not_shared`).
    pub fn task_pickup_get(
        &self,
        project_id: &str,
    ) -> Result<agora_protocol::v1::TaskPickupSettings, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(project_id).into_owned();
        let mut s = crate::task_pickup::settings(self.store(), &project)
            .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "task_pickup.get"))?;
        let (review, shared) = {
            let g = self.lock();
            (
                g.view.review_projects.contains(&project),
                crate::board::nodes_with(&g.view, &project).len() >= 2,
            )
        };
        s.active = review && shared && s.enabled;
        if !review {
            s.inactive_reason = "review_off".into();
        } else if !shared {
            s.inactive_reason = "not_shared".into();
        }
        Ok(s)
    }

    /// ADR-0131: the owner marks an open task of a Review-enabled project as one the rule may take, or clears the mark (any task the
    /// board holds). The mark is the hub's fact `TaskPickupEligible`; asking for what is already so records nothing.
    pub fn task_pickup_eligible_set(
        &self,
        req: &agora_protocol::v1::TaskPickupEligibleSet,
        now_ms: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(&req.project_id).into_owned();
        let mut g = self.lock();
        let key = format!("{project}/{}", req.task_id);
        let Some(task) = g
            .view
            .tasks
            .get(&key)
            .filter(|_| g.view.review_projects.contains(&project))
        else {
            return Err(Error::new(ErrorCode::TaskNotFound).with("task_id", req.task_id.as_str()));
        };
        if task.pickup_eligible == req.eligible {
            return Ok(());
        }
        if req.eligible && (task.done || !task.owner.is_empty()) {
            return Err(Error::new(ErrorCode::TaskNotOpen).with("task_id", req.task_id.as_str()));
        }
        self.emit(
            &mut g,
            Body::TaskPickupEligible(agora_protocol::v1::TaskPickupEligible {
                project_id: project,
                task_id: req.task_id.clone(),
                eligible: req.eligible,
            }),
            now_ms,
        )
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "task_pickup.mark"))
    }

    /// ADR-0130: one page of a project's channel notices (the owner's, in this step).
    pub(crate) fn project_notices_page(
        &self,
        req: &agora_protocol::v1::ProjectNoticesPage,
        now_ms: u64,
    ) -> Result<agora_protocol::v1::ProjectNoticesPageResult, agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        let project = agora_core::fold_project_id(&req.project_id).into_owned();
        crate::project_notice::page(self.store(), &project, req, now_ms).map_err(|_| {
            Error::new(ErrorCode::Internal).with("incident_id", "project_notices.page")
        })
    }

    fn review_available(
        g: &Inner,
        project: &str,
        task: &str,
        revision: u64,
    ) -> Result<(), agora_protocol::Error> {
        use agora_protocol::{Error, ErrorCode};
        if !g.view.review_projects.contains(project)
            || !g.view.tasks.contains_key(&format!("{project}/{task}"))
        {
            return Err(Error::new(ErrorCode::TaskNotFound).with("task_id", task));
        }
        if revision == 0 {
            return Err(
                Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "report_revision")
            );
        }
        Ok(())
    }

    /// ADR-0112: `fleet_status`, answered for a solo hub, or a team hub whose owner turned it on; refused `board.not_allowed`
    /// otherwise. It names no project and takes no arguments. Only a node whose own latest link agreed on `mesh.fleet_status.v1` is
    /// answered (Amendment A: one that did not is not in the view either); another gets `protocol.capability_missing`, and answers its
    /// agents from itself alone.
    fn fleet_call(
        &self,
        view: &crate::projection::View,
        agreed: &std::collections::BTreeSet<String>,
        node: &str,
        call: &agora_protocol::v1::BoardCall,
    ) -> crate::board::Answer {
        let invalid = |field: &str| crate::board::Answer {
            verdict: crate::board::Verdict::Invalid(
                agora_protocol::Error::new(agora_protocol::ErrorCode::ProtocolInvalidMessage)
                    .with("field", field),
            ),
            events: Vec::new(),
            handoff: None,
            fanout: None,
            notices: Vec::new(),
        };
        if !call.project_id.is_empty() {
            return invalid("project_id");
        }
        if !serde_json::from_str::<serde_json::Value>(&call.arguments_json)
            .is_ok_and(|v| v.is_object())
        {
            return invalid("arguments_json");
        }
        if !agreed.contains(node) {
            let cap = agora_protocol::handshake::FLEET_STATUS_V1;
            return crate::board::answer(crate::board::Verdict::Done {
                result: crate::board::tool_error(
                    agora_protocol::ErrorCode::ProtocolCapabilityMissing,
                    "capability",
                    cap,
                ),
                is_error: true,
            });
        }
        if !crate::users::fleet_allowed(&self.store) {
            return crate::board::fleet_refused();
        }
        crate::board::fleet_answer(view, agreed)
    }

    /// Restores an uninitialized board and returns its storage key, with the notices the restore owes agents. Callers hold the hub
    /// lock so calls and joins cannot reload over one another's newer in-memory work.
    fn restore_board(
        &self,
        g: &mut Inner,
        project: &str,
        now_ms: u64,
    ) -> (String, Vec<crate::board::Notice>) {
        let key = format!("board.{project}");
        if self.boards.has(project) {
            return (key, Vec::new());
        }
        let mut parts = Vec::new();
        if let Ok(Some(bytes)) = self.store.setting(&key) {
            parts.push(bytes);
        }
        let own = parts.first().cloned();
        // ADR-0115: boards an older hub stored under the project's spellings in another case (one per spelling it saw). Each is
        // merged into the folded project's board once (`board-merged.<spelling>` remembers it, so a restart does not add it twice)
        // and the result is stored under the folded id; the old records are left for a downgrade.
        let spellings: std::collections::BTreeSet<String> = g
            .view
            .spellings_of(project)
            .filter(|s| *s != project)
            .map(str::to_string)
            .collect();
        let mut merged = Vec::new();
        for spelling in spellings {
            let marker = format!("board-merged.{spelling}");
            if !matches!(self.store.setting(&marker), Ok(None)) {
                continue;
            }
            if let Ok(Some(bytes)) = self.store.setting(&format!("board.{spelling}")) {
                parts.push(bytes);
                merged.push(marker);
            }
        }
        let runs = BoardRuns::for_project(g, project);
        match (parts.len(), merged.is_empty()) {
            (0, _) => {}
            (1, true) => self.boards.load_retaining(
                project,
                &parts[0],
                now_ms,
                runs.retained,
                &g.view.node_starts,
            ),
            _ => {
                let m = self
                    .boards
                    .merge_snapshots(&parts, now_ms, |a| runs_in(&g.view, a, project));
                let none = self.boards.checkpoint(project);
                self.boards.load_retaining(
                    project,
                    &m.bytes,
                    now_ms,
                    runs.retained.clone(),
                    &g.view.node_starts,
                );
                // #1150: the window learns what the merge changed (a task with a new id, and the one that kept the id it had), and
                // the merged board is stored with its markers and those events in one transaction. A board stored without its
                // markers would be merged again at the next start and its tasks added twice; so if the store refuses, the folded
                // board is used alone, as it was stored, and the merge is tried again at the next start.
                let mut restated = m.restated;
                // Publish a base row if this is the first time a linked task appears in this view.
                restated.extend(m.linked.into_iter().filter(|id| {
                    !g.view
                        .tasks
                        .get(&format!("{project}/{id}"))
                        .is_some_and(|task| task.board_revision.is_some())
                }));
                let mut changes = self.boards.task_changes(project, &restated);
                changes.extend(self.boards.reconcile_runs(
                    project,
                    runs.retained.clone(),
                    &runs.lost,
                    std::iter::empty::<&str>(),
                    now_ms,
                ));
                // As after a join, only an agent running in the project is told (a node that started again lost its agents). One
                // whose machine is not connected now (after a hub start, before it is back) is told when it connects: the markers
                // are stored, so this merge will not run again to tell it, and its notices are stored with them (#1150).
                let mut notices = Vec::new();
                let mut owed =
                    std::collections::BTreeMap::<String, Vec<crate::board::Notice>>::new();
                for n in m.notices {
                    if !runs_in(&g.view, &format!("{}/{}", n.to_node, n.to_agent), project) {
                        continue;
                    }
                    if self.router.is_connected(&n.to_node) {
                        notices.push(n);
                    } else {
                        let list = match owed.entry(n.to_node.clone()) {
                            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                            std::collections::btree_map::Entry::Vacant(e) => {
                                e.insert(self.owed_notices(&n.to_node))
                            }
                        };
                        if list.len() < OWED_NOTICES {
                            list.push(n);
                        }
                    }
                }
                let settings: Vec<(String, Vec<u8>)> = merged
                    .into_iter()
                    .map(|marker| (marker, project.as_bytes().to_vec()))
                    .chain(owed.iter().map(|(node, list)| {
                        (format!("{OWED_NOTICES_KEY}{node}"), owed_bytes(list))
                    }))
                    .collect();
                let stored = self.write_unrecorded(g).is_ok()
                    && self
                        .store_board(g, project, &key, changes, (&settings, None), now_ms)
                        .is_ok();
                if !stored {
                    self.boards.restore(project, none);
                    if let Some(bytes) = own {
                        self.boards.load_retaining(
                            project,
                            &bytes,
                            now_ms,
                            runs.retained,
                            &g.view.node_starts,
                        );
                    }
                    return (key, Vec::new());
                }
                return (key, notices);
            }
        }
        (key, Vec::new())
    }

    /// Stores `project`'s board under `key` with the hub's events `bodies` and the further `settings`, in one transaction, and
    /// publishes the events once stored.
    fn store_board(
        &self,
        g: &mut Inner,
        project: &str,
        key: &str,
        bodies: Vec<Body>,
        (settings, remove): (&[(String, Vec<u8>)], Option<&str>),
        now_ms: u64,
    ) -> Result<(), StoreError> {
        self.write_unrecorded(g)?;
        let snapshot = self
            .boards
            .snapshot_through(project, now_ms, g.pos)
            .ok_or_else(|| StoreError(format!("no board for {project}")))?;
        let all: Vec<(&str, &[u8])> = std::iter::once((key, snapshot.as_slice()))
            .chain(settings.iter().map(|(k, v)| (k.as_str(), v.as_slice())))
            .collect();
        self.store_hub_events(g, bodies, &all, remove, now_ms)
    }

    fn store_hub_events(
        &self,
        g: &mut Inner,
        bodies: Vec<Body>,
        settings: &[(&str, &[u8])],
        remove: Option<&str>,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        let first = g.hub_seq + 1;
        let events: Vec<Event> = bodies
            .into_iter()
            .zip(first..)
            .map(|(body, seq)| Event {
                producer_id: RESERVED_HUB_ID.to_string(),
                seq,
                at_ms: now_ms,
                body: Some(body),
            })
            .collect();
        let payloads: Vec<(u64, Vec<u8>)> =
            events.iter().map(|e| (now_ms, e.encode_to_vec())).collect();
        let positions = self.store.append_batch_with_setting_changes(
            RESERVED_HUB_ID,
            first,
            &payloads,
            settings,
            remove,
        )?;
        g.hub_seq += events.len() as u64;
        for (pos, event) in positions.into_iter().zip(events) {
            Self::publish(g, Delivered { pos, event });
        }
        Ok(())
    }

    /// ADR-0115: `req` as `node` should get it: a project it names in the spelling that node last reported for it (an older node
    /// spells a repository on a case-insensitive host in its own case and knows it only so). Commands that name no project, and every
    /// command to a node that spells it folded, are unchanged. A launch keeps its project as signed (the node answered it itself).
    pub fn spelled_for(
        &self,
        node: &str,
        mut req: agora_protocol::v1::CommandRequest,
    ) -> agora_protocol::v1::CommandRequest {
        use agora_protocol::v1::command_request::Command as C;
        let project = match req.command.as_mut() {
            Some(C::AgentStart(c)) => &mut c.project_id,
            Some(C::TaskUpdate(c)) => &mut c.project_id,
            Some(C::TaskDispatch(c)) => &mut c.project_id,
            Some(C::BoardJoin(c)) => &mut c.project_id,
            Some(C::DeliverTaskHandoff(c)) => &mut c.project_id,
            Some(C::DeliverTaskAcceptanceNotice(c)) => &mut c.project_id,
            _ => return req,
        };
        let g = self.lock();
        let spelled = g.view.spelled_for(node, project);
        if spelled != project.as_str() {
            *project = spelled.to_string();
        }
        req
    }

    fn publish(g: &mut Inner, d: Delivered) {
        // An answer to a waiting approval: how long the agent waited, both times on the asking machine's clock.
        if let Some(Body::ApprovalResolved(r)) = &d.event.body {
            let key = crate::projection::qualified(&d.event.producer_id, &r.approval_id);
            if let Some(a) = g.view.approvals.get(&key) {
                let waited = d.event.at_ms.saturating_sub(a.requested_at_ms);
                g.approval_wait
                    .observe(std::time::Duration::from_millis(waited));
            }
        }
        let back = g.view.brings_back(&d.event);
        // #1036: whether this fact takes a node offline, for board membership's next look.
        let presence = presence_of(&d.event).map(|node| {
            let online = g.view.nodes.get(node).is_some_and(|n| n.online);
            (node.to_string(), online)
        });
        g.view.apply_at(d.pos, &d.event);
        if let Some((node, true)) = presence {
            if !g.view.nodes.get(&node).is_some_and(|n| n.online) {
                g.left.insert(node);
            }
        }
        g.pos = d.pos;
        // ADR-0073: a forgotten machine came back. A client that joined while it was hidden holds none of its folders or agents, and
        // no event will say them again; every client is let go, reconnects from its position and, being before this one, gets a
        // snapshot (see `subscribe_within`).
        if back {
            g.view.remembered_at = d.pos;
            g.subs.clear();
            return;
        }
        // `try_send`: a full queue means the subscriber is too slow; drop it rather than stall every other node.
        let before = g.subs.len();
        g.subs.retain(|s| match s.try_send(d.clone()) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
        });
        g.subs_dropped = g
            .subs_dropped
            .saturating_add(u64::try_from(before - g.subs.len()).unwrap_or(u64::MAX));
    }

    /// The stored events after `after`, or `None` when they come to more than `max_bytes`: then a snapshot is cheaper and bounded.
    /// The size is asked of the store first, so a replay over budget copies no payload at all (#519 review: a page of 1 000 large
    /// events was read into memory before the check).
    fn replay(&self, after: u64, max_bytes: usize) -> Result<Option<Vec<Delivered>>, StoreError> {
        if self.store.payload_bytes_after(after)? > u64::try_from(max_bytes).unwrap_or(u64::MAX) {
            return Ok(None);
        }
        let mut backlog = Vec::new();
        let (mut at, mut bytes) = (after, 0usize);
        loop {
            let page = self.store.events_after(at, PAGE)?;
            let Some(last) = page.last() else { break };
            at = last.pos;
            bytes += page.iter().map(|e| e.payload.len()).sum::<usize>();
            if bytes > max_bytes {
                return Ok(None);
            }
            backlog.extend(page.iter().filter_map(decode));
        }
        Ok(Some(backlog))
    }

    /// Subscribes from `after` (the last position the subscriber saw), or from the start with `None`. If `after`
    /// is ahead of the log (the hub was restored from an older backup), or further behind than [`MAX_REPLAY_EVENTS`] or
    /// [`MAX_REPLAY_BYTES`] of replay, the subscriber gets a snapshot instead.
    pub fn subscribe(&self, after: Option<u64>) -> Result<Subscription, StoreError> {
        self.subscribe_within(after, MAX_REPLAY_EVENTS, MAX_REPLAY_BYTES)
    }

    fn subscribe_within(
        &self,
        after: Option<u64>,
        max_events: u64,
        max_bytes: usize,
    ) -> Result<Subscription, StoreError> {
        let mut g = self.lock();
        let (tx, rx) = sync_channel(SUBSCRIBER_BUFFER);
        // Positions only grow (one per stored event), so `pos - n` bounds the number of events to replay before any is read.
        let backlog = match after {
            Some(n)
                if n <= g.pos
                    && g.pos - n <= max_events
                    && n >= g.view.remembered_at
                    && (g.view.distrusted_until == 0 || n > g.view.distrusted_until) =>
            {
                self.replay(n, max_bytes)?
            }
            _ => None,
        };
        let sub = match backlog {
            Some(backlog) => Subscription {
                snapshot: None,
                backlog,
                live: rx,
            },
            None => Subscription {
                snapshot: Some((g.view.clone(), g.pos)),
                backlog: Vec::new(),
                live: rx,
            },
        };
        g.subs.push(tx);
        Ok(sub)
    }

    pub fn subscriber_count(&self) -> usize {
        self.lock().subs.len()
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
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_protocol::handshake::Support;
    use agora_protocol::v1::{AgentStarted, Hello, NodeOnline, Resume, Role};

    #[test]
    fn agent_starts_are_audited_once_with_the_asking_agent() {
        use agora_protocol::v1::{AgentStartRefused, ApprovalRequested, ApprovalResolved};
        let mut view = View::default();
        let at = |body: Body| Event {
            producer_id: "n1".into(),
            seq: 1,
            at_ms: 5,
            body: Some(body),
        };
        let asked = at(Body::ApprovalRequested(ApprovalRequested {
            approval_id: "ap-1".into(),
            agent_id: "a".into(),
            action: "agent.start".into(),
            detail: "{}".into(),
            expires_at_ms: 9,
            ..Default::default()
        }));
        let row = spawn_audit(&view, &asked).unwrap();
        assert_eq!(
            (row.0.as_str(), row.1.as_str(), row.3.as_str()),
            ("n1/a", "agent.start.asked", "ap-1")
        );
        view.apply(&asked);
        let decided = at(Body::ApprovalResolved(ApprovalResolved {
            approval_id: "ap-1".into(),
            approved: true,
            signer_device_id: "phone".into(),
            helper_grant: 3,
            helpers_may_start: false,
            ..Default::default()
        }));
        let row = spawn_audit(&view, &decided).unwrap();
        assert_eq!(
            (row.0.as_str(), row.3.as_str()),
            ("n1/a", "approved:phone:grant=3:nested=false")
        );
        // #1150 (review of #1234, F2): the request stated again after its decision (a late re-announcement) is no second "asked".
        view.apply(&decided);
        assert!(spawn_audit(&view, &asked).is_none());
        let refused = at(Body::AgentStartRefused(AgentStartRefused {
            agent_id: "a".into(),
            kind: "codex".into(),
            folder: "/w".into(),
            code: "mesh.helper_limit".into(),
        }));
        assert_eq!(spawn_audit(&view, &refused).unwrap().3, "mesh.helper_limit");
        let started = at(Body::AgentStarted(AgentStarted {
            shared_items: Vec::new(),
            launch_settings: Vec::new(),
            run_id: Vec::new(),
            agent_id: "b".into(),
            project_id: "p".into(),
            node_id: "n1".into(),
            worktree_id: String::new(),
            kind: "codex".into(),
            level: 1,
            parent_agent_id: "a".into(),
            same_process: false,
            launch_options: Vec::new(),
            skips_permissions: false,
            grant_id: String::new(),
            parent_node_id: String::new(),
            parent_node_agent_id: String::new(),
        }));
        let row = spawn_audit(&view, &started).unwrap();
        assert_eq!((row.0.as_str(), row.3.as_str()), ("n1/a", "ok:n1/b"));
        view.apply(&started);
        // Said again (a restart or a resync): not a new start.
        assert!(spawn_audit(&view, &started).is_none());
    }

    #[test]
    fn a_start_that_does_not_ask_is_audited_once_with_its_options() {
        let mut view = crate::projection::View::default();
        let at = |body| Event {
            producer_id: "n1".into(),
            seq: 1,
            at_ms: 7,
            body: Some(body),
        };
        let started = |skips, options: &[&str]| {
            at(Body::AgentStarted(AgentStarted {
                shared_items: Vec::new(),
                launch_settings: Vec::new(),
                run_id: Vec::new(),
                agent_id: "c".into(),
                project_id: "p".into(),
                node_id: "n1".into(),
                worktree_id: String::new(),
                kind: "codex".into(),
                level: 1,
                parent_agent_id: String::new(),
                same_process: false,
                launch_options: options.iter().map(|o| (*o).to_string()).collect(),
                skips_permissions: skips,
                grant_id: String::new(),
                parent_node_id: String::new(),
                parent_node_agent_id: String::new(),
            }))
        };
        assert!(spawn_audit(&view, &started(false, &[])).is_none());
        assert!(spawn_audit(&view, &started(false, &["resume-last"])).is_none());
        let skip = started(true, &["skip-permissions"]);
        let row = spawn_audit(&view, &skip).unwrap();
        assert_eq!(
            (row.0.as_str(), row.1.as_str(), row.3.as_str()),
            (
                "n1/c",
                "agent.launch_options",
                "skips_permissions:skip-permissions"
            )
        );
        view.apply(&skip);
        assert!(spawn_audit(&view, &skip).is_none());
    }

    fn support() -> Support {
        Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        }
    }

    fn hello() -> Hello {
        Hello {
            role: Role::Node as i32,
            protocol_generations: vec![1],
            capabilities: vec![],
            build: "t".into(),
            locale: None,
        }
    }

    fn open_session<'a>(
        hub: &'a Hub,
        sup: &'a Support,
        node: &str,
    ) -> NodeSession<&'a SqliteStore> {
        let mut s = NodeSession::new(hub.store(), node, sup);
        s.hello(&hello(), 0).unwrap();
        s.resume(&Resume::default()).unwrap();
        s
    }

    fn online(node: &str, seq: u64) -> Vec<u8> {
        Event {
            producer_id: node.into(),
            seq,
            at_ms: seq,
            body: Some(Body::NodeOnline(NodeOnline {
                node_id: node.into(),
                hostname: "h".into(),
                os: "linux".into(),
                build: "b".into(),
                binary: String::new(),
                retained_agent_runs: Vec::new(),
            })),
        }
        .encode_to_vec()
    }

    fn agent(node: &str, seq: u64, id: &str) -> Vec<u8> {
        Event {
            producer_id: node.into(),
            seq,
            at_ms: seq,
            body: Some(Body::AgentStarted(AgentStarted {
                shared_items: Vec::new(),
                launch_settings: Vec::new(),
                run_id: Vec::new(),
                agent_id: id.into(),
                project_id: "p".into(),
                node_id: node.into(),
                worktree_id: "w".into(),
                kind: "shell".into(),
                level: 2,
                parent_agent_id: String::new(),
                same_process: false,
                launch_options: Vec::new(),
                skips_permissions: false,
                grant_id: String::new(),
                parent_node_id: String::new(),
                parent_node_agent_id: String::new(),
            })),
        }
        .encode_to_vec()
    }

    fn hub() -> Hub {
        Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()
    }

    #[test]
    fn ingest_updates_the_view_and_the_log_together() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        hub.ingest(&mut s, &agent("n1", 2, "a")).unwrap();
        let (view, pos) = hub.view();
        assert_eq!(pos, 2);
        assert!(view.nodes["n1"].online);
        assert!(view.agents.contains_key("n1/a"));
        // A duplicate changes nothing and is not published.
        let sub = hub.subscribe(Some(2)).unwrap();
        assert_eq!(
            hub.ingest(&mut s, &agent("n1", 2, "a")).unwrap(),
            Ingest::Duplicate { acked: 2 }
        );
        assert!(sub.live.try_recv().is_err());
    }

    #[test]
    fn f372_the_ingested_event_counter_does_not_wrap_after_saturation() {
        let (hub, sup) = (hub(), support());
        hub.metrics
            .events_ingested
            .store(u64::MAX, std::sync::atomic::Ordering::Relaxed);
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        assert_eq!(
            hub.metrics
                .events_ingested
                .load(std::sync::atomic::Ordering::Relaxed),
            u64::MAX
        );
    }

    #[test]
    fn the_ingested_event_counter_still_reaches_its_maximum() {
        let (hub, sup) = (hub(), support());
        hub.metrics
            .events_ingested
            .store(u64::MAX - 1, std::sync::atomic::Ordering::Relaxed);
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        assert_eq!(
            hub.metrics
                .events_ingested
                .load(std::sync::atomic::Ordering::Relaxed),
            u64::MAX
        );
    }

    #[test]
    fn verifies_f372_ingested_counter_saturation_for_applied_resynced_and_near_max_events() {
        let sup = support();

        let applied = hub();
        applied
            .metrics
            .events_ingested
            .store(u64::MAX, std::sync::atomic::Ordering::Relaxed);
        let mut applied_session = open_session(&applied, &sup, "applied");
        applied
            .ingest(&mut applied_session, &online("applied", 1))
            .unwrap();
        assert_eq!(
            applied
                .metrics
                .events_ingested
                .load(std::sync::atomic::Ordering::Relaxed),
            u64::MAX
        );

        let resynced = hub();
        resynced
            .metrics
            .events_ingested
            .store(u64::MAX, std::sync::atomic::Ordering::Relaxed);
        let mut resynced_session = open_session(&resynced, &sup, "resynced");
        resynced_session.snapshot_required(9).unwrap();
        assert!(matches!(
            resynced.ingest(&mut resynced_session, &online("resynced", 7)),
            Ok(Ingest::Resynced { .. })
        ));
        assert_eq!(
            resynced
                .metrics
                .events_ingested
                .load(std::sync::atomic::Ordering::Relaxed),
            u64::MAX
        );

        let near = hub();
        near.metrics
            .events_ingested
            .store(u64::MAX - 1, std::sync::atomic::Ordering::Relaxed);
        let mut near_session = open_session(&near, &sup, "near");
        near.ingest(&mut near_session, &online("near", 1)).unwrap();
        assert_eq!(
            near.metrics
                .events_ingested
                .load(std::sync::atomic::Ordering::Relaxed),
            u64::MAX
        );
    }

    #[test]
    fn f375_subscriber_drop_metrics_do_not_wrap_after_saturation() {
        let dropped_after_publish = |starting| {
            let hub = hub();
            let (tx, rx) = sync_channel(1);
            drop(rx);
            let mut inner = hub.lock();
            inner.subs.push(tx);
            inner.subs_dropped = starting;
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                Hub::publish(
                    &mut inner,
                    Delivered {
                        pos: 1,
                        event: Event {
                            producer_id: "n".into(),
                            seq: 1,
                            at_ms: 1,
                            body: None,
                        },
                    },
                );
            }))
            .map(|()| inner.subs_dropped)
            .map_err(|_| ())
        };

        assert_eq!(dropped_after_publish(u64::MAX - 1), Ok(u64::MAX));
        println!("CONTROL OK");

        let actual = dropped_after_publish(u64::MAX);
        println!("EXPECTED: Ok({})", u64::MAX);
        println!("ACTUAL: {actual:?}");
        if actual == Ok(u64::MAX) {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, Ok(u64::MAX));
    }

    #[test]
    fn verifies_f375_subscriber_drop_metrics_are_monotonic_at_boundaries() {
        let dropped_after = |starting, subscribers| {
            let hub = hub();
            let mut inner = hub.lock();
            for _ in 0..subscribers {
                let (tx, rx) = sync_channel(1);
                drop(rx);
                inner.subs.push(tx);
            }
            inner.subs_dropped = starting;
            Hub::publish(
                &mut inner,
                Delivered {
                    pos: 1,
                    event: Event {
                        producer_id: "n".into(),
                        seq: 1,
                        at_ms: 1,
                        body: None,
                    },
                },
            );
            inner.subs_dropped
        };

        assert_eq!(dropped_after(7, 0), 7);
        assert_eq!(dropped_after(2, 3), 5);
        assert_eq!(dropped_after(u64::MAX - 1, 2), u64::MAX);
        println!("FIX VERIFIED");
    }

    /// ADR-0054: the event a node's resync lands on goes into the view and to subscribers like any applied one.
    #[test]
    fn a_resynced_event_is_published_and_folded_into_the_view() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        let sub = hub.subscribe(Some(1)).unwrap();
        s.snapshot_required(9).unwrap();
        assert_eq!(
            hub.ingest(&mut s, &agent("n1", 7, "a")).unwrap(),
            Ingest::Resynced {
                acked: 7,
                pos: 2,
                from_seq: 2,
                to_seq: 6
            }
        );
        assert!(hub.view().0.agents.contains_key("n1/a"));
        assert_eq!(sub.live.try_recv().map(|d| d.pos).ok(), Some(2));
    }

    #[test]
    fn a_closed_agent_can_be_forgotten_but_a_running_one_cannot() {
        use agora_protocol::{v1::AgentExited, ErrorCode};
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        hub.ingest(&mut s, &agent("n1", 2, "a")).unwrap();
        // Running: refused, and nothing was recorded.
        let e = hub.forget_agent("n1/a", 5).unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentRunning);
        assert_eq!(hub.view().1, 2);
        assert_eq!(
            hub.forget_agent("n1/nobody", 5).unwrap_err().code,
            ErrorCode::AgentNotFound
        );
        let exited = Event {
            producer_id: "n1".into(),
            seq: 3,
            at_ms: 3,
            body: Some(Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
            })),
        }
        .encode_to_vec();
        hub.ingest(&mut s, &exited).unwrap();
        let sub = hub.subscribe(Some(3)).unwrap();
        hub.forget_agent("n1/a", 6).unwrap();
        // Clients hear of it as an event; the event is in the log, the agent's history is not rewritten, and asking again is harmless.
        let heard = sub.live.try_recv().unwrap();
        assert!(matches!(heard.event.body, Some(Body::AgentForgotten(_))));
        assert_eq!(hub.view().1, 4);
        hub.forget_agent("n1/a", 7).unwrap();
        assert_eq!(hub.view().1, 4);
        let (view, _) = hub.view();
        assert!(view.agents["n1/a"].forgotten);
        assert!(!view.agents["n1/a"].running);
    }

    /// ADR-0108: a forget is owed to the agent's node in the store, so a hub restart keeps it; a second forget is owed once; forgetting
    /// the machine drops what it was owed.
    #[test]
    fn a_forget_is_owed_to_the_agents_node_across_a_restart_until_the_machine_is_forgotten() {
        use agora_protocol::v1::AgentExited;
        let path =
            std::env::temp_dir().join(format!("agora-hub-forgets-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let sup = support();
        {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            let mut s = open_session(&hub, &sup, "n1");
            hub.ingest(&mut s, &online("n1", 1)).unwrap();
            hub.ingest(&mut s, &agent("n1", 2, "agent-3")).unwrap();
            assert!(hub.forget_agent("n1/agent-3", 3).is_err(), "it runs");
            assert!(
                hub.forgets().pending("n1").is_empty(),
                "a refused forget is owed to nobody"
            );
            let exited = Event {
                producer_id: "n1".into(),
                seq: 3,
                at_ms: 3,
                body: Some(Body::AgentExited(AgentExited {
                    agent_id: "agent-3".into(),
                    exit_code: 0,
                })),
            };
            hub.ingest(&mut s, &exited.encode_to_vec()).unwrap();
            assert_eq!(
                hub.forget_agent("n1/agent-3", 4).unwrap(),
                ("n1".to_string(), "agent-3".to_string())
            );
            hub.forget_agent("n1/agent-3", 5).unwrap();
            assert_eq!(hub.forgets().pending("n1"), vec!["agent-3"]);
        }
        // A new hub process on the same store: still owed.
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert_eq!(hub.forgets().pending("n1"), vec!["agent-3"]);
        hub.forgets().answered("n1", "agent-3").unwrap();
        assert!(hub.forgets().pending("n1").is_empty());
        // The machine is forgotten: what it was owed goes.
        hub.forget_agent("n1/agent-3", 6).unwrap();
        assert_eq!(hub.forgets().pending("n1"), vec!["agent-3"]);
        hub.forget_node("n1", false, 7).unwrap();
        assert!(hub.forgets().pending("n1").is_empty());
        drop(hub);
        let _ = std::fs::remove_file(&path);
    }

    /// ADR-0132: a link that opens writes the published part of what it negotiated, right after its `NodeLink { up }`.
    #[test]
    fn an_opened_link_publishes_what_it_negotiated_of_the_published_list() {
        let hub = hub();
        let (_reg, _cmds, generation) = hub
            .node_link_opened(
                "n1",
                vec!["fleet.status.v1".into(), "task.dispatch".into()],
                1,
            )
            .unwrap();
        let (view, _) = hub.view();
        assert_eq!(
            view.nodes["n1"].capabilities,
            Some((generation, vec!["task.dispatch".to_string()]))
        );
    }

    #[test]
    fn an_offline_machine_can_be_forgotten_and_comes_back_when_it_connects() {
        use agora_protocol::{v1::AgentExited, ErrorCode};
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        hub.ingest(&mut s, &agent("n1", 2, "closed")).unwrap();
        hub.ingest(&mut s, &agent("n1", 3, "running")).unwrap();
        let exited = Event {
            producer_id: "n1".into(),
            seq: 4,
            at_ms: 4,
            body: Some(Body::AgentExited(AgentExited {
                agent_id: "closed".into(),
                exit_code: 0,
            })),
        };
        hub.ingest(&mut s, &exited.encode_to_vec()).unwrap();
        // Connected: refused, nothing recorded. Unknown: refused.
        let before = hub.view().1;
        assert_eq!(
            hub.forget_node("n1", false, 5).unwrap_err().code,
            ErrorCode::NodeOnline
        );
        assert_eq!(
            hub.forget_node("nobody", false, 5).unwrap_err().code,
            ErrorCode::NodeUnknown
        );
        assert_eq!(hub.view().1, before);

        hub.node_link_closed(reg, generation, false, 5, 5);
        let sub = hub.subscribe(Some(hub.view().1)).unwrap();
        hub.forget_node("n1", false, 6).unwrap();
        let heard = sub.live.try_recv().unwrap();
        assert!(matches!(heard.event.body, Some(Body::NodeForgotten(_))));
        // Kept in the hub's records, left out of what clients are shown.
        let (view, _) = hub.view();
        assert!(view.nodes["n1"].forgotten);
        assert!(view.agents["n1/closed"].forgotten && view.agents["n1/running"].forgotten);
        let shown = crate::server::snapshot_of(&view, 0);
        assert!(shown.nodes.is_empty(), "{:?}", shown.nodes);
        assert!(shown.agents.is_empty(), "{:?}", shown.agents);
        // Asking again is harmless.
        let at = hub.view().1;
        hub.forget_node("n1", false, 7).unwrap();
        assert_eq!(hub.view().1, at);

        // It connects again: listed again, with the agent it still runs; the one closed before stays forgotten.
        let _back = hub.node_link_opened("n1", Vec::new(), 8).unwrap();
        let (view, _) = hub.view();
        assert!(!view.nodes["n1"].forgotten);
        let shown = crate::server::snapshot_of(&view, 0);
        assert_eq!(shown.nodes.len(), 1);
        let agents: Vec<&str> = shown.agents.iter().map(|a| a.agent_id.as_str()).collect();
        assert_eq!(agents, ["n1/running"]);
    }

    #[test]
    fn a_client_that_joined_while_a_machine_was_forgotten_gets_its_records_when_it_comes_back() {
        // #535 review (Codex): a client that subscribed while the machine was hidden holds none of its folders or agents, and the
        // machine's return is only a `NodeLink`; it must be given a snapshot, not a replay.
        use agora_protocol::v1::CheckoutDiscovered;
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        let checkout = Event {
            producer_id: "n1".into(),
            seq: 2,
            at_ms: 2,
            body: Some(Body::CheckoutDiscovered(CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: "n1".into(),
                project_id: "p".into(),
                path: "/repo".into(),
            })),
        };
        hub.ingest(&mut s, &checkout.encode_to_vec()).unwrap();
        hub.ingest(&mut s, &agent("n1", 3, "running")).unwrap();
        hub.node_link_closed(reg, generation, false, 4, 4);
        hub.forget_node("n1", false, 5).unwrap();

        // This client joins while the machine is hidden: its snapshot has none of it.
        let joined = hub.subscribe(None).unwrap();
        let (view, at) = joined.snapshot.clone().unwrap();
        let shown = crate::server::snapshot_of(&view, at);
        assert!(shown.nodes.is_empty() && shown.checkouts.is_empty() && shown.agents.is_empty());

        // The machine comes back: every live client is let go...
        let _back = hub.node_link_opened("n1", Vec::new(), 6).unwrap();
        assert!(
            joined.live.try_recv().is_err(),
            "a live client was kept: it would only hear NodeLink"
        );
        // ...and resuming from where it was gives a snapshot with the machine's folders and running agent, not a replay.
        let again = hub.subscribe(Some(at)).unwrap();
        assert!(again.backlog.is_empty());
        let (view, pos) = again.snapshot.expect("a snapshot");
        let shown = crate::server::snapshot_of(&view, pos);
        assert_eq!(shown.nodes.len(), 1);
        assert_eq!(shown.checkouts.len(), 1);
        assert_eq!(
            shown
                .agents
                .iter()
                .map(|a| a.agent_id.as_str())
                .collect::<Vec<_>>(),
            ["n1/running"]
        );
        // A client that resumes from after the return replays as usual.
        let after = hub.subscribe(Some(pos)).unwrap();
        assert!(after.snapshot.is_none());
        // The hub restarting keeps the rule: the rebuilt view knows where the machine came back (its `NodeLink { up }`, before the
        // link's published capabilities, ADR-0132).
        assert!(view.remembered_at > at && view.remembered_at <= pos);
        assert_eq!(
            View::rebuild(hub.store()).unwrap().0.remembered_at,
            view.remembered_at
        );
    }

    #[test]
    fn forgetting_with_refuse_return_revokes_the_machines_certificates() {
        let (hub, sup) = (hub(), support());
        let ca = crate::ca::Ca::generate("ca").unwrap();
        let (_, csr) = crate::ca::new_device_request().unwrap();
        let mut e = crate::enroll::Enrollment::new(hub.store());
        let code = e.create_code(1).unwrap();
        let issued = e.redeem(&ca, &code, "n1", &csr, 2).unwrap();
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        hub.node_disconnected("n1", 3).unwrap();
        hub.forget_node("n1", true, 4).unwrap();
        assert!(!crate::enroll::Enrollment::new(hub.store())
            .is_active(&issued.serial_hex)
            .unwrap());
        let (view, _) = hub.view();
        assert!(view.nodes["n1"].forgotten);
    }

    #[test]
    fn a_new_subscriber_gets_a_snapshot_then_live_events() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        let sub = hub.subscribe(None).unwrap();
        let (view, pos) = sub.snapshot.unwrap();
        assert_eq!((view.nodes.len(), pos), (1, 1));
        assert!(sub.backlog.is_empty());
        hub.ingest(&mut s, &agent("n1", 2, "a")).unwrap();
        let live = sub.live.try_recv().unwrap();
        assert_eq!(live.pos, 2);
    }

    #[test]
    fn a_subscriber_too_far_behind_gets_a_snapshot_not_an_unbounded_replay() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        for i in 1..=6 {
            hub.ingest(&mut s, &agent("n1", i, &format!("a{i}")))
                .unwrap();
        }
        let head = hub.view().1;
        // Within the budget: the backlog, as before.
        let near = hub.subscribe_within(Some(head - 2), 2, usize::MAX).unwrap();
        assert!(near.snapshot.is_none());
        assert_eq!(near.backlog.len(), 2);
        // More events behind than the budget: a snapshot at the head, nothing replayed.
        let far = hub.subscribe_within(Some(head - 3), 2, usize::MAX).unwrap();
        assert!(far.backlog.is_empty());
        let (view, pos) = far.snapshot.expect("a snapshot");
        assert_eq!(pos, head);
        assert_eq!(view.agents.len(), 6);
        // More bytes than the budget, though few events: a snapshot too.
        let heavy = hub.subscribe_within(Some(head - 2), 10, 1).unwrap();
        assert!(heavy.backlog.is_empty() && heavy.snapshot.is_some());
        // The snapshot/live boundary: the next event reaches the far subscriber live, once, right after the snapshot's position.
        hub.ingest(&mut s, &agent("n1", 7, "a7")).unwrap();
        let next = far.live.try_recv().unwrap();
        assert_eq!(next.pos, head + 1);
        assert!(far.live.try_recv().is_err());
    }

    #[test]
    fn a_client_away_for_more_than_the_replay_budget_resumes_from_a_snapshot() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        let first = hub.view().1;
        let total = MAX_REPLAY_EVENTS + 1;
        for i in 1..=total {
            hub.ingest(&mut s, &agent("n1", i, "a")).unwrap();
        }
        let sub = hub.subscribe(Some(first)).unwrap();
        assert!(
            sub.backlog.is_empty(),
            "replayed {} events",
            sub.backlog.len()
        );
        assert_eq!(sub.snapshot.map(|(_, pos)| pos), Some(hub.view().1));
    }

    #[test]
    fn resubscribing_from_a_position_replays_only_what_was_missed() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        for i in 1..=5 {
            hub.ingest(&mut s, &agent("n1", i, &format!("a{i}")))
                .unwrap();
        }
        let sub = hub.subscribe(Some(3)).unwrap();
        assert!(sub.snapshot.is_none());
        assert_eq!(
            sub.backlog.iter().map(|d| d.pos).collect::<Vec<_>>(),
            [4, 5]
        );
        // At the head: nothing to replay.
        assert!(hub.subscribe(Some(5)).unwrap().backlog.is_empty());
        // Ahead of the log (a restored hub): a snapshot instead of a lie.
        assert!(hub.subscribe(Some(99)).unwrap().snapshot.is_some());
    }

    /// Reviewer notes on #629: a second open over the same store keeps the replay barrier (it is recomputed from the stored history,
    /// never remembered) and adds nothing; a client that resumes from beyond the log's end gets a snapshot, with or without the barrier.
    #[test]
    fn a_second_open_over_a_history_with_a_barrier_keeps_it_and_a_resume_beyond_the_end_is_healed()
    {
        use agora_protocol::v1::AgentForgotten;
        let path =
            std::env::temp_dir().join(format!("agora-hub-barrier-{}.db", std::process::id()));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
        let store = SqliteStore::open(&path).unwrap();
        let put = |producer: &str, seq: u64, body: Body| {
            let payload = Event {
                producer_id: producer.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec();
            store.append(producer, seq, seq, &payload).unwrap();
        };
        put(
            "n1",
            1,
            Body::NodeOnline(NodeOnline {
                node_id: "n1".into(),
                ..Default::default()
            }),
        );
        put(
            "n2",
            1,
            Body::NodeOnline(NodeOnline {
                node_id: "n2".into(),
                ..Default::default()
            }),
        );
        // A record stored before sessions refused cross-node facts: n2 forgetting n1's agent. Position 3 is the barrier.
        put(
            "n2",
            2,
            Body::AgentForgotten(AgentForgotten {
                agent_id: "n1/a".into(),
            }),
        );
        let first = Hub::open_at(store, 100).unwrap();
        let (first_view, first_end) = first.view();
        assert_eq!(first_view.distrusted_until, 3);
        assert!(first_end > 3, "opening recorded the machines offline");
        drop(first);

        let second = Hub::open_at(SqliteStore::open(&path).unwrap(), 200).unwrap();
        let (view, end) = second.view();
        assert_eq!(end, first_end, "opening again adds nothing");
        // A rebuild that meets a stored forged record puts the barrier at the end of the log it read (here the first open's end, which
        // includes the hub's own records of that open), so it only moves forward and never lets an older position replay.
        assert_eq!(
            view.distrusted_until, first_end,
            "recomputed from the history"
        );
        // At or before the barrier: a snapshot, however near the end.
        for after in [0, 1, 3, 4, end] {
            assert!(
                second.subscribe(Some(after)).unwrap().snapshot.is_some(),
                "after {after}"
            );
        }
        // Beyond the end: a snapshot, and the barrier does not turn that into a replay.
        for after in [end + 1, end + 1000, u64::MAX] {
            let sub = second.subscribe(Some(after)).unwrap();
            assert!(
                sub.snapshot.is_some() && sub.backlog.is_empty(),
                "after {after}"
            );
            assert_eq!(sub.snapshot.map(|(_, pos)| pos), Some(end));
        }
        drop(second);
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
    }

    #[test]
    fn a_slow_subscriber_is_dropped_and_does_not_stall_ingestion() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        let slow = hub.subscribe(None).unwrap();
        let fast = hub.subscribe(None).unwrap();
        assert_eq!(hub.subscriber_count(), 2);
        let n = SUBSCRIBER_BUFFER as u64 + 10;
        for i in 1..=n {
            hub.ingest(&mut s, &agent("n1", i, &format!("a{i}")))
                .unwrap();
            // The fast one keeps up.
            while fast.live.try_recv().is_ok() {}
        }
        // The slow one was dropped (its queue overflowed); the fast one stayed.
        assert_eq!(hub.subscriber_count(), 1);
        let got = std::iter::from_fn(|| slow.live.try_recv().ok()).count();
        assert_eq!(got, SUBSCRIBER_BUFFER);
        assert_eq!(hub.view().1, n);
    }

    /// What the view shows that a fact from n2 naming n1 would change: n1's card and agent, or the machine n2's entry is listed on.
    fn shown(body: &Body, v: &View) -> String {
        match body {
            Body::NodeOnline(_) => format!("n1/a running={}", v.agents["n1/a"].running),
            Body::NodeOffline(_) => format!("n1 online={}", v.nodes["n1"].online),
            Body::NodeResources(_) => format!("n1 agents_running={}", v.nodes["n1"].agents_running),
            Body::CheckoutDiscovered(_) => format!("n2/c on machine {}", v.checkouts["n2/c"].0),
            Body::AgentStarted(_) => format!("n2/a on machine {}", v.agents["n2/a"].node_id),
            Body::TerminalOpened(_) => format!("n2/t on machine {}", v.terminals["n2/t"].node_id),
            Body::WorkspaceRegistered(_) => {
                format!("n2/w on machine {}", v.workspaces["n2/w"].node_id)
            }
            _ => String::new(),
        }
    }

    /// Threat model T19: a node speaks for itself only. n2 sends each fact that carries a node id naming n1: every one is refused
    /// and changes nothing (n1's agent keeps running, its card and presence stay, nothing of n2's is listed on n1). The same facts
    /// naming n2 itself are accepted.
    #[test]
    fn a_node_cannot_speak_for_another_node() {
        let sup = support();
        let at = |seq: u64, body: Body| {
            Event {
                producer_id: "n2".into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let fresh = || {
            let hub = hub();
            let mut n1 = open_session(&hub, &sup, "n1");
            hub.ingest(&mut n1, &online("n1", 1)).unwrap();
            hub.ingest(&mut n1, &agent("n1", 2, "a")).unwrap();
            let mut n2 = open_session(&hub, &sup, "n2");
            hub.ingest(&mut n2, &online("n2", 1)).unwrap();
            drop((n1, n2));
            hub
        };
        let mut accepted = Vec::new();
        for body in crate::session::tests::naming("n1") {
            let hub = fresh();
            let mut n2 = open_session(&hub, &sup, "n2");
            let before = hub.view();
            match hub.ingest(&mut n2, &at(2, body.clone())) {
                Err(SessionError::Protocol(e)) => {
                    assert_eq!(e.code.as_str(), "protocol.invalid_message");
                    assert_eq!(hub.view(), before);
                    assert_eq!(hub.store().acked("n2").unwrap(), 1);
                }
                got => accepted.push(format!("{got:?}: {}", shown(&body, &hub.view().0))),
            }
        }
        assert!(accepted.is_empty(), "accepted naming n1: {accepted:#?}");
        // Control: the same facts naming the sender are its own word.
        for body in crate::session::tests::naming("n2") {
            let hub = fresh();
            let mut n2 = open_session(&hub, &sup, "n2");
            assert!(matches!(
                hub.ingest(&mut n2, &at(2, body)),
                Ok(Ingest::Applied { .. })
            ));
        }
    }

    /// ADR-0073, ADR-0053: forgetting a machine or an agent is the hub's own fact. A node that sends one about another machine or its
    /// agent is refused, and that agent stays listed and running.
    #[test]
    fn a_node_cannot_forget_another_machine_or_its_agent() {
        let sup = support();
        let mut accepted = Vec::new();
        for body in [
            Body::NodeForgotten(agora_protocol::v1::NodeForgotten {
                node_id: "n1".into(),
                refused_return: true,
            }),
            Body::AgentForgotten(agora_protocol::v1::AgentForgotten {
                agent_id: "n1/a".into(),
            }),
        ] {
            let hub = hub();
            let mut n1 = open_session(&hub, &sup, "n1");
            hub.ingest(&mut n1, &online("n1", 1)).unwrap();
            hub.ingest(&mut n1, &agent("n1", 2, "a")).unwrap();
            let mut n2 = open_session(&hub, &sup, "n2");
            hub.ingest(&mut n2, &online("n2", 1)).unwrap();
            let before = hub.view();
            let forget = Event {
                producer_id: "n2".into(),
                seq: 2,
                at_ms: 2,
                body: Some(body.clone()),
            }
            .encode_to_vec();
            match hub.ingest(&mut n2, &forget) {
                Err(SessionError::Protocol(e)) => {
                    assert_eq!(e.code.as_str(), "protocol.invalid_message");
                    assert_eq!(hub.view(), before);
                    assert_eq!(hub.store().acked("n2").unwrap(), 1);
                }
                got => {
                    let (v, _) = hub.view();
                    let (n, a) = (&v.nodes["n1"], &v.agents["n1/a"]);
                    accepted.push(format!(
                        "{body:?} {got:?}: n1 forgotten={}, n1/a forgotten={} running={}",
                        n.forgotten, a.forgotten, a.running
                    ));
                }
            }
        }
        assert!(accepted.is_empty(), "accepted: {accepted:#?}");
    }

    #[test]
    fn a_dropped_connection_is_recorded_as_a_hub_event_and_survives_restart() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        let sub = hub.subscribe(None).unwrap();
        hub.node_disconnected("n1", 50).unwrap();
        assert!(!hub.view().0.nodes["n1"].online);
        let d = sub.live.try_recv().unwrap();
        assert_eq!(d.event.producer_id, RESERVED_HUB_ID);
        // A second drop gets the next hub seq, and the log stays contiguous for producer "hub".
        hub.node_disconnected("n1", 60).unwrap();
        assert_eq!(hub.store().acked(RESERVED_HUB_ID).unwrap(), 2);
        // Reopening on the same store rebuilds the same view and continues the hub's numbering.
        let live_view = hub.view();
        let store = SqliteStore::open_in_memory().unwrap();
        for e in hub.store().events_after(0, 100).unwrap() {
            store
                .append(&e.producer, e.seq, e.at_ms, &e.payload)
                .unwrap();
        }
        let again = Hub::open(store).unwrap();
        assert_eq!(again.view(), live_view);
        again.node_disconnected("n1", 70).unwrap();
        assert_eq!(again.store().acked(RESERVED_HUB_ID).unwrap(), 3);
    }

    /// ADR-0070: right after the hub opens no connection exists, so a node the log leaves online (the hub was killed with its
    /// connection open, or only an old `NodeOnline` says so) is recorded offline, once, with "last seen" from the log.
    #[test]
    fn opening_the_hub_records_nodes_the_log_leaves_online_as_offline_once() {
        use agora_protocol::v1::NodeResources;
        let store = SqliteStore::open_in_memory().unwrap();
        let put = |producer: &str, seq: u64, at_ms: u64, body: Body| {
            let e = Event {
                producer_id: producer.into(),
                seq,
                at_ms,
                body: Some(body),
            };
            store
                .append(producer, seq, at_ms, &e.encode_to_vec())
                .unwrap();
        };
        let link = |node: &str, up: bool, reason: NodeLinkReason, generation, heard| {
            Body::NodeLink(NodeLink {
                node_id: node.into(),
                up,
                reason: reason as i32,
                generation,
                last_heard_ms: heard,
            })
        };
        let started = |node: &str| {
            Body::NodeOnline(NodeOnline {
                node_id: node.into(),
                hostname: "h".into(),
                os: "linux".into(),
                build: "b".into(),
                binary: String::new(),
                retained_agent_runs: Vec::new(),
            })
        };
        // "up": its connection (generation 2) was open when the hub was killed; it was last heard at 500.
        put("up", 1, 10, started("up"));
        put(
            "hub",
            1,
            11,
            link("up", true, NodeLinkReason::Opened, 1, 11),
        );
        put(
            "hub",
            2,
            20,
            link("up", false, NodeLinkReason::Closed, 1, 19),
        );
        put(
            "hub",
            3,
            30,
            link("up", true, NodeLinkReason::Opened, 2, 30),
        );
        put(
            "up",
            2,
            500,
            Body::NodeResources(NodeResources {
                node_id: "up".into(),
                ..NodeResources::default()
            }),
        );
        // "down": its last fact is offline already.
        put("down", 1, 40, started("down"));
        put(
            "hub",
            4,
            41,
            link("down", true, NodeLinkReason::Opened, 1, 41),
        );
        put(
            "hub",
            5,
            60,
            link("down", false, NodeLinkReason::Silent, 1, 45),
        );
        // "old": seen only through a `NodeOnline` from before ADR-0070.
        put("old", 1, 70, started("old"));
        let before = store.events_after(0, 100).unwrap().len();

        let hub = Hub::open_at(store, 9_000).unwrap();
        let (view, _) = hub.view();
        for (node, seen) in [("up", 500), ("down", 45), ("old", 70)] {
            assert!(!view.nodes[node].online, "{node} is offline");
            assert_eq!(view.nodes[node].last_event_ms, seen, "{node} last seen");
        }
        let added: Vec<Event> = hub
            .store()
            .events_after(0, 100)
            .unwrap()
            .iter()
            .skip(before)
            .filter_map(decode)
            .map(|d| d.event)
            .collect();
        assert!(added
            .iter()
            .all(|e| e.producer_id == RESERVED_HUB_ID && e.at_ms == 9_000));
        // The hub's numbering continues where the log left it.
        assert_eq!(
            added.iter().map(|e| e.seq).collect::<Vec<_>>(),
            [6, 7, 8, 9]
        );
        let mut facts: Vec<(String, Option<(u64, u64)>)> = added
            .into_iter()
            .map(|e| match e.body {
                Some(Body::NodeOffline(o)) => (o.node_id, None),
                Some(Body::NodeLink(l)) => {
                    assert!(!l.up);
                    assert_eq!(l.reason, NodeLinkReason::Closed as i32);
                    (l.node_id, Some((l.generation, l.last_heard_ms)))
                }
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        facts.sort();
        assert_eq!(
            facts,
            [
                ("old".to_string(), None),
                ("old".to_string(), Some((0, 70))),
                ("up".to_string(), None),
                ("up".to_string(), Some((2, 500))),
            ]
        );
        // A rebuilt view agrees with the live one, and opening again records nothing.
        let live = hub.view();
        let store = SqliteStore::open_in_memory().unwrap();
        for e in hub.store().events_after(0, 100).unwrap() {
            store
                .append(&e.producer, e.seq, e.at_ms, &e.payload)
                .unwrap();
        }
        let again = Hub::open_at(store, 10_000).unwrap();
        assert_eq!(again.view(), live);
        assert_eq!(again.store().acked(RESERVED_HUB_ID).unwrap(), 9);
        // The next connection of "up" is a newer generation and brings it back online.
        let (_reg, _cmds, generation) = again.node_link_opened("up", Vec::new(), 10_001).unwrap();
        assert_eq!(generation, 3);
        assert!(again.view().0.nodes["up"].online);
    }

    #[test]
    fn concurrent_nodes_and_subscribers_see_every_event_once_in_order() {
        let hub = std::sync::Arc::new(hub());
        let sup = support();
        let per_node = 200u64;
        // A subscriber joins while ingestion is already running.
        let writers: Vec<_> = (0..3)
            .map(|n| {
                let hub = hub.clone();
                let sup = sup.clone();
                std::thread::spawn(move || {
                    let node = format!("n{n}");
                    let mut s = open_session(&hub, &sup, &node);
                    for i in 1..=per_node {
                        hub.ingest(&mut s, &agent(&node, i, &format!("a{i}")))
                            .unwrap();
                    }
                })
            })
            .collect();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let sub = hub.subscribe(None).unwrap();
        let (_, snap_pos) = sub.snapshot.clone().unwrap();
        for w in writers {
            w.join().unwrap();
        }
        let positions: Vec<u64> = std::iter::from_fn(|| sub.live.try_recv().ok())
            .map(|d| d.pos)
            .collect();
        // Live events continue exactly after the snapshot, one by one, through the end of the log.
        let total = 3 * per_node;
        assert_eq!(positions, (snap_pos + 1..=total).collect::<Vec<_>>());
    }

    #[test]
    fn nodes_cannot_take_the_hub_producer_id() {
        let ca = crate::ca::Ca::generate("ca").unwrap();
        let (_, csr) = crate::ca::new_device_request().unwrap();
        assert!(ca.issue_node(RESERVED_HUB_ID, &csr).is_err());
    }

    #[test]
    fn ingest_publishes_bounded_quota_timestamp_matching_store() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let sup = Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        };
        let mut session = open_session(&hub, &sup, "n1");
        let ev = Event {
            producer_id: "n1".into(),
            seq: 1,
            at_ms: 0,
            body: Some(Body::AgentQuotaObserved(
                agora_protocol::v1::AgentQuotaObserved {
                    node_id: "n1".into(),
                    tool: "claude".into(),
                    window: "5h".into(),
                    observed_at_ms: u64::MAX - 1,
                    used_percent: 20,
                    ..Default::default()
                },
            )),
        };
        hub.ingest(&mut session, &ev.encode_to_vec()).unwrap();
        let key = ("n1".to_string(), "claude".to_string(), "5h".to_string());
        let live_ts = hub.view().0.quota[&key].observed_at_ms;
        let rebuilt_ts = crate::projection::View::rebuild(hub.store())
            .unwrap()
            .0
            .quota[&key]
            .observed_at_ms;
        assert_eq!(live_ts, rebuilt_ts);
        assert!(live_ts < u64::MAX - 1);
    }

    const ROOT_0115: &str = "db6f7d0123456789abcdef0123456789abcdef01";

    /// ADR-0115: an older node's checkout and agent in `project` (in whatever case it spells it).
    fn in_project(node: &str, seq: u64, project: &str) -> Vec<Vec<u8>> {
        let ev = |seq: u64, body: Body| {
            Event {
                producer_id: node.into(),
                seq,
                at_ms: seq,
                body: Some(body),
            }
            .encode_to_vec()
        };
        vec![
            ev(
                seq,
                Body::CheckoutDiscovered(agora_protocol::v1::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    node_id: node.into(),
                    project_id: project.into(),
                    path: "/src/agora".into(),
                }),
            ),
            ev(
                seq + 1,
                Body::AgentStarted(AgentStarted {
                    agent_id: "a".into(),
                    project_id: project.into(),
                    node_id: node.into(),
                    worktree_id: "w".into(),
                    kind: "shell".into(),
                    level: 2,
                    ..Default::default()
                }),
            ),
        ]
    }

    fn board_call_0115(project: &str, tool: &str, args: &str) -> agora_protocol::v1::BoardCall {
        agora_protocol::v1::BoardCall {
            from_agent: "a".into(),
            project_id: project.into(),
            tool: tool.into(),
            arguments_json: args.into(),
            ..Default::default()
        }
    }

    /// ADR-0115: `old` (an older node, its clone's remote `…/ersinkoc/Agora`) and `new` (a newer node, which folds `…/ersinkoc/agora`).
    fn two_spellings(hub: &Hub) -> (String, String) {
        let sup = support();
        let old = format!("github.com/ersinkoc/Agora#{ROOT_0115}");
        let folded = format!("github.com/ersinkoc/agora#{ROOT_0115}");
        for (node, project) in [("old", &old), ("new", &folded)] {
            let mut s = open_session(hub, &sup, node);
            hub.ingest(&mut s, &online(node, 1)).unwrap();
            for ev in in_project(node, 2, project) {
                hub.ingest(&mut s, &ev).unwrap();
            }
        }
        (old, folded)
    }

    /// ADR-0115: a node that spells a GitHub repository in another case is in the same project as one that spells it folded, in the
    /// hub's view, its rebuilt view, board membership and the board; a command about the project reaches each in its own spelling.
    #[test]
    fn an_older_nodes_cased_project_id_is_one_project_with_a_newer_nodes() {
        let (hub, path) = hub_on_file("adr0115-one-project");
        let (old, folded) = two_spellings(&hub);
        let check = |view: &View| {
            assert_eq!(view.checkouts["old/c"].1, folded);
            assert_eq!(view.checkouts["new/c"].1, folded);
            assert_eq!(view.agents["old/a"].project_id, folded);
            assert_eq!(view.agents["new/a"].project_id, folded);
            assert_eq!(crate::board::nodes_with(view, &folded), ["new", "old"]);
            assert!(crate::board::nodes_with(view, &old).is_empty());
            assert_eq!(view.spelled_for("old", &folded), old);
            assert_eq!(view.spelled_for("new", &folded), folded);
        };
        check(&hub.view().0);
        check(&View::rebuild(hub.store()).unwrap().0);
        // One shared project: both nodes are asked to join it, by its folded id.
        let mut asked = hub.board_membership(4);
        asked.sort();
        assert_eq!(
            asked,
            [
                ("new".to_string(), folded.clone()),
                ("old".to_string(), folded.clone())
            ]
        );
        hub.board_join_settled("old", &folded);
        hub.board_join_settled("new", &folded);
        // The older node's board call names the project in its case; the newer node sees the task it made.
        let made = hub.board_call(
            "old",
            &board_call_0115(&old, "task_create", r#"{"title":"ship it"}"#),
            5,
        );
        assert!(
            matches!(
                made.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            made.verdict
        );
        let listed = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        match listed.verdict {
            crate::board::Verdict::Done { result, .. } => {
                assert!(result.to_string().contains("ship it"), "{result}");
            }
            other => panic!("{other:?}"),
        }
        let view = hub.view().0;
        assert!(view.tasks.values().all(|t| t.project_id == folded));
        assert!(!view.tasks.is_empty());
        // A command about the project, as a window sends it (folded), reaches each node in its own spelling.
        let dispatch = |node: &str| {
            let req = agora_protocol::v1::CommandRequest {
                command: Some(agora_protocol::v1::command_request::Command::TaskDispatch(
                    agora_protocol::v1::TaskDispatch {
                        project_id: folded.clone(),
                        task_id: "t".into(),
                        agent_id: "a".into(),
                        by_user: String::new(),
                        dispatch_ref: Vec::new(),
                    },
                )),
                ..Default::default()
            };
            match hub.spelled_for(node, req).command {
                Some(agora_protocol::v1::command_request::Command::TaskDispatch(d)) => d.project_id,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(dispatch("old"), old);
        assert_eq!(dispatch("new"), folded);
        let join = hub.spelled_for(
            "old",
            agora_protocol::v1::CommandRequest {
                command: Some(agora_protocol::v1::command_request::Command::BoardJoin(
                    agora_protocol::v1::BoardJoin {
                        project_id: folded.clone(),
                    },
                )),
                ..Default::default()
            },
        );
        assert!(matches!(
            join.command,
            Some(agora_protocol::v1::command_request::Command::BoardJoin(j)) if j.project_id == old
        ));
        // Stored events keep what the node sent.
        let stored = hub.store().events_after(0, 100).unwrap();
        assert!(stored.iter().any(|stored| {
            Event::decode(stored.payload.as_slice()).is_ok_and(
                |e| matches!(e.body, Some(Body::CheckoutDiscovered(c)) if c.project_id == old),
            )
        }));
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0115: once the older node updates and reports the folded id, the hub forgets its old spelling; a node that never spelled
    /// it otherwise is sent the id as given, and another host keeps its case (two projects).
    #[test]
    fn a_node_that_updates_is_sent_the_folded_id_and_other_hosts_keep_their_case() {
        let hub = hub();
        let (_, folded) = two_spellings(&hub);
        let sup = support();
        let mut s = open_session(&hub, &sup, "old");
        for ev in in_project("old", 4, &folded) {
            hub.ingest(&mut s, &ev).unwrap();
        }
        assert_eq!(hub.view().0.spelled_for("old", &folded), folded);
        assert!(hub.view().0.spellings.is_empty());
        let mut s = open_session(&hub, &sup, "self-hosted");
        hub.ingest(&mut s, &online("self-hosted", 1)).unwrap();
        for ev in in_project(
            "self-hosted",
            2,
            &format!("git.example.org/O/R#{ROOT_0115}"),
        ) {
            hub.ingest(&mut s, &ev).unwrap();
        }
        let view = hub.view().0;
        assert_eq!(
            view.checkouts["self-hosted/c"].1,
            format!("git.example.org/O/R#{ROOT_0115}")
        );
        assert!(
            crate::board::nodes_with(&view, &format!("git.example.org/o/r#{ROOT_0115}")).is_empty()
        );
    }

    /// ADR-0115: a board an older hub stored under the project's spelling in another case is the folded project's board after the
    /// update, and is stored again under the folded id (the old record stays for a downgrade).
    #[test]
    fn a_board_stored_under_an_older_spelling_is_found() {
        let (hub, path) = hub_on_file("adr0115-old-board");
        let (old, folded) = two_spellings(&hub);
        hub.store()
            .set_setting(
                &format!("board.{old}"),
                br#"{"next": 2, "tasks": [{"id": "t-1", "title": "kept from before", "detail": "", "depends_on": [], "done": false, "owner": null, "summary": ""}], "leases": []}"#,
            )
            .unwrap();
        hub.board_join_settled("old", &folded);
        hub.board_join_settled("new", &folded);
        let listed = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        match listed.verdict {
            crate::board::Verdict::Done { result, .. } => {
                assert!(result.to_string().contains("kept from before"), "{result}");
            }
            other => panic!("{other:?}"),
        }
        let again = hub
            .store()
            .setting(&format!("board.{folded}"))
            .unwrap()
            .unwrap();
        assert!(String::from_utf8_lossy(&again).contains("kept from before"));
        assert!(hub
            .store()
            .setting(&format!("board.{old}"))
            .unwrap()
            .is_some());
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0115: an older hub kept a board per spelling. Every one is merged into the folded project's board once (an id taken twice
    /// gets a new one, its dependency follows), stored under the folded id, and a restarted hub does not add them again.
    #[test]
    fn every_board_stored_under_an_older_spelling_is_merged_once() {
        let (hub, path) = hub_on_file("adr0115-many-boards");
        let (old, folded) = two_spellings(&hub);
        let upper = format!("github.com/ERSINKOC/AGORA#{ROOT_0115}");
        let sup = support();
        let mut s = open_session(&hub, &sup, "older");
        hub.ingest(&mut s, &online("older", 1)).unwrap();
        for ev in in_project("older", 2, &upper) {
            hub.ingest(&mut s, &ev).unwrap();
        }
        let task = |id: &str, title: &str, deps: &[&str]| serde_json::json!({"id": id, "title": title, "detail": "", "depends_on": deps, "done": false, "owner": null, "summary": ""});
        let board = |tasks: Vec<serde_json::Value>| {
            serde_json::json!({"next": 3, "tasks": tasks, "leases": []}).to_string()
        };
        let put = |spelling: &str, text: String| {
            hub.store()
                .set_setting(&format!("board.{spelling}"), text.as_bytes())
                .unwrap();
        };
        put(&folded, board(vec![task("t-1", "folded one", &[])]));
        put(&old, board(vec![task("t-1", "cased one", &[])]));
        put(
            &upper,
            board(vec![
                task("t-1", "upper one", &[]),
                task("t-2", "upper two", &["t-1"]),
            ]),
        );
        for n in ["old", "new", "older"] {
            hub.board_join_settled(n, &folded);
        }
        let list = |hub: &Hub| -> serde_json::Value {
            match hub
                .board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6)
                .verdict
            {
                crate::board::Verdict::Done { result, .. } => {
                    serde_json::from_str(result["content"][0]["text"].as_str().unwrap_or("null"))
                        .unwrap()
                }
                other => panic!("{other:?}"),
            }
        };
        let titles = |v: &serde_json::Value| -> Vec<String> {
            let mut t: Vec<String> = v
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["title"].as_str().unwrap().to_string())
                .collect();
            t.sort();
            t
        };
        let first = list(&hub);
        assert_eq!(
            titles(&first),
            ["cased one", "folded one", "upper one", "upper two"],
            "{first}"
        );
        let ids: std::collections::BTreeSet<&str> = first
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["task_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), 4, "{first}");
        let two = first
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["title"] == "upper two")
            .unwrap();
        let one = first
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["title"] == "upper one")
            .unwrap();
        assert_eq!(two["depends_on"][0], one["task_id"], "{first}");
        assert!(hub
            .store()
            .setting(&format!("board.{old}"))
            .unwrap()
            .is_some());
        drop(hub);
        // Restarted: the merged board is read back under the folded id, and the older ones are not added again.
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let mut links = Vec::new();
        for n in ["old", "new", "older"] {
            links.push(hub.node_link_opened(n, Vec::new(), 7).unwrap());
            hub.board_join_settled(n, &folded);
        }
        let again = list(&hub);
        assert_eq!(titles(&again), titles(&first), "{again}");
        drop(hub);
        remove_db(&path);
    }

    /// F1821 (ADR-0115): an older hub stored a board under each spelling it saw, and recorded each with its own `TaskChanged`. Every
    /// one is merged, not only the spelling it named last: a spelling no node reports any more is found by the hub's own records.
    #[test]
    fn every_spelling_the_older_hub_recorded_is_merged() {
        use crate::store::EventStore;
        let (hub, path) = hub_on_file("f1821-hub-spellings");
        let (_, folded) = two_spellings(&hub);
        // Spellings no node reports now: only the older hub's own board facts name them, the second one last.
        let first = format!("github.com/Ersinkoc/agora#{ROOT_0115}");
        let last = format!("github.com/ERSINKOC/AGORA#{ROOT_0115}");
        let mut seq = hub.store().acked(RESERVED_HUB_ID).unwrap();
        for (project, task) in [(&first, "t-first"), (&last, "t-last")] {
            seq += 1;
            let e = Event {
                producer_id: RESERVED_HUB_ID.into(),
                seq,
                at_ms: seq,
                body: Some(Body::TaskChanged(agora_protocol::v1::TaskChanged {
                    task_id: task.into(),
                    project_id: project.clone(),
                    title: task.into(),
                    ..Default::default()
                })),
            };
            hub.store()
                .append(RESERVED_HUB_ID, seq, seq, &e.encode_to_vec())
                .unwrap();
        }
        for (project, title) in [(&first, "first one"), (&last, "last one")] {
            hub.store()
                .set_setting(
                    &format!("board.{project}"),
                    board_text(&[("t-1", title, None)]).as_bytes(),
                )
                .unwrap();
        }
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let mut links = Vec::new();
        for n in ["old", "new"] {
            links.push(hub.node_link_opened(n, Vec::new(), 7).unwrap());
            hub.board_join_settled(n, &folded);
        }
        assert_eq!(listed_titles(&hub, &folded), ["first one", "last one"]);
        drop(links);
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0115 board, as an older hub stored it.
    fn board_text(tasks: &[(&str, &str, Option<&str>)]) -> String {
        let tasks: Vec<serde_json::Value> = tasks
            .iter()
            .map(|(id, title, owner)| serde_json::json!({"id": id, "title": title, "detail": "", "depends_on": [], "done": false, "owner": owner, "summary": ""}))
            .collect();
        serde_json::json!({"next": 3, "tasks": tasks, "leases": []}).to_string()
    }

    /// The titles `task_list` gives for `project` on `hub`, sorted.
    fn listed_titles(hub: &Hub, project: &str) -> Vec<String> {
        match hub
            .board_call("new", &board_call_0115(project, "task_list", "{}"), 6)
            .verdict
        {
            crate::board::Verdict::Done { result, .. } => {
                let v: serde_json::Value =
                    serde_json::from_str(result["content"][0]["text"].as_str().unwrap_or("null"))
                        .unwrap();
                let mut t: Vec<String> = v
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|t| t["title"].as_str().unwrap().to_string())
                    .collect();
                t.sort();
                t
            }
            other => panic!("{other:?}"),
        }
    }

    /// The ADR-0115 merge scenario of the tests below: the folded board's `t-1` and `t-2`, and the older spelling's `t-1`, claimed by
    /// `old/a`. The hub is opened again on its file, so the agents are still running and their nodes did not start again since (a
    /// node that did lost its agents, and their claims go back as the board loads); the machines in `linked` connect.
    fn merge_scenario(
        name: &str,
        linked: &[&str],
    ) -> (
        Hub,
        std::path::PathBuf,
        String,
        Vec<crate::router::Registration>,
    ) {
        let (hub, path) = hub_on_file(name);
        let (old, folded) = two_spellings(&hub);
        let put = |spelling: &str, text: String| {
            hub.store()
                .set_setting(&format!("board.{spelling}"), text.as_bytes())
                .unwrap();
        };
        put(
            &folded,
            board_text(&[("t-1", "folded one", None), ("t-2", "folded two", None)]),
        );
        put(&old, board_text(&[("t-1", "cased one", Some("old/a"))]));
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let mut links = Vec::new();
        for n in linked {
            links.push(hub.node_link_opened(n, Vec::new(), 5).unwrap().0);
        }
        for n in ["old", "new"] {
            hub.board_join_settled(n, &folded);
        }
        (hub, path, folded, links)
    }

    /// #1150 (ADR-0115 notes 1 and 2): merging an older hub's boards tells the window of each task given a new id and of the task
    /// that kept the id (it showed both boards' `t-1` as one), and tells the owner of a moved task its new id (`task_moved`, as after
    /// a join), once.
    #[test]
    fn a_board_merge_restates_the_tasks_it_renamed_and_tells_their_owners() {
        let (hub, path, folded, links) = merge_scenario("adr0115-merge-events", &["old", "new"]);
        let first = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        let view = hub.view().0;
        let task = |title: &str| {
            view.tasks
                .iter()
                .find(|(_, t)| t.title == title)
                .map(|(k, t)| (k.clone(), t.owner.clone()))
        };
        assert_eq!(
            task("folded one"),
            Some((format!("{folded}/t-1"), String::new())),
            "{:?}",
            view.tasks
        );
        let (moved_key, owner) = task("cased one").expect("the moved task is shown");
        assert_eq!(owner, "old/a", "its owner keeps it under its new id");
        let moved = moved_key
            .strip_prefix(&format!("{folded}/"))
            .unwrap()
            .to_string();
        assert_ne!(moved, "t-1");
        assert!(
            task("folded two").is_none(),
            "a task whose id no other board had is not restated"
        );
        assert_eq!(
            first.notices,
            [crate::board::Notice {
                to_node: "old".into(),
                to_agent: "a".into(),
                body: serde_json::json!({"board": "task_moved", "from": "t-1", "to": moved})
                    .to_string(),
            }]
        );
        let again = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 7);
        assert!(again.notices.is_empty());
        assert!(hub.take_owed_notices("old").is_empty());
        drop(links);
        drop(hub);
        remove_db(&path);
    }

    /// #1150 (review of #1223, H2): after a hub start, the merge runs at the first board call, often before every machine is back. A
    /// notice for an agent whose machine is not connected is kept and given when it connects, once; nothing is sent to it before.
    #[test]
    fn a_board_merge_notice_for_a_machine_not_connected_waits_for_it() {
        let (hub, path, folded, mut links) = merge_scenario("adr0115-merge-owed", &["new"]);
        let first = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        assert!(first.notices.is_empty(), "{:?}", first.notices);
        links.push(hub.node_link_opened("old", Vec::new(), 7).unwrap().0);
        let owed = hub.take_owed_notices("old");
        assert_eq!(owed.len(), 1, "{owed:?}");
        assert_eq!(
            (owed[0].to_node.as_str(), owed[0].to_agent.as_str()),
            ("old", "a")
        );
        assert!(owed[0].body.contains("task_moved"), "{}", owed[0].body);
        assert!(hub.take_owed_notices("old").is_empty(), "given once");
        drop(links);
        drop(hub);
        remove_db(&path);
    }

    /// #1150: a notice owed to a machine that is not connected is stored with the merge that made it (the merge never runs again to
    /// make it twice), so a hub that restarts before the machine is back still gives it, once. Forgetting the machine drops them.
    #[test]
    fn a_board_merge_notice_owed_to_a_machine_outlives_a_hub_restart() {
        let (hub, path, folded, links) = merge_scenario("adr0115-merge-owed-restart", &["new"]);
        let first = hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        assert!(first.notices.is_empty(), "{:?}", first.notices);
        drop(links);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let link = hub.node_link_opened("old", Vec::new(), 7).unwrap().0;
        let owed = hub.take_owed_notices("old");
        assert_eq!(owed.len(), 1, "{owed:?}");
        assert_eq!(
            (owed[0].to_node.as_str(), owed[0].to_agent.as_str()),
            ("old", "a")
        );
        assert!(owed[0].body.contains("task_moved"), "{}", owed[0].body);
        assert!(hub.take_owed_notices("old").is_empty(), "given once");
        assert_eq!(
            hub.store().setting("board-notices.old").unwrap(),
            None,
            "given notices leave no row"
        );
        drop(link);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert!(
            hub.take_owed_notices("old").is_empty(),
            "given once, across restarts too"
        );
        drop(hub);
        remove_db(&path);

        // A machine forgotten before it came back is owed nothing.
        let (hub, path, folded, links) = merge_scenario("adr0115-merge-owed-forget", &["new"]);
        hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 6);
        hub.forget_node("old", false, 7).unwrap();
        drop(links);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert!(hub.take_owed_notices("old").is_empty());
        assert_eq!(hub.store().setting("board-notices.old").unwrap(), None);
        drop(hub);
        remove_db(&path);

        // Review of #1234: a merge after the machine was forgotten owes its agents nothing (they are not counted as running).
        let (hub, path, folded, links) = merge_scenario("adr0115-merge-forgot-first", &["new"]);
        hub.forget_node("old", false, 6).unwrap();
        hub.board_call("new", &board_call_0115(&folded, "task_list", "{}"), 7);
        assert_eq!(hub.store().setting("board-notices.old").unwrap(), None);
        drop(links);
        drop(hub);
        remove_db(&path);
    }

    /// #1150 (ADR-0115 note 3): the merged board and its `board-merged.<spelling>` markers are stored together. When the store
    /// refuses the markers, the folded board is used alone (nothing of the merge is stored), a change made meanwhile is kept, and the
    /// next start merges once: no task is added twice, none is lost.
    #[test]
    fn a_board_merge_whose_markers_are_refused_never_adds_tasks_twice() {
        let (hub, path) = hub_on_file("adr0115-merge-markers");
        let (old, folded) = two_spellings(&hub);
        for (spelling, title) in [(&folded, "folded one"), (&old, "cased one")] {
            hub.store()
                .set_setting(
                    &format!("board.{spelling}"),
                    board_text(&[("t-1", title, None)]).as_bytes(),
                )
                .unwrap();
        }
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch(
                "CREATE TRIGGER no_markers BEFORE INSERT ON settings WHEN NEW.key LIKE 'board-merged.%'
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        for n in ["old", "new"] {
            hub.board_join_settled(n, &folded);
        }
        assert_eq!(listed_titles(&hub, &folded), ["folded one"]);
        let made = hub.board_call(
            "new",
            &board_call_0115(&folded, "task_create", r#"{"title": "made meanwhile"}"#),
            7,
        );
        assert!(
            matches!(
                made.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "{:?}",
            made.verdict
        );
        other.execute_batch("DROP TRIGGER no_markers;").unwrap();
        drop(other);
        drop(hub);
        for _ in 0..2 {
            let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
            for n in ["old", "new"] {
                let _ = hub.node_link_opened(n, Vec::new(), 8).unwrap();
                hub.board_join_settled(n, &folded);
            }
            assert_eq!(
                listed_titles(&hub, &folded),
                ["cased one", "folded one", "made meanwhile"]
            );
        }
        remove_db(&path);
    }

    /// A hub on a file, another connection to the same file (what another process is: `agora hub login`, the front door, `agora hub
    /// code`), and a cleanup.
    fn hub_on_file(name: &str) -> (Hub, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("agora-hub-{name}-{}.db", std::process::id()));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
        (Hub::open(SqliteStore::open(&path).unwrap()).unwrap(), path)
    }

    fn remove_db(path: &std::path::Path) {
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
    }

    fn call_task_board(
        hub: &Hub,
        node: &str,
        tool: &str,
        args: serde_json::Value,
    ) -> crate::board::Answer {
        hub.board_call(
            node,
            &agora_protocol::v1::BoardCall {
                from_agent: "a".into(),
                project_id: "p".into(),
                tool: tool.into(),
                arguments_json: args.to_string(),
                ..Default::default()
            },
            crate::server::now_ms(),
        )
    }

    fn board_result(answer: crate::board::Answer) -> serde_json::Value {
        let crate::board::Verdict::Done {
            result,
            is_error: false,
        } = answer.verdict
        else {
            panic!("board refused: {:?}", answer.verdict);
        };
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    fn stage_handoff(hub: &Hub, caps: Vec<String>) -> (String, Vec<crate::router::Registration>) {
        let support = support();
        let mut links = Vec::new();
        for (index, node) in ["giver", "receiver"].into_iter().enumerate() {
            let (registration, _, _) = hub.node_link_opened(node, caps.clone(), 10).unwrap();
            links.push(registration);
            let mut session = open_session(hub, &support, node);
            let mut started = Event::decode(agent(node, 1, "a").as_slice()).unwrap();
            let Some(Body::AgentStarted(a)) = started.body.as_mut() else {
                panic!("expected an agent start");
            };
            a.run_id = vec![index as u8 + 1; 16];
            hub.ingest(&mut session, &started.encode_to_vec()).unwrap();
        }
        let task = board_result(call_task_board(
            hub,
            "giver",
            "task_create",
            serde_json::json!({"title": "handoff"}),
        ));
        let id = task["task_id"].as_str().unwrap().to_string();
        board_result(call_task_board(
            hub,
            "giver",
            "task_claim",
            serde_json::json!({"task_id": id}),
        ));
        (id, links)
    }

    fn transfer(hub: &Hub, id: &str) -> crate::board::Answer {
        call_task_board(
            hub,
            "giver",
            "handoff",
            serde_json::json!({
                "to": "receiver/a", "task_id": id, "summary": "context", "refs": ["commit"]
            }),
        )
    }

    fn emit_node_event(hub: &Hub, node: &str, seq: u64, body: Body) {
        let support = support();
        let mut session = open_session(hub, &support, node);
        hub.ingest(
            &mut session,
            &Event {
                producer_id: node.into(),
                seq,
                at_ms: crate::server::now_ms(),
                body: Some(body),
            }
            .encode_to_vec(),
        )
        .unwrap();
    }

    #[test]
    fn subtasks_obey_board_capability_scope_limits_and_replay() {
        use agora_mesh::mcp::SUBTASK_TOOL;
        use agora_protocol::handshake::BOARD_SUBTASKS_V1;
        use serde_json::json;

        let (hub, path) = hub_on_file("board-subtasks");
        let (root, _links) = stage_handoff(&hub, vec![BOARD_SUBTASKS_V1.into()]);
        let create = |hub: &Hub, node: &str, parent: &str, title: &str| {
            call_task_board(
                hub,
                node,
                SUBTASK_TOOL,
                json!({"parent_task_id": parent, "title": title}),
            )
        };
        let error = |answer: crate::board::Answer| {
            let crate::board::Verdict::Done {
                result,
                is_error: true,
            } = answer.verdict
            else {
                panic!("expected a board refusal: {:?}", answer.verdict);
            };
            agora_mesh::mcp::tool_result_value(&result).unwrap()
        };

        let before = hub.view().1;
        assert_eq!(
            error(create(&hub, "giver", &root, "disabled"))["error"]["code"],
            "board.subtasks_unavailable"
        );
        assert_eq!(hub.view().1, before);
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(15).unwrap();

        let (_old_link, _commands, _) = hub.node_link_opened("receiver", Vec::new(), 16).unwrap();
        let before = hub.view().1;
        assert_eq!(
            error(create(&hub, "receiver", &root, "old node"))["error"]["code"],
            "board.subtasks_unavailable"
        );
        let (_link, _commands, _) = hub
            .node_link_opened("receiver", vec![BOARD_SUBTASKS_V1.into()], 17)
            .unwrap();
        assert!(before < hub.view().1, "the replacement is recorded");
        let before = hub.view().1;
        assert_eq!(
            error(create(&hub, "giver", "t-99999", "absent parent"))["error"]["code"],
            "task.not_found"
        );
        assert_eq!(hub.view().1, before);

        let child = board_result(create(&hub, "receiver", &root, "child"))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let grandchild = board_result(create(&hub, "giver", &child, "grandchild"))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let after_family = hub.view().1;
        let too_deep = error(create(&hub, "giver", &grandchild, "too deep"));
        assert_eq!(too_deep["error"]["code"], "task.subtask_limit");
        assert_eq!(too_deep["error"]["params"]["limit"], 3);
        assert_eq!(hub.view().1, after_family);

        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch("CREATE TRIGGER refuse_child BEFORE INSERT ON settings WHEN NEW.key = 'board.p' BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
        let failed = create(&hub, "giver", &root, "disk refused");
        assert!(
            matches!(failed.verdict, crate::board::Verdict::Invalid(e) if e.code == agora_protocol::ErrorCode::Internal)
        );
        assert_eq!(hub.view().1, after_family);
        connection
            .execute_batch("DROP TRIGGER refuse_child;")
            .unwrap();
        drop(connection);

        for _ in 1..49 {
            board_result(create(&hub, "giver", &root, "sibling"));
        }
        let before_finish = hub.view().1;
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| create(&hub, "giver", &root, "last slot one"));
            let b = scope.spawn(|| create(&hub, "receiver", &root, "last slot two"));
            (a.join().unwrap(), b.join().unwrap())
        });
        let refused = match (&a.verdict, &b.verdict) {
            (
                crate::board::Verdict::Done {
                    is_error: false, ..
                },
                _,
            ) => b,
            (
                _,
                crate::board::Verdict::Done {
                    is_error: false, ..
                },
            ) => a,
            _ => panic!("one creation must succeed"),
        };
        let limit = error(refused);
        assert_eq!(limit["error"]["code"], "task.subtask_limit");
        assert_eq!(limit["error"]["params"]["limit"], 50);
        assert_eq!(hub.view().1, before_finish + 2);
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let replay = hub.subscribe(Some(before_finish)).unwrap();
        let task_events: Vec<_> = replay
            .backlog
            .iter()
            .filter_map(|d| d.event.body.as_ref())
            .filter(|body| matches!(body, Body::TaskChanged(_) | Body::TaskParentLinked(_)))
            .collect();
        assert!(
            matches!(&task_events[..], [Body::TaskChanged(task), Body::TaskParentLinked(link)]
            if link.task_id == task.task_id && link.parent_task_id == root)
        );
        let (view, pos) = hub.view();
        assert_eq!(
            view.tasks[&format!("p/{child}")].parent_task_id.as_deref(),
            Some(root.as_str())
        );
        let snapshot = crate::server::snapshot_of(&view, pos);
        assert_eq!(
            snapshot
                .tasks
                .iter()
                .filter(|t| t.parent_task_id.as_deref() == Some(root.as_str()))
                .count(),
            50
        );
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|node| {
                hub.board_join_settled(node, "p");
                hub.node_link_opened(node, vec![BOARD_SUBTASKS_V1.into()], 20)
                    .unwrap()
            })
            .collect();
        let listed = board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            json!({"task_id": grandchild}),
        ));
        assert_eq!(listed[0]["parent_task_id"], child);
        assert!(listed[0]["owner"].is_null());

        let support = support();
        let mut session = open_session(&hub, &support, "giver");
        let forged = Event {
            producer_id: "giver".into(),
            seq: 2,
            at_ms: 25,
            body: Some(Body::TaskParentLinked(
                agora_protocol::v1::TaskParentLinked {
                    project_id: "p".into(),
                    task_id: child.clone(),
                    parent_task_id: grandchild,
                },
            )),
        };
        assert!(hub.ingest(&mut session, &forged.encode_to_vec()).is_err());
        assert_eq!(
            hub.view().0.tasks[&format!("p/{child}")]
                .parent_task_id
                .as_deref(),
            Some(root.as_str())
        );
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0130: an accepted report on a project whose channel notices are on keeps one notice (a retry adds none), records a content-free
    /// hint, and the owner reads it in a page; a returned report keeps none, and the settings say whether notices are written.
    #[test]
    fn a_dispatchers_notice_comes_only_from_a_verified_claim_of_their_own_dispatch() {
        use agora_protocol::handshake::TASK_DISPATCH_REF_V1;
        use serde_json::json;
        use v1::{
            PersonalNoticesPage, ProjectNoticesSettingsSet, TaskReviewDecide, TaskReviewDecision,
        };
        let (hub, path) = hub_on_file("dispatcher-notice");
        let (_task, _links) = stage_handoff(&hub, vec![TASK_DISPATCH_REF_V1.into()]);
        hub.project_notices_set(&ProjectNoticesSettingsSet {
            project_id: "p".into(),
            dispatcher: true,
            channel: String::new(),
        })
        .unwrap();
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(20).unwrap();
        let create = |title: &str| {
            board_result(call_task_board(
                &hub,
                "receiver",
                "task_create",
                json!({ "title": title }),
            ))["task_id"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let dispatch = |task: &str, node: &str| {
            let mut req = v1::CommandRequest {
                target_node: node.into(),
                command: Some(v1::command_request::Command::TaskDispatch(
                    v1::TaskDispatch {
                        project_id: "p".into(),
                        task_id: task.into(),
                        agent_id: "a".into(),
                        by_user: String::new(),
                        dispatch_ref: vec![1, 2, 3],
                    },
                )),
                ..Default::default()
            };
            let r = hub.issue_dispatch_ref("eda", &mut req);
            let Some(v1::command_request::Command::TaskDispatch(d)) = req.command else {
                unreachable!()
            };
            (d.dispatch_ref, r)
        };
        let claim = |task: &str, run: u8, reference: &[u8]| {
            board_result(hub.board_call(
                "receiver",
                &v1::BoardCall {
                    from_agent: "a".into(),
                    project_id: "p".into(),
                    tool: "task_claim".into(),
                    arguments_json: json!({ "task_id": task }).to_string(),
                    from_run_id: vec![run; 16],
                    dispatch_ref: reference.to_vec(),
                    ..Default::default()
                },
                crate::server::now_ms(),
            ));
        };
        let report = |task: &str| {
            board_result(call_task_board(
                &hub,
                "receiver",
                "task_complete",
                json!({"task_id": task, "summary": "done"}),
            ));
        };
        let decide = |task: &str, decision: TaskReviewDecision, at: u64| {
            hub.task_review_decide(
                "owner",
                &TaskReviewDecide {
                    project_id: "p".into(),
                    task_id: task.into(),
                    report_revision: 1,
                    decision: decision as i32,
                },
                at,
            )
            .unwrap();
        };
        let page = |user: &str, grants: Option<&[&str]>| {
            let grants = grants.map(|g| {
                g.iter()
                    .map(|s| s.to_string())
                    .collect::<std::collections::BTreeSet<_>>()
            });
            hub.personal_notices_page(
                user,
                grants.as_ref(),
                &PersonalNoticesPage {
                    limit: 50,
                    ..Default::default()
                },
                40,
            )
            .unwrap()
            .notices
        };
        let provenance = |task: &str| crate::dispatch_ref::get(hub.store(), "p", task).unwrap();

        // The client's own value is replaced; a node that does not carry references gets none.
        let first = create("first");
        let (absent, none) = dispatch(&first, "nobody");
        assert!(absent.is_empty() && none.is_none());
        let (written, reference) = dispatch(&first, "receiver");
        let reference = reference.unwrap();
        assert_eq!(written, reference);
        assert_eq!(reference.len(), crate::dispatch_ref::REF_LEN);
        // The claim records the person, unverified until the node's answer says the dispatch was done.
        claim(&first, 2, &reference);
        let p = provenance(&first).unwrap();
        assert_eq!(
            (p.user.as_str(), p.agent.as_str(), p.run, p.verified),
            ("eda", "receiver/a", [2; 16], false)
        );
        hub.dispatch_answered(&reference, true);
        assert!(provenance(&first).unwrap().verified);
        report(&first);
        assert_eq!(hub.personal_hint("eda"), 0);
        decide(&first, TaskReviewDecision::Accept, 30);
        let mine = page("eda", None);
        assert_eq!(mine.len(), 1);
        assert_eq!(
            (
                mine[0].task_id.as_str(),
                mine[0].report_revision,
                mine[0].accepted_ms
            ),
            (first.as_str(), 1, 30)
        );
        assert_eq!(
            hub.personal_hint("eda"),
            1,
            "the recipient's windows are told"
        );
        assert!(
            page("someone-else", None).is_empty(),
            "only the recipient's own"
        );
        assert_eq!(
            page("eda", Some(&["receiver/p"])).len(),
            1,
            "a member who can read the project"
        );
        assert!(
            page("eda", Some(&["receiver/q"])).is_empty(),
            "access lost: left out"
        );
        assert!(provenance(&first).is_none(), "spent");

        // A forged reference, the wrong run, and a dispatch the node did not carry out record nothing (the claim still stands).
        let forged = create("forged");
        let (_, _) = dispatch(&forged, "receiver");
        claim(&forged, 2, &[7; crate::dispatch_ref::REF_LEN]);
        assert!(provenance(&forged).is_none());
        let wrong_run = create("wrong run");
        let (_, r) = dispatch(&wrong_run, "receiver");
        claim(&wrong_run, 9, &r.unwrap());
        assert!(provenance(&wrong_run).is_none());
        let failed = create("failed");
        let (_, r) = dispatch(&failed, "receiver");
        let r = r.unwrap();
        claim(&failed, 2, &r);
        assert!(provenance(&failed).is_some());
        hub.dispatch_answered(&r, false);
        assert!(provenance(&failed).is_none());
        // A returned report: the claim's provenance goes with it, and an acceptance after a new plain claim tells nobody.
        let returned = create("returned");
        let (_, r) = dispatch(&returned, "receiver");
        let r = r.unwrap();
        claim(&returned, 2, &r);
        hub.dispatch_answered(&r, true);
        report(&returned);
        decide(&returned, TaskReviewDecision::Return, 31);
        assert!(provenance(&returned).is_none());
        assert_eq!(page("eda", None).len(), 1);
        assert_eq!(hub.personal_hint("eda"), 1);
        drop(hub);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_accepted_report_leaves_one_channel_notice_and_a_hint() {
        use serde_json::json;
        use v1::{
            ProjectNoticesPage, ProjectNoticesSettingsSet, TaskReviewDecide, TaskReviewDecision,
        };
        let (hub, path) = hub_on_file("channel-notice");
        let (_task, _links) = stage_handoff(&hub, Vec::new());
        let set = ProjectNoticesSettingsSet {
            project_id: "p".into(),
            dispatcher: false,
            channel: "#dev".into(),
        };
        assert_eq!(
            hub.project_notices_set(&ProjectNoticesSettingsSet {
                channel: "dev".into(),
                ..set.clone()
            })
            .unwrap_err()
            .code,
            agora_protocol::ErrorCode::ProtocolInvalidMessage
        );
        hub.project_notices_set(&set).unwrap();
        let before = hub.project_notices_get("p").unwrap();
        assert_eq!(
            (
                before.channel.as_str(),
                before.active,
                before.inactive_reason.as_str()
            ),
            ("#dev", false, "review_off")
        );
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(20).unwrap();
        assert!(hub.project_notices_get("p").unwrap().active);
        let task = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            json!({"title":"notice me"}),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let submit = || {
            board_result(call_task_board(
                &hub,
                "receiver",
                "task_claim",
                json!({"task_id": task}),
            ));
            board_result(call_task_board(
                &hub,
                "receiver",
                "task_complete",
                json!({"task_id": task, "summary": "done"}),
            ));
        };
        let decide = |revision, decision: TaskReviewDecision| TaskReviewDecide {
            project_id: "p".into(),
            task_id: task.clone(),
            report_revision: revision,
            decision: decision as i32,
        };
        let page = |hub: &Hub| {
            hub.project_notices_page(
                &ProjectNoticesPage {
                    project_id: "p".into(),
                    limit: 50,
                    ..Default::default()
                },
                30,
            )
            .unwrap()
        };
        let hints = |hub: &Hub| {
            hub.store()
                .events_after(0, 100_000)
                .unwrap()
                .into_iter()
                .filter_map(|stored| Event::decode(stored.payload.as_slice()).ok())
                .filter(|e| matches!(&e.body, Some(Body::ProjectNoticesChanged(c)) if c.project_id == "p"))
                .count()
        };
        submit();
        hub.task_review_decide("owner", &decide(1, TaskReviewDecision::Return), 21)
            .unwrap();
        assert!(
            page(&hub).notices.is_empty(),
            "a returned report keeps none"
        );
        submit();
        hub.task_review_decide("owner", &decide(2, TaskReviewDecision::Accept), 22)
            .unwrap();
        hub.task_review_decide("owner", &decide(2, TaskReviewDecision::Accept), 23)
            .unwrap();
        let got = page(&hub);
        assert_eq!(got.notices.len(), 1);
        let n = &got.notices[0];
        assert_eq!(
            (
                n.task_id.as_str(),
                n.report_revision,
                n.accepted_ms,
                n.channel.as_str()
            ),
            (task.as_str(), 2, 22, "#dev")
        );
        assert_eq!(hints(&hub), 1);
        drop(hub);
        let _ = std::fs::remove_file(&path);
    }

    /// ADR-0131 step 1: the owner's pickup settings say why pickups are off, and the owner's mark on an open task is the hub's fact,
    /// kept by the view (also after a restart), carried by the snapshot, recorded once, and refused on a task that is not open.
    #[test]
    fn the_owner_marks_an_open_task_for_pickup_and_the_settings_say_why_it_is_off() {
        use agora_protocol::ErrorCode;
        use serde_json::json;
        use v1::{TaskPickupEligibleSet, TaskPickupSettingsSet};
        let (hub, path) = hub_on_file("task-pickup");
        let (_task, _links) = stage_handoff(&hub, Vec::new());
        let set = TaskPickupSettingsSet {
            project_id: "p".into(),
            enabled: true,
            node_ids: vec!["receiver".into()],
            agent_kinds: vec!["fake".into()],
        };
        assert_eq!(
            hub.task_pickup_set(&TaskPickupSettingsSet {
                node_ids: vec!["a/b".into()],
                ..set.clone()
            })
            .unwrap_err()
            .code,
            ErrorCode::ProtocolInvalidMessage
        );
        hub.task_pickup_set(&set).unwrap();
        let off = hub.task_pickup_get("p").unwrap();
        assert_eq!(
            (off.enabled, off.active, off.inactive_reason.as_str()),
            (true, false, "review_off")
        );
        let task = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            json!({"title":"take me"}),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let mark = |eligible: bool, task: &str| TaskPickupEligibleSet {
            project_id: "p".into(),
            task_id: task.into(),
            eligible,
        };
        assert_eq!(
            hub.task_pickup_eligible_set(&mark(true, &task), 30)
                .unwrap_err()
                .code,
            ErrorCode::TaskNotFound,
            "only on a Review-enabled board"
        );
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(31).unwrap();
        let on = hub.task_pickup_get("p").unwrap();
        assert_eq!((on.active, on.inactive_reason.as_str()), (true, ""));
        assert_eq!(
            hub.task_pickup_eligible_set(&mark(true, "nope"), 32)
                .unwrap_err()
                .code,
            ErrorCode::TaskNotFound
        );
        hub.task_pickup_eligible_set(&mark(true, &task), 33)
            .unwrap();
        hub.task_pickup_eligible_set(&mark(true, &task), 34)
            .unwrap();
        let marks = |hub: &Hub| {
            hub.store()
                .events_after(0, 100_000)
                .unwrap()
                .into_iter()
                .filter_map(|stored| Event::decode(stored.payload.as_slice()).ok())
                .filter(
                    |e| matches!(&e.body, Some(Body::TaskPickupEligible(m)) if m.project_id == "p"),
                )
                .count()
        };
        assert_eq!(
            marks(&hub),
            1,
            "asking for what is already so records nothing"
        );
        let key = format!("p/{task}");
        let (view, pos) = hub.view();
        assert!(view.tasks[&key].pickup_eligible);
        let snap = crate::server::snapshot_of(&view, pos);
        assert!(snap
            .tasks
            .iter()
            .any(|t| t.task_id == task && t.pickup_eligible));
        // A claimed task cannot be marked; the mark already made stays until the owner clears it.
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            json!({"task_id": task}),
        ));
        let other = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            json!({"title":"claimed"}),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            json!({"task_id": other}),
        ));
        assert_eq!(
            hub.task_pickup_eligible_set(&mark(true, &other), 35)
                .unwrap_err()
                .code,
            ErrorCode::TaskNotOpen
        );
        assert!(
            hub.view().0.tasks[&key].pickup_eligible,
            "a claim keeps the mark"
        );
        hub.task_pickup_eligible_set(&mark(false, &task), 36)
            .unwrap();
        assert!(!hub.view().0.tasks[&key].pickup_eligible);
        hub.task_pickup_eligible_set(&mark(true, &other), 37)
            .unwrap_err();
        drop(hub);
        let reopened = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert!(
            !reopened.view().0.tasks[&key].pickup_eligible,
            "the view after a restart is the log's"
        );
        assert_eq!(marks(&reopened), 2);
        drop(reopened);
        let _ = std::fs::remove_file(&path);
    }

    /// ADR-0131 step 2: `task_take_next` at the hub. The run is the calling node's own (another node naming it is `unknown_run`), the
    /// owner's settings decide, the first marked open task in creation order is claimed with a `TaskPickedUp` and an outcome row in one
    /// transaction, a retry of the same sequence gets the same answer, an older one is stale, 0 recovers, a run that holds a claim gets
    /// it back, and the limits and the capability are kept.
    #[test]
    fn an_idle_run_takes_the_next_marked_task_once_and_only_for_itself() {
        use agora_protocol::handshake::BOARD_TAKE_NEXT_V1;
        use serde_json::json;
        use v1::{TaskPickupEligibleSet, TaskPickupSettingsSet};
        let (hub, path) = hub_on_file("take-next");
        let (_held, _links) = stage_handoff(&hub, vec![BOARD_TAKE_NEXT_V1.into()]);
        let mut at = crate::server::now_ms() / 1000 * 1000 + 10_000;
        let mut take = |node: &str, run: u8, seq: u64| {
            // A new second each time, so only the limits test meets the limits.
            at += 1000;
            hub.board_call(
                node,
                &v1::BoardCall {
                    from_agent: "a".into(),
                    project_id: "p".into(),
                    tool: "task_take_next".into(),
                    arguments_json: "{}".into(),
                    from_run_id: vec![run; 16],
                    request_seq: seq,
                    ..Default::default()
                },
                at,
            )
        };
        let error = |a: crate::board::Answer| -> (String, serde_json::Value) {
            let crate::board::Verdict::Done {
                result,
                is_error: true,
            } = a.verdict
            else {
                panic!("expected a refusal: {:?}", a.verdict);
            };
            let v: serde_json::Value =
                serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
            (
                v["error"]["code"].as_str().unwrap().to_string(),
                v["error"]["params"].clone(),
            )
        };
        // receiver/a runs as [2; 16]; giver/a as [1; 16] and holds the staged task.
        assert_eq!(
            error(take("receiver", 2, 1)),
            ("task.pickup_off".into(), json!({"reason": "owner_off"}))
        );
        hub.task_pickup_set(&TaskPickupSettingsSet {
            project_id: "p".into(),
            enabled: true,
            node_ids: vec!["receiver".into()],
            agent_kinds: vec!["shell".into()],
        })
        .unwrap();
        assert_eq!(
            error(take("receiver", 2, 1)).1,
            json!({"reason": "review_off"})
        );
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(20).unwrap();
        let create = |title: &str| {
            board_result(call_task_board(
                &hub,
                "giver",
                "task_create",
                json!({"title": title}),
            ))["task_id"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let first = create("first");
        let unmarked = create("unmarked");
        let second = create("second");
        for t in [&second, &first] {
            hub.task_pickup_eligible_set(
                &TaskPickupEligibleSet {
                    project_id: "p".into(),
                    task_id: t.clone(),
                    eligible: true,
                },
                21,
            )
            .unwrap();
        }
        // Another node cannot speak for this run, nor a run that is not the agent's current one, nor a run of no agent.
        assert_eq!(
            error(take("giver", 2, 1)).1,
            json!({"reason": "unknown_run"})
        );
        assert_eq!(
            error(take("receiver", 9, 1)).1,
            json!({"reason": "unknown_run"})
        );
        // The giver's run is real but its node is not on the allow-list.
        assert_eq!(error(take("giver", 1, 1)).1, json!({"reason": "node"}));
        assert_eq!(
            board_result(take("receiver", 2, 0)),
            json!({"outcome": "empty", "request_seq": 0}),
            "nothing committed yet"
        );

        let got = board_result(take("receiver", 2, 1));
        assert_eq!(
            (got["outcome"].as_str(), got["request_seq"].as_u64()),
            (Some("claimed"), Some(1))
        );
        assert_eq!(
            got["task"]["task_id"].as_str(),
            Some(first.as_str()),
            "the first marked task in creation order"
        );
        assert_eq!(got["task"]["owner"].as_str(), Some("receiver/a"));
        let picked = hub.view().0.tasks[&format!("p/{first}")]
            .picked_up
            .clone()
            .unwrap();
        assert_eq!(
            (
                picked.node_id.as_str(),
                picked.agent_id.as_str(),
                picked.run_id.as_slice(),
                picked.rule.as_str()
            ),
            ("receiver", "receiver/a", &[2u8; 16][..], "take_next")
        );
        assert!(hub.view().0.tasks[&format!("p/{unmarked}")]
            .owner
            .is_empty());
        // The same sequence again is the same answer; an older one is stale; 0 recovers it.
        assert_eq!(board_result(take("receiver", 2, 1)), got);
        assert_eq!(board_result(take("receiver", 2, 0)), got);
        // A newer request while the run holds the claim gets the claim back, and nothing new is claimed.
        let again = board_result(take("receiver", 2, 2));
        assert_eq!(
            (again["outcome"].as_str(), again["task"]["task_id"].as_str()),
            (Some("existing"), Some(first.as_str()))
        );
        assert_eq!(
            error(take("receiver", 2, 1)),
            ("task.pickup_stale".into(), json!({"committed_seq": "2"}))
        );
        assert!(hub.view().0.tasks[&format!("p/{second}")].owner.is_empty());
        let pickups = |hub: &Hub| {
            hub.store()
                .events_after(0, 100_000)
                .unwrap()
                .into_iter()
                .filter_map(|stored| Event::decode(stored.payload.as_slice()).ok())
                .filter(|e| matches!(&e.body, Some(Body::TaskPickedUp(_))))
                .count()
        };
        assert_eq!(pickups(&hub), 1);
        // The limits: a second request of the run in the same second is refused, and does not count.
        let same = at + 1000;
        let call = |seq: u64| v1::BoardCall {
            from_agent: "a".into(),
            project_id: "p".into(),
            tool: "task_take_next".into(),
            arguments_json: "{}".into(),
            from_run_id: vec![2; 16],
            request_seq: seq,
            ..Default::default()
        };
        board_result(hub.board_call("receiver", &call(3), same));
        assert_eq!(
            error(hub.board_call("receiver", &call(4), same + 10)),
            ("rate.limited".into(), json!({"limit": "1"}))
        );
        // The settings decide at each take: the owner turns it off.
        hub.task_pickup_set(&TaskPickupSettingsSet {
            project_id: "p".into(),
            enabled: false,
            node_ids: vec![],
            agent_kinds: vec![],
        })
        .unwrap();
        assert_eq!(
            error(hub.board_call("receiver", &call(4), same + 2000)).1,
            json!({"reason": "owner_off"})
        );
        // A link without the capability is told so.
        drop(_links);
        let (_r, _, _) = hub.node_link_opened("receiver", Vec::new(), 30).unwrap();
        assert_eq!(
            error(hub.board_call("receiver", &call(5), same + 4000)).0,
            "protocol.capability_missing"
        );
        // The outcome row survives a restart.
        drop(_r);
        drop(hub);
        let reopened = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let row = crate::task_pickup::outcome(
            reopened.store(),
            &crate::task_pickup::outcome_key("p", "receiver", &[2; 16]),
        )
        .unwrap()
        .unwrap();
        assert_eq!(row.seq, 3);
        assert_eq!(pickups(&reopened), 1);
        drop(reopened);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn accepted_report_notices_commit_once_and_survive_a_hub_restart() {
        use agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1;
        use serde_json::json;
        use v1::{TaskReviewDecide, TaskReviewDecision};
        let (hub, path) = hub_on_file("parent-review-notice");
        let caps = vec![TASK_ACCEPTANCE_NOTICE_V1.into()];
        let (_task, _links) = stage_handoff(&hub, caps.clone());
        hub.store().enable_task_review("p").unwrap();
        hub.store().enable_task_parent_notices("p").unwrap();
        hub.refresh_task_review_projects(20).unwrap();
        let helper = "receiver";
        let task = board_result(call_task_board(
            &hub,
            helper,
            "task_create",
            json!({"title":"test notice"}),
        ))["task_id"]
            .as_str()
            .unwrap()
            .to_string();
        let parent = hub.helper_notice_parent("giver", "a", &[1; 16]).unwrap();
        hub.remember_task_notice_parent(Some(crate::helpers::VerifiedParent {
            helper_node: helper.into(),
            helper_agent: "a".into(),
            helper_run: [2; 16],
            parent: parent.clone(),
        }));
        let submit = |hub: &Hub| {
            board_result(call_task_board(
                hub,
                helper,
                "task_claim",
                json!({"task_id": task}),
            ));
            board_result(call_task_board(
                hub,
                helper,
                "task_complete",
                json!({"task_id": task, "summary": "fixture"}),
            ));
        };
        let decide = |revision, decision: TaskReviewDecision| TaskReviewDecide {
            project_id: "p".into(),
            task_id: task.clone(),
            report_revision: revision,
            decision: decision as i32,
        };
        submit(&hub);
        hub.task_review_decide("owner", &decide(1, TaskReviewDecision::Return), 21)
            .unwrap();
        assert!(hub.lock().task_notices.is_empty());
        submit(&hub);
        assert_eq!(
            hub.boards.review_parent("p", &task, 2),
            Some(parent.clone())
        );

        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("CREATE TRIGGER refuse_notice BEFORE INSERT ON settings WHEN NEW.key GLOB 'task-acceptance-notice.*' BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
        let accept = decide(2, TaskReviewDecision::Accept);
        assert_eq!(
            hub.task_review_decide("owner", &accept, 22)
                .unwrap_err()
                .code,
            agora_protocol::ErrorCode::Internal
        );
        assert!(!hub.view().0.tasks[&format!("p/{task}")].done);
        assert!(hub.lock().task_notices.is_empty());
        db.execute_batch("DROP TRIGGER refuse_notice").unwrap();
        drop(db);

        hub.task_review_decide("owner", &accept, 23).unwrap();
        hub.task_review_decide("owner", &accept, 24).unwrap();
        let pending = hub.lock().task_notices.values().next().unwrap().clone();
        assert_eq!(pending.notice.report_revision, 2);
        assert_eq!(pending.notice.accepted_at_ms, 23);
        assert_eq!(pending.notice.receiver_run_id, parent.run_id);
        assert_eq!(hub.lock().task_notices.len(), 1);
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert!(hub.view().0.tasks[&format!("p/{task}")].done);
        assert!(hub
            .task_notice_batch(25, &Default::default(), &Default::default())
            .unwrap()
            .is_empty());
        assert!(hub.task_notice_pending(&pending.notice.delivery_id));
        let _old_link = hub.node_link_opened("giver", Vec::new(), 26).unwrap();
        assert!(hub
            .task_notice_batch(27, &Default::default(), &Default::default())
            .unwrap()
            .is_empty());
        let _link = hub.node_link_opened("giver", caps, 28).unwrap();
        let retry = hub
            .task_notice_batch(29, &Default::default(), &Default::default())
            .unwrap();
        assert_eq!(retry.as_slice(), std::slice::from_ref(&pending));
        let receipts = std::collections::BTreeSet::from([pending.notice.delivery_id.clone()]);
        assert!(hub
            .task_notice_batch(30, &receipts, &Default::default())
            .unwrap()
            .is_empty());
        assert!(!hub.task_notice_pending(&pending.notice.delivery_id));
        assert!(hub
            .store()
            .settings_with_prefix(crate::task_notice::QUEUE_PREFIX)
            .unwrap()
            .is_empty());
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn a_review_opt_in_waits_for_online_sharing() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_id, mut links) = stage_handoff(&hub, Vec::new());
        let generation = hub.view().0.nodes["receiver"].link_generation;
        assert!(hub.node_link_closed(links.pop().unwrap(), generation, false, 10, 11));
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(12).unwrap();
        assert!(!hub.view().0.review_projects.contains("p"));
        let _receiver = hub.node_link_opened("receiver", Vec::new(), 13).unwrap();
        hub.refresh_task_review_projects(14).unwrap();
        assert!(hub.view().0.review_projects.contains("p"));
    }

    #[test]
    fn review_persists_reports_blocks_dependencies_and_refuses_a_stale_decision() {
        use agora_protocol::v1::{
            TaskReviewDecide, TaskReviewDecision, TaskReviewRead, TaskReviewState,
        };
        use serde_json::json;
        let (hub, path) = hub_on_file("board-review");
        let (task, _links) = stage_handoff(&hub, Vec::new());
        let dependent = board_result(call_task_board(
            &hub,
            "giver",
            "task_create",
            json!({"title": "dependent", "depends_on": [task]}),
        ));
        let dependent = dependent["task_id"].as_str().unwrap();
        hub.store().enable_task_review("p").unwrap();
        hub.refresh_task_review_projects(15).unwrap();
        let submit = |hub: &Hub, summary| {
            board_result(call_task_board(
                hub,
                "giver",
                "task_complete",
                json!({"task_id": task, "summary": summary, "refs": ["test:result"]}),
            ));
        };
        let decide = |revision, decision: TaskReviewDecision| TaskReviewDecide {
            project_id: "p".into(),
            task_id: task.clone(),
            report_revision: revision,
            decision: decision as i32,
        };
        let read = |revision| TaskReviewRead {
            project_id: "p".into(),
            task_id: task.clone(),
            report_revision: revision,
        };
        submit(&hub, "first report");
        let key = format!("p/{task}");
        emit_node_event(
            &hub,
            "receiver",
            2,
            Body::TaskChanged(agora_protocol::v1::TaskChanged {
                project_id: "p".into(),
                task_id: task.clone(),
                title: "colliding local task".into(),
                claimed_by_agent_id: "a".into(),
                done: true,
            }),
        );
        let (view, pos) = hub.view();
        assert_eq!(view.task_reviews[&key].state(), TaskReviewState::Pending);
        assert_eq!(view.tasks[&key].owner, "giver/a");
        assert_eq!(view.tasks[&key].title, "handoff");
        assert!(!view.tasks[&key].done);
        let snapshot = crate::server::snapshot_of(&view, pos);
        assert_eq!(snapshot.review_enabled_project_ids, ["p"]);
        let legacy = snapshot.tasks.iter().find(|t| t.task_id == task).unwrap();
        assert!(!legacy.done);
        assert_eq!(legacy.claimed_by_agent_id, "giver/a");
        let blocked = call_task_board(
            &hub,
            "receiver",
            "task_claim",
            json!({"task_id": dependent}),
        );
        assert!(matches!(
            blocked.verdict,
            crate::board::Verdict::Done { is_error: true, .. }
        ));
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|n| {
                hub.board_join_settled(n, "p");
                hub.node_link_opened(n, Vec::new(), 20).unwrap()
            })
            .collect();
        assert_eq!(
            hub.view().0.task_reviews[&key].state(),
            TaskReviewState::Pending
        );
        let report = hub.task_review_read(&read(1), 22).unwrap();
        assert_eq!(report.summary, "first report");
        assert_eq!(report.refs, ["test:result"]);
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch("CREATE TRIGGER refuse_review BEFORE INSERT ON settings WHEN NEW.key = 'board.p' BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
        assert_eq!(
            hub.task_review_decide("owner", &decide(1, TaskReviewDecision::Return), 23)
                .unwrap_err()
                .code,
            agora_protocol::ErrorCode::Internal
        );
        assert_eq!(
            hub.view().0.task_reviews[&key].state(),
            TaskReviewState::Pending
        );
        connection
            .execute_batch("DROP TRIGGER refuse_review;")
            .unwrap();
        let first_decision = decide(1, TaskReviewDecision::Return);
        hub.task_review_decide("owner", &first_decision, 24)
            .unwrap();
        assert!(hub.view().0.tasks[&key].owner.is_empty());
        let returned_at = hub.view().1;
        hub.task_review_decide("owner", &first_decision, 25)
            .unwrap();
        assert_eq!(hub.view().1, returned_at);
        board_result(call_task_board(
            &hub,
            "giver",
            "task_claim",
            json!({"task_id": task}),
        ));
        assert_eq!(
            hub.task_review_read(&read(1), 26).unwrap().summary,
            "first report"
        );
        submit(&hub, "second report");
        assert_eq!(
            hub.task_review_decide("owner", &first_decision, 27)
                .unwrap_err()
                .code,
            agora_protocol::ErrorCode::TaskReviewStale
        );
        assert_eq!(
            hub.task_review_read(&read(1), 28).unwrap_err().code,
            agora_protocol::ErrorCode::TaskReviewStale
        );
        let accept = decide(2, TaskReviewDecision::Accept);
        let other = decide(2, TaskReviewDecision::Return);
        // Both calls use the same report revision. Exactly one decision can commit.
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| hub.task_review_decide("owner", &accept, 29));
            let b = hub.task_review_decide("owner", &other, 30);
            (a.join().unwrap(), b)
        });
        assert_ne!(a.is_ok(), b.is_ok());
        a.or(b).unwrap();
        let (accepted_revision, accepted_text) = if hub.view().0.tasks[&key].done {
            (2, "second report")
        } else {
            assert!(hub.view().0.tasks[&key].owner.is_empty());
            board_result(call_task_board(
                &hub,
                "giver",
                "task_claim",
                json!({"task_id": task}),
            ));
            submit(&hub, "third report");
            hub.task_review_decide("owner", &decide(3, TaskReviewDecision::Accept), 31)
                .unwrap();
            (3, "third report")
        };
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            json!({"task_id": dependent}),
        ));
        let state = hub.view().0.task_reviews[&key].state();
        drop(connection);
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        assert_eq!(hub.view().0.task_reviews[&key].state(), state);
        assert_eq!(
            hub.task_review_read(&read(accepted_revision), 32)
                .unwrap()
                .summary,
            accepted_text
        );
        drop(hub);
        remove_db(&path);
    }

    fn restart_receiver(hub: &Hub, evidence: &[u8]) {
        use agora_protocol::v1::{CheckoutDiscovered, RetainedAgentRun};
        for node in ["giver", "receiver"] {
            emit_node_event(
                hub,
                node,
                2,
                Body::CheckoutDiscovered(CheckoutDiscovered {
                    project_id: "p".into(),
                    node_id: node.into(),
                    checkout_id: "checkout".into(),
                    ..Default::default()
                }),
            );
        }
        emit_node_event(
            hub,
            "receiver",
            3,
            Body::NodeOnline(NodeOnline {
                node_id: "receiver".into(),
                retained_agent_runs: evidence
                    .iter()
                    .map(|byte| RetainedAgentRun {
                        agent_id: "a".into(),
                        run_id: vec![*byte; 16],
                    })
                    .collect(),
                ..Default::default()
            }),
        );
    }

    fn restart_receiver_agent(hub: &Hub, run: u8) {
        let started = Event::decode(agent("receiver", 4, "a").as_slice()).unwrap();
        let Some(Body::AgentStarted(mut a)) = started.body else {
            panic!("expected start")
        };
        a.run_id = vec![run; 16];
        a.same_process = run == 2;
        emit_node_event(hub, "receiver", 4, Body::AgentStarted(a));
    }

    #[test]
    fn handoff_claim_survives_holder_restart_and_lazy_board_restore() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        let cap = vec![TASK_HANDOFF_V1.into()];
        let (hub, path) = hub_on_file("handoff-holder-restart");
        let (id, _links) = stage_handoff(&hub, cap.clone());
        board_result(transfer(&hub, &id));
        let ordinary = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({"title": "ordinary"}),
        ));
        let ordinary = ordinary["task_id"].as_str().unwrap();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            serde_json::json!({"task_id": ordinary}),
        ));
        restart_receiver(&hub, &[2]);
        assert_eq!(hub.view().0.tasks[&format!("p/{id}")].owner, "receiver/a");
        // ADR-0124 Amendment A: an ordinary claim of the run the holder kept is kept too.
        assert_eq!(
            hub.view().0.tasks[&format!("p/{ordinary}")].owner,
            "receiver/a"
        );
        assert!(hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .is_empty());
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|n| {
                hub.board_join_settled(n, "p");
                hub.node_link_opened(n, cap.clone(), 10).unwrap()
            })
            .collect();
        assert!(!hub.boards.has("p"));
        let rows = board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .any(|t| t["task_id"] == id && t["owner"] == "receiver/a"),
            "{rows}"
        );
        let refused = call_task_board(
            &hub,
            "giver",
            "task_claim",
            serde_json::json!({"task_id": id}),
        );
        assert!(matches!(
            refused.verdict,
            crate::board::Verdict::Done { is_error: true, .. }
        ));
        assert!(!hub.view().0.agents["receiver/a"].running);
        restart_receiver_agent(&hub, 2);
        let pending = hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .pop()
            .unwrap();
        assert!(hub
            .settle_handoff(
                &pending,
                &crate::handoff::Attempt::Delivered,
                crate::server::now_ms()
            )
            .unwrap());
        assert_eq!(hub.view().0.tasks[&format!("p/{id}")].owner, "receiver/a");
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn a_delivered_handoff_keeps_its_claim_after_the_restart_is_replayed() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        let cap = vec![TASK_HANDOFF_V1.into()];
        let (hub, path) = hub_on_file("handoff-claim-after-delivery");
        let (id, _links) = stage_handoff(&hub, cap.clone());
        board_result(transfer(&hub, &id));
        let now = crate::server::now_ms();
        let pending = hub.pending_handoffs(now, |_| true, 1).pop().unwrap();
        restart_receiver(&hub, &[2]);
        assert!(!hub
            .settle_handoff(&pending, &crate::handoff::Attempt::Delivered, now)
            .unwrap());
        restart_receiver_agent(&hub, 2);
        assert!(hub
            .settle_handoff(&pending, &crate::handoff::Attempt::Delivered, now)
            .unwrap());
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let _links: Vec<_> = ["giver", "receiver"]
            .into_iter()
            .map(|n| {
                hub.board_join_settled(n, "p");
                hub.node_link_opened(n, cap.clone(), 10).unwrap()
            })
            .collect();
        let rows = board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(rows[0]["owner"], "receiver/a");
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0124 Amendment A (the maintainer's decision of 2026-11-29): a claim of a run its node says the holder kept stays its own
    /// through the node's restart (no other agent can take it meanwhile) and after the same run is announced again; it is given back
    /// when that run ends, and at once when the evidence is missing, ambiguous or names another run, or another run takes the id.
    #[test]
    fn an_ordinary_claim_of_a_kept_run_survives_its_nodes_restart_until_that_run_ends() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::AgentExited;
        let claimed = |hub: &Hub| {
            let made = board_result(call_task_board(
                hub,
                "receiver",
                "task_create",
                serde_json::json!({"title": "mine"}),
            ));
            let task = made["task_id"].as_str().unwrap().to_string();
            board_result(call_task_board(
                hub,
                "receiver",
                "task_claim",
                serde_json::json!({"task_id": task}),
            ));
            task
        };
        let owner = |hub: &Hub, task: &str| hub.view().0.tasks[&format!("p/{task}")].owner.clone();
        // The holder kept the run (evidence [2], the receiver's run): kept through the restart and the same run's announcement.
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let task = claimed(&hub);
        restart_receiver(&hub, &[2]);
        assert_eq!(owner(&hub, &task), "receiver/a");
        let taken = call_task_board(
            &hub,
            "giver",
            "task_claim",
            serde_json::json!({"task_id": task}),
        );
        assert!(
            matches!(
                taken.verdict,
                crate::board::Verdict::Done { is_error: true, .. }
            ),
            "nobody else takes it meanwhile"
        );
        restart_receiver_agent(&hub, 2);
        board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(owner(&hub, &task), "receiver/a");
        // That run ends: the claim is given back.
        emit_node_event(
            &hub,
            "receiver",
            5,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 0,
            }),
        );
        // As for any agent that ends, the board gives its claims back when it next looks (its next call syncs the agents).
        board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(owner(&hub, &task), "", "the kept run ended");
        // The kept run ends before it was announced again (not on the board then): given back at once.
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let task = claimed(&hub);
        restart_receiver(&hub, &[2]);
        assert_eq!(owner(&hub, &task), "receiver/a");
        emit_node_event(
            &hub,
            "receiver",
            4,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 1,
            }),
        );
        assert_eq!(
            owner(&hub, &task),
            "",
            "the kept run ended before its announcement"
        );
        // Missing, ambiguous or other evidence, or another run taking the id: given back as before.
        for (evidence, new_run) in [(&[][..], 2), (&[2, 9][..], 2), (&[9][..], 2), (&[2][..], 9)] {
            let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
            let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
            let task = claimed(&hub);
            restart_receiver(&hub, evidence);
            restart_receiver_agent(&hub, new_run);
            board_result(call_task_board(
                &hub,
                "giver",
                "task_list",
                serde_json::json!({}),
            ));
            assert_eq!(owner(&hub, &task), "", "{evidence:?}/{new_run}");
        }
    }

    /// Review of ADR-0124 Amendment A: a kept claim of an agent forgotten while it waited for its restart goes back at the board's
    /// next look; and a kept claim given back while the store refuses the board stays where the view says (the board is put back),
    /// then goes back once the store takes it.
    #[test]
    fn a_kept_claim_goes_back_for_a_forgotten_agent_and_never_half_way_when_the_store_refuses() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::AgentExited;
        let claimed = |hub: &Hub| {
            let made = board_result(call_task_board(
                hub,
                "receiver",
                "task_create",
                serde_json::json!({"title": "mine"}),
            ));
            let task = made["task_id"].as_str().unwrap().to_string();
            board_result(call_task_board(
                hub,
                "receiver",
                "task_claim",
                serde_json::json!({"task_id": task}),
            ));
            task
        };
        let owner = |hub: &Hub, task: &str| hub.view().0.tasks[&format!("p/{task}")].owner.clone();
        let board_owner = |hub: &Hub, task: &str| {
            let rows = board_result(call_task_board(
                hub,
                "giver",
                "task_list",
                serde_json::json!({}),
            ));
            rows.as_array()
                .unwrap()
                .iter()
                .find(|t| t["task_id"] == task)
                .map(|t| t["owner"].as_str().unwrap_or("").to_string())
                .unwrap_or_default()
        };
        // Forgotten while it waited: given back at the next look.
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let task = claimed(&hub);
        restart_receiver(&hub, &[2]);
        assert_eq!(owner(&hub, &task), "receiver/a");
        hub.forget_agent("receiver/a", crate::server::now_ms())
            .unwrap();
        assert_eq!(
            board_owner(&hub, &task),
            "",
            "a forgotten agent keeps nothing"
        );
        assert_eq!(owner(&hub, &task), "");

        // The store refuses the board when the kept run ends: nothing changes, in the board or the view; then it goes back.
        let (hub, path) = hub_on_file("kept-claim-store-refused");
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let task = claimed(&hub);
        restart_receiver(&hub, &[2]);
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch(
                "CREATE TRIGGER fail_board BEFORE INSERT ON settings WHEN NEW.key = 'board.p'
            BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        emit_node_event(
            &hub,
            "receiver",
            4,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 1,
            }),
        );
        assert_eq!(owner(&hub, &task), "receiver/a", "the view kept it");
        other.execute_batch("DROP TRIGGER fail_board;").unwrap();
        assert_eq!(board_owner(&hub, &task), "", "given back once stored");
        assert_eq!(owner(&hub, &task), "");
        drop(other);
        drop(hub);
        remove_db(&path);
    }

    /// A run that ends and another run that takes the same local id with no board call between them: the new run inherits nothing
    /// (the board looks at the run, not only the id). The same run announced again keeps its claim.
    #[test]
    fn a_new_run_with_the_same_id_inherits_no_claim_even_without_a_board_call_between() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::AgentExited;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let made = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({"title": "mine"}),
        ));
        let task = made["task_id"].as_str().unwrap().to_string();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            serde_json::json!({"task_id": task}),
        ));
        emit_node_event(
            &hub,
            "receiver",
            2,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 1,
            }),
        );
        let started = Event::decode(agent("receiver", 3, "a").as_slice()).unwrap();
        let Some(Body::AgentStarted(mut a)) = started.body else {
            panic!("expected start")
        };
        a.run_id = vec![9; 16];
        emit_node_event(&hub, "receiver", 3, Body::AgentStarted(a));
        board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(
            hub.view().0.tasks[&format!("p/{task}")].owner,
            "",
            "the new run took nothing over"
        );

        // The same, with the new run's first board call rolled back (the store refuses it): the board and the runs it recorded go
        // back together, so the next call still sees the new run as new (review of the change).
        let (hub, path) = hub_on_file("new-run-rollback");
        let (_, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let made = board_result(call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({"title": "mine"}),
        ));
        let task = made["task_id"].as_str().unwrap().to_string();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_claim",
            serde_json::json!({"task_id": task}),
        ));
        emit_node_event(
            &hub,
            "receiver",
            2,
            Body::AgentExited(AgentExited {
                agent_id: "a".into(),
                exit_code: 1,
            }),
        );
        let started = Event::decode(agent("receiver", 3, "a").as_slice()).unwrap();
        let Some(Body::AgentStarted(mut a)) = started.body else {
            panic!("expected start")
        };
        a.run_id = vec![9; 16];
        emit_node_event(&hub, "receiver", 3, Body::AgentStarted(a));
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch(
                "CREATE TRIGGER fail_board BEFORE INSERT ON settings WHEN NEW.key = 'board.p'
            BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        let refused = call_task_board(
            &hub,
            "receiver",
            "task_create",
            serde_json::json!({"title": "refused"}),
        );
        assert!(
            !matches!(
                refused.verdict,
                crate::board::Verdict::Done {
                    is_error: false,
                    ..
                }
            ),
            "the store refused it"
        );
        other.execute_batch("DROP TRIGGER fail_board;").unwrap();
        board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(
            hub.view().0.tasks[&format!("p/{task}")].owner,
            "",
            "the new run took nothing over after a rolled-back call"
        );
        drop(other);
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn handoff_claim_opens_for_missing_or_ambiguous_evidence_and_replaced_runs() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        for (evidence, new_run) in [(&[][..], 2), (&[2, 9][..], 2), (&[9][..], 2), (&[2][..], 9)] {
            let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
            let (id, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
            board_result(transfer(&hub, &id));
            restart_receiver(&hub, evidence);
            restart_receiver_agent(&hub, new_run);
            assert!(
                hub.view().0.tasks[&format!("p/{id}")].owner.is_empty(),
                "{evidence:?}/{new_run}"
            );
        }
    }

    #[test]
    fn a_handoff_receipt_retries_failed_restart_cleanup_before_removing_its_run() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        for reopen in [false, true] {
            let (hub, path) = hub_on_file(if reopen {
                "handoff-restart-crash"
            } else {
                "handoff-restart-cleanup-failed"
            });
            let (id, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
            board_result(transfer(&hub, &id));
            let ordinary = board_result(call_task_board(
                &hub,
                "receiver",
                "task_create",
                serde_json::json!({"title": "ordinary"}),
            ));
            let ordinary = ordinary["task_id"].as_str().unwrap();
            board_result(call_task_board(
                &hub,
                "receiver",
                "task_claim",
                serde_json::json!({"task_id": ordinary}),
            ));
            let now = crate::server::now_ms();
            let pending = hub.pending_handoffs(now, |_| true, 1).pop().unwrap();
            let other = rusqlite::Connection::open(&path).unwrap();
            other
                .execute_batch(
                    "CREATE TRIGGER fail_board BEFORE INSERT ON settings WHEN NEW.key = 'board.p'
            BEGIN SELECT RAISE(ABORT, 'refused'); END;",
                )
                .unwrap();
            restart_receiver(&hub, &[]);
            restart_receiver_agent(&hub, 9);
            assert_eq!(hub.view().0.tasks[&format!("p/{id}")].owner, "receiver/a");
            assert!(hub
                .settle_handoff(&pending, &crate::handoff::Attempt::Delivered, now)
                .is_err());
            assert!(hub.store().setting(&pending.key()).unwrap().is_some());
            let hub = if reopen {
                drop(hub);
                Hub::open(SqliteStore::open(&path).unwrap()).unwrap()
            } else {
                hub
            };
            other.execute_batch("DROP TRIGGER fail_board;").unwrap();
            assert!(hub
                .settle_handoff(&pending, &crate::handoff::Attempt::Delivered, now)
                .unwrap());
            for task in [&id, ordinary] {
                assert!(hub.view().0.tasks[&format!("p/{task}")].owner.is_empty());
            }
            assert!(hub.store().setting(&pending.key()).unwrap().is_none());
            drop(other);
            drop(hub);
            remove_db(&path);
        }
    }

    #[test]
    fn acknowledging_expiry_during_reattachment_leaves_the_claim_in_place() {
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (id, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        board_result(transfer(&hub, &id));
        let pending = hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .pop()
            .unwrap();
        restart_receiver(&hub, &[2]);
        let now = pending.delivery.valid_until_ms;
        hub.expire_handoffs(now, |_| false).unwrap();
        hub.acknowledge_task_handoff(&pending.id(), now).unwrap();
        assert!(hub.store().setting(&pending.key()).unwrap().is_some());
        board_result(call_task_board(
            &hub,
            "giver",
            "task_list",
            serde_json::json!({}),
        ));
        assert_eq!(hub.view().0.tasks[&format!("p/{id}")].owner, "receiver/a");
        restart_receiver_agent(&hub, 2);
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_complete",
            serde_json::json!({"task_id": id, "summary": "done"}),
        ));
        hub.expire_handoffs(now, |_| false).unwrap();
        assert!(hub.store().setting(&pending.key()).unwrap().is_none());
        assert!(hub.view().0.tasks[&format!("p/{id}")].done);
    }

    #[tokio::test]
    async fn durable_handoff_recovers_after_commit_before_send_and_reuses_the_lost_receipt_id() {
        use crate::{handoff, router::ToNode};
        use agora_protocol::handshake::TASK_HANDOFF_V1;
        use agora_protocol::v1::{self, command_ok, command_request, command_response};

        let (hub, path) = hub_on_file("handoff-pre-send");
        let (task, _links) = stage_handoff(&hub, vec![TASK_HANDOFF_V1.into()]);
        let (_receiver, mut unsent) = hub
            .router()
            .register_with_capabilities("receiver", vec![TASK_HANDOFF_V1.into()]);
        let answer = transfer(&hub, &task);
        assert!(
            answer.handoff.is_none(),
            "legacy send must not race the durable queue"
        );
        board_result(answer);
        assert!(unsent.try_recv().is_err());
        let before = hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .pop()
            .unwrap();
        assert_eq!(hub.view().0.tasks[&format!("p/{task}")].owner, "receiver/a");
        drop(hub);

        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let (_receiver, mut commands, _) = hub
            .node_link_opened("receiver", vec![TASK_HANDOFF_V1.into()], 20)
            .unwrap();
        let pending = hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .pop()
            .unwrap();
        assert_eq!(pending, before);
        assert!(!hub
            .begin_handoff_attempt(&pending, crate::server::now_ms())
            .unwrap());
        let router = hub.router();
        let receive = |command| {
            let ToNode::Command { request, reply, .. } = command else {
                panic!("unexpected command");
            };
            let Some(command_request::Command::DeliverTaskHandoff(delivery)) = request.command
            else {
                panic!("expected a durable delivery");
            };
            (delivery, reply)
        };
        let (result, accepted) = tokio::join!(handoff::send_on(router, &pending), async {
            let (delivery, reply) = receive(commands.recv().await.unwrap());
            drop(reply); // The receiver accepted it, but the return path broke.
            delivery
        });
        assert_eq!(result, handoff::Attempt::Retry);
        assert_eq!(accepted, pending.delivery);
        assert!(hub.handoff_is_pending(&accepted.delivery_id, crate::server::now_ms()));

        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let (_receiver, mut commands, _) = hub
            .node_link_opened("receiver", vec![TASK_HANDOFF_V1.into()], 30)
            .unwrap();
        let pending = hub
            .pending_handoffs(crate::server::now_ms(), |_| true, 1)
            .pop()
            .unwrap();
        assert!(hub
            .begin_handoff_attempt(&pending, crate::server::now_ms())
            .unwrap());
        let router = hub.router();

        let (result, ()) = tokio::join!(handoff::send_on(router, &pending), async {
            let (delivery, reply) = receive(commands.recv().await.unwrap());
            assert_eq!(
                delivery, accepted,
                "receiver deduplicates the identical delivery"
            );
            reply
                .send(v1::CommandResponse {
                    result: Some(command_response::Result::Ok(v1::CommandOk {
                        result: Some(command_ok::Result::TaskHandoffReceipt(
                            v1::TaskHandoffReceipt {
                                delivery_id: accepted.delivery_id.clone(),
                                receiver_run_id: accepted.receiver_run_id.clone(),
                            },
                        )),
                    })),
                    ..Default::default()
                })
                .unwrap();
        });
        assert_eq!(result, handoff::Attempt::Delivered);
        hub.settle_handoff(&pending, &result, crate::server::now_ms())
            .unwrap();
        drop(hub);
        let hub = Hub::open(SqliteStore::open(&path).unwrap()).unwrap();
        let (view, pos) = hub.view();
        let snapshot = crate::server::snapshot_of(&view, pos);
        assert_eq!(snapshot.task_handoff_deliveries.len(), 1);
        assert_eq!(
            snapshot.task_handoff_deliveries[0].state(),
            DeliveryState::Delivered
        );
        assert!(hub.store().handoff_settings().unwrap().is_empty());
        assert_eq!(hub.view().0.tasks[&format!("p/{task}")].owner, "receiver/a");
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn an_expired_handoff_is_visible_and_acknowledgment_frees_its_reservation_after_restart() {
        let (hub, path) = hub_on_file("handoff-status");
        let (task, _links) = stage_handoff(
            &hub,
            vec![agora_protocol::handshake::TASK_HANDOFF_V1.into()],
        );
        board_result(transfer(&hub, &task));
        let (view, pos) = hub.view();
        let owner = crate::server::snapshot_of(&view, pos);
        let queued = &owner.task_handoff_deliveries[0];
        assert_eq!(queued.state(), DeliveryState::Pending);
        assert!(hub
            .acknowledge_task_handoff(&queued.delivery_id, queued.changed_at_ms)
            .is_err());
        let deadline = queued.changed_at_ms + crate::handoff::WINDOW_MS;
        let pending = hub
            .pending_handoffs(deadline - 1, |_| true, 1)
            .pop()
            .unwrap();
        hub.expire_handoffs(deadline, |_| false).unwrap();
        assert!(hub.pending_handoffs(deadline - 1, |_| true, 1).is_empty());
        assert!(hub.begin_handoff_attempt(&pending, deadline - 1).is_err());
        let (view, pos) = hub.view();
        let snapshot = crate::server::snapshot_of(&view, pos);
        let outcome = &snapshot.task_handoff_deliveries[0];
        assert_eq!(outcome.state(), DeliveryState::Unresolved);
        assert!(!outcome.acknowledged);
        assert_eq!(view.tasks[&format!("p/{task}")].owner, "receiver/a");
        assert_eq!(hub.store().handoff_settings().unwrap().len(), 1);
        let member =
            crate::scope::Scope::from_view(["giver/p".into(), "receiver/p".into()].into(), &view);
        assert!(crate::server::snapshot_of(&member.filter_view(&view), pos)
            .task_handoff_deliveries
            .is_empty());
        drop(hub);

        let hub = Hub::open_at(SqliteStore::open(&path).unwrap(), deadline + 1).unwrap();
        let before = hub.view().1;
        hub.acknowledge_task_handoff(&outcome.delivery_id, deadline + 2)
            .unwrap();
        hub.acknowledge_task_handoff(&outcome.delivery_id, deadline + 2)
            .unwrap();
        let (view, pos) = hub.view();
        assert_eq!(pos, before + 1, "a repeat does not record a second event");
        assert_eq!(view.tasks[&format!("p/{task}")].owner, "receiver/a");
        assert!(hub.store().handoff_settings().unwrap().is_empty());
        drop(hub);

        let hub = Hub::open_at(SqliteStore::open(&path).unwrap(), deadline + 3).unwrap();
        let (view, pos) = hub.view();
        let snapshot = crate::server::snapshot_of(&view, pos);
        let outcome = &snapshot.task_handoff_deliveries[0];
        assert_eq!(outcome.state(), DeliveryState::Unresolved);
        assert!(outcome.acknowledged);
        assert_eq!(view.tasks[&format!("p/{task}")].owner, "receiver/a");
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn a_task_handoff_queue_write_failure_preserves_the_giver() {
        let (hub, path) = hub_on_file("handoff-store-refusal");
        let caps = vec![agora_protocol::handshake::TASK_HANDOFF_V1.into()];
        let (task, _links) = stage_handoff(&hub, caps);
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TRIGGER no_handoff BEFORE INSERT ON settings
             WHEN NEW.key GLOB 'task-handoff.*'
             BEGIN SELECT RAISE(ABORT, 'full'); END;",
        )
        .unwrap();
        let answer = transfer(&hub, &task);
        assert!(matches!(answer.verdict, crate::board::Verdict::Invalid(_)));
        assert_eq!(hub.view().0.tasks[&format!("p/{task}")].owner, "giver/a");
        assert!(hub.store().handoff_settings().unwrap().is_empty());
        db.execute_batch("DROP TRIGGER no_handoff;").unwrap();
        board_result(transfer(&hub, &task));
        drop(db);
        drop(hub);
        remove_db(&path);
    }

    #[test]
    fn rejection_compensates_only_the_revision_created_by_the_handoff() {
        let hub = Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap();
        let (task, _links) = stage_handoff(
            &hub,
            vec![agora_protocol::handshake::TASK_HANDOFF_V1.into()],
        );
        let now = crate::server::now_ms();
        let pending = || hub.pending_handoffs(now, |_| true, 1).pop().unwrap();
        board_result(transfer(&hub, &task));
        hub.settle_handoff(
            &pending(),
            &crate::handoff::Attempt::Rejected(agora_protocol::ErrorCode::MeshRecipientUnknown),
            now,
        )
        .unwrap();
        let key = format!("p/{task}");
        assert_eq!(hub.view().0.tasks[&key].owner, "giver/a");

        board_result(transfer(&hub, &task));
        let rejected = pending();
        board_result(call_task_board(
            &hub,
            "receiver",
            "task_complete",
            serde_json::json!({"task_id": task, "summary": "finished"}),
        ));
        hub.settle_handoff(
            &rejected,
            &crate::handoff::Attempt::Rejected(agora_protocol::ErrorCode::MeshRecipientUnknown),
            now,
        )
        .unwrap();
        assert!(hub.view().0.tasks[&key].done);
        assert_eq!(hub.view().0.tasks[&key].owner, "receiver/a");
    }

    /// #957: a machine that connects while another process writes the hub's database is shown online. The record of its connection
    /// read before it wrote, in a deferred transaction, so SQLite answered "database is locked" at once instead of waiting; the
    /// failure was dropped, and the machine stayed connected but offline in every view, with nothing to correct it (seen as "the node
    /// never came back online": the test's own `agora hub login` wrote the database while the node reconnected).
    #[test]
    fn a_machine_that_connects_while_another_process_writes_is_shown_online() {
        let (hub, path) = hub_on_file("presence-busy");
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch("BEGIN IMMEDIATE; INSERT OR REPLACE INTO settings (key, value) VALUES ('other', x'00');")
            .unwrap();
        let commit = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            other.execute_batch("COMMIT;").unwrap();
        });
        let opened = hub.node_link_opened("n1", Vec::new(), 1);
        commit.join().unwrap();
        assert!(opened.is_ok());
        assert!(hub.view().0.nodes.get("n1").is_some_and(|n| n.online));
        drop(hub);
        remove_db(&path);
    }

    /// #957: a connection whose opening the hub cannot record is not live: the error comes back (the server ends the connection),
    /// the router does not have the node, and the node's next connection, once the store works again, is recorded online. Before,
    /// the router took it and the failure was dropped, so the machine was connected but shown offline for as long as it stayed.
    #[test]
    fn a_connection_whose_opening_cannot_be_recorded_is_not_kept() {
        let (hub, path) = hub_on_file("presence-refused");
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch("CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;")
            .unwrap();
        assert!(hub.node_link_opened("n1", Vec::new(), 1).is_err());
        assert!(!hub.router().is_connected("n1"));
        assert!(!hub.view().0.nodes.get("n1").is_some_and(|n| n.online));
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        let (_reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 2).unwrap();
        assert_eq!(generation, 1);
        assert!(hub.router().is_connected("n1"));
        assert!(hub.view().0.nodes["n1"].online);
        drop(hub);
        remove_db(&path);
    }

    const REFUSE_EVENTS: &str =
        "CREATE TRIGGER no_events BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT, 'full'); END;";

    /// The presence facts in the log about `node`, as `(up, reason, generation)` (`NodeOffline` is `(false, -1, 0)`).
    fn presence(hub: &Hub, node: &str) -> Vec<(bool, i32, u64)> {
        hub.store()
            .events_after(0, 10_000)
            .unwrap()
            .iter()
            .filter_map(decode)
            .filter_map(|d| match d.event.body {
                Some(Body::NodeLink(l)) if l.node_id == node => {
                    Some((l.up, l.reason, l.generation))
                }
                Some(Body::NodeOffline(o)) if o.node_id == node => Some((false, -1, 0)),
                _ => None,
            })
            .collect()
    }

    /// #996: the end of a connection the store refused to record is kept, not dropped, and written once the store works again,
    /// with no reconnect: the view, a live subscriber and a rebuilt view all show the machine offline, and it can be forgotten.
    /// Before, the failure was dropped and the machine that had left stayed online until it came back or the hub restarted.
    #[test]
    fn a_connection_whose_end_cannot_be_recorded_is_recorded_once_the_store_works() {
        let (hub, path) = hub_on_file("presence-end-refused");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        let sub = hub.subscribe(None).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(REFUSE_EVENTS).unwrap();
        assert!(hub.node_link_closed(reg, generation, false, 5, 6));
        assert!(!hub.router().is_connected("n1"));
        assert!(hub.has_unrecorded());
        assert!(hub.record_unrecorded().is_err());
        assert!(hub.has_unrecorded());
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        hub.record_unrecorded().unwrap();
        assert!(!hub.has_unrecorded());
        let (view, _) = hub.view();
        assert!(!view.nodes["n1"].online);
        assert_eq!(view.nodes["n1"].last_event_ms, 5);
        assert!(!View::rebuild(hub.store()).unwrap().0.nodes["n1"].online);
        let live: Vec<_> = std::iter::from_fn(|| sub.live.try_recv().ok())
            .filter_map(|d| match d.event.body {
                Some(Body::NodeLink(l)) => Some((l.up, l.reason, l.generation)),
                Some(Body::NodeOffline(_)) => Some((false, -1, 0)),
                _ => None,
            })
            .collect();
        assert_eq!(
            live,
            [(false, -1, 0), (false, NodeLinkReason::Closed as i32, 1)]
        );
        hub.forget_node("n1", false, 7).unwrap();
        drop(hub);
        remove_db(&path);
    }

    /// #996: when only the second of a connection's two end facts is refused, only that one is kept: the first is not written twice.
    #[test]
    fn only_the_end_facts_the_store_refused_are_written_later() {
        let (hub, path) = hub_on_file("presence-end-partial");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        // The log holds the opening (its `NodeLink` and its published capabilities, ADR-0132); `NodeOffline` is the third event and goes
        // in, `NodeLink` would be the fourth.
        other
            .execute_batch("CREATE TRIGGER no_events BEFORE INSERT ON events WHEN (SELECT COUNT(*) FROM events) >= 3 BEGIN SELECT RAISE(ABORT, 'full'); END;")
            .unwrap();
        assert!(hub.node_link_closed(reg, generation, false, 5, 6));
        assert!(!hub.view().0.nodes["n1"].online);
        assert!(hub.has_unrecorded());
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        hub.record_unrecorded().unwrap();
        assert_eq!(
            presence(&hub, "n1"),
            [
                (true, NodeLinkReason::Opened as i32, 1),
                (false, -1, 0),
                (false, NodeLinkReason::Closed as i32, 1),
            ]
        );
        drop(hub);
        remove_db(&path);
    }

    /// ADR-0112 Amendment A (review of #1205): a link whose opening the store refuses does not keep the earlier link's agreement on
    /// the hub-wide view; the machine is left out until a link is recorded.
    #[test]
    fn a_refused_link_does_not_keep_the_earlier_agreement_on_the_fleet_view() {
        let (hub, path) = hub_on_file("fleet-refused-link");
        let fleet = vec![agora_protocol::handshake::FLEET_STATUS_V1.to_string()];
        let _first = hub.node_link_opened("n1", fleet.clone(), 1).unwrap();
        assert!(hub.lock().fleet_agreed.contains("n1"));
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(REFUSE_EVENTS).unwrap();
        assert!(hub.node_link_opened("n1", fleet.clone(), 2).is_err());
        assert!(!hub.lock().fleet_agreed.contains("n1"));
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        let _again = hub.node_link_opened("n1", fleet, 3).unwrap();
        assert!(hub.lock().fleet_agreed.contains("n1"));
        drop(hub);
        remove_db(&path);
    }

    /// #996: a board call writes the ends the store refused before it decides anything, so the board sees a machine that left as
    /// offline (never hands work to it) and its events come after that record. While the store still refuses, the call is answered
    /// `internal` (`board.store`) and the end stays waiting.
    #[test]
    fn a_board_call_records_a_waiting_end_first() {
        let (hub, path) = hub_on_file("presence-end-board");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(REFUSE_EVENTS).unwrap();
        assert!(hub.node_link_closed(reg, generation, false, 5, 6));
        let call = agora_protocol::v1::BoardCall {
            from_agent: "a".into(),
            project_id: "p".into(),
            tool: "task_list".into(),
            arguments_json: "{}".into(),
            ..Default::default()
        };
        match hub.board_call("n2", &call, 7).verdict {
            crate::board::Verdict::Invalid(e) => assert_eq!(
                e,
                agora_protocol::Error::new(agora_protocol::ErrorCode::Internal)
                    .with("incident_id", "board.store")
            ),
            _ => panic!("a board call went ahead while a machine's end could not be recorded"),
        }
        assert!(hub.has_unrecorded());
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        let _ = hub.board_call("n2", &call, 8);
        assert!(!hub.has_unrecorded());
        assert!(!hub.view().0.nodes["n1"].online);
        drop(hub);
        remove_db(&path);
    }

    /// #996: a waiting end the store does not apply (the hub's count of its own facts no longer matches the store's) is not
    /// dropped: the attempt fails, the count is read again, and the next attempt writes it.
    #[test]
    fn a_waiting_end_the_store_does_not_apply_is_kept_and_written_later() {
        let (hub, path) = hub_on_file("presence-end-unapplied");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(REFUSE_EVENTS).unwrap();
        assert!(hub.node_link_closed(reg, generation, false, 5, 6));
        other
            .execute_batch("DROP TRIGGER no_events; UPDATE producers SET last_seq = last_seq + 1 WHERE producer = 'hub';")
            .unwrap();
        assert!(hub.record_unrecorded().is_err());
        assert!(hub.has_unrecorded());
        assert!(hub.view().0.nodes["n1"].online);
        hub.record_unrecorded().unwrap();
        assert!(!hub.has_unrecorded());
        assert!(!hub.view().0.nodes["n1"].online);
        assert!(!View::rebuild(hub.store()).unwrap().0.nodes["n1"].online);
        drop(hub);
        remove_db(&path);
    }

    /// #996: a machine that dials again after its last end could not be recorded is recorded down, then up, in that order, so the
    /// late end never hides the new connection. While the store still refuses, the new connection is not kept (#957); once it
    /// works, the next one is recorded online, with the next generation.
    #[test]
    fn a_machine_whose_end_was_not_recorded_comes_back_online_in_order() {
        let (hub, path) = hub_on_file("presence-end-then-open");
        let (reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 1).unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch(REFUSE_EVENTS).unwrap();
        assert!(hub.node_link_closed(reg, generation, true, 5, 6));
        assert!(hub.node_link_opened("n1", Vec::new(), 7).is_err());
        assert!(!hub.router().is_connected("n1"));
        other.execute_batch("DROP TRIGGER no_events;").unwrap();
        let (_reg, _cmds, generation) = hub.node_link_opened("n1", Vec::new(), 8).unwrap();
        assert_eq!(generation, 2);
        assert!(!hub.has_unrecorded());
        assert!(hub.router().is_connected("n1"));
        assert!(hub.view().0.nodes["n1"].online);
        assert!(View::rebuild(hub.store()).unwrap().0.nodes["n1"].online);
        assert_eq!(
            presence(&hub, "n1"),
            [
                (true, NodeLinkReason::Opened as i32, 1),
                (false, -1, 0),
                (false, NodeLinkReason::Silent as i32, 1),
                (true, NodeLinkReason::Opened as i32, 2),
            ]
        );
        drop(hub);
        remove_db(&path);
    }

    /// How a machine's end reaches the log in [`rejoin_asks`].
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum End {
        /// Recorded when the connection ends, and looked at (as `server.rs` does) before the machine dials again.
        Recorded,
        /// Refused when the connection ends; the machine's redial writes it, then its own `up`, in one step.
        Owed,
        /// Refused when the connection ends; a first redial writes it but not its own `up`, and a second redial writes the `up`.
        OwedSplit,
    }

    /// `(node, project)` pairs board membership asks to hand over their local work.
    type Asks = Vec<(String, String)>;

    /// #1036: what board membership asks when `n1` leaves the project `p` it shares with the other `nodes` and dials again (each
    /// node runs an agent in `p`), and what the look after that asks.
    fn rejoin_asks(name: &str, nodes: &[&str], end: End) -> (Asks, Asks) {
        let (hub, path) = hub_on_file(name);
        let sup = support();
        let mut links = Vec::new();
        for n in nodes {
            let mut s = open_session(&hub, &sup, n);
            links.push(hub.node_link_opened(n, Vec::new(), 1).unwrap());
            hub.ingest(&mut s, &online(n, 1)).unwrap();
            hub.ingest(&mut s, &agent(n, 2, "a")).unwrap();
        }
        // The project became shared: every node was asked, and every one answered.
        assert_eq!(hub.board_membership(3).len(), nodes.len());
        assert!(hub.board_membership(3).is_empty());
        for n in nodes {
            hub.board_join_settled(n, "p");
        }
        let other = rusqlite::Connection::open(&path).unwrap();
        if end != End::Recorded {
            other.execute_batch(REFUSE_EVENTS).unwrap();
        }
        let (reg, _cmds, generation) = links.remove(0);
        assert!(hub.node_link_closed(reg, generation, false, 5, 6));
        // What the server does right after a connection's end.
        assert!(hub.board_membership(6).is_empty());
        if end == End::OwedSplit {
            let held: i64 = other
                .query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))
                .unwrap();
            other
                .execute_batch(&format!(
                    "DROP TRIGGER no_events; CREATE TRIGGER no_events BEFORE INSERT ON events WHEN (SELECT COUNT(*) FROM events) >= {} BEGIN SELECT RAISE(ABORT, 'full'); END;",
                    held + 2
                ))
                .unwrap();
            assert!(hub.node_link_opened("n1", Vec::new(), 7).is_err());
            assert!(!hub.has_unrecorded());
            assert!(!hub.view().0.nodes["n1"].online);
        }
        if end != End::Recorded {
            other.execute_batch("DROP TRIGGER no_events;").unwrap();
        }
        let _back = hub.node_link_opened("n1", Vec::new(), 8).unwrap();
        assert!(!hub.has_unrecorded());
        assert!(hub.view().0.nodes["n1"].online);
        let mut asked = hub.board_membership(8);
        asked.sort();
        let again = hub.board_membership(9);
        drop(hub);
        remove_db(&path);
        (asked, again)
    }

    /// #1036: a machine whose end the store refused, and whose own redial then writes that end and its new `up` together, is asked
    /// to hand over its local board work (ADR-0039 amendment B) exactly as after an end recorded at once, and only once; so are the
    /// other nodes the same look asks. Before, board membership saw the machine online at both looks and asked nobody.
    #[test]
    fn a_machine_whose_end_is_written_by_its_own_redial_is_asked_to_rejoin_the_board() {
        let pairs = |nodes: &[&str]| -> Asks {
            nodes
                .iter()
                .map(|n| ((*n).to_string(), "p".to_string()))
                .collect()
        };
        // Three nodes: the project stays shared while n1 is away, so n1 alone is asked when it is back. Two nodes: it stops being
        // shared, so both are asked.
        for (nodes, expected) in [
            (&["n1", "n2", "n3"][..], pairs(&["n1"])),
            (&["n1", "n2"][..], pairs(&["n1", "n2"])),
        ] {
            for end in [End::Recorded, End::Owed, End::OwedSplit] {
                let name = format!("board-rejoin-{}-{end:?}", nodes.len());
                assert_eq!(
                    rejoin_asks(&name, nodes, end),
                    (expected.clone(), Vec::new()),
                    "{nodes:?} {end:?}"
                );
            }
        }
    }

    /// ADR-0112: `fleet_status` is answered on a solo hub, refused `board.not_allowed` (no parameters) once the hub has people
    /// besides the owner, and answered again when the owner turns it on; it names no project.
    #[test]
    fn fleet_status_is_answered_alone_and_on_a_team_only_with_the_owners_switch() {
        let (hub, sup) = (hub(), support());
        let mut s = open_session(&hub, &sup, "n1");
        hub.ingest(&mut s, &online("n1", 1)).unwrap();
        // Amendment A: n1's link agreed on the view; n2's did not (its policy, or an older node), so it is left out.
        let _n1 = hub
            .node_link_opened(
                "n1",
                vec![agora_protocol::handshake::FLEET_STATUS_V1.into()],
                2,
            )
            .unwrap();
        let mut s2 = open_session(&hub, &sup, "n2");
        hub.ingest(&mut s2, &online("n2", 1)).unwrap();
        let _n2 = hub.node_link_opened("n2", Vec::new(), 3).unwrap();
        let call = agora_protocol::v1::BoardCall {
            from_agent: "a".into(),
            tool: "fleet_status".into(),
            arguments_json: "{}".into(),
            ..Default::default()
        };
        let answered = |hub: &Hub| match hub.board_call("n1", &call, 5).verdict {
            crate::board::Verdict::Done { result, is_error } => {
                let text: serde_json::Value =
                    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
                (text, is_error)
            }
            other => panic!("{other:?}"),
        };
        let (text, is_error) = answered(&hub);
        assert!(!is_error, "{text}");
        assert_eq!(text["machines"][0]["id"], "n1", "{text}");
        assert_eq!(text["machines"].as_array().unwrap().len(), 1, "{text}");
        assert_eq!(text["partial"], false);
        // Once n2 connects again and agrees, it is listed; a later link that does not agree takes it out again.
        let _n2 = hub
            .node_link_opened(
                "n2",
                vec![agora_protocol::handshake::FLEET_STATUS_V1.into()],
                4,
            )
            .unwrap();
        assert_eq!(answered(&hub).0["machines"].as_array().unwrap().len(), 2);
        let _n2 = hub.node_link_opened("n2", Vec::new(), 5).unwrap();
        assert_eq!(answered(&hub).0["machines"].as_array().unwrap().len(), 1);
        // A node whose link did not agree is not answered at all (it answers its agents from itself).
        match hub.board_call("n2", &call, 6).verdict {
            crate::board::Verdict::Done { result, is_error } => {
                assert!(is_error);
                let text: serde_json::Value =
                    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
                assert_eq!(
                    text,
                    serde_json::json!({"error": {"code": "protocol.capability_missing", "params": {"capability": "mesh.fleet_status.v1"}}})
                );
            }
            other => panic!("{other:?}"),
        }

        crate::users::Users::new(hub.store())
            .add("Eda", crate::users::Role::Member, 2)
            .unwrap();
        let (text, is_error) = answered(&hub);
        assert!(is_error);
        assert_eq!(
            text,
            serde_json::json!({"error": {"code": "board.not_allowed", "params": {}}})
        );

        crate::users::set_fleet_switch(hub.store(), true, 3).unwrap();
        let (text, is_error) = answered(&hub);
        assert!(!is_error, "{text}");
        assert_eq!(text["machines"][0]["id"], "n1");
        crate::users::set_fleet_switch(hub.store(), false, 4).unwrap();
        assert!(answered(&hub).1);

        // It names no project and takes an object.
        for (project, args, field) in [("p", "{}", "project_id"), ("", "[]", "arguments_json")] {
            let bad = agora_protocol::v1::BoardCall {
                project_id: project.into(),
                arguments_json: args.into(),
                ..call.clone()
            };
            match hub.board_call("n1", &bad, 6).verdict {
                crate::board::Verdict::Invalid(e) => {
                    assert_eq!(e.code, agora_protocol::ErrorCode::ProtocolInvalidMessage);
                    assert_eq!(
                        e.params.get("field"),
                        Some(&agora_protocol::ParamValue::Str(field.into()))
                    );
                }
                other => panic!("{other:?}"),
            }
        }
    }
}
