//! Serving a node's connection: the handshake, its conversation, and persisting and streaming its events.

use super::*;

/// The conversation with one authenticated node, until it ends. `node_id` comes from the certificate. When the
/// connection opened, the hub records the node online, and at the end offline (ADR-0070). When the node broke the protocol, the connection ends with the
/// error's stable code as the close reason, so the node can say why instead of seeing a bare reset; the hub's log says it too.
pub async fn serve_node<S>(
    conn: Conn<S>,
    node_id: &str,
    hub: &Arc<Hub>,
    support: &Support,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    serve_node_within(conn, node_id, hub, support, NODE_SILENCE).await
}

/// [`serve_node`] with another silence deadline than [`NODE_SILENCE`] (tests use a short one).
pub async fn serve_node_within<S>(
    conn: Conn<S>,
    node_id: &str,
    hub: &Arc<Hub>,
    support: &Support,
    silence: Duration,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    serve_node_from(
        conn,
        None,
        node_id,
        hub,
        support,
        silence,
        Arc::new(|| true),
    )
    .await
}

/// [`serve_node_within`] for as long as `valid` holds: when it stops holding (a revoked certificate), the conversation ends with
/// `auth.device_revoked` and the node is recorded offline, the handshake included. The certificate path uses it with the enrollment
/// record; tests with a switch.
pub async fn serve_node_while<S>(
    conn: Conn<S>,
    node_id: &str,
    hub: &Arc<Hub>,
    support: &Support,
    silence: Duration,
    valid: Valid,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    serve_node_from(conn, None, node_id, hub, support, silence, valid).await
}

/// [`serve_node_within`] when the connection's first frame was already read (it must be the node's `Hello`; ADR-0061 reads it to
/// tell a one-shot question from a node's conversation).
pub(super) async fn serve_node_from<S>(
    mut conn: Conn<S>,
    first: Option<Frame>,
    node_id: &str,
    hub: &Arc<Hub>,
    support: &Support,
    silence: Duration,
    valid: Valid,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let result = converse_node(&mut conn, first, node_id, hub, support, silence, valid).await;
    match &result {
        Err(ServeError::Protocol(e)) => {
            // Codes and parameters only: this is the hub's log, not a user's screen.
            crate::log_line!("node refused: {node_id} {} {:?}", e.code.as_str(), e.params);
            conn.close_with(e.code.as_str()).await;
        }
        // Closed, so a node that was only frozen or asleep reads the end of the stream as soon as it runs again and dials at once.
        // Bounded: a peer that reads nothing must not hold this task. It is recorded offline as `silent` (see `converse_node`).
        Err(ServeError::Silent) => {
            crate::log_line!("node silent: {node_id}");
            let _ = tokio::time::timeout(Duration::from_secs(1), conn.close()).await;
        }
        // Said in the hub's log: the node sees only a dropped connection (#935: "database is locked" here went unlogged).
        Err(ServeError::Store(e)) => crate::log_line!("node link ended: {node_id} store: {}", e.0),
        // t-6238: a node that agreed `events.refused.v1` was sent `EventRefused` (in `converse_node`); closed, bounded, so it reads that
        // frame before the end of the stream.
        Err(ServeError::Divergent { seq }) => {
            crate::log_line!("node link ended: {node_id} divergent event at {seq}");
            let _ = tokio::time::timeout(Duration::from_secs(1), conn.close()).await;
        }
        // t-13529: every other end is said too, so the log answers why a machine left.
        Err(ServeError::Transport(e)) => {
            crate::log_line!("node link ended: {node_id} connection: {e}")
        }
        Err(ServeError::EventWriter(e)) => {
            crate::log_line!("node link ended: {node_id} store work: {e}")
        }
        _ => {}
    }
    result
}

/// Runs what waits for the store in a link's opening and at its end. The runtime's other tasks move off this thread meanwhile, so
/// machines that come back or leave while the hub's disk stalls do not stop the windows and the links that are open (t-13529). The task
/// itself waits, so the order stays. The threads that take over come out of the runtime's blocking pool (512 by default): with more
/// machines waiting than that it is as before. A runtime of one thread (a test's) cannot move its tasks and runs the work as it is.
fn aside<T>(work: impl FnOnce() -> T) -> T {
    let many = tokio::runtime::Handle::try_current()
        .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
    if many {
        tokio::task::block_in_place(work)
    } else {
        work()
    }
}

