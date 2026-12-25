//! The node's side of its connection to the hub, as a state machine over decoded messages (the mirror of the hub's
//! `NodeSession`). No sockets and no framing: the transport (WSS with the node's client certificate, or SSH stdio)
//! carries the messages. Nodes are autonomous (AGENTS.md): nothing here is needed for agents to run, and everything
//! the node reports is already safe in the durable event buffer before it is ever sent.
//!
//! Order: `hello` → (peer's `Welcome`) → `resume` → (peer's `ResumeOk`) → `next_batch`* while the connection lasts.
//! The hub decides where replay starts (`ResumeOk.from_seq`); the node only checks it still has those events. When it no longer
//! does (the size cap dropped them, or the hub was restored from an older backup), the node resynchronizes (ADR-0054): it
//! re-states its present at the tail of its buffer (ADR-0055), tells the hub with `SnapshotRequired` and sends what it still has.

use std::sync::Arc;

use agora_protocol::v1::{Hello, Resume, ResumeOk, Role, Welcome};

use crate::daemon::EventSink;
use crate::event_buffer::ReplayError;

/// What this build speaks (docs/specs/protocol.md section 1).
pub const GENERATION: u32 = 1;

#[derive(Debug, PartialEq, Eq)]
pub enum UplinkError {
    /// A message arrived that does not fit the current step.
    OutOfOrder,
    /// The hub chose a protocol generation this node did not offer.
    BadGeneration(u32),
    /// The node cannot send what the hub needs and cannot resynchronize on this connection: events it was about to send were
    /// dropped by the size cap while it was sending, or the hub keeps asking for lost events after `SnapshotRequired` (a hub from
    /// before ADR-0054 ignores it). The connection ends; the next one resynchronizes ([`Replay::Resync`]). `oldest_retained` is
    /// the first event the node still has.
    Stale {
        oldest_retained: u64,
    },
    Io(String),
}

/// How sending continues after the hub said where to start (`ResumeOk`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Replay {
    /// The node still has everything from there: send as usual.
    Resumed,
    /// The node no longer has `from_seq..oldest_retained` (ADR-0054). It re-stated its present at the tail of its buffer; the
    /// caller sends `SnapshotRequired` (control stream, kind 4, empty) before any further event, then sends from `oldest_retained`.
    Resync { from_seq: u64, oldest_retained: u64 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    New,
    HelloSent,
    Negotiated,
    Streaming,
}

/// What [`Uplink::batch_due`] read, from which place.
pub struct BatchRead {
    after: u64,
    events: Result<Vec<Vec<u8>>, ReplayError>,
}

pub struct Uplink {
    sink: Arc<EventSink>,
    build: String,
    capabilities: Vec<String>,
    phase: Phase,
    /// Last sequence number handed out for sending on this connection.
    cursor: u64,
    /// Events handed out for sending on this connection, rewinds included.
    handed_out: u64,
    /// The `from_seq` this connection last resynchronized for. A later answer at or below it was sent by the hub before it read
    /// our `SnapshotRequired` (its numbers only move forward), so it needs no second announcement.
    resynced_from: Option<u64>,
    /// How many such late answers can still come: at most one per event handed out before the resync. A hub that sends more has
    /// ignored `SnapshotRequired`, and the connection ends instead of replaying the same events forever.
    late_answers: u64,
    /// ADR-0086 step 2: the epoch of the hub record this node keeps, stated in its `Hello` (0: none).
    known_hub_epoch: u64,
    /// ADR-0086 step 3: the record itself, sent with the epoch: the proof a hub behind steps down on.
    hub_record: Option<agora_protocol::v1::HubRecord>,
    /// t-2547: the capabilities this connection's hub agreed on (its `Welcome`). An event whose arm needs one it did not agree on is
    /// sent without its body, its number kept (`agora_protocol::gated_events`).
    agreed: Vec<String>,
}

impl Uplink {
    pub fn new(sink: Arc<EventSink>, build: &str, capabilities: &[&str]) -> Self {
        Self {
            sink,
            build: build.to_string(),
            capabilities: capabilities.iter().map(|c| (*c).to_string()).collect(),
            phase: Phase::New,
            cursor: 0,
            handed_out: 0,
            resynced_from: None,
            late_answers: 0,
            known_hub_epoch: 0,
            hub_record: None,
            agreed: Vec::new(),
        }
    }

    /// ADR-0086 step 2: the epoch of the hub record this node keeps, for its `Hello`.
    pub fn with_known_hub_epoch(mut self, epoch: u64) -> Self {
        self.known_hub_epoch = epoch;
        self
    }

    /// ADR-0086 step 3: the hub record this node keeps, sent in its `Hello`.
    pub fn with_hub_record(mut self, record: Option<agora_protocol::v1::HubRecord>) -> Self {
        self.hub_record = record;
        self
    }

