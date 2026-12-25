//! The hub's side of one node connection, as a state machine over decoded messages. No I/O and no framing:
//! the transport (WSS + mTLS, ADR-0011) authenticates the node, decodes frames and feeds this, so the same
//! logic is testable without sockets. The producer id comes from the authenticated identity, never from the
//! node's own messages.
//!
//! Order: `hello` → `resume` → (`event` | `snapshot_required`)*. Anything out of order is `protocol.invalid_message`; an event that
//! names another producer than the certificate is `protocol.producer_mismatch`.
//!
//! `SnapshotRequired` from the node (ADR-0054) says it cannot replay from where the hub asked: the next event above what the
//! hub holds becomes the new base of this producer's numbering, once, and the skipped numbers are recorded as lost.

use agora_protocol::handshake::{negotiate, Support};
use agora_protocol::v1::{Event, Hello, Resume, ResumeOk, Role, Welcome};
use agora_protocol::{Error, ErrorCode};
use prost::Message;
use std::ops::Deref;

use crate::store::{Append, EventStore, StoreError};

/// What happened to one received event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ingest {
    /// Stored at global log position `pos`; `acked` is the highest contiguous seq now held for this node.
    Applied { acked: u64, pos: u64 },
    /// Already held; `acked` is unchanged and may be re-sent.
    Duplicate { acked: u64 },
    /// Not the next event. Nothing was stored; the node must replay from `expected` (answer with `ResumeOk`).
    Gap { expected: u64 },
    /// Stored as the new base after the node's `SnapshotRequired` (ADR-0054): `from_seq..=to_seq` were skipped and are recorded as
    /// lost. Otherwise like `Applied`.
    Resynced {
        acked: u64,
        pos: u64,
        from_seq: u64,
        to_seq: u64,
    },
}

#[derive(Debug)]
pub enum SessionError {
    /// The peer broke the protocol; send this error and close.
    Protocol(Error),
    Store(StoreError),
    /// t-6238 (the event resend audit's S5): the hub holds another event at this node's `seq`, so nothing was stored and the link
    /// ends; a node that agreed `events.refused.v1` is told so first (`EventRefused`).
    Divergent {
        seq: u64,
    },
}

impl From<Error> for SessionError {
    fn from(e: Error) -> Self {
        Self::Protocol(e)
    }
}

impl From<StoreError> for SessionError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

fn invalid(field: &str) -> SessionError {
    Error::new(ErrorCode::ProtocolInvalidMessage)
        .with("field", field)
        .into()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    New,
    Negotiated,
    Ready,
}

pub struct NodeSession<S> {
    store: S,
    producer: String,
    support: Support,
    phase: Phase,
    /// When the node said it cannot replay (ADR-0054) and no event above the hub's ack has come since.
    resync_at_ms: Option<u64>,
    last_ignored_board_log: Option<std::time::Instant>,
    /// ADR-0156 slice 1 (t-2809): this link agreed on `usage.quota_routes.v1`, so a route reading is kept with its body.
    quota_routes: bool,
    /// ADR-0155 (t-2125 slice 2b-2b): this link agreed on `team.v1`, so a team change naming this node as its board's writer is kept
    /// with its body.
    teams: bool,
    /// ADR-0041 Amendment C (t-3922): this link agreed on `node.typing.v1`, so a typing report is kept with its body.
    node_typing: bool,
    /// t-13685: this link agreed on `hub.standby_ready.v1`, so a standby's readiness is kept with its body.
    standby_ready: bool,
    jobs: bool,
    /// t-12005: this link agreed on `job.resources.v1`, so a running job's figures are kept with their body.
    job_resources: bool,
    /// ADR-0210: this link agreed on `agents.pause.v1`, so a pause is kept with its body.
    pauses: bool,
    /// ADR-0147 Amendment B (t-3966): this link agreed on `mesh.unread_keys.v1`, so an unread count is kept with its keys.
    unread_keys: bool,
    unread_wake: bool,
    unread_outcome: bool,
    unread_turn: bool,
    unread_box: bool,
}

/// One event as the hub will store it ([`NodeSession::prepare`]).
struct Prepared {
    ev: Event,
    ignored_board: bool,
    /// [`crate::event_run::quiet`], of the event as it was sent.
    quiet: bool,
    /// Its bytes, when they are not the ones sent.
    rewritten: Option<Vec<u8>>,
}

/// Quiet events that follow each other in number, ready to be stored in one commit ([`NodeSession::front_run`]).
pub(crate) struct Run {
    /// Each event as it will be shown, with the bytes to store.
    events: Vec<(Event, Vec<u8>)>,
}

impl<S: Deref<Target = crate::store::SqliteStore>> NodeSession<S> {
    /// The quiet events at the front of `batch` that may share a commit (t-13731), when there are at least two. Changes nothing in the
    /// session. An event that would be refused ends the run and is left for [`event_stored`](Self::event_stored), which says why.
    pub(crate) fn front_run<'a>(
        &self,
        batch: impl IntoIterator<Item = &'a Vec<u8>>,
    ) -> Option<Run> {
        // The first event after a node said it cannot replay may jump: it goes alone (ADR-0054).
        if self.resync_at_ms.is_some() {
            return None;
        }
        let mut events: Vec<(Event, Vec<u8>)> = Vec::new();
        for payload in batch {
            let Ok(p) = self.prepare(payload, |_, _| false) else {
                break;
            };
            let next = events
                .last()
                .is_none_or(|(before, _)| before.seq.checked_add(1) == Some(p.ev.seq));
            // A number or time the store cannot hold is its own event's error.
            let fits = i64::try_from(p.ev.seq).is_ok() && i64::try_from(p.ev.at_ms).is_ok();
            if !(p.quiet && next && fits) {
                break;
            }
            // Shown as it is stored, as `Hub::ingest_locked` does.
            events.push(match p.rewritten {
                Some(bytes) => (Event::decode(bytes.as_slice()).unwrap_or(p.ev), bytes),
                None => (p.ev, payload.clone()),
            });
        }
        (events.len() > 1).then_some(Run { events })
    }

    /// Stores `run` in one commit and returns each event with its position, in order. `None`, with nothing written, when the store does
    /// not hold exactly the numbers before it: the caller takes its events one by one.
    pub(crate) fn store_run(&self, run: Run) -> Result<Option<Vec<(u64, Event)>>, StoreError> {
        let rows: Vec<(u64, u64, &[u8])> = run
            .events
            .iter()
            .map(|(ev, bytes)| (ev.seq, ev.at_ms, bytes.as_slice()))
            .collect();
        let positions = self.store.append_run(&self.producer, &rows)?;
        Ok(positions.map(|p| {
            p.into_iter()
                .zip(run.events.into_iter().map(|(ev, _)| ev))
                .collect()
        }))
    }
}

impl<S: Deref<Target: EventStore>> NodeSession<S> {
    /// `producer` is the node id from its client certificate.
    pub fn new(store: S, producer: &str, support: &Support) -> Self {
        Self {
            store,
            producer: producer.to_string(),
            support: support.clone(),
            phase: Phase::New,
            resync_at_ms: None,
            last_ignored_board_log: None,
            quota_routes: false,
            teams: false,
            node_typing: false,
            standby_ready: false,
            jobs: false,
            job_resources: false,
            pauses: false,
            unread_keys: false,
            unread_wake: false,
            unread_outcome: false,
            unread_turn: false,
            unread_box: false,
        }
    }

    pub(crate) fn producer(&self) -> &str {
        &self.producer
    }