pub(super) async fn converse_node<S>(
    conn: &mut Conn<S>,
    first: Option<Frame>,
    node_id: &str,
    hub: &Arc<Hub>,
    support: &Support,
    silence: Duration,
    valid: Valid,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut session = NodeSession::new(hub.shared_store(), node_id, support);
    let revoked = || {
        ServeError::Protocol(Error::new(ErrorCode::AuthDeviceRevoked).with("device_id", node_id))
    };

    // The handshake is watched as the conversation is (#558 review): a certificate revoked between Hello and Resume ends it, and a
    // node that stops in the middle is dropped after `silence` instead of holding the connection forever.
    let welcome = {
        let handshake = async {
            let hello_frame = match first {
                Some(f) if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::HELLO) => f,
                Some(_) => return Err(invalid("frame")),
                None => expect(conn, STREAM_CONTROL, kinds::HELLO).await?,
            };
            let hello =
                v1::Hello::decode(hello_frame.payload.as_slice()).map_err(|_| invalid("hello"))?;
            let own_epoch = hub.hub_epoch();
            // ADR-0086 step 3: a machine that shows a takeover's record (the owner's, of a higher epoch) makes this hub step down: its
            // other machines are offered that record, and from then on it serves nobody.
            if let Some(proof) = hello.hub_record.as_ref().filter(|r| r.epoch > own_epoch) {
                match hub.step_down(proof, node_id, now_ms()) {
                    Ok(true) => offer_this_record(hub, proof, None),
                    Ok(false) => {}
                    Err(e) => crate::log_line!(
                        "hub: a takeover record from {node_id} was refused: {}",
                        e.code.as_str()
                    ),
                }
            }
            if let Some(record) = hub.superseded() {
                let refused = || {
                    ServeError::Protocol(
                        Error::new(ErrorCode::HubSuperseded)
                            .with("epoch", record.epoch.to_string().as_str()),
                    )
                };
                // A machine that knows that epoch, or cannot take a record, has nothing to learn here.
                let takes = hello
                    .capabilities
                    .iter()
                    .any(|c| c == HUB_RECORD_CAPABILITY);
                if hello.known_hub_epoch >= record.epoch || !takes {
                    return Err(refused());
                }
                // One behind it (it was away): the handshake, without taking its events (nothing is acknowledged, so the machine
                // keeps them for the hub it follows next), then the record offered, then the end.
                let mut welcome = aside(|| session.hello(&hello, now_ms()))?;
                welcome.hub_epoch = own_epoch;
                conn.send(&frame(
                    STREAM_CONTROL,
                    kinds::WELCOME,
                    welcome.encode_to_vec(),
                ))
                .await?;
                let resume = v1::Resume::decode(
                    expect(conn, STREAM_CONTROL, kinds::RESUME)
                        .await?
                        .payload
                        .as_slice(),
                )
                .map_err(|_| invalid("resume"))?;
                let ok = aside(|| session.resume(&resume))?;
                conn.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok.encode_to_vec()))
                    .await?;
                offer_and_end(conn, &record).await;
                return Err(refused());
            }
            // ADR-0086 step 2: a machine that accepted a newer epoch than this hub's is not served by it. Written down and refused
            // with a code (logged by the caller), never dropped without a word.
            if hello.known_hub_epoch > own_epoch {
                hub.note_superseded(node_id, hello.known_hub_epoch, now_ms());
                return Err(ServeError::Protocol(
                    Error::new(ErrorCode::HubSuperseded)
                        .with("epoch", hello.known_hub_epoch.to_string().as_str()),
                ));
            }
            // ADR-0086 Amendment E (t-3558 S4): a hub whose enforced lease lapsed serves no machine until a majority is back. Checked
            // after the proof above, so a lapsed hub still learns that it was replaced. The machine dials again with its backoff, and
            // its agents go on as with the hub off.
            if hub.lease_lapsed() {
                return Err(ServeError::Protocol(Error::new(ErrorCode::HubLeaseLapsed)));
            }
            let mut welcome = aside(|| session.hello(&hello, now_ms()))?;
            welcome.hub_epoch = own_epoch;
            conn.send(&frame(
                STREAM_CONTROL,
                kinds::WELCOME,
                welcome.encode_to_vec(),
            ))
            .await?;
            let resume = v1::Resume::decode(
                expect(conn, STREAM_CONTROL, kinds::RESUME)
                    .await?
                    .payload
                    .as_slice(),
            )
            .map_err(|_| invalid("resume"))?;
            let ok = aside(|| session.resume(&resume))?;
            conn.send(&frame(STREAM_CONTROL, kinds::RESUME_OK, ok.encode_to_vec()))
                .await?;
            Ok::<_, ServeError>(welcome)
        };
        tokio::select! {
            r = tokio::time::timeout(silence, handshake) => r.map_err(|_| ServeError::Silent)??,
            end = still_valid(&valid) => return Err(end.map_or_else(ServeError::EventWriter, |()| revoked())),
        }
    };
    // Checked once more right before the node is recorded online, on this task: recording it waits for the store too.
    if !aside(|| valid()) {
        return Err(revoked());
    }

    // ADR-0070: the connection is open, so the hub records the node online (a first connect or a reconnect alike: nothing the node
    // runs is reset) and, when it ends, offline with why. Both come from this certificate-authenticated connection only.
    let verifies_devices = welcome.capabilities.iter().any(|c| c == "device.trust");
    // ADR-0086 step 2: a node that keeps a hub record gets the one in force on each connection.
    let takes_record = welcome
        .capabilities
        .iter()
        .any(|c| c == HUB_RECORD_CAPABILITY);
    let subtasks_agreed = welcome
        .capabilities
        .iter()
        .any(|c| c == agora_protocol::handshake::BOARD_SUBTASKS_V1);
    // ADR-0161: a node that agreed sends its agents' activity lines on this link.
    let activity_agreed = welcome
        .capabilities
        .iter()
        .any(|c| c == agora_protocol::handshake::AGENT_ACTIVITY_V1);
    // ADR-0166 step 3: a node that agreed sends its running updaters' output lines on this link, each let through by the link's gate.
    let self_updates_agreed = welcome
        .capabilities
        .iter()
        .any(|c| c == agora_protocol::handshake::AGENT_SELF_UPDATE_V1);
    // ADR-0171 (t-5890 step 2b): a node that agreed sends its clones' progress lines on this link.
    let clones_agreed = welcome
        .capabilities
        .iter()
        .any(|c| c == agora_protocol::handshake::GIT_CLONE_V1);
    // t-6238 (the event resend audit's S5): a node that agreed is told why its link ends over a divergent event.
    let refusals_agreed = welcome
        .capabilities
        .iter()
        .any(|c| c == agora_protocol::handshake::EVENTS_REFUSED_V1);
    // #957: a connection whose opening the hub cannot record is ended (the node dials again and is recorded then), never kept live
    // while every view shows the machine offline.
    let (registration, commands, generation) =
        aside(|| hub.node_link_opened(node_id, welcome.capabilities, now_ms()))?;
    let load = registration.load();
    // ADR-0161: however this link ends (an error, a replacement, a panic), the lines it set go with it; a newer link of the node keeps
    // its own.
    let activity = activity_agreed.then_some(generation);
    let _activity_end = activity.map(|link| ActivityEnd {
        hub,
        node: node_id,
        link,
    });
    // ADR-0088 Amendment A: the frames of the hub's own preview connections to this node, written only while no command waits.
    let previews = registration.preview_queue();
    aside(|| {
        // ADR-0061: a node that verifies endorsements gets every one it may have missed while it was away, and every revocation.
        if verifies_devices {
            give_device_changes(hub, node_id);
        }
        if takes_record {
            offer_hub_record(hub, Some(node_id));
        }
        // ADR-0108: the forgets owed to it, oldest first (a node without `agent.forget.local` is never sent one; they wait).
        give_forgets(hub, node_id, hub.forgets().pending(node_id));
        // ADR-0192 section 3 (t-10594): each message to every agent that waited for this machine, before its deadline, once; paced, so
        // the node's rate for one person's posts to one agent never drops one: a pass a minute while more wait and this link is the latest.
        if hub.give_waiting_broadcasts(node_id, Some(generation), now_ms()) {
            let (hub, node) = (Arc::clone(hub), node_id.to_string());
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(crate::hub::broadcast::PASS_GAP).await;
                    if !hub.give_waiting_broadcasts(&node, Some(generation), now_ms()) {
                        return;
                    }
                }
            });
        }
        // t-2128 S7b: each loaded shared board's team statement it keeps (only on a connection that agreed `team.leader_give.v1`).
        hub.give_team_statements(node_id);
        // #1150: board notices made while it was away (a merge of an older hub's boards that renamed its agent's task or dropped its lease).
        for n in hub.take_owed_notices(node_id) {
            board_notice(hub, &n);
        }
        // ADR-0039 amendment B, #1036: board membership looks now, not only at the node's next event. A redial that wrote the node's
        // late end together with its `up` makes it due to hand over its local work, and an idle node that is caught up may send no
        // event for a long time (ADR-0054). The asks go out after the device changes, before anything the connection carries.
        for (node, project) in hub.board_membership(now_ms()) {
            ask_board_join(hub, node, project);
        }
    });
    let mut last_heard = tokio::time::Instant::now();
    let mut events = NodeEvents {
        session: Some(session),
        writing: None,
    };
    // A certificate revoked while the connection is open ends it here, inside the conversation, so the end below still records the
    // node offline (it used to be cancelled from outside, and a revoked machine stayed online in every view).
    let result = tokio::select! {
        r = stream_events(conn, &mut events, hub, node_id, (commands, &load, subtasks_agreed, previews, activity, self_updates_agreed, clones_agreed), silence, &mut last_heard) => r,
        end = still_valid(&valid) => Err(end.map_or_else(ServeError::EventWriter, |()| revoked())),
        // ADR-0086 step 3: a hub that stepped down ends every machine's connection once the record had time to reach it. Amendment
        // E (S4): so does one whose enforced lease lapsed (one recheck for both), unless it stepped down meanwhile: then the step
        // down's grace lets its record reach the machine first.
        () = still(|| lease_or_step_down_holds(hub)) => Err(ServeError::Protocol(
            match hub.superseded() {
                Some(r) => Error::new(ErrorCode::HubSuperseded).with("epoch", r.epoch.to_string().as_str()),
                None => Error::new(ErrorCode::HubLeaseLapsed),
            },
        )),
    };
    // The certificate check can cancel the stream while a write is running. Wait for that event before recording the link closed.
    if events.writing.is_some() {
        let _ = events.settle().await;
    }
    // t-6238: the hub holds another event at this number. A node that agreed `events.refused.v1` is told which, with a stable code, so
    // it shows it and holds off instead of sending it again at once; to one that did not, nothing is sent (it sees the link end).
    if let (Err(ServeError::Divergent { seq }), true) = (&result, refusals_agreed) {
        let error = Error::new(ErrorCode::HubEventDivergent)
            .with("seq", i64::try_from(*seq).unwrap_or(i64::MAX));
        let refused = v1::EventRefused {
            seq: *seq,
            error: Some(error.to_info()),
        };
        let _ = put(
            conn,
            &frame(STREAM_EVENTS, kinds::EVENT_REFUSED, refused.encode_to_vec()),
            silence,
        )
        .await;
    }
    // However it ended, the router now knows this node is not connected (commands to it fail with `node.offline` at once), unless
    // a newer connection of the node replaced this one: that one is live, and the node is not offline.
    let now = now_ms();
    let heard_ms = now.saturating_sub(last_heard.elapsed().as_millis() as u64);
    let silent = matches!(result, Err(ServeError::Silent));
    aside(|| {
        if hub.node_link_closed(registration, generation, silent, heard_ms, now) {
            // Forget it as a member of its projects, so it is asked to hand over its local work when it is back (ADR-0039 amendment
            // B); anyone the change makes due is asked now.
            for (node, project) in hub.board_membership(now) {
                ask_board_join(hub, node, project);
            }
        }
    });
    // #996: the store refused the end: it is written as soon as the store works, even if nothing else happens on the hub.
    if hub.has_unrecorded() {
        record_later(hub);
    }
    result
}