    pub fn hello(&mut self) -> Result<Hello, UplinkError> {
        if self.phase != Phase::New {
            return Err(UplinkError::OutOfOrder);
        }
        self.phase = Phase::HelloSent;
        Ok(Hello {
            role: Role::Node as i32,
            protocol_generations: vec![GENERATION],
            capabilities: self.capabilities.clone(),
            build: self.build.clone(),
            locale: None,
            // ADR-0086 step 2: a hub behind this epoch refuses the connection (`hub.superseded`) instead of serving it.
            known_hub_epoch: self.known_hub_epoch,
            // ADR-0086 step 3: the proof a hub behind steps down on.
            hub_record: self.hub_record.clone(),
        })
    }

    pub fn on_welcome(&mut self, welcome: &Welcome) -> Result<(), UplinkError> {
        if self.phase != Phase::HelloSent {
            return Err(UplinkError::OutOfOrder);
        }
        if welcome.chosen_generation != GENERATION {
            return Err(UplinkError::BadGeneration(welcome.chosen_generation));
        }
        self.phase = Phase::Negotiated;
        // t-2547: what both sides agreed on; the hub's `Welcome` lists only what it shares with this node's `Hello`.
        self.agreed = welcome
            .capabilities
            .iter()
            .filter(|c| self.capabilities.contains(c))
            .cloned()
            .collect();
        // ADR-0147 Amendment A: unread counts are recorded only for a hub that agreed on them too. Set before the resume, so a resync
        // announcement this link asks for already says them.
        let both = |cap: &str| {
            self.capabilities.iter().any(|c| c == cap)
                && welcome.capabilities.iter().any(|c| c == cap)
        };
        self.sink
            .set_unread_link(both(agora_protocol::handshake::MESH_UNREAD_V1));
        // ADR-0147 Amendment B: and their keys only for a hub that agreed on them too.
        self.sink
            .set_unread_keys_link(both(agora_protocol::handshake::MESH_UNREAD_KEYS_V1));
        // ADR-0175 decision 6 (t-6332 node step): how mail reaches its agents only for a hub that agreed on it too.
        self.sink
            .set_reach_link(both(agora_protocol::handshake::MESH_REACH_V1));
        // ADR-0197 (t-11275): what its agents use only for a hub that agreed on it too.
        self.sink
            .set_resources_link(both(agora_protocol::handshake::AGENT_RESOURCES_V1));
        // t-11594: browsers are renewed only for a hub that does not keep them.
        self.sink
            .set_browsers_kept_link(both(agora_protocol::handshake::BROWSER_SEEN_KEPT_V1));
        // t-12005: and what its running jobs use.
        self.sink
            .set_job_resources_link(both(agora_protocol::handshake::JOB_RESOURCES_V1));
        // ADR-0171 (t-5890 step 2b): the clones' progress lines only for a hub that agreed on clones too.
        self.sink
            .set_clone_link(both(agora_protocol::handshake::GIT_CLONE_V1));
        Ok(())
    }

    /// What the node believes the hub has acknowledged; the hub's own record decides, this is informational.
    pub fn resume(&self) -> Result<Resume, UplinkError> {
        if self.phase != Phase::Negotiated {
            return Err(UplinkError::OutOfOrder);
        }
        Ok(Resume {
            last_acked_seq: Some(self.sink.acked()),
        })
    }

    /// The hub says where to start. Everything before `from_seq` is, by the hub's own record, safely stored.
    pub fn on_resume_ok(&mut self, ok: &ResumeOk) -> Result<Replay, UplinkError> {
        if self.phase != Phase::Negotiated {
            return Err(UplinkError::OutOfOrder);
        }
        // The hub is ahead of everything this node has (it acknowledged those numbers for an earlier life of this producer):
        // events below `from_seq` would be dropped as duplicates, so number on from there and announce the node again.
        if ok.from_seq > self.sink.next_seq() {
            self.sink
                .catch_up_with_hub(ok.from_seq)
                .map_err(|e| UplinkError::Io(e.to_string()))?;
        }
        let replay = self.rewind_to(ok.from_seq)?;
        self.phase = Phase::Streaming;
        // ADR-0041 Amendment C (t-3922): a hub clears how this machine gates typing at each new link; one that agreed hears it again
        // (a resync's announcement already says it).
        let agreed = |cap: &str| self.agreed.iter().any(|c| c == cap);
        if replay == Replay::Resumed && agreed(agora_protocol::handshake::NODE_TYPING_V1) {
            self.sink.restate_typing();
        }
        if replay == Replay::Resumed && agreed(agora_protocol::handshake::HUB_STANDBY_READY_V1) {
            self.sink.restate_standby_ready();
        }
        // ADR-0210: a hub that did not know of pauses until now got them without their body.
        if replay == Replay::Resumed && agreed(agora_protocol::handshake::AGENTS_PAUSE_V1) {
            self.sink.restate_pauses();
        }
        Ok(replay)
    }