    pub fn hello(&mut self, hello: &Hello, now_ms: u64) -> Result<Welcome, SessionError> {
        if self.phase != Phase::New {
            return Err(invalid("hello"));
        }
        if hello.role != Role::Node as i32 {
            return Err(invalid("role"));
        }
        let welcome = negotiate(hello, &self.support, &self.producer, now_ms)?;
        self.quota_routes = welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::QUOTA_ROUTES_V1);
        self.teams = welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::TEAM_V1);
        self.pauses = welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::AGENTS_PAUSE_V1);
        self.jobs = welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::JOB_V1);
        self.standby_ready = welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::HUB_STANDBY_READY_V1);
        self.job_resources = welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::JOB_RESOURCES_V1);
        self.node_typing = welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::NODE_TYPING_V1);
        self.unread_wake = [
            agora_protocol::handshake::MESH_UNREAD_V1,
            agora_protocol::handshake::MESH_UNREAD_WAKE_V1,
        ]
        .iter()
        .all(|cap| welcome.capabilities.iter().any(|c| c == *cap));
        self.unread_outcome = [
            agora_protocol::handshake::MESH_UNREAD_V1,
            agora_protocol::handshake::MESH_UNREAD_WAKE_OUTCOME_V1,
        ]
        .iter()
        .all(|cap| welcome.capabilities.iter().any(|c| c == *cap));
        self.unread_turn = [
            agora_protocol::handshake::MESH_UNREAD_V1,
            agora_protocol::handshake::MESH_WAKE_TURN_V1,
        ]
        .iter()
        .all(|cap| welcome.capabilities.iter().any(|c| c == *cap));
        self.unread_box = [
            agora_protocol::handshake::MESH_UNREAD_V1,
            agora_protocol::handshake::MESH_UNREAD_BOX_V1,
        ]
        .iter()
        .all(|cap| welcome.capabilities.iter().any(|c| c == *cap));
        self.unread_keys = welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::MESH_UNREAD_KEYS_V1);
        self.phase = Phase::Negotiated;
        Ok(welcome)
    }

    /// The hub's own record decides where replay starts: whatever the node believes, `from_seq` is the first
    /// event the hub does not hold. (A node that lost its buffer is caught by `Gap` on the first event.)
    pub fn resume(&mut self, _request: &Resume) -> Result<ResumeOk, SessionError> {
        if self.phase != Phase::Negotiated {
            return Err(invalid("resume"));
        }
        let acked = self.store.acked(&self.producer)?;
        self.phase = Phase::Ready;
        Ok(ResumeOk {
            from_seq: acked + 1,
        })
    }

    /// The node cannot replay from where the hub asked (ADR-0054): its next event above the hub's ack becomes the new base. Only
    /// after the handshake; a second one before such an event changes nothing more.
    pub fn snapshot_required(&mut self, now_ms: u64) -> Result<(), SessionError> {
        if self.phase != Phase::Ready {
            return Err(invalid("snapshot_required"));
        }
        self.resync_at_ms.get_or_insert(now_ms);
        Ok(())
    }

    /// Decode and store one event payload from this node.
    pub fn event(&mut self, payload: &[u8]) -> Result<Ingest, SessionError> {
        self.event_stored(payload, |_, _| true)
            .map(|(outcome, _)| outcome)
    }

    /// Decode, clamp, and store one event payload, also returning the rewritten bytes when clamping changed them.
    pub(crate) fn event_stored(
        &mut self,
        payload: &[u8],
        accepts_local_board: impl FnOnce(&str, &agora_protocol::v1::LocalTaskBoardChanged) -> bool,
    ) -> Result<(Ingest, Option<Vec<u8>>), SessionError> {
        let Prepared {
            ev,
            ignored_board,
            rewritten,
            ..
        } = self.prepare(payload, accepts_local_board)?;
        let raw = payload;
        let payload = rewritten.as_deref().unwrap_or(raw);
        let before_resync = self
            .resync_at_ms
            .map(|_| self.store.acked(&self.producer))
            .transpose()?;
        let appended = self.store.append_resent(
            &self.producer,
            ev.seq,
            ev.at_ms,
            payload,
            self.resync_at_ms,
            &|row| same_resend(row, raw),
        )?;
        let ingest = match appended {
            Append::Applied { pos } => {
                // The first event above the ack ends the resync, jump or not: it is allowed once.
                self.resync_at_ms = None;
                Ingest::Applied {
                    acked: self.store.acked(&self.producer)?,
                    pos,
                }
            }
            Append::Resynced {
                pos,
                from_seq,
                to_seq,
            } => {
                self.resync_at_ms = None;
                Ingest::Resynced {
                    acked: self.store.acked(&self.producer)?,
                    pos,
                    from_seq,
                    to_seq,
                }
            }
            Append::Duplicate => {
                let acked = self.store.acked(&self.producer)?;
                if before_resync.is_some_and(|before| ev.seq > before && acked >= ev.seq) {
                    self.resync_at_ms = None;
                }
                Ingest::Duplicate { acked }
            }
            Append::Gap { expected } => Ingest::Gap { expected },
            Append::Divergent { seq } => return Err(SessionError::Divergent { seq }),
        };
        if ignored_board
            && matches!(ingest, Ingest::Applied { .. } | Ingest::Resynced { .. })
            && self
                .last_ignored_board_log
                .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(60))
        {
            self.last_ignored_board_log = Some(std::time::Instant::now());
            crate::log_line!(
                "local_board.event_ignored[node={} seq={}]",
                self.producer,
                ev.seq
            );
        }
        Ok((ingest, rewritten))
    }

    /// Everything said about one event before it is stored: whether it is refused, taken as a blank row, or kept with a bounded time.
    /// Changes nothing in the session, so a run the store does not take ([`store_run`](Self::store_run)) leaves it as it was.
    fn prepare(
        &self,
        payload: &[u8],
        accepts_local_board: impl FnOnce(&str, &agora_protocol::v1::LocalTaskBoardChanged) -> bool,
    ) -> Result<Prepared, SessionError> {
        if self.phase != Phase::Ready {
            return Err(invalid("event"));
        }
        let mut ev = Event::decode(payload).map_err(|_| invalid("event"))?;
        // Its own name or nothing: a node's buffer from before enrollment (`local`) or under another name is refused with a code
        // that says so, which the transport sends as its close reason.
        if ev.producer_id != self.producer {
            let shown: String = ev.producer_id.chars().take(64).collect();
            return Err(Error::new(ErrorCode::ProtocolProducerMismatch)
                .with("node_id", self.producer.as_str())
                .with("producer_id", shown.as_str())
                .into());
        }
        if ev.seq == 0 {
            return Err(invalid("seq"));
        }
        // A node speaks for itself only (threat model T19). A fact naming another node would end that node's agents, say it is
        // online or gone, overwrite its numbers, or list this node's folders, agents and terminals on it (and in its projects).
        // Presence (ADR-0070) and forgetting are the hub's own facts, written from the certificate-authenticated connection.
        match ev.body.as_ref().map(crate::projection::named_node) {
            Some(Err(field)) => return Err(invalid(field)),
            Some(Ok(Some(node))) if node != self.producer => return Err(invalid("node_id")),
            _ => {}
        }
        // Asked before the body may be blanked below.
        let quiet = ev.body.as_ref().is_some_and(crate::event_run::quiet);
        let ignored_board = matches!(
            &ev.body,
            Some(agora_protocol::v1::event::Body::LocalTaskBoardChanged(change))
                if !crate::projection::valid_local_board_change(&self.producer, change)
                    || !accepts_local_board(&self.producer, change)
        );
        // ADR-0156 slice 1 (t-2154, agent-113's Q-A): a node's route reading on a link that did not agree on `usage.quota_routes.v1`
        // is taken as a blank row, its number used and its body never stored or shown (t-2809: kept whole on a link that agreed).
        // Refusing it would end the node's session, and the node would send it again on every redial: the link would stall for good.
        // ADR-0155 (t-2125 slices 2a-2, 2b-2b): so is a node's team change on a link that did not agree on `team.v1`, or one that
        // does not name this node as its board's writer (a node states only the teams its own board writes) or breaks a rule of the
        // team (`valid_team_change`), so a statement the hub would refuse never reaches a window.
        // F2452 (t-2866): an agent the hub could not key or read back (an id that is empty, too long, or holds a `/` or a control
        // character; never one a node mints) is taken the same way: its number used, its body never stored or shown.
        let ignored = ignored_board
            || matches!(
                &ev.body,
                Some(agora_protocol::v1::event::Body::TeamChanged(change))
                    if !self.teams
                        || !crate::projection::teams::valid_team_change(&self.producer, change)
            )
            || matches!(
                &ev.body,
                Some(agora_protocol::v1::event::Body::AgentStarted(started))
                    if !crate::projection::plain_agent_id(&started.agent_id)
            )
            || (!self.quota_routes
                && matches!(
                    &ev.body,
                    Some(agora_protocol::v1::event::Body::QuotaRouteObserved(_))
                ))
            // ADR-0041 Amendment C (t-3922): so is a typing report on a link that did not agree on `node.typing.v1`.
            || matches!(&ev.body,Some(agora_protocol::v1::event::Body::JobChanged(j))
                if !self.jobs || !crate::projection::jobs::valid(j))
            || matches!(&ev.body,Some(agora_protocol::v1::event::Body::JobResources(r))
                if !self.job_resources || !crate::projection::jobs::valid_figures(r))
            // ADR-0210: a pause that no node says in this shape reaches no window either.
            || matches!(&ev.body,Some(agora_protocol::v1::event::Body::AgentsPauseChanged(p))
                if !self.pauses || !crate::projection::pauses::valid(p))
            || (!self.standby_ready
                && matches!(
                    &ev.body,
                    Some(agora_protocol::v1::event::Body::StandbyReadyChanged(_))
                ))
            || (!self.node_typing
                && matches!(
                    &ev.body,
                    Some(agora_protocol::v1::event::Body::NodeTyping(_))
                ));
        // ADR-0091: a plan-limit reading is never newer than this hub's own clock (plus a little skew), whatever the node's clock says;
        // the stored event carries the bounded time, so a restart reads the same.
        let rewritten = if ignored {
            // A rejected board row still consumes its sequence. Its content must
            // never become visible later, even if the writer subsequently joins.
            ev.body = None;
            Some(ev.encode_to_vec())
        } else {
            // ADR-0041 Amendment C (t-3922): a typing report is stored with only a reason the hub keeps, so each row stays small.
            // ADR-0147 Amendment B (t-3966): an unread count with only the keys the hub keeps (none on a link that did not agree).
            bound_quota_time(&ev, now_ms())
                .or_else(|| bound_typing_reason(&ev))
                .or_else(|| bound_job(&ev))
                .or_else(|| {
                    bound_unread(
                        &ev,
                        self.unread_keys,
                        self.unread_wake,
                        self.unread_outcome,
                        self.unread_turn,
                        self.unread_box,
                    )
                })
        };
        Ok(Prepared {
            ev,
            ignored_board,
            quiet,
            rewritten,
        })
    }
}

/// F2418: whether `row`, the event the hub holds at this producer's number, is the node's resent event `raw` as the hub stored it.
/// Asked only when the number is held already. The hub rewrites some events before storing: a local board row it refuses is kept with
/// its body blanked (a pure function of the event; only whether it applies depends on the view, which can change between sends); an arm
/// gated by a capability (`gated_events::GATED`) is kept blank on a link that did not agree on it (t-2872); and a plan-limit or route
/// reading is cut to the hub's clock then (`bound_quota_time`): the row's own cut is applied, never the clock's now, and only a cut,
/// which moves the time back; an unread count's keys are kept only on a link that agreed and cut to its count (t-3966), so an unread
/// count that differs only in its keys is the same event. Everything else must be byte-exact. A blanked row matches any board change at the same
/// producer, number and time, since its body is gone. That is accepted: the stored row shows nothing either way, and a refused change
/// was never to be shown.
fn same_resend(row: &[u8], raw: &[u8]) -> bool {
    use agora_protocol::v1::event::Body;
    if row == raw {
        return true;
    }
    // t-2872 (t-2547 hardening): an arm gated by a capability (`agora_protocol::gated_events::GATED`) is kept blank on a link that did
    // not agree on it, and a node of t-2547 strips it on such a link itself. A held blank row and a resend of that arm, or a held arm and
    // a blank resend, at the same producer, number and time, are the same event; decided from the table, so an arm added to it later is
    // covered too.
    let blank = |bytes: &[u8]| {
        Event::decode(bytes).ok().map(|mut e| {
            e.body = None;
            e.encode_to_vec()
        })
    };
    let gated = |bytes: &[u8]| agora_protocol::gated_events::needed_capability(bytes).is_some();
    if (gated(raw) && blank(raw).as_deref() == Some(row))
        || (gated(row) && blank(row).as_deref() == Some(raw))
    {
        return true;
    }
    // t-2316 (ADR-0122 Amendment B decision 7): a node sends an agent start without the items it did not give the agent to a hub that
    // did not agree `share.items.not_given`, and keeps it whole in its log. Held without them and resent whole after this hub agreed
    // (or held whole and resent without them, by a hub that no longer agrees), at the same producer, number and time, it is the same
    // event; a start with another set of given items is not.
    let bare = agora_protocol::gated_events::without_items_not_given;
    if matches!(bare(raw), std::borrow::Cow::Owned(b) if b == row)
        || matches!(bare(row), std::borrow::Cow::Owned(b) if b == raw)
    {
        return true;
    }
    let Ok(mut ev) = Event::decode(raw) else {
        return false;
    };
    // ADR-0041 Amendment C (t-3922): a typing report the hub kept with its reason cleared.
    if bound_typing_reason(&ev).is_some_and(|kept| kept == row) {
        return true;
    }
    // t-13310: a job's change held with its reason or figures cleared; also by a hub that knew fewer words than this one.
    if let (Some(Body::JobChanged(sent)), Ok(held)) = (ev.body.as_ref(), Event::decode(row)) {
        if let Some(Body::JobChanged(h)) = &held.body {
            let mut sent = sent.clone();
            sent.resources = None;
            if h.reason.is_empty() {
                sent.reason.clear();
            }
            let sent = Event {
                body: Some(Body::JobChanged(sent)),
                ..ev.clone()
            };
            return sent == held;
        }
    }
    // ADR-0147 Amendment B (t-3966): an unread count held with other keys than it is resent with, and otherwise the same: the hub
    // kept none on a link that did not agree, or cut them, and a node strips them on such a link itself. The keys are a hint for the
    // window's count; the event is the count.
    if let (Some(Body::AgentUnreadChanged(_)), Ok(mut held)) =
        (ev.body.as_ref(), Event::decode(row))
    {
        if let Some(Body::AgentUnreadChanged(h)) = held.body.as_mut() {
            h.keys.clear();
            h.wake_reason = 0;
            h.wake_outcome = 0;
            h.wake_turn = 0;
            h.r#box = 0;
            let mut sent = ev.clone();
            if let Some(Body::AgentUnreadChanged(s)) = sent.body.as_mut() {
                s.keys.clear();
                s.wake_reason = 0;
                s.wake_outcome = 0;
                s.wake_turn = 0;
                s.r#box = 0;
            }
            return sent == held;
        }
    }
    match ev.body.as_mut() {
        Some(Body::LocalTaskBoardChanged(_)) => {
            ev.body = None;
            ev.encode_to_vec() == row
        }
        // F2452 (t-2866): an agent start the hub kept blank for its id.
        Some(Body::AgentStarted(started))
            if !crate::projection::plain_agent_id(&started.agent_id) =>
        {
            ev.body = None;
            ev.encode_to_vec() == row
        }
        // A route reading the hub kept with its time bounded (t-2809); one it kept blank is decided above.
        Some(Body::QuotaRouteObserved(sent)) => {
            let Ok(Event {
                body: Some(Body::QuotaRouteObserved(held)),
                ..
            }) = Event::decode(row)
            else {
                return false;
            };
            if held.observed_at_ms >= sent.observed_at_ms {
                return false;
            }
            sent.observed_at_ms = held.observed_at_ms;
            ev.encode_to_vec() == row
        }
        Some(Body::AgentQuotaObserved(sent)) => {
            let Ok(Event {
                body: Some(Body::AgentQuotaObserved(held)),
                ..
            }) = Event::decode(row)
            else {
                return false;
            };
            if held.observed_at_ms >= sent.observed_at_ms {
                return false;
            }
            sent.observed_at_ms = held.observed_at_ms;
            ev.encode_to_vec() == row
        }
        _ => false,
    }
}