/// What one node link's loop works with: the commands queued for the node and the connection's count of them, whether it agreed on
/// board subtasks, the hub's preview frames for it, its generation when it agreed on `agent.activity.v1`, whether it agreed on
/// `agent.self_update.v1` (ADR-0166 step 3) and whether it agreed on `git.clone.v1` (ADR-0171).
type LinkParts<'a> = (
    tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
    &'a crate::router::LinkLoad,
    bool,
    Option<tokio::sync::mpsc::Receiver<crate::router::PreviewOut>>,
    Option<u64>,
    bool,
    bool,
);

/// ADR-0161: drops the activity lines one link of a node set, when that link's conversation ends however it ends.
struct ActivityEnd<'a> {
    hub: &'a Hub,
    node: &'a str,
    link: u64,
}

impl Drop for ActivityEnd<'_> {
    fn drop(&mut self) {
        self.hub.activity_link_closed(self.node, self.link);
    }
}

/// #996: retries the presence facts the store refused until they are written, waiting longer each time (up to 5 s), at most one
/// task per hub. Once they are, the board's membership is worked out again, as when a connection's end is recorded at once. The
/// task holds the hub only during an attempt (a hub dropped meanwhile ends it), and however it ends, a panic included, it lets
/// the next close start another.
pub(super) fn record_later(hub: &Arc<Hub>) {
    use std::sync::atomic::Ordering;
    /// Clears `recording_later` when the task ends while it still owns it.
    struct Owner {
        hub: std::sync::Weak<Hub>,
        owns: bool,
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            if let (true, Some(hub)) = (self.owns, self.hub.upgrade()) {
                hub.recording_later.store(false, Ordering::Release);
            }
        }
    }
    if hub.recording_later.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut owner = Owner {
        hub: Arc::downgrade(hub),
        owns: true,
    };
    tokio::spawn(async move {
        let mut wait = Duration::from_millis(100);
        loop {
            tokio::time::sleep(wait).await;
            let Some(hub) = owner.hub.upgrade() else {
                return;
            };
            let recorded = {
                let hub = Arc::clone(&hub);
                tokio::task::spawn_blocking(move || hub.record_unrecorded().is_ok())
                    .await
                    .unwrap_or(false)
            };
            if recorded {
                for (node, project) in hub.board_membership(now_ms()) {
                    ask_board_join(&hub, node, project);
                }
                owner.owns = false;
                hub.recording_later.store(false, Ordering::Release);
                // A connection that ended between the write and the line above found this task still running and left its
                // facts to it.
                if !hub.has_unrecorded() || hub.recording_later.swap(true, Ordering::AcqRel) {
                    return;
                }
                owner.owns = true;
                wait = Duration::from_millis(100);
            } else {
                wait = (wait * 2).min(Duration::from_secs(5));
            }
        }
    });
}

/// Sends one frame to a node, but never waits longer than `limit` for it: a node that stopped reading fills the socket's buffer,
/// and a send that waits forever would keep its connection from ever being found dead.
pub(super) async fn put<S>(conn: &mut Conn<S>, f: &Frame, limit: Duration) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    match tokio::time::timeout(limit, conn.send(f)).await {
        Ok(r) => Ok(r?),
        Err(_) => Err(ServeError::Silent),
    }
}

#[derive(Default)]
pub(super) struct PersistedEvents {
    pub(super) acked: Option<u64>,
    /// The highest log position among the batch's events (an event held already: where it is held), for the acknowledgement that
    /// waits for a standby (t-947 4d-2).
    pub(super) pos: u64,
    pub(super) count: u32,
    pub(super) gap: Option<(u64, VecDeque<Vec<u8>>)>,
}

pub(super) type WriteResult = (
    NodeSession<Arc<SqliteStore>>,
    Result<PersistedEvents, ServeError>,
);