    /// The hub reported a gap (it expected `expected`, answered with `ResumeOk`): send again from there.
    pub fn on_gap(&mut self, expected: u64) -> Result<Replay, UplinkError> {
        if self.phase != Phase::Streaming {
            return Err(UplinkError::OutOfOrder);
        }
        self.rewind_to(expected)
    }

    fn rewind_to(&mut self, from_seq: u64) -> Result<Replay, UplinkError> {
        if from_seq >= self.sink.oldest_retained() {
            self.cursor = from_seq.saturating_sub(1);
            return Ok(Replay::Resumed);
        }
        if self.resynced_from.is_some_and(|r| from_seq <= r) {
            let oldest = self.sink.oldest_retained();
            if self.late_answers == 0 {
                return Err(UplinkError::Stale {
                    oldest_retained: oldest,
                });
            }
            // A late answer to what we sent before resynchronizing: send again from the oldest event we still have.
            self.late_answers -= 1;
            self.cursor = oldest.saturating_sub(1);
            return Ok(Replay::Resumed);
        }
        // Gone: say what is true now at the tail (ADR-0055: led by `NodeOnline` only if this process's start is among what is
        // gone), then send everything still held. The announcement may push older events out under the cap, so the oldest is read
        // again after it.
        self.sink.resync(from_seq, self.sink.oldest_retained());
        let oldest = self.sink.oldest_retained();
        self.cursor = oldest.saturating_sub(1);
        self.resynced_from = Some(from_seq);
        self.late_answers = self.handed_out;
        Ok(Replay::Resync {
            from_seq,
            oldest_retained: oldest,
        })
    }

    /// Up to `max` encoded events not yet sent on this connection, oldest first. Empty when caught up. Waits for the disk; the
    /// connection's loop uses [`batch_due`](Self::batch_due) and [`take_batch`](Self::take_batch) instead.
    pub fn next_batch(&mut self, max: usize) -> Result<Vec<Vec<u8>>, UplinkError> {
        match self.batch_due(max)? {
            Some(read) => self.take_batch(read()),
            None => Ok(Vec::new()),
        }
    }