/// How far ahead of the receiver's clock a reading's time may be (clock skew between a node and the hub).
pub(crate) const QUOTA_SKEW_MS: u64 = 120_000;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// ADR-0091: the encoded event with `observed_at_ms` cut back to `now_ms + skew`, or `None` when it is a different event or already
/// within bounds. A node whose clock is ahead cannot win a window forever by dating its readings in the future.
pub(crate) fn bound_quota_time(ev: &Event, now_ms: u64) -> Option<Vec<u8>> {
    use agora_protocol::v1::event::Body;
    let observed = match &ev.body {
        Some(Body::AgentQuotaObserved(q)) => q.observed_at_ms,
        // ADR-0156 slice 1 (t-2809): a route reading's age decides whether a route is ready (note 6): never younger than the hub's
        // clock says.
        Some(Body::QuotaRouteObserved(q)) => q.observed_at_ms,
        _ => return None,
    };
    let limit = now_ms.saturating_add(QUOTA_SKEW_MS);
    if observed <= limit {
        return None;
    }
    let mut cut = ev.clone();
    match cut.body.as_mut() {
        Some(Body::AgentQuotaObserved(c)) => c.observed_at_ms = limit,
        Some(Body::QuotaRouteObserved(c)) => c.observed_at_ms = limit,
        _ => {}
    }
    Some(cut.encode_to_vec())
}

/// ADR-0041 Amendment C (t-3922): the encoded typing report with a `reason` the hub does not keep cleared
/// ([`crate::projection::typing_reason_kept`]), or `None` when it is a different event or kept as it is. A node cannot make a stored
/// row large or put text in it.
pub(crate) fn bound_typing_reason(ev: &Event) -> Option<Vec<u8>> {
    use agora_protocol::v1::event::Body;
    match &ev.body {
        Some(Body::NodeTyping(t)) if !crate::projection::typing_reason_kept(t) => {
            let mut kept = ev.clone();
            if let Some(Body::NodeTyping(t)) = kept.body.as_mut() {
                t.reason.clear();
            }
            Some(kept.encode_to_vec())
        }
        // t-13685: the same for a standby's reason.
        Some(Body::StandbyReadyChanged(s)) if !crate::projection::standby_reason_kept(s) => {
            let mut kept = ev.clone();
            if let Some(Body::StandbyReadyChanged(s)) = kept.body.as_mut() {
                s.reason.clear();
            }
            Some(kept.encode_to_vec())
        }
        // ADR-0210: who asked for a pause is named by the hub as it hands the pause on, never by a machine.
        Some(Body::AgentsPauseChanged(p)) if !p.person_name.is_empty() => {
            let mut kept = ev.clone();
            if let Some(Body::AgentsPauseChanged(p)) = kept.body.as_mut() {
                p.person_name.clear();
            }
            Some(kept.encode_to_vec())
        }
        _ => None,
    }
}

/// t-13310, t-12005: the encoded job change without what a node does not say ([`crate::projection::jobs::kept`]), or `None` when it is a
/// different event or kept as it is.
fn bound_job(ev: &Event) -> Option<Vec<u8>> {
    use agora_protocol::v1::event::Body;
    let Some(Body::JobChanged(j)) = &ev.body else {
        return None;
    };
    let kept = crate::projection::jobs::kept(j);
    (kept != *j).then(|| {
        Event {
            body: Some(Body::JobChanged(kept)),
            ..ev.clone()
        }
        .encode_to_vec()
    })
}