/// A node waits for its current batch to finish before processing later frames. The session moves into the blocking job
/// with its resync state. A hub-wide permit bounds the jobs sent to Tokio's blocking pool.
pub(super) struct NodeEvents {
    pub(super) session: Option<NodeSession<Arc<SqliteStore>>>,
    pub(super) writing: Option<tokio::task::JoinHandle<WriteResult>>,
}

impl NodeEvents {
    pub(super) async fn write(
        &mut self,
        hub: &Arc<Hub>,
        batch: VecDeque<Vec<u8>>,
    ) -> Result<PersistedEvents, ServeError> {
        let slot = Arc::clone(&hub.event_writer)
            .acquire_owned()
            .await
            .map_err(|_| StoreError("node event writer is closed".into()))?;
        let mut session = self
            .session
            .take()
            .ok_or_else(|| StoreError("node event session is unavailable".into()))?;
        let hub = Arc::clone(hub);
        self.writing = Some(tokio::task::spawn_blocking(move || {
            let _slot = slot;
            let result = persist_events(&hub, &mut session, batch);
            (session, result)
        }));
        self.settle().await
    }

    pub(super) async fn settle(&mut self) -> Result<PersistedEvents, ServeError> {
        let writing = self
            .writing
            .as_mut()
            .ok_or_else(|| StoreError("no node event write is pending".into()))?;
        let finished = writing.await;
        self.writing = None;
        let (session, result) = finished.map_err(ServeError::EventWriter)?;
        self.session = Some(session);
        result
    }

    pub(super) fn snapshot_required(&mut self, at_ms: u64) -> Result<(), ServeError> {
        self.session
            .as_mut()
            .ok_or_else(|| StoreError("node event session is unavailable".into()))?
            .snapshot_required(at_ms)?;
        Ok(())
    }
}

pub(super) fn persist_events(
    hub: &Arc<Hub>,
    session: &mut NodeSession<Arc<SqliteStore>>,
    mut batch: VecDeque<Vec<u8>>,
) -> Result<PersistedEvents, ServeError> {
    let mut persisted = PersistedEvents::default();
    // The highest number among the batch's events held already: where it is held is looked up once, after the loop.
    let mut duplicate: Option<u64> = None;
    let mut runs = true;
    loop {
        if runs && batch.len() > 1 {
            match hub.ingest_run(session, &mut batch)? {
                crate::hub::IngestRun::Stored { acked, pos, count } => {
                    persisted.acked = Some(acked);
                    persisted.pos = persisted.pos.max(pos);
                    persisted.count += count;
                    ask_board_joins(hub);
                    continue;
                }
                crate::hub::IngestRun::Alone => {}
                crate::hub::IngestRun::NotNext => runs = false,
            }
        }
        let Some(payload) = batch.pop_front() else {
            break;
        };
        match persist_event(hub, session, &payload)? {
            Ingest::Applied { acked, pos } | Ingest::Resynced { acked, pos, .. } => {
                persisted.acked = Some(acked);
                persisted.pos = persisted.pos.max(pos);
                persisted.count += 1;
            }
            Ingest::Duplicate { acked } => {
                // Held already, maybe not yet on a standby (sent again after a reconnect): acknowledged once a standby holds where.
                duplicate = Some(duplicate.map_or(acked, |d| d.max(acked)));
                persisted.acked = Some(acked);
                persisted.count += 1;
            }
            Ingest::Gap { expected } => {
                // The link must send ResumeOk before processing subsequent frames.
                persisted.gap = Some((expected, batch));
                break;
            }
        }
    }
    if let Some(seq) = duplicate {
        persisted.pos = persisted.pos.max(held_at(hub, session.producer(), seq)?);
    }
    Ok(persisted)
}

/// The most stored-but-unacknowledged batches a node connection keeps apart (t-947 4d-2); past it the newest are merged.
const PENDING_ACKS: usize = 64;

/// Where the hub holds `producer`'s event `seq`: 0 only when no row has it (retention removed it, long since on any standby); any
/// other failure is an error, never an acknowledgement given early (agent-113's review).
fn held_at(hub: &Hub, producer: &str, seq: u64) -> Result<u64, StoreError> {
    let seq = i64::try_from(seq).map_err(|_| StoreError(format!("seq {seq} out of range")))?;
    let conn = hub.store().lock()?;
    match conn.query_row(
        "SELECT pos FROM events WHERE producer = ?1 AND seq = ?2",
        rusqlite::params![producer, seq],
        |r| r.get::<_, i64>(0),
    ) {
        Ok(p) => {
            u64::try_from(p).map_err(|_| StoreError(format!("event position {p} out of range")))
        }
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(0),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn persist_event(
    hub: &Arc<Hub>,
    session: &mut NodeSession<Arc<SqliteStore>>,
    payload: &[u8],
) -> Result<Ingest, ServeError> {
    let outcome = hub.ingest(session, payload)?;
    // ADR-0054: the skipped range is in the event store. Record it in the audit trail as well before acknowledging the event.
    if let Ingest::Resynced {
        from_seq, to_seq, ..
    } = outcome
    {
        let node_id = session.producer();
        crate::log_line!("node resync: {node_id} skipped {from_seq}..={to_seq}");
        if crate::audit::Audit::new(hub.store())
            .record(
                now_ms(),
                crate::ca::RESERVED_HUB_ID,
                "node.resynced",
                node_id,
                &format!("{from_seq}..={to_seq}"),
            )
            .is_err()
        {
            hub.note_lost_audit("node.resynced", "row_missing");
        }
    }
    if matches!(outcome, Ingest::Applied { .. } | Ingest::Resynced { .. }) {
        ask_board_joins(hub);
    }
    Ok(outcome)
}

fn ask_board_joins(hub: &Arc<Hub>) {
    for (node, project) in hub.board_membership(now_ms()) {
        ask_board_join(hub, node, project);
    }
}

pub(super) type ReceivedFrame = Result<Option<Frame>, TransportError>;

#[derive(Default)]
pub(super) struct NodeFrames {
    pub(super) events: VecDeque<Vec<u8>>,
    pub(super) next: Option<ReceivedFrame>,
}

impl NodeFrames {
    pub(super) async fn recv<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        conn: &mut Conn<S>,
    ) -> ReceivedFrame {
        if let Some(payload) = self.events.pop_front() {
            Ok(Some(frame(STREAM_EVENTS, kinds::EVENT, payload)))
        } else if let Some(next) = self.next.take() {
            next
        } else {
            conn.recv().await
        }
    }

    /// Collect a bounded run of events that can be read immediately. Keep any following control or data frame for the
    /// next iteration, in order. One event above the byte target is still accepted on its own.
    pub(super) fn batch<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        conn: &mut Conn<S>,
        first: Vec<u8>,
        limit: usize,
    ) -> VecDeque<Vec<u8>> {
        let mut bytes = first.len();
        let mut batch = VecDeque::from([first]);
        while batch.len() < limit && bytes < WRITE_BATCH_BYTES {
            let payload = if let Some(payload) = self.events.pop_front() {
                payload
            } else {
                if self.next.is_some() {
                    break;
                }
                match conn.recv().now_or_never() {
                    Some(Ok(Some(f))) if (f.stream_id, f.kind) == (STREAM_EVENTS, kinds::EVENT) => {
                        f.payload
                    }
                    Some(next) => {
                        self.next = Some(next);
                        break;
                    }
                    None => break,
                }
            };
            if bytes + payload.len() > WRITE_BATCH_BYTES {
                self.events.push_front(payload);
                break;
            }
            bytes += payload.len();
            batch.push_back(payload);
        }
        batch
    }
}