    /// The read of the next batch, to be run where waiting for the disk holds nothing up (t-13496); `None` when there is nothing new.
    pub fn batch_due(
        &self,
        max: usize,
    ) -> Result<Option<impl FnOnce() -> BatchRead + Send + 'static>, UplinkError> {
        if self.phase != Phase::Streaming {
            return Err(UplinkError::OutOfOrder);
        }
        if self.sink.last_seq() <= self.cursor {
            return Ok(None);
        }
        let (sink, after) = (Arc::clone(&self.sink), self.cursor);
        Ok(Some(move || BatchRead {
            after,
            events: sink.payloads_after_max(after, max),
        }))
    }

    /// The batch as it goes to this hub. Empty when the connection was told meanwhile to go on from somewhere else.
    pub fn take_batch(&mut self, read: BatchRead) -> Result<Vec<Vec<u8>>, UplinkError> {
        if read.after != self.cursor {
            return Ok(Vec::new());
        }
        let batch = match read.events {
            Ok(b) => b,
            Err(ReplayError::Stale { oldest_retained }) => {
                return Err(UplinkError::Stale { oldest_retained })
            }
            Err(ReplayError::Io(e)) => return Err(UplinkError::Io(e.to_string())),
        };
        self.cursor += batch.len() as u64;
        self.handed_out += batch.len() as u64;
        // t-2547: a gated arm this hub did not agree on goes without its body, so an older hub never refuses it and stalls the stream;
        // every other event is passed on as it is, without being decoded.
        Ok(batch
            .into_iter()
            .map(
                |payload| match agora_protocol::gated_events::for_link(&payload, &self.agreed) {
                    std::borrow::Cow::Borrowed(_) => payload,
                    std::borrow::Cow::Owned(stripped) => stripped,
                },
            )
            .collect())
    }

    /// The hub acknowledged everything up to `up_to_seq` (ADR-0026 `EventAck`): the buffer may drop it.
    /// Never ends the link: one that cannot be written stays the hub's to give again (t-13332).
    /// Waits for the disk.
    pub fn on_ack(&self, up_to_seq: u64) {
        self.sink.ack(up_to_seq);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::daemon::Announce;
    use agora_protocol::v1::{event::Body, Event};
    use prost::Message;

    /// What the test announcer states besides `NodeOnline`: one `NodeResources` with this many agents.
    const MARK: u32 = 777;

    /// A test's sink and its folder, removed (after the sink) when the test ends: before, every run left its agora-uplink-* folders
    /// in the temp folder.
    struct Scratch {
        sink: Option<Arc<EventSink>>,
        dir: std::path::PathBuf,
    }

    impl std::ops::Deref for Scratch {
        type Target = Arc<EventSink>;
        fn deref(&self) -> &Arc<EventSink> {
            self.sink.as_ref().unwrap()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            self.sink.take();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn bare(name: &str, cap: u64) -> Scratch {
        let dir = std::env::temp_dir().join(format!("agora-uplink-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Scratch {
            sink: Some(Arc::new(EventSink::open_with_cap(&dir, "n1", cap).unwrap())),
            dir,
        }
    }

    /// A sink whose announcer says `NodeOnline` when asked to (as the node's does), then its marker.
    fn sink(name: &str, cap: u64) -> Scratch {
        let s = bare(name, cap);
        s.set_announcer(Box::new(|ev, how| {
            if how == Announce::Restart {
                ev.node_online("n1");
            }
            ev.node_resources("n1", MARK, 0, 0);
        }));
        s
    }

    /// ADR-0147 Amendment A: the node records unread counts only when both sides offered `mesh.unread.v1`, decided anew at every
    /// welcome.
    #[test]
    fn unread_counts_are_agreed_only_when_both_sides_offer_them() {
        let s = bare("unread-link", 1 << 20);
        let unread = agora_protocol::handshake::MESH_UNREAD_V1;
        for (node, hub, agreed) in [
            (true, true, true),
            (true, false, false),
            (false, true, false),
            (true, true, true),
        ] {
            let offered: &[&str] = if node { &[unread] } else { &[] };
            let mut up = Uplink::new(Arc::clone(&s), "test", offered);
            up.hello().unwrap();
            up.on_welcome(&Welcome {
                chosen_generation: GENERATION,
                capabilities: if hub {
                    vec![unread.to_string()]
                } else {
                    Vec::new()
                },
                ..Default::default()
            })
            .unwrap();
            assert_eq!(s.unread_link(), agreed, "node {node}, hub {hub}");
        }
    }

    /// ADR-0175 decision 6 (t-6332 node step): the node records how mail reaches its agents only when both sides offered
    /// `mesh.reach.v1`, decided anew at every welcome.
    #[test]
    fn reach_is_agreed_only_when_both_sides_offer_it() {
        let s = bare("reach-link", 1 << 20);
        let reach = agora_protocol::handshake::MESH_REACH_V1;
        for (node, hub, agreed) in [
            (true, true, true),
            (true, false, false),
            (false, true, false),
            (true, true, true),
        ] {
            let offered: &[&str] = if node { &[reach] } else { &[] };
            let mut up = Uplink::new(Arc::clone(&s), "test", offered);
            up.hello().unwrap();
            up.on_welcome(&Welcome {
                chosen_generation: GENERATION,
                capabilities: if hub {
                    vec![reach.to_string()]
                } else {
                    Vec::new()
                },
                ..Default::default()
            })
            .unwrap();
            assert_eq!(s.reach_link(), agreed, "node {node}, hub {hub}");
        }
    }

    /// ADR-0147 Amendment B: the counts carry their keys only when both sides offered `mesh.unread_keys.v1`, decided anew at every
    /// welcome.
    #[test]
    fn unread_keys_are_agreed_only_when_both_sides_offer_them() {
        let s = bare("unread-keys-link", 1 << 20);
        let unread = agora_protocol::handshake::MESH_UNREAD_V1;
        let keys = agora_protocol::handshake::MESH_UNREAD_KEYS_V1;
        for (node, hub, agreed) in [
            (true, true, true),
            (true, false, false),
            (false, true, false),
            (true, true, true),
        ] {
            let offered: &[&str] = if node { &[unread, keys] } else { &[unread] };
            let mut up = Uplink::new(Arc::clone(&s), "test", offered);
            up.hello().unwrap();
            up.on_welcome(&Welcome {
                chosen_generation: GENERATION,
                capabilities: if hub {
                    vec![unread.to_string(), keys.to_string()]
                } else {
                    vec![unread.to_string()]
                },
                ..Default::default()
            })
            .unwrap();
            assert!(s.unread_link());
            assert_eq!(s.unread_keys_link(), agreed, "node {node}, hub {hub}");
        }
    }

    fn is_mark(b: &Body) -> bool {
        matches!(b, Body::NodeResources(r) if r.agents_running == MARK)
    }

    /// The bodies recorded after `mark`.
    fn said_after(s: &EventSink, mark: u64) -> Vec<Body> {
        s.events_after(mark)
            .into_iter()
            .filter_map(|e| e.body)
            .collect()
    }

    fn streaming(sink: &Arc<EventSink>, from_seq: u64) -> (Uplink, Replay) {
        let mut up = Uplink::new(Arc::clone(sink), "t", &[]);
        up.hello().unwrap();
        up.on_welcome(&Welcome {
            chosen_generation: GENERATION,
            ..Default::default()
        })
        .unwrap();
        let replay = up.on_resume_ok(&ResumeOk { from_seq }).unwrap();
        (up, replay)
    }

    fn decoded(batch: &[Vec<u8>]) -> Vec<Event> {
        batch
            .iter()
            .map(|b| Event::decode(b.as_slice()).unwrap())
            .collect()
    }

    /// t-2547: a gated arm reaches a hub that agreed on its capability with its body, and any other hub without it, numbered as it was
    /// (the stream stays contiguous); an ungated event is sent as it is, even one holding a gated arm's key bytes inside.
    #[test]
    fn a_gated_arm_goes_without_its_body_to_a_hub_that_did_not_agree() {
        use agora_protocol::handshake::{MESH_UNREAD_V1, NODE_TYPING_V1, QUOTA_ROUTES_V1, TEAM_V1};
        use agora_protocol::v1::{AgentUnreadChanged, NodeResources, NodeTyping, NodeTypingMode};
        let s = bare("gated", 1 << 20);
        let ungated = Body::NodeResources(NodeResources {
            node_id: "n1".into(),
            // 1002 is the varint EA 07, `TeamChanged`'s key bytes.
            agents_running: 1002,
            ..Default::default()
        });
        let gated = [
            (Body::TeamChanged(Default::default()), TEAM_V1),
            (
                Body::AgentUnreadChanged(AgentUnreadChanged {
                    agent_id: "a1".into(),
                    count: 2,
                    oldest_at_ms: 5,
                    ..Default::default()
                }),
                MESH_UNREAD_V1,
            ),
            (
                Body::QuotaRouteObserved(Default::default()),
                QUOTA_ROUTES_V1,
            ),
            (
                Body::NodeTyping(NodeTyping {
                    mode: NodeTypingMode::Free.into(),
                    reason: String::new(),
                }),
                NODE_TYPING_V1,
            ),
        ];
        let mut bodies = vec![ungated.clone()];
        bodies.extend(gated.iter().map(|(b, _)| b.clone()));
        s.record_bodies(bodies);
        let all = [TEAM_V1, MESH_UNREAD_V1, QUOTA_ROUTES_V1, NODE_TYPING_V1];
        for (offered, hub) in [
            (&all[..], &all[..]),
            (&all[..], &[][..]),
            // A capability only the hub names is not agreed: the node did not offer it.
            (&[][..], &all[..]),
            (&all[..], &[TEAM_V1][..]),
        ] {
            let mut up = streaming_with(&s, offered, hub);
            let sent = decoded(&up.next_batch(100).unwrap());
            assert_eq!(
                sent.iter().map(|e| e.seq).collect::<Vec<_>>(),
                [1, 2, 3, 4, 5],
                "{hub:?}"
            );
            assert!(sent.iter().all(|e| e.producer_id == "n1" && e.at_ms > 0));
            assert_eq!(sent[0].body.as_ref(), Some(&ungated));
            for (e, (body, cap)) in sent[1..].iter().zip(&gated) {
                let agreed = offered.contains(cap) && hub.contains(cap);
                assert_eq!(
                    e.body.as_ref(),
                    agreed.then_some(body),
                    "{cap} offered {offered:?} hub {hub:?}"
                );
            }
        }
    }

    /// ADR-0041 Amendment C (t-3922, agora-ac): a hub clears a machine's typing report at each new link, so a link that resumes with no
    /// resync and agreed on `node.typing.v1` hears the last report again; one that did not agree, or a node that said none, nothing.
    #[test]
    fn a_resumed_link_that_agreed_hears_the_last_typing_report_again() {
        use agora_protocol::handshake::NODE_TYPING_V1;
        use agora_protocol::v1::{NodeTyping, NodeTypingMode};
        let s = bare("typing-again", 1 << 20);
        let reports = |s: &EventSink| {
            s.events_after(0)
                .into_iter()
                .filter(|e| matches!(e.body, Some(Body::NodeTyping(_))))
                .count()
        };
        let _ = streaming_with(&s, &[NODE_TYPING_V1], &[NODE_TYPING_V1]);
        assert_eq!(reports(&s), 0, "nothing said yet");
        s.node_typing(NodeTyping {
            mode: NodeTypingMode::Asks.into(),
            reason: String::new(),
        });
        assert_eq!(reports(&s), 1);
        let _ = streaming_with(&s, &[NODE_TYPING_V1], &[]);
        let _ = streaming_with(&s, &[], &[NODE_TYPING_V1]);
        assert_eq!(reports(&s), 1, "a link that did not agree");
        let _ = streaming_with(&s, &[NODE_TYPING_V1], &[NODE_TYPING_V1]);
        assert_eq!(reports(&s), 2, "said again");
        assert!(matches!(
            s.events_after(0).last().and_then(|e| e.body.clone()),
            Some(Body::NodeTyping(t)) if t.mode() == NodeTypingMode::Asks
        ));
    }

    /// A connection streaming from the first event, whose node offered `offered` and whose hub agreed on `hub`.
    fn streaming_with(sink: &Arc<EventSink>, offered: &[&str], hub: &[&str]) -> Uplink {
        let mut up = Uplink::new(Arc::clone(sink), "t", offered);
        up.hello().unwrap();
        up.on_welcome(&Welcome {
            chosen_generation: GENERATION,
            capabilities: hub.iter().map(|c| (*c).to_string()).collect(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            up.on_resume_ok(&ResumeOk { from_seq: 1 }).unwrap(),
            Replay::Resumed
        );
        up
    }

    /// ADR-0155 (agent-188's test, on the generic guard): a team change goes to a hub that agreed on other capabilities but not
    /// `team.v1` without its body, at its own seq, its neighbours unchanged; a `team.v1` hub gets it whole.
    #[test]
    fn a_team_change_goes_without_its_body_to_a_hub_without_team_v1() {
        let team = agora_protocol::handshake::TEAM_V1;
        let s = bare("teams", 1 << 20);
        s.node_resources("n1", 1, 0, 0);
        let change = agora_protocol::v1::TeamChanged {
            project_id: "p".into(),
            local_board_node_id: "n1".into(),
            team_version: 3,
            ..Default::default()
        };
        s.record_bodies(vec![Body::TeamChanged(change.clone())]);
        s.node_resources("n1", 2, 0, 0);
        let offered = [team, "team", "share.items"];
        let with = decoded(
            &streaming_with(&s, &offered, &[team])
                .next_batch(100)
                .unwrap(),
        );
        // A hub that agreed other capabilities, not `team.v1`.
        let without = decoded(
            &streaming_with(&s, &offered, &[team.trim_end_matches(".v1"), "share.items"])
                .next_batch(100)
                .unwrap(),
        );
        assert_eq!(with.len(), 3);
        assert_eq!(without.len(), 3);
        assert_eq!(with[1].body, Some(Body::TeamChanged(change)));
        assert_eq!((without[1].seq, &without[1].body), (with[1].seq, &None));
        for i in [0, 2] {
            assert_eq!(without[i], with[i], "only the team change is blanked");
        }
    }

    #[test]
    fn a_resume_the_node_can_serve_is_unchanged() {
        let s = sink("resume", 1 << 20);
        for i in 0..5 {
            s.node_resources("n1", i, i, 0);
        }
        let (mut up, replay) = streaming(&s, 3);
        assert_eq!(replay, Replay::Resumed);
        let sent = decoded(&up.next_batch(100).unwrap());
        assert_eq!(sent.iter().map(|e| e.seq).collect::<Vec<_>>(), [3, 4, 5]);
        assert_eq!(s.next_seq(), 6, "nothing was announced");
        assert_eq!(up.on_gap(4).unwrap(), Replay::Resumed);
        assert_eq!(decoded(&up.next_batch(100).unwrap())[0].seq, 4);
    }

    /// t-10727: after `agora node reset-buffer` set a refused buffer aside, the node starts over. The hub holds 1..=8 and refused this
    /// node's 8 (it holds another 8), so it answers from 9: the fresh buffer starts at 1, so the hub is ahead; the node numbers on from
    /// the hub's next number and states what it runs now there, and the refused event, kept with the set-aside log, is never sent again.
    #[test]
    fn a_buffer_set_aside_after_a_refusal_starts_over_from_the_hubs_next_number() {
        let dir = std::env::temp_dir().join(format!("agora-uplink-{}-reset", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        {
            let old = EventSink::open_with_cap(&dir, "n1", 1 << 20).unwrap();
            for i in 1..=10 {
                old.node_resources("n1", 1000 + i, 0, 0);
            }
            assert_eq!(old.next_seq(), 11);
        }
        let aside = crate::event_buffer::set_aside_refused(&dir, 1_797_000_000).unwrap();
        assert!(aside.is_file(), "kept, never deleted");
        assert_eq!(
            crate::event_buffer::refused_set_asides(&dir),
            std::slice::from_ref(&aside)
        );
        let s = EventSink::open_with_cap(&dir, "n1", 1 << 20).unwrap();
        s.set_announcer(Box::new(|ev, how| {
            if how == Announce::Restart {
                ev.node_online("n1");
            }
            ev.node_resources("n1", MARK, 0, 0);
        }));
        let s = Arc::new(s);
        assert_eq!(s.next_seq(), 1, "a fresh buffer");
        let (mut up, replay) = streaming(&s, 9);
        assert_eq!(replay, Replay::Resumed);
        let sent = decoded(&up.next_batch(100).unwrap());
        assert_eq!(
            sent.first().map(|e| e.seq),
            Some(9),
            "from the hub's next number"
        );
        assert!(sent.windows(2).all(|w| w[1].seq == w[0].seq + 1));
        assert!(
            sent.iter().any(|e| e.body.as_ref().is_some_and(is_mark)),
            "what it runs now: {sent:?}"
        );
        assert!(
            !sent.iter().any(|e| matches!(
                &e.body,
                Some(Body::NodeResources(r)) if (1001..=1010).contains(&r.agents_running)
            )),
            "nothing of the set-aside buffer is sent again"
        );
        drop(up);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0054: what used to end every connection in `Stale` now resynchronizes: the present is announced at the tail and
    /// sending starts at the oldest event still held.
    #[test]
    fn a_resume_from_dropped_events_resyncs_with_the_announcement_at_the_tail() {
        let s = sink("resync", 600);
        // The process started at 1, and the hub never got it (ADR-0055: then the announcement is led by `NodeOnline`).
        s.node_online("n1");
        for i in 0..40 {
            s.node_resources("n1", i, i, 0);
        }
        let before = s.next_seq();
        assert!(s.oldest_retained() > 2);
        let (mut up, replay) = streaming(&s, 1);
        let oldest = s.oldest_retained();
        assert_eq!(
            replay,
            Replay::Resync {
                from_seq: 1,
                oldest_retained: oldest
            }
        );
        assert_eq!(s.next_seq(), before + 2, "one announcement, new numbers");
        let sent = decoded(&up.next_batch(1000).unwrap());
        assert_eq!(sent[0].seq, oldest, "the cursor sat at oldest_retained - 1");
        let tail = &sent[sent.len() - 2..];
        assert_eq!(tail[0].seq, before);
        assert!(matches!(tail[0].body, Some(Body::NodeOnline(_))));
        assert!(tail[1].body.as_ref().is_some_and(is_mark));
        assert!(sent.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    }

    /// ADR-0055 section 1: `NodeOnline` leads the announcement exactly when this process's start is in `[from_seq,
    /// oldest_retained)`, the range the hub lost. If the hub has it, or the replay will deliver it, the announcement states facts.
    #[test]
    fn node_online_leads_a_resync_only_when_the_hub_lost_this_processs_start() {
        // (from_seq, oldest_retained, led by NodeOnline); the start is event 1.
        for (i, (from, oldest, restart)) in [
            (1, 3, true),
            (1, 2, true),
            (2, 3, false),
            (2, 2, false),
            (1, 1, false),
        ]
        .into_iter()
        .enumerate()
        {
            let s = sink(&format!("decide-{i}"), 1 << 20);
            s.node_online("n1");
            for n in 0..4 {
                s.node_resources("n1", n, n, 0);
            }
            assert_eq!(s.last_online(), 1);
            let mark = s.next_seq() - 1;
            s.resync(from, oldest);
            let said = said_after(&s, mark);
            assert_eq!(
                matches!(said.first(), Some(Body::NodeOnline(_))),
                restart,
                "from {from}, oldest {oldest}: {said:?}"
            );
            assert_eq!(said.iter().filter(|b| is_mark(b)).count(), 1, "said once");
        }
        // A sink that never recorded `NodeOnline` has no start to lose.
        let s = sink("decide-none", 1 << 20);
        s.node_resources("n1", 0, 0, 0);
        s.resync(1, 100);
        assert!(!said_after(&s, 1)
            .iter()
            .any(|b| matches!(b, Body::NodeOnline(_))));
    }

    /// ADR-0055 through the uplink: the hub already has this process's start, so the resync announcement has no `NodeOnline`.
    #[test]
    fn a_resync_after_a_start_the_hub_has_states_facts_without_node_online() {
        let s = sink("facts", 600);
        s.node_online("n1");
        for i in 0..40 {
            s.node_resources("n1", i, i, 0);
        }
        let before = s.next_seq();
        let (mut up, replay) = streaming(&s, 2);
        assert!(matches!(replay, Replay::Resync { from_seq: 2, .. }));
        assert_eq!(s.next_seq(), before + 1, "only the facts");
        let sent = decoded(&up.next_batch(1000).unwrap());
        assert!(!sent
            .iter()
            .any(|e| matches!(e.body, Some(Body::NodeOnline(_)))));
        assert!(sent.last().unwrap().body.as_ref().is_some_and(is_mark));
    }

    /// ADR-0055 section 3: the start was still held, but the facts pushed it out under the size cap. A full announcement led by
    /// `NodeOnline` follows, and it is held.
    #[test]
    fn an_announcement_that_evicts_the_start_is_followed_by_a_full_one() {
        let s = bare("evicts", 2000);
        s.set_announcer(Box::new(|ev, how| {
            if how == Announce::Restart {
                ev.node_online("n1");
            } else {
                // The facts are larger than what the cap keeps after an eviction.
                for _ in 0..2 {
                    let filler = std::path::PathBuf::from(format!("/f/{}", "x".repeat(800)));
                    ev.checkout_discovered("n1", "pad", &filler);
                }
            }
            ev.node_resources("n1", MARK, 0, 0);
        }));
        for i in 0..150 {
            s.node_resources("n1", i, i, 0);
        }
        s.node_online("n1");
        let start = s.last_online();
        assert!(start >= s.oldest_retained() && s.oldest_retained() > 1);
        let (mut up, replay) = streaming(&s, 1);
        assert!(s.oldest_retained() > start, "the facts evicted the start");
        let restart = s.last_online();
        assert!(restart > start && restart >= s.oldest_retained(), "held");
        assert!(
            matches!(replay, Replay::Resync { from_seq: 1, oldest_retained } if oldest_retained == s.oldest_retained())
        );
        let sent = decoded(&up.next_batch(1000).unwrap());
        let online = sent
            .iter()
            .position(|e| matches!(e.body, Some(Body::NodeOnline(_))))
            .unwrap();
        assert_eq!(sent[online].seq, restart);
        assert!(sent[online + 1].body.as_ref().is_some_and(is_mark));
        assert_eq!(online + 2, sent.len(), "the full announcement is last");
    }

    /// t-2866 (agora-86's finding): a Restart announcement larger than the size cap used to push its own `NodeOnline` (and its first
    /// facts) out before they were sent. It is kept from the cap until the hub has it: the whole announcement goes, led by `NodeOnline`,
    /// and once the hub acknowledges it the cap applies again.
    #[test]
    fn a_restart_announcement_larger_than_the_cap_is_sent_whole() {
        let s = bare("oversized", 2000);
        s.set_announcer(Box::new(|ev, how| {
            if how == Announce::Restart {
                ev.node_online("n1");
            }
            // About 4 KB of facts under a 2000-byte cap, as many running agents would be.
            for i in 0..5 {
                let folder = std::path::PathBuf::from(format!("/f/{i}/{}", "x".repeat(800)));
                ev.checkout_discovered("n1", "pad", &folder);
            }
            ev.node_resources("n1", MARK, 0, 0);
        }));
        s.node_online("n1");
        for i in 0..150 {
            s.node_resources("n1", i, i, 0);
        }
        assert!(s.oldest_retained() > s.last_online(), "the start is gone");
        let (mut up, replay) = streaming(&s, 1);
        assert!(matches!(replay, Replay::Resync { from_seq: 1, .. }));
        let restart = s.last_online();
        assert!(
            restart >= s.oldest_retained(),
            "the announcement's start is held"
        );
        let sent = decoded(&up.next_batch(1000).unwrap());
        let online = sent
            .iter()
            .position(|e| matches!(e.body, Some(Body::NodeOnline(_))))
            .expect("NodeOnline is sent");
        assert_eq!(sent[online].seq, restart);
        let facts = sent[online + 1..]
            .iter()
            .filter(|e| matches!(e.body, Some(Body::CheckoutDiscovered(_))))
            .count();
        assert_eq!(facts, 5, "every fact of the announcement");
        assert!(sent.last().unwrap().body.as_ref().is_some_and(is_mark));
        // Acknowledged, the announcement is under the cap's rule again.
        let last = sent.last().unwrap().seq;
        up.on_ack(last);
        for i in 0..150 {
            s.node_resources("n1", i, i, 0);
        }
        assert!(s.oldest_retained() > last, "the cap applies again");
    }

    /// A hub from before ADR-0054 ignores `SnapshotRequired` and keeps asking for the lost events: the connection ends as `Stale`
    /// (and is tried again later) instead of replaying the same events forever.
    #[test]
    fn a_hub_that_ignores_snapshot_required_ends_the_connection() {
        let s = sink("oldhub", 600);
        for i in 0..40 {
            s.node_resources("n1", i, i, 0);
        }
        let (mut up, replay) = streaming(&s, 2);
        assert!(matches!(replay, Replay::Resync { .. }));
        let next = s.next_seq();
        assert!(!up.next_batch(1).unwrap().is_empty());
        // The old hub answers that event with a gap for 2 again; nothing was in flight before the resync.
        assert!(matches!(up.on_gap(2), Err(UplinkError::Stale { .. })));
        assert_eq!(s.next_seq(), next, "no second announcement");
    }

    #[test]
    fn without_an_announcer_a_resync_still_sends_what_is_held() {
        let s = bare("bare", 600);
        for i in 0..40 {
            s.node_resources("n1", i, i, 0);
        }
        let next = s.next_seq();
        let (mut up, replay) = streaming(&s, 1);
        assert!(matches!(replay, Replay::Resync { from_seq: 1, .. }));
        assert_eq!(s.next_seq(), next);
        assert_eq!(
            decoded(&up.next_batch(1000).unwrap())[0].seq,
            s.oldest_retained()
        );
    }
}