/// ADR-0147 Amendment B (t-3966): the encoded unread count with the keys the hub keeps: none on a link that did not agree on
/// `mesh.unread_keys.v1`, else at most [`agora_protocol::MAX_UNREAD_KEYS`] and never more than its count
/// ([`agora_protocol::unread_keys_kept`]); `None` when it is a different event or kept as it is. A node cannot make a stored row
/// large, and a hub never keeps keys a link did not agree to send.
fn bound_unread(
    ev: &Event,
    agreed: bool,
    wake: bool,
    outcome: bool,
    turn: bool,
    in_box: bool,
) -> Option<Vec<u8>> {
    use agora_protocol::v1::event::Body;
    let Some(Body::AgentUnreadChanged(u)) = &ev.body else {
        return None;
    };
    let kept = if agreed {
        agora_protocol::unread_keys_kept(u.count, &u.keys)
    } else {
        Vec::new()
    };
    let reason = if wake && u.count > 0 {
        u.wake_reason() as i32
    } else {
        0
    };
    let outcome = if outcome && u.count > 0 {
        u.wake_outcome() as i32
    } else {
        0
    };
    // ADR-0190 Amendment E: likewise only from a link that agreed, and only a value this hub knows.
    let turn = if turn && u.count > 0 {
        u.wake_turn() as i32
    } else {
        0
    };
    // t-14604: a value this build does not know is kept as unspecified.
    let in_box = if in_box && u.count > 0 {
        u.r#box() as i32
    } else {
        0
    };
    if kept == u.keys
        && reason == u.wake_reason
        && outcome == u.wake_outcome
        && turn == u.wake_turn
        && in_box == u.r#box
    {
        return None;
    }
    let mut bounded = ev.clone();
    if let Some(Body::AgentUnreadChanged(b)) = bounded.body.as_mut() {
        b.keys = kept;
        b.wake_reason = reason;
        b.wake_outcome = outcome;
        b.wake_turn = turn;
        b.r#box = in_box;
    }
    Some(bounded.encode_to_vec())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use super::*;
    use crate::store::SqliteStore;
    use agora_protocol::v1::event::Body;
    use agora_protocol::v1::NodeOnline;

    fn support() -> Support {
        Support {
            generations: vec![1],
            capabilities: vec!["terminal.raw".into()],
            required: vec![],
        }
    }

    fn node_hello() -> Hello {
        Hello {
            known_hub_epoch: 0,
            role: Role::Node as i32,
            protocol_generations: vec![1],
            capabilities: vec!["terminal.raw".into(), "unknown.thing".into()],
            build: "t".into(),
            locale: None,
            hub_record: None,
        }
    }

    fn event(producer: &str, seq: u64) -> Vec<u8> {
        Event {
            producer_id: producer.into(),
            seq,
            at_ms: 1,
            body: Some(agora_protocol::v1::event::Body::NodeOnline(NodeOnline {
                node_id: producer.into(),
                ..NodeOnline::default()
            })),
        }
        .encode_to_vec()
    }

    fn ready<'a>(
        store: &'a SqliteStore,
        support: &'a Support,
        id: &str,
    ) -> NodeSession<&'a SqliteStore> {
        let mut s = NodeSession::new(store, id, support);
        s.hello(&node_hello(), 0).unwrap();
        s.resume(&Resume::default()).unwrap();
        s
    }

    fn code(e: SessionError) -> ErrorCode {
        match e {
            SessionError::Protocol(e) => e.code,
            SessionError::Store(e) => panic!("{e}"),
            SessionError::Divergent { seq } => panic!("divergent at {seq}"),
        }
    }

    #[test]
    fn hello_negotiates_and_names_the_peer_by_identity() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = NodeSession::new(&store, "node-a", &sup);
        let w = s.hello(&node_hello(), 7).unwrap();
        assert_eq!(w.peer_id, "node-a");
        assert_eq!(w.capabilities, ["terminal.raw"]);
        assert_eq!(w.server_time_ms, 7);
    }

    #[test]
    fn only_nodes_may_use_a_node_session() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = NodeSession::new(&store, "n", &sup);
        let mut h = node_hello();
        h.role = Role::Client as i32;
        assert_eq!(
            code(s.hello(&h, 0).unwrap_err()),
            ErrorCode::ProtocolInvalidMessage
        );
    }

    /// ADR-0070: presence is the hub's fact; a node that sends a `NodeLink` (for itself or another node) is refused.
    #[test]
    fn a_node_cannot_send_presence() {
        let store = SqliteStore::open_in_memory().unwrap();
        let sup = support();
        let mut s = NodeSession::new(&store, "n1", &sup);
        s.hello(&node_hello(), 0).unwrap();
        s.resume(&Resume::default()).unwrap();
        let ev = Event {
            producer_id: "n1".into(),
            seq: 1,
            at_ms: 1,
            body: Some(agora_protocol::v1::event::Body::NodeLink(
                agora_protocol::v1::NodeLink {
                    node_id: "n2".into(),
                    up: true,
                    ..Default::default()
                },
            )),
        }
        .encode_to_vec();
        assert!(s.event(&ev).is_err());
        assert_eq!(store.acked("n1").unwrap(), 0);
    }

    /// Every body that carries a node id, naming `node` (local ids `c`, `a`, `t`, `w`).
    pub(crate) fn naming(node: &str) -> Vec<Body> {
        use agora_protocol::v1;
        let node = node.to_string();
        vec![
            Body::NodeOnline(v1::NodeOnline {
                node_id: node.clone(),
                ..Default::default()
            }),
            Body::NodeOffline(v1::NodeOffline {
                node_id: node.clone(),
            }),
            Body::NodeResources(v1::NodeResources {
                node_id: node.clone(),
                agents_running: 7,
                ..Default::default()
            }),
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "c".into(),
                node_id: node.clone(),
                ..Default::default()
            }),
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "a".into(),
                node_id: node.clone(),
                ..Default::default()
            }),
            Body::TerminalOpened(v1::TerminalOpened {
                terminal_id: "t".into(),
                node_id: node.clone(),
                ..Default::default()
            }),
            Body::WorkspaceRegistered(v1::WorkspaceRegistered {
                workspace_id: "w".into(),
                node_id: node,
                ..Default::default()
            }),
        ]
    }

    /// Threat model T19: a node speaks for itself only. A fact that names another node, nobody, or this node spelled otherwise is
    /// refused (`field = node_id`) and not stored; the same fact naming the sender is stored.
    #[test]
    fn a_fact_that_names_a_node_must_name_the_sender() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n1");
        let at = |seq: u64, body| {
            Event {
                producer_id: "n1".into(),
                seq,
                at_ms: 1,
                body: Some(body),
            }
            .encode_to_vec()
        };
        let refused = Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "node_id");
        let mut seq = 0;
        for (i, own) in naming("n1").into_iter().enumerate() {
            for other in ["n2", "", "N1"] {
                match s.event(&at(seq + 1, naming(other).swap_remove(i))) {
                    Err(SessionError::Protocol(e)) => {
                        assert_eq!(e, refused, "{own:?} naming {other:?}")
                    }
                    got => panic!("{own:?} naming {other:?}: {got:?}"),
                }
                assert_eq!(store.acked("n1").unwrap(), seq);
            }
            seq += 1;
            assert_eq!(
                s.event(&at(seq, own)).unwrap(),
                Ingest::Applied {
                    acked: seq,
                    pos: seq
                }
            );
        }
    }

    /// ADR-0073, ADR-0053: forgetting a machine or an agent is the hub's own fact, like presence; a node that sends one (about another
    /// machine or itself) is refused and nothing is stored.
    #[test]
    fn a_node_cannot_forget_a_machine_or_an_agent() {
        use agora_protocol::v1::{AgentForgotten, NodeForgotten};
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n1");
        let facts = [
            (
                Body::NodeForgotten(NodeForgotten {
                    node_id: "n2".into(),
                    refused_return: true,
                }),
                "node_forgotten",
            ),
            (
                Body::NodeForgotten(NodeForgotten {
                    node_id: "n1".into(),
                    refused_return: false,
                }),
                "node_forgotten",
            ),
            (
                Body::AgentForgotten(AgentForgotten {
                    agent_id: "n2/a".into(),
                }),
                "agent_forgotten",
            ),
            (
                Body::AgentForgotten(AgentForgotten {
                    agent_id: "n1/a".into(),
                }),
                "agent_forgotten",
            ),
        ];
        for (body, field) in facts {
            let ev = Event {
                producer_id: "n1".into(),
                seq: 1,
                at_ms: 1,
                body: Some(body.clone()),
            }
            .encode_to_vec();
            match s.event(&ev) {
                Err(SessionError::Protocol(e)) => assert_eq!(
                    e,
                    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field)
                ),
                got => panic!("{body:?}: {got:?}"),
            }
        }
        assert_eq!(store.acked("n1").unwrap(), 0);
    }

    /// ADR-0174: a machine refusing the hub's team is the hub's own word; a node that sends one (about itself or another machine,
    /// refused or cleared) is refused and nothing is stored.
    #[test]
    fn a_node_cannot_say_a_machine_refuses_the_hubs_team() {
        use agora_protocol::v1::TeamStatementRefused;
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n1");
        for (node, cleared) in [("n1", false), ("n2", false), ("n1", true)] {
            let body = Body::TeamStatementRefused(TeamStatementRefused {
                project_id: "p".into(),
                node_id: node.into(),
                kept_version: 9,
                hub_version: 7,
                cleared,
            });
            let ev = Event {
                producer_id: "n1".into(),
                seq: 1,
                at_ms: 1,
                body: Some(body.clone()),
            }
            .encode_to_vec();
            match s.event(&ev) {
                Err(SessionError::Protocol(e)) => assert_eq!(
                    e,
                    Error::new(ErrorCode::ProtocolInvalidMessage)
                        .with("field", "team_statement_refused")
                ),
                got => panic!("{body:?}: {got:?}"),
            }
        }
        assert_eq!(store.acked("n1").unwrap(), 0);
    }

    /// ADR-0157 Amendment B: forgetting a machine's folder is the hub's word (the owner's command); a node that sends
    /// `KnownFolderForgotten`, about itself or another machine, is refused and nothing is stored.
    #[test]
    fn a_node_cannot_say_a_folder_was_forgotten() {
        use agora_protocol::v1::KnownFolderForgotten;
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n1");
        for node in ["n1", "n2"] {
            let body = Body::KnownFolderForgotten(KnownFolderForgotten {
                node_id: node.into(),
                path: "/code/old".into(),
            });
            let ev = Event {
                producer_id: "n1".into(),
                seq: 1,
                at_ms: 1,
                body: Some(body.clone()),
            }
            .encode_to_vec();
            match s.event(&ev) {
                Err(SessionError::Protocol(e)) => assert_eq!(
                    e,
                    Error::new(ErrorCode::ProtocolInvalidMessage)
                        .with("field", "known_folder_forgotten")
                ),
                got => panic!("{body:?}: {got:?}"),
            }
        }
        assert_eq!(store.acked("n1").unwrap(), 0);
    }

    /// ADR-0155 Amendment B (t-10723): a refused carried give is the hub's own word; a node that sends one is refused and nothing is
    /// stored, so no machine can make the owner's window offer a grant.
    #[test]
    fn a_node_cannot_say_a_carried_give_waits_for_a_grant() {
        use agora_protocol::v1::TeamGiveRefused;
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n1");
        for node in ["n1", "n2"] {
            let body = Body::TeamGiveRefused(TeamGiveRefused {
                project_id: "p".into(),
                task_id: "t-1".into(),
                node_id: node.into(),
                agent_id: "a-1".into(),
                code: "approval.grant_required".into(),
            });
            let ev = Event {
                producer_id: "n1".into(),
                seq: 1,
                at_ms: 1,
                body: Some(body.clone()),
            }
            .encode_to_vec();
            match s.event(&ev) {
                Err(SessionError::Protocol(e)) => assert_eq!(
                    e,
                    Error::new(ErrorCode::ProtocolInvalidMessage)
                        .with("field", "team_give_refused")
                ),
                got => panic!("{body:?}: {got:?}"),
            }
        }
        assert_eq!(store.acked("n1").unwrap(), 0);
    }

    #[test]
    fn events_before_the_handshake_are_refused() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = NodeSession::new(&store, "n", &sup);
        assert_eq!(
            code(s.event(&event("n", 1)).unwrap_err()),
            ErrorCode::ProtocolInvalidMessage
        );
        s.hello(&node_hello(), 0).unwrap();
        assert_eq!(
            code(s.event(&event("n", 1)).unwrap_err()),
            ErrorCode::ProtocolInvalidMessage
        );
        assert_eq!(
            code(s.hello(&node_hello(), 0).unwrap_err()),
            ErrorCode::ProtocolInvalidMessage
        );
    }

    #[test]
    fn resume_starts_after_what_the_hub_holds() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        {
            let mut s = ready(&store, &sup, "n");
            s.event(&event("n", 1)).unwrap();
            s.event(&event("n", 2)).unwrap();
        }
        let mut again = NodeSession::new(&store, "n", &sup);
        again.hello(&node_hello(), 0).unwrap();
        // The node claims it only acked 0; the hub still says replay starts at 3 (it already holds 1 and 2).
        let ok = again
            .resume(&Resume {
                last_acked_seq: Some(0),
            })
            .unwrap();
        assert_eq!(ok.from_seq, 3);
    }

    #[test]
    fn ingest_reports_applied_duplicate_and_gap() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n");
        assert_eq!(
            s.event(&event("n", 1)).unwrap(),
            Ingest::Applied { acked: 1, pos: 1 }
        );
        assert_eq!(
            s.event(&event("n", 1)).unwrap(),
            Ingest::Duplicate { acked: 1 }
        );
        assert_eq!(
            s.event(&event("n", 3)).unwrap(),
            Ingest::Gap { expected: 2 }
        );
        assert_eq!(
            s.event(&event("n", 2)).unwrap(),
            Ingest::Applied { acked: 2, pos: 2 }
        );
    }

    fn store_after_a_lagging_watermark() -> SqliteStore {
        let store = SqliteStore::open_in_memory().unwrap();
        for seq in 1..=2 {
            store.append("n", seq, 1, &event("n", seq)).unwrap();
        }
        store
            .lock()
            .unwrap()
            .execute("UPDATE producers SET last_seq = 1 WHERE producer = 'n'", [])
            .unwrap();
        store
    }

    #[test]
    fn resent_event_with_identical_bytes_repairs_the_watermark_without_reapplying() {
        let (store, sup) = (store_after_a_lagging_watermark(), support());
        let mut session = ready(&store, &sup, "n");
        let before = store.events_after(0, 10).unwrap();
        session.snapshot_required(77).unwrap();
        assert_eq!(
            session.event(&event("n", 2)).unwrap(),
            Ingest::Duplicate { acked: 2 }
        );
        assert_eq!(store.events_after(0, 10).unwrap(), before);
        assert!(store.resyncs().unwrap().is_empty());
        assert_eq!(
            session.event(&event("n", 4)).unwrap(),
            Ingest::Gap { expected: 3 }
        );
        assert_eq!(
            session.event(&event("n", 3)).unwrap(),
            Ingest::Applied { acked: 3, pos: 3 }
        );
    }

    #[test]
    fn resent_event_with_different_bytes_preserves_the_log_and_watermark() {
        let (store, sup) = (store_after_a_lagging_watermark(), support());
        let mut session = ready(&store, &sup, "n");
        let before = store.events_after(0, 10).unwrap();
        let mut changed = Event::decode(event("n", 2).as_slice()).unwrap();
        changed.at_ms += 1;
        let Err(SessionError::Divergent { seq: 2 }) = session.event(&changed.encode_to_vec())
        else {
            panic!("the conflicting event must be refused as divergent at its number");
        };
        assert_eq!(store.events_after(0, 10).unwrap(), before);
        assert_eq!(store.acked("n").unwrap(), 1);
    }

    /// F2418 (the event resend audit of 44d6619cf): the hub stores two kinds of event rewritten, so a node's resend of one differs from
    /// the row in bytes while it is the same event. With a stale watermark (set by hand: no path on main leaves one), such a resend
    /// was "divergent", the link ended, and the node's redial sent it again: the stream stalled for good. `events` are seqs 1..=4;
    /// 1..=3 are stored with `stored_accepts`, then the watermark is put back to 1 and the node resends from 2 with `resend_accepts`.
    fn resend_after_a_lagging_watermark(
        events: &[Vec<u8>],
        stored_accepts: bool,
        resend_accepts: bool,
    ) -> (SqliteStore, Vec<Ingest>) {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut session = ready(&store, &sup, "n");
        for e in &events[..3] {
            session.event_stored(e, |_, _| stored_accepts).unwrap();
        }
        store
            .lock()
            .unwrap()
            .execute("UPDATE producers SET last_seq = 1 WHERE producer = 'n'", [])
            .unwrap();
        let before = store.events_after(0, 10).unwrap();
        let mut session = ready(&store, &sup, "n");
        let got = events[1..]
            .iter()
            .map(|e| session.event_stored(e, |_, _| resend_accepts).unwrap().0)
            .collect();
        let after = store.events_after(0, 10).unwrap();
        assert_eq!(
            after[..3],
            before[..],
            "a resend never changes a stored row"
        );
        (store, got)
    }

    fn quota(seq: u64, observed_at_ms: u64, used_percent: u32) -> Vec<u8> {
        Event {
            producer_id: "n".into(),
            seq,
            at_ms: 1,
            body: Some(Body::AgentQuotaObserved(
                agora_protocol::v1::AgentQuotaObserved {
                    node_id: "n".into(),
                    tool: "codex".into(),
                    window: "five_hour".into(),
                    used_percent,
                    resets_at_ms: observed_at_ms + 3_600_000,
                    source: "file".into(),
                    observed_at_ms,
                },
            )),
        }
        .encode_to_vec()
    }

    fn board_row(seq: u64) -> Vec<u8> {
        Event {
            producer_id: "n".into(),
            seq,
            at_ms: 1,
            body: Some(Body::LocalTaskBoardChanged(
                agora_protocol::v1::LocalTaskBoardChanged {
                    team_only: false,
                    project_id: "p".into(),
                    revision: 1,
                    state: agora_protocol::v1::LocalTaskBoardState::Frozen as i32,
                    task: None,
                },
            )),
        }
        .encode_to_vec()
    }

    fn route_row(seq: u64) -> Vec<u8> {
        Event {
            producer_id: "n".into(),
            seq,
            at_ms: 1,
            body: Some(Body::QuotaRouteObserved(
                agora_protocol::v1::QuotaRouteObserved {
                    route: "team-max".into(),
                    kind: "claude-code".into(),
                    window: "five_hour".into(),
                    level: "critical".into(),
                    resets_at_ms: 3_600_000,
                    observed_at_ms: 1,
                    attribution: "run".into(),
                    source: "statusline".into(),
                    ..Default::default()
                },
            )),
        }
        .encode_to_vec()
    }

    /// ADR-0156 slice 1 (t-2154, agent-113's Q-A): a node's route reading never ends its session (that would stall its link for
    /// good); it is taken as a blank row, its number used, and nothing of it is stored.
    #[test]
    fn a_route_reading_is_taken_blank_and_never_ends_the_session() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n");
        assert_eq!(
            s.event(&event("n", 1)).unwrap(),
            Ingest::Applied { acked: 1, pos: 1 }
        );
        assert_eq!(
            s.event(&route_row(2)).unwrap(),
            Ingest::Applied { acked: 2, pos: 2 }
        );
        assert_eq!(
            s.event(&event("n", 3)).unwrap(),
            Ingest::Applied { acked: 3, pos: 3 }
        );
        let held = store.events_after(1, 1).unwrap();
        let ev = Event::decode(held[0].payload.as_slice()).unwrap();
        assert_eq!((ev.producer_id.as_str(), ev.seq), ("n", 2));
        assert!(ev.body.is_none(), "a route reading's body is never stored");
    }

    /// ADR-0041 Amendment C (t-3922): a typing report is stored blank on a link that did not agree on `node.typing.v1`; on one that
    /// did, whole when its reason is a kept one and with its reason cleared otherwise, and the node's resend of what it sent is the
    /// event the hub holds.
    #[test]
    fn a_typing_report_is_kept_only_on_an_agreed_link_and_only_with_a_kept_reason() {
        use agora_protocol::v1::{NodeTyping, NodeTypingMode};
        let typing = agora_protocol::handshake::NODE_TYPING_V1;
        let row = |seq: u64, mode: NodeTypingMode, reason: &str| {
            Event {
                producer_id: "n".into(),
                seq,
                at_ms: 1,
                body: Some(Body::NodeTyping(NodeTyping {
                    mode: mode as i32,
                    reason: reason.into(),
                })),
            }
            .encode_to_vec()
        };
        let held_body = |store: &SqliteStore, seq: u64| {
            let held = store.events_after(seq - 1, 1).unwrap();
            Event::decode(held[0].payload.as_slice()).unwrap().body
        };
        // A link that did not agree.
        let plain_store = SqliteStore::open_in_memory().unwrap();
        let plain_support = support();
        let mut plain = ready(&plain_store, &plain_support, "n");
        plain.event(&event("n", 1)).unwrap();
        let sent = row(2, NodeTypingMode::Free, "");
        plain.event(&sent).unwrap();
        assert!(held_body(&plain_store, 2).is_none(), "never stored");
        assert!(same_resend(
            &plain_store.events_after(1, 1).unwrap()[0].payload,
            &sent
        ));
        // A link that agreed.
        let store = SqliteStore::open_in_memory().unwrap();
        let sup = Support {
            capabilities: vec![typing.into()],
            ..support()
        };
        let mut s = NodeSession::new(&store, "n", &sup);
        s.hello(
            &Hello {
                capabilities: vec![typing.into()],
                ..node_hello()
            },
            0,
        )
        .unwrap();
        s.resume(&Resume::default()).unwrap();
        s.event(&event("n", 1)).unwrap();
        let kept = row(2, NodeTypingMode::Unread, "policy.unreadable");
        s.event(&kept).unwrap();
        assert_eq!(
            store.events_after(1, 1).unwrap()[0].payload,
            kept,
            "a kept reason is stored as sent"
        );
        for (seq, mode, reason) in [
            (3, NodeTypingMode::Unread, "Please type yes"),
            (4, NodeTypingMode::Unread, "a".repeat(65).as_str()),
            (5, NodeTypingMode::Asks, "policy.unreadable"),
        ] {
            let sent = row(seq, mode, reason);
            s.event(&sent).unwrap();
            let held = store.events_after(seq - 1, 1).unwrap();
            let Some(Body::NodeTyping(t)) = Event::decode(held[0].payload.as_slice()).unwrap().body
            else {
                panic!("a typing report");
            };
            assert_eq!((t.mode(), t.reason.as_str()), (mode, ""), "{reason}");
            assert!(same_resend(&held[0].payload, &sent), "the node's resend");
            assert!(!same_resend(
                &held[0].payload,
                &row(seq, NodeTypingMode::Team, "")
            ));
        }
    }

    /// t-13310, t-12005: a job's change is stored with a reason the hub knows, as sent; another word, and figures a node put there, are
    /// cleared, and the node's resend of what it sent is the event the hub holds.
    #[test]
    fn a_jobs_reason_is_a_known_word_and_its_figures_are_the_hubs() {
        use agora_protocol::v1::{JobChanged, JobClass, JobResources, JobState};
        let job = agora_protocol::handshake::JOB_V1.to_string();
        let row = |seq: u64, reason: &str, figures: bool| {
            Event {
                producer_id: "n".into(),
                seq,
                at_ms: 1,
                body: Some(Body::JobChanged(JobChanged {
                    job_id: vec![1; 16],
                    agent_id: "a".into(),
                    job_class: JobClass::Test as i32,
                    state: JobState::Ended as i32,
                    reason: reason.into(),
                    memory_cap_bytes: Some(5),
                    resources: figures.then(JobResources::default),
                    ..Default::default()
                })),
            }
            .encode_to_vec()
        };
        let store = SqliteStore::open_in_memory().unwrap();
        let sup = Support {
            capabilities: vec![job.clone()],
            ..support()
        };
        let mut s = NodeSession::new(&store, "n", &sup);
        let hello = Hello {
            capabilities: vec![job],
            ..node_hello()
        };
        s.hello(&hello, 0).unwrap();
        s.resume(&Resume::default()).unwrap();
        let known = agora_protocol::JOB_REASONS;
        for (seq, word) in (1..).zip(known) {
            let sent = row(seq, word, false);
            s.event(&sent).unwrap();
            assert_eq!(store.events_after(seq - 1, 1).unwrap()[0].payload, sent);
        }
        let next = known.len() as u64 + 1;
        for (seq, word, figures, kept) in [
            (next, "Please type yes", false, ""),
            (next + 1, "memory_cap", true, "memory_cap"),
            (next + 2, "other", true, ""),
        ] {
            let sent = row(seq, word, figures);
            s.event(&sent).unwrap();
            let held = &store.events_after(seq - 1, 1).unwrap()[0].payload;
            assert_eq!(*held, row(seq, kept, false), "{word}");
            assert!(same_resend(held, &sent));
            // Another job change at the same number is not that event; a word this hub knows and the row lost is.
            let mut other = Event::decode(sent.as_slice()).unwrap();
            if let Some(Body::JobChanged(j)) = other.body.as_mut() {
                j.memory_cap_bytes = Some(6);
            }
            assert!(!same_resend(held, &other.encode_to_vec()));
            assert_eq!(
                same_resend(held, &row(seq, "time_limit", false)),
                kept.is_empty()
            );
        }
    }

    /// t-12005: a running job's figures are stored blank on a link that did not agree on them, and where they are not a node's shape.
    #[test]
    fn a_jobs_figures_are_kept_only_on_an_agreed_link_and_in_shape() {
        use agora_protocol::handshake::{JOB_RESOURCES_V1, JOB_V1};
        use agora_protocol::v1::JobResources;
        let row = |seq: u64, cpu_permille: u32| {
            Event {
                producer_id: "n".into(),
                seq,
                at_ms: 1,
                body: Some(Body::JobResources(JobResources {
                    job_id: vec![1; 16],
                    agent_id: "a".into(),
                    cpu_permille,
                    ..Default::default()
                })),
            }
            .encode_to_vec()
        };
        for agreed in [false, true] {
            let mut capabilities = vec![JOB_V1.to_string()];
            capabilities.extend(agreed.then(|| JOB_RESOURCES_V1.to_string()));
            let store = SqliteStore::open_in_memory().unwrap();
            let sup = Support {
                capabilities: capabilities.clone(),
                ..support()
            };
            let mut s = NodeSession::new(&store, "n", &sup);
            let hello = Hello {
                capabilities,
                ..node_hello()
            };
            s.hello(&hello, 0).unwrap();
            s.resume(&Resume::default()).unwrap();
            for (seq, cpu, kept) in [(1, 1000, agreed), (2, 1001, false)] {
                let sent = row(seq, cpu);
                s.event(&sent).unwrap();
                let held = &store.events_after(seq - 1, 1).unwrap()[0].payload;
                let body = Event::decode(held.as_slice()).unwrap().body;
                assert_eq!(body.is_some(), kept, "{agreed} {cpu}");
                assert!(same_resend(held, &sent));
            }
        }
    }

    #[test]
    fn unread_wake_extension_alone_does_not_enable_reasons() {
        use agora_protocol::handshake::{MESH_UNREAD_V1, MESH_UNREAD_WAKE_V1};
        for base in [false, true] {
            let store = SqliteStore::open_in_memory().unwrap();
            let mut capabilities = vec![MESH_UNREAD_WAKE_V1.to_string()];
            if base {
                capabilities.push(MESH_UNREAD_V1.to_string());
            }
            let sup = Support {
                capabilities: capabilities.clone(),
                ..support()
            };
            let mut session = NodeSession::new(&store, "n", &sup);
            session
                .hello(
                    &Hello {
                        capabilities,
                        ..node_hello()
                    },
                    0,
                )
                .unwrap();
            assert_eq!(session.unread_wake, base);
        }
    }

    #[test]
    fn unread_outcome_is_independently_negotiated_and_bounded() {
        use agora_protocol::v1::{AgentUnreadChanged, UnreadWakeOutcome};
        let started = UnreadWakeOutcome::Started as i32;
        for (agreed, count, value, expected) in [
            (false, 1, started, 0),
            (true, 0, started, 0),
            (true, 1, 999, 0),
            (true, 1, started, started),
        ] {
            let ev = Event {
                body: Some(Body::AgentUnreadChanged(AgentUnreadChanged {
                    count,
                    wake_outcome: value,
                    ..Default::default()
                })),
                ..Default::default()
            };
            let raw = bound_unread(&ev, false, false, agreed, false, false);
            if let Some(bytes) = &raw {
                assert!(same_resend(bytes, &ev.encode_to_vec()));
            }
            let held = raw.map_or(ev, |bytes| Event::decode(bytes.as_slice()).unwrap());
            let Some(Body::AgentUnreadChanged(u)) = held.body else {
                panic!("missing count")
            };
            assert_eq!(u.wake_outcome, expected);
        }
    }

    /// ADR-0190 Amendment E: a begun turn is kept only from a link that agreed on `mesh.wake_turn.v1` with the counts, only beside a
    /// count, and only as a value this hub knows; what it cut is the same event when it is sent again.
    #[test]
    fn a_begun_turn_is_kept_only_from_an_agreed_link_with_a_count() {
        use agora_protocol::handshake::{MESH_UNREAD_V1, MESH_WAKE_TURN_V1};
        use agora_protocol::v1::{AgentUnreadChanged, UnreadWakeTurn};
        let started = UnreadWakeTurn::Started as i32;
        for (agreed, count, value, expected) in [
            (false, 1, started, 0),
            (true, 0, started, 0),
            (true, 1, 999, 0),
            (true, 1, started, started),
        ] {
            let ev = Event {
                body: Some(Body::AgentUnreadChanged(AgentUnreadChanged {
                    count,
                    wake_turn: value,
                    ..Default::default()
                })),
                ..Default::default()
            };
            let raw = bound_unread(&ev, false, false, false, agreed, false);
            if let Some(bytes) = &raw {
                assert!(same_resend(bytes, &ev.encode_to_vec()));
            }
            let held = raw.map_or(ev, |bytes| Event::decode(bytes.as_slice()).unwrap());
            let Some(Body::AgentUnreadChanged(u)) = held.body else {
                panic!("missing count")
            };
            assert_eq!(u.wake_turn, expected);
        }
        for (capabilities, agreed) in [
            (vec![MESH_WAKE_TURN_V1.to_string()], false),
            (vec![MESH_UNREAD_V1.to_string()], false),
            (
                vec![MESH_UNREAD_V1.to_string(), MESH_WAKE_TURN_V1.to_string()],
                true,
            ),
        ] {
            let support = Support {
                capabilities: vec![MESH_UNREAD_V1.into(), MESH_WAKE_TURN_V1.into()],
                ..support()
            };
            let store = SqliteStore::open_in_memory().unwrap();
            let mut session = NodeSession::new(&store, "n", &support);
            session
                .hello(
                    &Hello {
                        capabilities,
                        ..node_hello()
                    },
                    0,
                )
                .unwrap();
            assert_eq!(session.unread_turn, agreed);
        }
    }

    /// t-14604: `box` is kept only with the count's capability and its own, only beside a count, and only as a value this hub knows; a
    /// resend of the row it was cut from is the same event.
    #[test]
    fn an_unread_box_is_negotiated_and_bounded() {
        use agora_protocol::handshake::{MESH_UNREAD_BOX_V1, MESH_UNREAD_V1};
        use agora_protocol::v1::{AgentUnreadChanged, UnreadBox};
        for (caps, agreed) in [
            (vec![MESH_UNREAD_BOX_V1], false),
            (vec![MESH_UNREAD_V1], false),
            (vec![MESH_UNREAD_V1, MESH_UNREAD_BOX_V1], true),
        ] {
            let store = SqliteStore::open_in_memory().unwrap();
            let capabilities: Vec<String> = caps.iter().map(|c| c.to_string()).collect();
            let sup = Support {
                capabilities: capabilities.clone(),
                ..support()
            };
            let mut session = NodeSession::new(&store, "n", &sup);
            let hello = Hello {
                capabilities,
                ..node_hello()
            };
            session.hello(&hello, 0).unwrap();
            assert_eq!(session.unread_box, agreed, "{caps:?}");
        }
        let (text, narrow) = (UnreadBox::HoldsText as i32, UnreadBox::TooNarrow as i32);
        for (agreed, count, value, expected) in [
            (false, 1, text, 0),
            (true, 0, text, 0),
            (true, 1, 999, 0),
            (true, 1, text, text),
            (true, 1, narrow, narrow),
        ] {
            let ev = Event {
                body: Some(Body::AgentUnreadChanged(AgentUnreadChanged {
                    count,
                    r#box: value,
                    ..Default::default()
                })),
                ..Default::default()
            };
            let raw = bound_unread(&ev, false, false, false, false, agreed);
            if let Some(bytes) = &raw {
                assert!(same_resend(bytes, &ev.encode_to_vec()));
            }
            let held = raw.map_or(ev, |bytes| Event::decode(bytes.as_slice()).unwrap());
            let Some(Body::AgentUnreadChanged(u)) = held.body else {
                panic!("missing count")
            };
            assert_eq!(u.r#box, expected, "{agreed} {count} {value}");
        }
    }

    #[test]
    fn unread_wake_requires_negotiation_a_count_and_a_known_reason() {
        use agora_protocol::v1::{AgentUnreadChanged, UnreadWakeReason};
        let busy = UnreadWakeReason::Busy as i32;
        for (agreed, count, reason) in [
            (false, 1, busy),
            (true, 0, busy),
            (true, 1, 999),
            (true, 1, busy),
        ] {
            let ev = Event {
                body: Some(Body::AgentUnreadChanged(AgentUnreadChanged {
                    count,
                    wake_reason: reason,
                    ..Default::default()
                })),
                ..Default::default()
            };
            let raw = bound_unread(&ev, false, agreed, false, false, false);
            if let Some(bytes) = &raw {
                assert!(same_resend(bytes, &ev.encode_to_vec()));
            }
            let held = raw.map_or(ev, |bytes| Event::decode(bytes.as_slice()).unwrap());
            let Some(Body::AgentUnreadChanged(u)) = held.body else {
                panic!("missing count")
            };
            assert_eq!(
                u.wake_reason,
                if agreed && count > 0 && reason == busy {
                    busy
                } else {
                    0
                }
            );
        }
    }

    /// ADR-0147 Amendment B (t-3966): an unread count keeps its keys only on a link that agreed on `mesh.unread_keys.v1`, at most 64
    /// and never more than its count; a resend that differs only in its keys is the same event, one with another count is not.
    #[test]
    fn an_unread_count_keeps_its_keys_only_on_an_agreed_link_cut_to_its_count() {
        use agora_protocol::v1::AgentUnreadChanged;
        let row = |seq: u64, count: u32, keys: Vec<u64>| {
            Event {
                producer_id: "n".into(),
                seq,
                at_ms: 1,
                body: Some(Body::AgentUnreadChanged(AgentUnreadChanged {
                    agent_id: "a1".into(),
                    count,
                    oldest_at_ms: 900,
                    keys,
                    wake_reason: 0,
                    wake_outcome: 0,
                    wake_turn: 0,
                    r#box: 0,
                })),
            }
            .encode_to_vec()
        };
        let held_keys = |store: &SqliteStore, seq: u64| {
            let held = store.events_after(seq - 1, 1).unwrap();
            let Some(Body::AgentUnreadChanged(u)) =
                Event::decode(held[0].payload.as_slice()).unwrap().body
            else {
                panic!("an unread count");
            };
            (u.count, u.keys, held[0].payload.clone())
        };
        // A link that did not agree: the count is kept, the keys never.
        let plain_store = SqliteStore::open_in_memory().unwrap();
        let plain_support = support();
        let mut plain = ready(&plain_store, &plain_support, "n");
        plain.event(&event("n", 1)).unwrap();
        let sent = row(2, 2, vec![7, 8]);
        plain.event(&sent).unwrap();
        let (count, keys, held) = held_keys(&plain_store, 2);
        assert_eq!((count, keys), (2, Vec::new()));
        assert!(same_resend(&held, &sent), "the node's resend with its keys");
        assert!(same_resend(&held, &row(2, 2, Vec::new())), "or without");
        assert!(!same_resend(&held, &row(2, 3, vec![7, 8])), "another count");
        // A link that agreed.
        let keys_cap = agora_protocol::handshake::MESH_UNREAD_KEYS_V1;
        let store = SqliteStore::open_in_memory().unwrap();
        let sup = Support {
            capabilities: vec![keys_cap.into()],
            ..support()
        };
        let mut s = NodeSession::new(&store, "n", &sup);
        s.hello(
            &Hello {
                capabilities: vec![keys_cap.into()],
                ..node_hello()
            },
            0,
        )
        .unwrap();
        s.resume(&Resume::default()).unwrap();
        s.event(&event("n", 1)).unwrap();
        let whole = row(2, 2, vec![7, 8]);
        s.event(&whole).unwrap();
        assert_eq!(held_keys(&store, 2).2, whole, "kept as sent");
        // More keys than items, and more than 64.
        let many: Vec<u64> = (1..=70).collect();
        for (seq, count, kept) in [(3, 1, 1), (4, 70, 64), (5, 0, 0)] {
            let sent = row(seq, count, many.clone());
            s.event(&sent).unwrap();
            let (c, keys, held) = held_keys(&store, seq);
            assert_eq!((c, keys), (count, many[..kept].to_vec()), "{count}");
            assert!(same_resend(&held, &sent), "the node's resend");
        }
    }

    /// ADR-0156 slice 1 (t-2809): on a link that agreed on `usage.quota_routes.v1` a route reading is kept whole, its observation time
    /// bounded by the hub's clock; the same link's resend of it is held.
    #[test]
    fn a_route_reading_is_kept_whole_on_a_link_that_agreed() {
        let routes = agora_protocol::handshake::QUOTA_ROUTES_V1;
        let store = SqliteStore::open_in_memory().unwrap();
        let sup = Support {
            capabilities: vec![routes.into()],
            ..support()
        };
        let mut s = NodeSession::new(&store, "n", &sup);
        let w = s
            .hello(
                &Hello {
                    capabilities: vec![routes.into()],
                    ..node_hello()
                },
                0,
            )
            .unwrap();
        assert_eq!(w.capabilities, [routes]);
        s.resume(&Resume::default()).unwrap();
        s.event(&event("n", 1)).unwrap();
        // A reading from a clock far ahead.
        let ahead = |seq: u64| {
            let mut ev = Event::decode(route_row(seq).as_slice()).unwrap();
            if let Some(Body::QuotaRouteObserved(q)) = ev.body.as_mut() {
                q.observed_at_ms = u64::MAX / 2;
            }
            ev.encode_to_vec()
        };
        assert_eq!(
            s.event(&ahead(2)).unwrap(),
            Ingest::Applied { acked: 2, pos: 2 }
        );
        let held = store.events_after(1, 1).unwrap();
        let ev = Event::decode(held[0].payload.as_slice()).unwrap();
        let Some(Body::QuotaRouteObserved(q)) = ev.body else {
            panic!("{ev:?}")
        };
        assert_eq!(
            (q.route.as_str(), q.level.as_str()),
            ("team-max", "critical")
        );
        assert!(
            q.observed_at_ms <= now_ms() + QUOTA_SKEW_MS,
            "bounded by the hub's clock"
        );
        // The same reading resent (its time as the node sent it) is the event the hub holds.
        assert!(same_resend(&held[0].payload, &ahead(2)));
        assert!(
            !same_resend(&held[0].payload, &route_row(2)),
            "an older time is another reading"
        );
        // A link that did not agree still takes it blank.
        let other = SqliteStore::open_in_memory().unwrap();
        let plain_support = support();
        let mut plain = ready(&other, &plain_support, "n");
        plain.event(&event("n", 1)).unwrap();
        plain.event(&route_row(2)).unwrap();
        let blank = Event::decode(other.events_after(1, 1).unwrap()[0].payload.as_slice()).unwrap();
        assert!(blank.body.is_none());
    }

    /// t-2872: for every arm in `gated_events::GATED`, a held blank row and a resend with the body (and the reverse) at the same
    /// producer, number and time are one event; another number or time is not, and an ungated arm stays byte-exact.
    #[test]
    fn a_blanked_gated_arm_and_its_resend_are_one_event_for_every_gated_arm() {
        use agora_protocol::v1::{
            AgentReachChanged, AgentResources, AgentUnreadChanged, AgentsPauseChanged, BrowserGone,
            BrowserSeen, FlowPersonMessage, FlowUse, FlowUseChanged, JobChanged, JobResources,
            NodeResources, NodeTyping, NodeTypingMode, OpenUrlOffered, PreviewSuggestionGone,
            QuotaRouteObserved, StandbyReadyChanged, TeamChanged, WorkspaceHeldChanged,
        };
        let at = |seq: u64, at_ms: u64, body: Option<Body>| {
            Event {
                producer_id: "n".into(),
                seq,
                at_ms,
                body,
            }
            .encode_to_vec()
        };
        let arms = [
            Body::AgentUnreadChanged(AgentUnreadChanged {
                agent_id: "agent-3".into(),
                count: 2,
                oldest_at_ms: 5,
                ..Default::default()
            }),
            Body::TeamChanged(TeamChanged {
                project_id: "p".into(),
                team_version: 1,
                ..Default::default()
            }),
            Body::QuotaRouteObserved(QuotaRouteObserved {
                route: "team-max".into(),
                kind: "claude-code".into(),
                ..Default::default()
            }),
            Body::NodeTyping(NodeTyping {
                mode: NodeTypingMode::Asks.into(),
                reason: String::new(),
            }),
            Body::WorkspaceHeldChanged(WorkspaceHeldChanged {
                workspace_id: "directory:/w".into(),
                held_paths: 1,
                ..Default::default()
            }),
            Body::AgentReachChanged(AgentReachChanged {
                agent_id: "agent-44".into(),
                reach: "none".into(),
                reason: "no_mesh_tool".into(),
            }),
            Body::FlowUseChanged(FlowUseChanged {
                project_id: "p".into(),
                flow_sha256: vec![7; 32],
                r#use: Some(FlowUse {
                    tasks_taken: 1,
                    checks_this_hour: 3,
                }),
            }),
            Body::FlowPersonMessage(FlowPersonMessage {
                project_id: "p".into(),
                flow_sha256: vec![7; 32],
                task_id: "t-1".into(),
                step_id: "tell".into(),
                at_ms: 99,
            }),
            Body::OpenUrlOffered(OpenUrlOffered {
                agent_id: "agent-44".into(),
                offer_id: "o-1".into(),
                ..Default::default()
            }),
            Body::BrowserSeen(BrowserSeen {
                agent_id: "agent-44".into(),
                browser_id: "b-1".into(),
                ..Default::default()
            }),
            Body::BrowserGone(BrowserGone {
                agent_id: "agent-44".into(),
                browser_id: "b-1".into(),
            }),
            Body::AgentResources(AgentResources {
                agent_id: "agent-44".into(),
                cpu_permille: 120,
                ..Default::default()
            }),
            Body::JobChanged(JobChanged {
                job_id: vec![1; 16],
                agent_id: "agent-44".into(),
                ..Default::default()
            }),
            Body::PreviewSuggestionGone(PreviewSuggestionGone {
                agent_id: "agent-44".into(),
                port: 3000,
            }),
            Body::AgentsPauseChanged(AgentsPauseChanged {
                pause_id: "p-1".into(),
                ..Default::default()
            }),
            Body::StandbyReadyChanged(StandbyReadyChanged {
                checked_at_ms: 9,
                ..Default::default()
            }),
            Body::JobResources(JobResources {
                agent_id: "agent-7".into(),
                ..Default::default()
            }),
        ];
        assert_eq!(arms.len(), agora_protocol::gated_events::GATED.len());
        for body in arms {
            let whole = at(7, 100, Some(body.clone()));
            let blank = at(7, 100, None);
            assert!(
                same_resend(&blank, &whole),
                "held blank, resent whole: {body:?}"
            );
            assert!(
                same_resend(&whole, &blank),
                "held whole, resent blank: {body:?}"
            );
            assert!(
                !same_resend(&at(8, 100, None), &whole),
                "another number: {body:?}"
            );
            assert!(
                !same_resend(&at(7, 101, None), &whole),
                "another time: {body:?}"
            );
        }
        // An ungated arm is never matched with a blank row.
        let resources = at(
            7,
            100,
            Some(Body::NodeResources(NodeResources {
                node_id: "n".into(),
                agents_running: 1,
                ..Default::default()
            })),
        );
        assert!(!same_resend(&at(7, 100, None), &resources));
        assert!(!same_resend(&resources, &at(7, 100, None)));
    }

    /// ADR-0210: a name a machine puts on a pause is not kept, and the same pause resent with it is the event the hub holds.
    #[test]
    fn a_pause_is_kept_without_the_name_a_machine_gives_and_its_resend_is_held() {
        let pause = |id: &str, name: &str| Event {
            producer_id: "n".into(),
            seq: 7,
            at_ms: 100,
            body: Some(agora_protocol::v1::event::Body::AgentsPauseChanged(
                agora_protocol::v1::AgentsPauseChanged {
                    pause_id: id.into(),
                    person_id: "phone".into(),
                    person_name: name.into(),
                    ..Default::default()
                },
            )),
        };
        let (named, plain) = (pause("p-1", "The boss"), pause("p-1", ""));
        assert_eq!(bound_typing_reason(&plain), None);
        let kept = bound_typing_reason(&named).unwrap();
        assert_eq!(kept, plain.encode_to_vec());
        assert!(same_resend(&kept, &named.encode_to_vec()));
        assert!(!same_resend(
            &kept,
            &pause("p-2", "The boss").encode_to_vec()
        ));
    }

    /// t-2316: an agent start held without its items not given and the same start resent whole (and the reverse) at the same producer,
    /// number and time are one event; a start whose given items differ, or at another number, is not.
    #[test]
    fn an_agent_start_held_without_its_items_not_given_and_resent_whole_is_one_event() {
        use agora_protocol::v1::{AgentStarted, SharedItemRef};
        let item = |name: &str, code: &str| SharedItemRef {
            name: name.into(),
            item_hash: format!("h-{name}"),
            not_given_code: code.into(),
        };
        let at = |seq: u64, items: Vec<SharedItemRef>| {
            Event {
                producer_id: "n".into(),
                seq,
                at_ms: 100,
                body: Some(Body::AgentStarted(AgentStarted {
                    agent_id: "agent-3".into(),
                    kind: "codex".into(),
                    shared_items: items,
                    ..Default::default()
                })),
            }
            .encode_to_vec()
        };
        let whole = at(7, vec![item("db", ""), item("review", "skills_not_loaded")]);
        let stripped = at(7, vec![item("db", "")]);
        assert!(
            same_resend(&stripped, &whole),
            "held stripped, resent whole"
        );
        assert!(
            same_resend(&whole, &stripped),
            "held whole, resent stripped"
        );
        assert!(
            !same_resend(&at(7, vec![item("docs", "")]), &whole),
            "another given item"
        );
        assert!(!same_resend(&at(7, vec![]), &whole), "a given item missing");
        assert!(
            !same_resend(&at(8, vec![item("db", "")]), &whole),
            "another number"
        );
        // A start that names nothing not given stays byte-exact.
        assert!(!same_resend(&at(7, vec![]), &stripped));
    }

    #[test]
    fn a_resent_route_reading_the_hub_blanked_is_held() {
        let events = [event("n", 1), route_row(2), event("n", 3), event("n", 4)];
        let (store, got) = resend_after_a_lagging_watermark(&events, true, true);
        assert_eq!(got, RESENT);
        assert_eq!(store.acked("n").unwrap(), 4);
    }

    fn team_change(seq: u64, board: &str) -> Vec<u8> {
        Event {
            producer_id: "n".into(),
            seq,
            at_ms: 1,
            body: Some(Body::TeamChanged(agora_protocol::v1::TeamChanged {
                project_id: "p".into(),
                local_board_node_id: board.into(),
                team_version: 1,
                ..Default::default()
            })),
        }
        .encode_to_vec()
    }

    /// ADR-0155: a hub without `team.v1` keeps no team, so a node's team change, whichever board it names, is stored without its
    /// body (seq consumed) and the session goes on. A refusal would end the session, and the unacked event would come back at every
    /// reconnect.
    #[test]
    fn a_nodes_team_change_is_blanked_never_refused() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n");
        s.event(&event("n", 1)).unwrap();
        for (seq, board) in [(2, "n"), (3, "other"), (4, "")] {
            assert!(matches!(
                s.event(&team_change(seq, board)).unwrap(),
                Ingest::Applied { .. }
            ));
        }
        s.event(&event("n", 5)).unwrap();
        let rows = store.events_after(0, 10).unwrap();
        assert_eq!(rows.len(), 5);
        for row in &rows[1..4] {
            let ev = Event::decode(row.payload.as_slice()).unwrap();
            assert_eq!(ev.body, None, "seq {}", ev.seq);
        }
        assert_eq!(store.acked("n").unwrap(), 5);
    }

    /// ADR-0155 (t-2125 slice 2b-2b): on a link that agreed on `team.v1` a team change naming this node as its board's writer is kept
    /// whole; one naming another writer, or none, is still kept without its body.
    #[test]
    fn a_team_change_is_kept_whole_on_a_link_that_agreed_on_teams() {
        let teams = agora_protocol::handshake::TEAM_V1;
        let store = SqliteStore::open_in_memory().unwrap();
        let sup = Support {
            capabilities: vec![teams.into()],
            ..support()
        };
        let mut s = NodeSession::new(&store, "n", &sup);
        let w = s
            .hello(
                &Hello {
                    capabilities: vec![teams.into()],
                    ..node_hello()
                },
                0,
            )
            .unwrap();
        assert_eq!(w.capabilities, [teams]);
        s.resume(&Resume::default()).unwrap();
        s.event(&event("n", 1)).unwrap();
        for (seq, board) in [(2, "n"), (3, "other"), (4, "")] {
            assert!(matches!(
                s.event(&team_change(seq, board)).unwrap(),
                Ingest::Applied { .. }
            ));
        }
        // A statement that breaks a rule of the team (a member of another machine) is kept without its body too.
        let mut foreign = Event::decode(team_change(5, "n").as_slice()).unwrap();
        if let Some(Body::TeamChanged(c)) = foreign.body.as_mut() {
            c.upserted.push(agora_protocol::v1::TeamMember {
                agent: Some(agora_protocol::v1::TeamAgentIdentity {
                    node_id: "other".into(),
                    agent_id: "a".into(),
                    first_run_id: vec![1; 16],
                }),
                role: agora_protocol::v1::TeamRole::Developer as i32,
                bound_run_id: Vec::new(),
            });
        }
        assert!(matches!(
            s.event(&foreign.encode_to_vec()).unwrap(),
            Ingest::Applied { .. }
        ));
        let rows = store.events_after(0, 10).unwrap();
        let bodies: Vec<bool> = rows[1..5]
            .iter()
            .map(|row| {
                Event::decode(row.payload.as_slice())
                    .unwrap()
                    .body
                    .is_some()
            })
            .collect();
        assert_eq!(bodies, [true, false, false, false]);
    }

    #[test]
    fn a_resent_team_change_the_hub_blanked_is_held() {
        let events = [
            event("n", 1),
            team_change(2, "n"),
            event("n", 3),
            event("n", 4),
        ];
        let (store, got) = resend_after_a_lagging_watermark(&events, true, true);
        assert_eq!(got, RESENT);
        assert_eq!(store.acked("n").unwrap(), 4);
    }

    fn agent_started(seq: u64, agent: &str) -> Vec<u8> {
        Event {
            producer_id: "n".into(),
            seq,
            at_ms: 1,
            body: Some(Body::AgentStarted(agora_protocol::v1::AgentStarted {
                agent_id: agent.into(),
                node_id: "n".into(),
                kind: "shell".into(),
                ..Default::default()
            })),
        }
        .encode_to_vec()
    }

    /// F2452 (t-2866): an agent start whose id the hub could not key or read back (empty, over 256 bytes, with a `/` or a control
    /// character) is stored without its body (seq consumed) and the session goes on; a plain id is kept whole. A refusal would end the
    /// session, and the unacked event would come back at every reconnect.
    #[test]
    fn an_agent_start_with_an_unreadable_id_is_blanked_never_refused() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n");
        s.event(&event("n", 1)).unwrap();
        let long = "a".repeat(agora_protocol::MAX_RETAINED_AGENT_ID_BYTES + 1);
        for (seq, agent) in [
            (2, ""),
            (3, long.as_str()),
            (4, "other/agent-1"),
            (5, "agent\u{7}1"),
        ] {
            assert!(matches!(
                s.event(&agent_started(seq, agent)).unwrap(),
                Ingest::Applied { .. }
            ));
        }
        s.event(&agent_started(6, "agent-1")).unwrap();
        let rows = store.events_after(0, 10).unwrap();
        assert_eq!(rows.len(), 6);
        for row in &rows[1..5] {
            let ev = Event::decode(row.payload.as_slice()).unwrap();
            assert_eq!(ev.body, None, "seq {}", ev.seq);
        }
        let kept = Event::decode(rows[5].payload.as_slice()).unwrap();
        assert!(matches!(kept.body, Some(Body::AgentStarted(a)) if a.agent_id == "agent-1"));
        assert_eq!(store.acked("n").unwrap(), 6);
    }

    #[test]
    fn a_resent_agent_start_the_hub_blanked_is_held() {
        let events = [
            event("n", 1),
            agent_started(2, "other/agent-1"),
            event("n", 3),
            event("n", 4),
        ];
        let (store, got) = resend_after_a_lagging_watermark(&events, true, true);
        assert_eq!(got, RESENT);
        assert_eq!(store.acked("n").unwrap(), 4);
    }

    const RESENT: [Ingest; 3] = [
        Ingest::Duplicate { acked: 2 },
        Ingest::Duplicate { acked: 3 },
        Ingest::Applied { acked: 4, pos: 4 },
    ];

    #[test]
    fn a_resent_quota_reading_the_hub_cut_is_held_not_divergent() {
        // The node's clock is 10 minutes ahead: the row holds the reading cut to the hub's clock then, the resend is cut later (or not).
        let ahead = now_ms() + 600_000;
        let events = [
            event("n", 1),
            quota(2, ahead, 40),
            event("n", 3),
            event("n", 4),
        ];
        let (store, got) = resend_after_a_lagging_watermark(&events, true, true);
        assert_eq!(got, RESENT);
        assert_eq!(store.acked("n").unwrap(), 4);
    }

    #[test]
    fn a_resent_board_row_the_hub_blanked_is_held_once_its_writer_joined() {
        let events = [event("n", 1), board_row(2), event("n", 3), event("n", 4)];
        let (store, got) = resend_after_a_lagging_watermark(&events, false, true);
        assert_eq!(got, RESENT);
        assert_eq!(store.acked("n").unwrap(), 4);
    }

    #[test]
    fn a_resent_board_row_stored_whole_is_held_after_its_writer_left() {
        let events = [event("n", 1), board_row(2), event("n", 3), event("n", 4)];
        let (store, got) = resend_after_a_lagging_watermark(&events, true, false);
        assert_eq!(got, RESENT);
        assert_eq!(store.acked("n").unwrap(), 4);
    }

    /// Only the hub's own rewrite is set aside: another reading at the same number, or a time the hub could not have cut to, is still
    /// a divergence, and nothing moves.
    #[test]
    fn a_resent_quota_reading_that_differs_otherwise_is_still_divergent() {
        let ahead = now_ms() + 600_000;
        for resent in [quota(2, ahead, 41), quota(2, 1_000, 40)] {
            let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
            let mut session = ready(&store, &sup, "n");
            for e in [event("n", 1), quota(2, ahead, 40), event("n", 3)] {
                session.event(&e).unwrap();
            }
            store
                .lock()
                .unwrap()
                .execute("UPDATE producers SET last_seq = 1 WHERE producer = 'n'", [])
                .unwrap();
            let before = store.events_after(0, 10).unwrap();
            let Err(SessionError::Divergent { seq: 2 }) = ready(&store, &sup, "n").event(&resent)
            else {
                panic!("another reading at a stored number must be refused");
            };
            assert_eq!(store.events_after(0, 10).unwrap(), before);
            assert_eq!(store.acked("n").unwrap(), 1);
        }
    }

    #[test]
    fn a_node_cannot_write_as_another_producer() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n");
        assert_eq!(
            code(s.event(&event("other", 1)).unwrap_err()),
            ErrorCode::ProtocolProducerMismatch
        );
        assert_eq!(store.acked("other").unwrap(), 0);
    }

    #[test]
    fn garbage_and_zero_seq_are_invalid() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n");
        assert_eq!(
            code(s.event(&[0xff, 0xff, 0xff]).unwrap_err()),
            ErrorCode::ProtocolInvalidMessage
        );
        assert_eq!(
            code(s.event(&event("n", 0)).unwrap_err()),
            ErrorCode::ProtocolInvalidMessage
        );
    }

    #[test]
    fn snapshot_required_before_the_handshake_is_invalid() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = NodeSession::new(&store, "n", &sup);
        assert_eq!(
            code(s.snapshot_required(1).unwrap_err()),
            ErrorCode::ProtocolInvalidMessage
        );
        s.hello(&node_hello(), 0).unwrap();
        assert_eq!(
            code(s.snapshot_required(1).unwrap_err()),
            ErrorCode::ProtocolInvalidMessage
        );
    }

    /// ADR-0054: a jump is accepted only right after `SnapshotRequired`, only forwards, and only once.
    #[test]
    fn a_jump_is_accepted_only_after_snapshot_required_only_forwards_and_once() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n");
        for i in 1..=3 {
            s.event(&event("n", i)).unwrap();
        }
        // Without it, a jump is a gap and nothing is stored.
        assert_eq!(
            s.event(&event("n", 9)).unwrap(),
            Ingest::Gap { expected: 4 }
        );
        s.snapshot_required(77).unwrap();
        s.snapshot_required(78).unwrap(); // a second one changes nothing more
                                          // Never backwards: what the hub holds stays a duplicate and does not use the resync up.
        assert_eq!(
            s.event(&event("n", 2)).unwrap(),
            Ingest::Duplicate { acked: 3 }
        );
        assert_eq!(
            s.event(&event("n", 9)).unwrap(),
            Ingest::Resynced {
                acked: 9,
                pos: 4,
                from_seq: 4,
                to_seq: 8
            }
        );
        assert_eq!(store.resyncs().unwrap(), [("n".to_string(), 4, 8, 77)]);
        // Once: the next jump is a gap again.
        assert_eq!(
            s.event(&event("n", 20)).unwrap(),
            Ingest::Gap { expected: 10 }
        );
        assert_eq!(
            s.event(&event("n", 10)).unwrap(),
            Ingest::Applied { acked: 10, pos: 5 }
        );
    }

    /// A `SnapshotRequired` followed by the very next number moves nothing and records nothing, and it is used up.
    #[test]
    fn snapshot_required_followed_by_the_next_number_changes_nothing() {
        let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
        let mut s = ready(&store, &sup, "n");
        s.event(&event("n", 1)).unwrap();
        s.snapshot_required(5).unwrap();
        assert_eq!(
            s.event(&event("n", 2)).unwrap(),
            Ingest::Applied { acked: 2, pos: 2 }
        );
        assert!(store.resyncs().unwrap().is_empty());
        assert_eq!(
            s.event(&event("n", 7)).unwrap(),
            Ingest::Gap { expected: 3 }
        );
        // And one never followed by an event (the connection ends) leaves the store as it was.
        let mut s = ready(&store, &sup, "n");
        s.snapshot_required(6).unwrap();
        drop(s);
        assert_eq!(store.acked("n").unwrap(), 2);
        assert!(store.resyncs().unwrap().is_empty());
        let mut s = ready(&store, &sup, "n");
        assert_eq!(
            s.event(&event("n", 7)).unwrap(),
            Ingest::Gap { expected: 3 },
            "a resync does not carry over to the next connection"
        );
    }

    /// T19: the stored-form rule (`projection::is_forged`, used by `View::rebuild` and the replay barrier) and the live rule in
    /// `NodeSession::event` must say the same about every body, or a history could hold what live ingestion would have refused (or the
    /// reverse). A new body that names a node must be added to `named_node`, and this table says what is expected of it.
    #[test]
    fn the_stored_form_rule_and_the_live_ingestion_rule_agree() {
        use agora_protocol::v1 as v;
        let other = "n2";
        let table: Vec<(&str, Option<Body>, bool)> = vec![
            ("no body", None, false),
            (
                "own online",
                Some(Body::NodeOnline(v::NodeOnline {
                    node_id: "n1".into(),
                    ..Default::default()
                })),
                false,
            ),
            (
                "other online",
                Some(Body::NodeOnline(v::NodeOnline {
                    node_id: other.into(),
                    ..Default::default()
                })),
                true,
            ),
            (
                "own offline",
                Some(Body::NodeOffline(v::NodeOffline {
                    node_id: "n1".into(),
                })),
                false,
            ),
            (
                "other offline",
                Some(Body::NodeOffline(v::NodeOffline {
                    node_id: other.into(),
                })),
                true,
            ),
            (
                "own resources",
                Some(Body::NodeResources(v::NodeResources {
                    node_id: "n1".into(),
                    ..Default::default()
                })),
                false,
            ),
            (
                "other resources",
                Some(Body::NodeResources(v::NodeResources {
                    node_id: other.into(),
                    ..Default::default()
                })),
                true,
            ),
            (
                "own checkout",
                Some(Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    node_id: "n1".into(),
                    ..Default::default()
                })),
                false,
            ),
            (
                "other checkout",
                Some(Body::CheckoutDiscovered(v::CheckoutDiscovered {
                    node_id: other.into(),
                    ..Default::default()
                })),
                true,
            ),
            (
                "own agent start",
                Some(Body::AgentStarted(v::AgentStarted {
                    node_id: "n1".into(),
                    ..Default::default()
                })),
                false,
            ),
            (
                "other agent start",
                Some(Body::AgentStarted(v::AgentStarted {
                    node_id: other.into(),
                    ..Default::default()
                })),
                true,
            ),
            (
                "own terminal",
                Some(Body::TerminalOpened(v::TerminalOpened {
                    node_id: "n1".into(),
                    ..Default::default()
                })),
                false,
            ),
            (
                "other terminal",
                Some(Body::TerminalOpened(v::TerminalOpened {
                    node_id: other.into(),
                    ..Default::default()
                })),
                true,
            ),
            (
                "own workspace",
                Some(Body::WorkspaceRegistered(v::WorkspaceRegistered {
                    node_id: "n1".into(),
                    ..Default::default()
                })),
                false,
            ),
            (
                "other workspace",
                Some(Body::WorkspaceRegistered(v::WorkspaceRegistered {
                    node_id: other.into(),
                    ..Default::default()
                })),
                true,
            ),
            (
                "a link (the hub's fact)",
                Some(Body::NodeLink(v::NodeLink {
                    node_id: "n1".into(),
                    ..Default::default()
                })),
                true,
            ),
            (
                "a forgotten machine (the hub's fact)",
                Some(Body::NodeForgotten(v::NodeForgotten {
                    node_id: "n1".into(),
                    ..Default::default()
                })),
                true,
            ),
            (
                "a forgotten agent (the hub's fact)",
                Some(Body::AgentForgotten(v::AgentForgotten {
                    agent_id: "n1/a".into(),
                })),
                true,
            ),
            (
                "a team change names its board, not a machine (blanked, never refused)",
                Some(Body::TeamChanged(v::TeamChanged {
                    local_board_node_id: other.into(),
                    ..Default::default()
                })),
                false,
            ),
            (
                "a state change names no node",
                Some(Body::AgentStateChanged(v::AgentStateChanged::default())),
                false,
            ),
        ];
        for (what, body, forged) in table {
            let ev = Event {
                producer_id: "n1".into(),
                seq: 1,
                at_ms: 1,
                body,
            };
            let payload = ev.encode_to_vec();
            // The stored form: what `rebuild` decodes from the log.
            let stored = Event::decode(payload.as_slice()).unwrap();
            assert_eq!(
                crate::projection::is_forged(&stored),
                forged,
                "stored rule: {what}"
            );
            // The live rule: a fresh session, one event.
            let (store, sup) = (SqliteStore::open_in_memory().unwrap(), support());
            let mut s = ready(&store, &sup, "n1");
            match s.event(&payload) {
                Ok(_) => assert!(
                    !forged,
                    "live ingestion accepted a body the stored rule calls forged: {what}"
                ),
                Err(e) => {
                    assert_eq!(code(e), ErrorCode::ProtocolInvalidMessage, "{what}");
                    assert!(
                        forged,
                        "live ingestion refused a body the stored rule accepts: {what}"
                    );
                }
            }
        }
        // The hub's own events are never forged in storage, whatever node they name (a node cannot produce them live: the producer
        // would not match its certificate).
        let hub_event = Event {
            producer_id: crate::ca::RESERVED_HUB_ID.into(),
            seq: 1,
            at_ms: 1,
            body: Some(Body::NodeLink(agora_protocol::v1::NodeLink {
                node_id: "n2".into(),
                ..Default::default()
            })),
        };
        assert!(!crate::projection::is_forged(&hub_event));
    }
}