struct PendingReply {
    reply: tokio::sync::oneshot::Sender<v1::CommandResponse>,
    terminal: bool,
}

type Waiting = std::collections::HashMap<String, PendingReply>;

/// A terminal input or resize reply can precede its echo. Neither reads the
/// event store. For every other request the caller may depend on the commit.
fn terminal_reply(payload: &[u8], waiting: &mut Waiting, load: &crate::router::LinkLoad) -> bool {
    let Ok(resp) = v1::CommandResponse::decode(payload) else {
        return false;
    };
    if !waiting.get(&resp.request_id).is_some_and(|p| p.terminal) {
        return false;
    }
    if let Some(p) = waiting.remove(&resp.request_id) {
        let _ = p.reply.send(resp);
        load.unanswered
            .store(waiting.len(), std::sync::atomic::Ordering::Relaxed);
    }
    true
}

async fn send_to_node<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    node_id: &str,
    to_node: Option<crate::router::ToNode>,
    load: &crate::router::LinkLoad,
    waiting: &mut Waiting,
    silence: Duration,
) -> Result<bool, ServeError> {
    // The router let this connection's queue go: a newer connection of the node replaced it. It ends here, so a node
    // still talking on it reads the end and dials again. Kept open, it streamed events (the machine's last-seen stayed
    // fresh) while, once the newer connection ended, the router had no link and every view showed the machine offline,
    // with no command or mesh message reaching it (gmktec-ubuntu, 2026-12-05).
    let Some(to_node) = to_node else {
        // Operational log, not UI text.
        crate::log_line!("node replaced: {node_id}");
        let _ = tokio::time::timeout(Duration::from_secs(1), conn.close()).await;
        return Ok(false);
    };
    match to_node {
        crate::router::ToNode::Command {
            request,
            reply,
            stream,
        } => {
            load.queued
                .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            waiting.retain(|_, p| !p.reply.is_closed());
            let payload = request.encode_to_vec();
            // Audit F2060: what the hub added on the way (its request id, a post's `origin`) can take a request that
            // arrived at the frame limit over it. Refused to whoever asked; it is no reason to end this node's link.
            if payload.len() > DEFAULT_MAX_PAYLOAD {
                let too_big =
                    Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "payload");
                let _ = reply.send(error_response(&request.request_id, &too_big));
                return Ok(true);
            }
            let terminal = matches!(
                request.command,
                Some(
                    command_request::Command::TerminalInput(_)
                        | command_request::Command::TerminalResize(_)
                )
            );
            waiting.insert(request.request_id.clone(), PendingReply { reply, terminal });
            load.unanswered
                .store(waiting.len(), std::sync::atomic::Ordering::Relaxed);
            put(conn, &frame(stream, 0, payload), silence).await?;
        }
        crate::router::ToNode::Close { stream } => {
            put(conn, &frame(stream, STREAM_CLOSE, Vec::new()), silence).await?;
        }
        // ADR-0100 Amendment A: only a link that agreed `terminal.repaint.v1` is sent one (`Router::repaint_client_stream`).
        crate::router::ToNode::Repaint { stream, queued } => {
            queued.store(false, std::sync::atomic::Ordering::Release);
            let ask = v1::TerminalRepaint::default().encode_to_vec();
            put(conn, &frame(stream, kinds::TERMINAL_REPAINT, ask), silence).await?;
        }
    }
    Ok(true)
}

/// A slow socket must not strand the sole event-writer permit. The semaphore
/// can grant it as soon as the previous batch finishes, before this link
/// polls its write again. Drive the write throughout the send, and finish
/// the frame even if the write wins the race.
async fn while_sending<W: std::future::Future + Unpin, T>(
    write: &mut W,
    send: impl std::future::Future<Output = Result<T, ServeError>>,
) -> Result<(T, Option<W::Output>), ServeError> {
    tokio::pin!(send);
    tokio::select! {
        biased;
        done = write => Ok((send.await?, Some(done))),
        sent = &mut send => Ok((sent?, None)),
    }
}

/// What stays the same for one link's loop.
#[derive(Clone, Copy)]
struct At<'a> {
    hub: &'a Arc<Hub>,
    node_id: &'a str,
    load: &'a crate::router::LinkLoad,
    silence: Duration,
}

/// While the store has not answered, the hub pings the node this often (ADR-0026: either side may). Any frame is a sign of life to the
/// node, and its own pings may lie unread behind the bounds below. An idle link is never pinged.
pub(super) const STORING_PING: Duration = Duration::from_secs(10);
/// A store call longer than this is said in the hub's log, once when it is noticed and once when it is over.
const STORING_SAID: Duration = Duration::from_secs(5);
/// At most one such pair begins in this time, over all links.
const STORING_SAID_EVERY: Duration = Duration::from_secs(60);

/// Whether a slow store may be said again at `now`; notes that it was.
pub(super) fn say_storing(
    last: &std::sync::Mutex<Option<std::time::Instant>>,
    now: std::time::Instant,
) -> bool {
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|at| now.saturating_duration_since(at) < STORING_SAID_EVERY) {
        return false;
    }
    *last = Some(now);
    true
}

/// Writes a line to the log off the link's task: the log may lie on the same slow disk, and its writes then wait too (seen with 4 s for
/// each: the link was silent for as long as the line took).
fn log_aside(line: String) {
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) => drop(runtime.spawn_blocking(move || crate::log_line!("{line}"))),
        Err(_) => crate::log_line!("{line}"),
    }
}

/// The second line of a slow store's pair, written when the wait is over in any way: also when the link ends first.
struct SlowStore<'a> {
    since: tokio::time::Instant,
    node_id: &'a str,
    answered: bool,
}

impl Drop for SlowStore<'_> {
    fn drop(&mut self) {
        let (secs, node_id) = (self.since.elapsed().as_secs(), self.node_id);
        if self.answered {
            log_aside(format!(
                "hub store slow: answered after {secs} s ({node_id})"
            ));
        } else {
            log_aside(format!(
                "hub store slow: link ended first, after {secs} s ({node_id})"
            ));
        }
    }
}

/// t-13529: waits for `work`, which waits for the store (off this task), and keeps the link alive meanwhile: it answers pings, sends the
/// node its commands, passes terminal traffic on and pings the node itself. Other frames keep their order behind `work`: up to
/// [`WRITE_BATCH`] events are read ahead, then nothing more. `None`: a newer connection of the node replaced this one.
async fn while_storing<S, W>(
    work: &mut W,
    conn: &mut Conn<S>,
    at: At<'_>,
    frames: &mut NodeFrames,
    commands: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
    waiting: &mut Waiting,
    last_heard: &mut tokio::time::Instant,
) -> Result<Option<W::Output>, ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
    W: std::future::Future + Unpin,
{
    static SAID: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let since = tokio::time::Instant::now();
    let (mut say_at, mut ping_at) = (Some(since + STORING_SAID), since + STORING_PING);
    let mut said = None;
    let mut bytes: usize = frames.events.iter().map(Vec::len).sum();
    let mut reading = true;
    let done = loop {
        reading = reading && frames.events.len() < WRITE_BATCH && bytes < WRITE_BATCH_BYTES;
        let next = tokio::select! {
            biased;
            done = &mut *work => break done,
            to_node = commands.recv() => {
                let send = send_to_node(conn, at.node_id, to_node, at.load, waiting, at.silence);
                let (open, finished) = while_sending(work, send).await?;
                if !open {
                    return Ok(None);
                }
                if let Some(done) = finished {
                    break done;
                }
                continue;
            }
            next = async {
                match frames.next.take() {
                    Some(next) => next,
                    None => conn.recv().await,
                }
            }, if reading => next,
            () = tokio::time::sleep_until(say_at.map_or(ping_at, |s| s.min(ping_at))) => {
                if say_at.take().is_some() {
                    if say_storing(&SAID, std::time::Instant::now()) {
                        log_aside(format!(
                            "hub store slow: no answer for {} s ({})",
                            since.elapsed().as_secs(),
                            at.node_id
                        ));
                        said = Some(SlowStore {
                            since,
                            node_id: at.node_id,
                            answered: false,
                        });
                    }
                    continue;
                }
                ping_at = tokio::time::Instant::now() + STORING_PING;
                let ping = frame(STREAM_CONTROL, kinds::PING, Vec::new());
                let (_, finished) = while_sending(work, put(conn, &ping, at.silence)).await?;
                if let Some(done) = finished {
                    break done;
                }
                continue;
            }
        };
        // A control frame, a close or an error must stay behind the work. NodeFrames already owns one lookahead for this case.
        match next {
            Ok(Some(f)) if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PING) => {
                *last_heard = tokio::time::Instant::now();
                let pong = frame(STREAM_CONTROL, kinds::PONG, f.payload);
                let (_, finished) = while_sending(work, put(conn, &pong, at.silence)).await?;
                if let Some(done) = finished {
                    break done;
                }
            }
            // The answer to a ping above, from a node that gives one.
            Ok(Some(f)) if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PONG) => {
                *last_heard = tokio::time::Instant::now();
            }
            Ok(Some(f))
                if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1)
                    && terminal_reply(&f.payload, waiting, at.load) =>
            {
                *last_heard = tokio::time::Instant::now();
            }
            // A terminal stream may overtake an event, including AgentExited. Its own terminal exit frame ends the relay, in stream
            // order. Router::relay_frame does not consult the event projection.
            Ok(Some(f)) if f.stream_id >= FIRST_DYNAMIC_STREAM => {
                *last_heard = tokio::time::Instant::now();
                at.hub
                    .router()
                    .relay_frame(at.node_id, f.stream_id, f.kind, f.payload);
            }
            Ok(Some(f))
                if (f.stream_id, f.kind) == (STREAM_EVENTS, kinds::EVENT)
                    && bytes + f.payload.len() <= WRITE_BATCH_BYTES =>
            {
                *last_heard = tokio::time::Instant::now();
                bytes += f.payload.len();
                frames.events.push_back(f.payload);
            }
            other => {
                frames.next = Some(other);
                // Do not consume more frames past this one. Commands to the node still flow while the store has the work.
                reading = false;
            }
        }
    };
    // Time when we chose not to read is not evidence of peer silence.
    if !reading {
        *last_heard = tokio::time::Instant::now();
    }
    if let Some(said) = said.as_mut() {
        said.answered = true;
    }
    Ok(Some(done))
}

/// Gives the hub an agent's activity lines ([`Hub::take_activity`]) without this task waiting for the hub's lock. `None` as in
/// [`while_storing`].
async fn keep_lines<S: AsyncRead + AsyncWrite + Unpin>(
    lines: Vec<v1::AgentActivity>,
    link: u64,
    conn: &mut Conn<S>,
    at: At<'_>,
    frames: &mut NodeFrames,
    commands: &mut tokio::sync::mpsc::UnboundedReceiver<crate::router::ToNode>,
    (waiting, last_heard): (&mut Waiting, &mut tokio::time::Instant),
) -> Result<Option<Vec<v1::AgentActivity>>, ServeError> {
    let lines = match at.hub.try_take_activity(at.node_id, link, lines) {
        Ok(unkept) => return Ok(Some(unkept)),
        Err(held) => held,
    };
    let (hub, node) = (Arc::clone(at.hub), at.node_id.to_string());
    let mut work = tokio::task::spawn_blocking(move || hub.take_activity(&node, link, lines));
    let kept = while_storing(&mut work, conn, at, frames, commands, waiting, last_heard).await?;
    kept.transpose().map_err(ServeError::EventWriter)
}

pub(super) async fn stream_events<S>(
    conn: &mut Conn<S>,
    events: &mut NodeEvents,
    hub: &Arc<Hub>,
    node_id: &str,
    // The commands queued for this node, and the connection's count of them (`GET /api/metrics`).
    // `activity`: the link's generation when it agreed on `agent.activity.v1` (ADR-0161). `self_updates`: it agreed on
    // `agent.self_update.v1` (ADR-0166 step 3). `clones_agreed`: it agreed on `git.clone.v1` (ADR-0171).
    (mut commands, load, subtasks_agreed, mut previews, activity, self_updates, clones_agreed): LinkParts<'_>,
    silence: Duration,
    last_heard: &mut tokio::time::Instant,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // Every frame from the node counts as a sign of life; an idle node sends its pings (every 10 s; 15 s before ADR-0070).
    // What is stored and not yet acknowledged, one entry per batch: (the highest contiguous seq, the highest position). While a standby
    // is attached, an event is acknowledged only once a standby holds its position (ADR-0086 section 2, t-947 4d-2): until then it stays
    // in the machine's buffer, which keeps working and replays it to whichever hub it reaches next. Bounded: past
    // `PENDING_ACKS` entries the newest are merged (a later acknowledgement, never an earlier one). Allocated once per connection.
    let mut pending: VecDeque<(u64, u64)> = VecDeque::with_capacity(PENDING_ACKS);
    let mut since_ack = 0u32;
    let mut frames = NodeFrames::default();
    // Commands sent to this node and not yet answered, by the request id the hub chose.
    let mut waiting = Waiting::new();
    let at = At {
        hub,
        node_id,
        load,
        silence,
    };
    // t-6702: a machine that agreed `agent.self_update.v1` (ADR-0166: it reports its kinds' updaters, so it is a release that also names
    // their providers) is asked for its kinds as its link starts, so their providers are known for pricing usage (ADR-0033) with no
    // window having asked. The answer is read below like any other (`kind_providers().note`); nobody waits on it, so a machine that
    // never answers costs nothing. A link that did not agree is sent nothing it did not expect before.
    if self_updates {
        let kinds_ask = v1::CommandRequest {
            request_id: "hub-agent-kinds".into(),
            idempotency_key: String::new(),
            target_node: String::new(),
            command: Some(command_request::Command::AgentKinds(v1::AgentKinds {})),
        };
        put(
            conn,
            &frame(STREAM_COMMANDS, 0, kinds_ask.encode_to_vec()),
            silence,
        )
        .await?;
    }
    // Mesh posts this node sent for another node (ADR-0031): answers come back here from tasks that wait on the target.
    let (posted_tx, mut posted) = tokio::sync::mpsc::unbounded_channel::<v1::CommandResponse>();
    let posts_open = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    // ADR-0161: this link's pace of the agents' activity lines, on its own clock (never set back).
    let mut lines = crate::activity::LinkLines::default();
    // ADR-0166 step 3: this link's allowance of updater output lines.
    let mut self_update_gate =
        self_updates.then(|| crate::self_update_lines::LinkGate::new(now_ms()));
    let link_start = tokio::time::Instant::now();
    let link_ms = || u64::try_from(link_start.elapsed().as_millis()).unwrap_or(u64::MAX);
    loop {
        if last_heard.elapsed() >= silence {
            return Err(ServeError::Silent);
        }
        if let Some(link) = activity {
            if lines.waits() {
                let now = link_ms();
                let due = lines.due(now);
                let Some(unkept) = keep_lines(
                    due,
                    link,
                    conn,
                    at,
                    &mut frames,
                    &mut commands,
                    (&mut waiting, last_heard),
                )
                .await?
                else {
                    return Ok(());
                };
                lines.retry(unkept, now);
            }
        }
        // t-19067: a link with nothing to acknowledge sleeps until a frame, a command, its next paced line or its silence; whatever else
        // it does comes with one of these.
        let mut wait = silence.saturating_sub(last_heard.elapsed());
        if !pending.is_empty() {
            wait = wait.min(ACK_IDLE);
        }
        if let Some(due) = lines.due_in(link_ms()) {
            wait = wait.min(due);
        }
        let idle;
        let received = tokio::select! {
            biased;
            to_node = commands.recv() => {
                if !send_to_node(conn, node_id, to_node, load, &mut waiting, silence).await? {
                    return Ok(());
                }
                continue;
            }
            Some(answer) = posted.recv() => {
                put(conn, &frame(STREAM_COMMANDS, 1, answer.encode_to_vec()), silence).await?;
                continue;
            }
            r = tokio::time::timeout(wait, frames.recv(conn)) => r,
            // ADR-0088 Amendment A: preview bytes are the lowest priority and never delay a command (a keystroke is one).
            Some(p) = async { match previews.as_mut() { Some(q) => q.recv().await, None => None } }, if commands.is_empty() => {
                put(conn, &frame(p.stream, p.kind, p.payload), silence).await?;
                continue;
            }
        };
        match received {
            Ok(Ok(Some(f))) => {
                idle = false;
                *last_heard = tokio::time::Instant::now();
                match (f.stream_id, f.kind) {
                    (STREAM_EVENTS, kinds::EVENT) => {
                        // Batches of up to `WRITE_BATCH`, smaller only to reach the next acknowledgement; while acknowledgements wait
                        // for a standby (`since_ack` past `ACK_BATCH`), whole batches (agent-113's review: not one event each).
                        let limit = if since_ack >= ACK_BATCH {
                            WRITE_BATCH
                        } else {
                            WRITE_BATCH.min((ACK_BATCH - since_ack) as usize)
                        };
                        let batch = frames.batch(conn, f.payload, limit);
                        // Only this link owns its session. A second batch can wait in wire order, subject to the same bounds as
                        // the first.
                        let write = events.write(hub, batch);
                        tokio::pin!(write);
                        let Some(persisted) = while_storing(
                            &mut write,
                            conn,
                            at,
                            &mut frames,
                            &mut commands,
                            &mut waiting,
                            last_heard,
                        )
                        .await?
                        else {
                            return Ok(());
                        };
                        let persisted = persisted?;
                        if let Some(seq) = persisted.acked {
                            let full = pending.len() >= PENDING_ACKS;
                            match pending.back_mut() {
                                Some(last) if full => {
                                    *last = (last.0.max(seq), last.1.max(persisted.pos));
                                }
                                _ => pending.push_back((seq, persisted.pos)),
                            }
                            since_ack = since_ack.saturating_add(persisted.count);
                        }
                        // Not the next event: tell the node where to start again (nothing was stored).
                        if let Some((expected, mut remaining)) = persisted.gap {
                            if !remaining.is_empty() {
                                remaining.append(&mut frames.events);
                                frames.events = remaining;
                            }
                            let ok = v1::ResumeOk { from_seq: expected };
                            put(
                                conn,
                                &frame(STREAM_CONTROL, kinds::RESUME_OK, ok.encode_to_vec()),
                                silence,
                            )
                            .await?;
                        }
                    }
                    // The node cannot replay from where the hub asked (ADR-0054): its next new event is the new base.
                    (STREAM_CONTROL, kinds::SNAPSHOT_REQUIRED) => {
                        events.snapshot_required(now_ms())?
                    }
                    (STREAM_CONTROL, kinds::PING) => {
                        put(
                            conn,
                            &frame(STREAM_CONTROL, kinds::PONG, f.payload),
                            silence,
                        )
                        .await?;
                    }
                    // A node asks the hub to carry one mesh message to an agent on another node (ADR-0031). Nothing else
                    // is accepted from a node on this stream.
                    (STREAM_COMMANDS, 0) => {
                        let req = v1::CommandRequest::decode(f.payload.as_slice())
                            .map_err(|_| invalid("request"))?;
                        // t-13529: it reads and writes the store, so it runs off this task; what the node sends next stays behind it.
                        let (hub, node, open, answers) = (
                            Arc::clone(hub),
                            node_id.to_string(),
                            Arc::clone(&posts_open),
                            posted_tx.clone(),
                        );
                        let mut call = tokio::task::spawn_blocking(move || {
                            post_for_node(&hub, &node, req, &open, answers, subtasks_agreed);
                        });
                        let Some(called) = while_storing(
                            &mut call,
                            conn,
                            at,
                            &mut frames,
                            &mut commands,
                            &mut waiting,
                            last_heard,
                        )
                        .await?
                        else {
                            return Ok(());
                        };
                        called.map_err(ServeError::EventWriter)?;
                    }
                    // An answer to a routed command: hand it to whoever asked. A garbled answer is dropped, and
                    // the asker's deadline turns it into `node.timeout`.
                    (STREAM_COMMANDS, 1) => {
                        if let Ok(resp) = v1::CommandResponse::decode(f.payload.as_slice()) {
                            // t-6184: the kinds' providers a machine names, kept for pricing usage (ADR-0033).
                            if let Some(v1::command_response::Result::Ok(v1::CommandOk {
                                result: Some(v1::command_ok::Result::AgentKinds(k)),
                            })) = &resp.result
                            {
                                hub.kind_providers().note(node_id, &k.kinds);
                            }
                            if let Some(reply) = waiting.remove(&resp.request_id) {
                                let _ = reply.reply.send(resp);
                            }
                            load.unanswered
                                .store(waiting.len(), std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                    // Terminal frames of a relayed subscription: passed to the client, never stored or decoded.
                    (stream, kind) if stream >= FIRST_DYNAMIC_STREAM => {
                        hub.router().relay_frame(node_id, stream, kind, f.payload);
                    }
                    // ADR-0086 step 4: a replication frame belongs to a standby's own connection only, never to a node's link.
                    (STREAM_EVENTS, kind) if kinds::is_replica(kind) => {
                        return Err(invalid("kind"));
                    }
                    // ADR-0161: an agent's activity line, memory only, on a link that agreed on `agent.activity.v1` (on another one it is
                    // ignored, as an unknown frame). A garbled one, or one for no agent id, is dropped; the link goes on.
                    (STREAM_EVENTS, kinds::AGENT_ACTIVITY) => {
                        if let Some(link) = activity {
                            let line = v1::AgentActivity::decode(f.payload.as_slice())
                                .ok()
                                .and_then(|l| crate::activity::bounded(l, node_id, now_ms()));
                            let now = link_ms();
                            if let Some(line) = line.and_then(|l| lines.take(l, now)) {
                                let Some(unkept) = keep_lines(
                                    vec![line],
                                    link,
                                    conn,
                                    at,
                                    &mut frames,
                                    &mut commands,
                                    (&mut waiting, last_heard),
                                )
                                .await?
                                else {
                                    return Ok(());
                                };
                                lines.retry(unkept, now);
                            }
                        }
                    }
                    // ADR-0166 step 3: a line of an updater this node runs, memory only, to the owner's windows; on a link that did not
                    // agree it is ignored, as an unknown frame. It is named after this link's node whatever it says, bounded again and
                    // paced; a garbled or excess line is dropped and the link goes on.
                    (STREAM_EVENTS, kinds::AGENT_SELF_UPDATE_OUTPUT) => {
                        if let Some(gate) = self_update_gate.as_mut() {
                            let line = v1::AgentSelfUpdateOutput::decode(f.payload.as_slice())
                                .ok()
                                .and_then(|l| crate::self_update_lines::bounded(l, node_id));
                            if let Some(line) = line.filter(|l| gate.admit(l, now_ms())) {
                                hub.self_update_lines().publish(&line);
                            }
                        }
                    }
                    // ADR-0171 (t-5890 step 2b): a clone's progress line, memory only, on a link that agreed on `git.clone.v1` (on another one
                    // it is ignored, as an unknown frame), to the window session that asked for that clone only. A garbled one is dropped.
                    (STREAM_EVENTS, kinds::REPO_CLONE_PROGRESS) if clones_agreed => {
                        if let Ok(line) = v1::RepoCloneProgress::decode(f.payload.as_slice()) {
                            hub.clone_watch()
                                .deliver(node_id, line, std::time::Instant::now());
                        }
                    }
                    // Unknown frames are ignored (newer peers may send more).
                    _ => {}
                }
            }
            // The node said goodbye: it stops, or starts its link over. Any other end reads "node link ended" or "node silent".
            Ok(Ok(None)) => {
                crate::log_line!("node link closed: {node_id}, by the machine itself");
                return Ok(());
            }
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => idle = true,
        }
        if !pending.is_empty() && (idle || since_ack >= ACK_BATCH) {
            // Without a standby attached, everything stored (as before); with one, what a standby holds. An idle link looks again
            // every `ACK_IDLE`.
            let held = hub.replication().held_pos();
            let mut up_to = None;
            while let Some(&(seq, pos)) = pending.front() {
                if held.is_some_and(|h| pos > h) {
                    break;
                }
                up_to = Some(seq);
                pending.pop_front();
            }
            if let Some(a) = up_to {
                let ack = v1::EventAck { up_to_seq: a };
                put(
                    conn,
                    &frame(STREAM_EVENTS, kinds::EVENT_ACK, ack.encode_to_vec()),
                    silence,
                )
                .await?;
                since_ack = 0;
            }
        }
    }
}

/// ADR-0086 step 3: how long a hub that stepped down keeps a machine's connection open, so the record it offered reaches it.
const STEP_DOWN_GRACE: Duration = Duration::from_secs(5);

/// Whether a machine's open connection is still served: the hub has not stepped down [`STEP_DOWN_GRACE`] ago, and its enforced lease
/// holds (ADR-0086 Amendment E, S4) or it stepped down within the grace (the record goes out first).
pub(super) fn lease_or_step_down_holds(hub: &Hub) -> bool {
    !stepped_down_for(hub, STEP_DOWN_GRACE) && (hub.superseded().is_some() || !hub.lease_lapsed())
}

/// Whether this hub stepped down at least `grace` ago.
fn stepped_down_for(hub: &Hub, grace: Duration) -> bool {
    hub.superseded_since()
        .is_some_and(|(_, at)| at.elapsed() >= grace)
}

/// ADR-0086 step 3: offers `record` to a machine on its own connection (the hub stepped down, so nothing else is said on it) and waits
/// a little for its answer; its events are read and dropped, never acknowledged.
async fn offer_and_end<S>(conn: &mut Conn<S>, record: &v1::HubRecord)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let req = v1::CommandRequest {
        request_id: "hub-record-superseded".into(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::HubRecordOffer(
            v1::HubRecordOffer {
                record: Some(record.clone()),
            },
        )),
    };
    if conn
        .send(&frame(STREAM_COMMANDS, 0, req.encode_to_vec()))
        .await
        .is_err()
    {
        return;
    }
    let answered = async {
        while let Ok(Some(f)) = conn.recv().await {
            if (f.stream_id, f.kind) == (STREAM_COMMANDS, 1) {
                if let Ok(r) = v1::CommandResponse::decode(f.payload.as_slice()) {
                    if r.request_id == "hub-record-superseded" {
                        return;
                    }
                }
            }
        }
    };
    let _ = tokio::time::timeout(STEP_DOWN_GRACE, answered).await;
}
