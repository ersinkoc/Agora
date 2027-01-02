//! Accepting connections: enrollment, unauthenticated peers, the WebSocket upgrade and the listen loop.

use super::life::{Life, Watched};
use super::*;
use crate::opening::Slot;

/// An unauthenticated peer: one `EnrollRequest`, one answer. The code is single use, short lived and rate limited
/// ([`Lockout`], shared by all connections); a refusal never says whether the code was wrong or expired.
pub async fn serve_enroll<S>(
    mut conn: Conn<S>,
    hub: &Hub,
    ca: &Ca,
    lockout: &Arc<Lockout>,
    first: Frame,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if (first.stream_id, first.kind) != (STREAM_COMMANDS, 0) {
        return Err(invalid("frame"));
    }
    let req =
        v1::CommandRequest::decode(first.payload.as_slice()).map_err(|_| invalid("request"))?;
    let Some(command_request::Command::Enroll(e)) = req.command else {
        // Nothing but enrollment is available without a certificate.
        let resp = error_response(&req.request_id, &Error::new(ErrorCode::AuthUnauthenticated));
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Err(ServeError::Refused);
    };
    // F2799 (ADR-0086): a hub that stepped down, or whose enforced lease lapsed, makes no new machine: a certificate of its CA would
    // be one the owner's record no longer stands behind. Refused before the code is looked at, so the code is not spent and the
    // answer does not depend on it; the person at the machine is told why.
    let fenced = hub.fenced();
    if let Some(error) = fenced {
        let resp = error_response(&req.request_id, &error);
        conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
            .await?;
        return Err(ServeError::Refused);
    }
    let now = now_ms();
    let mut enrollment = Enrollment::with_lockout(hub.store(), Arc::clone(lockout));
    let result = enrollment.redeem(ca, &e.code, &e.node_id, &e.csr_pem, now);
    let resp = match result {
        Ok(issued) => {
            hub.replication().flush();
            let not_after_ms = cert_not_after_ms(&issued.cert_pem, now, ca.lifetime_ms());
            v1::CommandResponse {
                request_id: req.request_id.clone(),
                result: Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::Enroll(v1::EnrollResponse {
                        cert_pem: issued.cert_pem,
                        ca_pem: ca.cert_pem().to_string(),
                        not_after_ms,
                        // ADR-0061: candidates only; the owner at the machine says which ones it trusts.
                        devices: crate::devices::Devices::new(hub.store())
                            .list_for_node(&e.node_id)
                            .unwrap_or_default(),
                    })),
                })),
            }
        }
        Err(EnrollError::LockedOut { .. }) => error_response(
            &req.request_id,
            &Error::new(ErrorCode::AuthForbidden).with("action", "enroll"),
        ),
        // Wrong, expired, used, or a request the CA refused: the same answer.
        Err(_) => error_response(&req.request_id, &Error::new(ErrorCode::AuthUnauthenticated)),
    };
    conn.send(&frame(STREAM_COMMANDS, 1, resp.encode_to_vec()))
        .await?;
    conn.close().await;
    Ok(())
}

/// Everything the connection handler needs.
pub struct ServerState {
    pub hub: Arc<Hub>,
    pub support: Support,
    /// Present when this hub enrolls nodes.
    pub ca: Option<Ca>,
    pub lockout: Arc<Lockout>,
    pub auth: Box<dyn ClientAuth + Send + Sync>,
    /// The web app, served over HTTP on the same port when present.
    pub assets: Option<Arc<dyn crate::web::Assets>>,
    /// Answers `POST /api/session` (sign-in with a one-time code) when present.
    pub sessions: Option<Arc<dyn crate::web::SessionApi>>,
}

/// A peer with no certificate: its first frame says what it wants, and the answer is yes only for what it proved.
/// An enrollment needs nothing but the code; a subscription needs a bearer token the hub accepts.
pub async fn serve_unauthenticated<S>(
    conn: Conn<S>,
    token: Option<&str>,
    state: &ServerState,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    serve_unauthenticated_with(conn, token, state, None).await
}

/// [`serve_unauthenticated`] for a connection whose TLS layer also knows where it came from and its pairing exporter (TLS 1.3 only):
/// only such a connection can pair (ADR-0065).
pub async fn serve_unauthenticated_with<S>(
    conn: Conn<S>,
    token: Option<&str>,
    state: &ServerState,
    pairing: Option<crate::pairing_net::PairPeer>,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    serve_unauthenticated_within(conn, token, state, pairing, NODE_SILENCE).await
}

/// [`serve_unauthenticated_with`] where the first frame must arrive within `first_frame`: a peer that says nothing is dropped as a
/// silent node is (ADR-0070, audit F880).
pub(super) async fn serve_unauthenticated_within<S>(
    conn: Conn<S>,
    token: Option<&str>,
    state: &ServerState,
    pairing: Option<crate::pairing_net::PairPeer>,
    first_frame: Duration,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    serve_unauthenticated_counted(
        conn,
        token,
        state,
        pairing,
        first_frame,
        Slot::untracked(),
        None,
    )
    .await
}

/// [`serve_unauthenticated_within`] holding the connection's `slot` among those still opening (K16) until its token proves it. `life`:
/// what the connection's stream notes ([`Watched`]), so a window that went silent is ended ([`super::life::CLIENT_SILENCE`]).
async fn serve_unauthenticated_counted<S>(
    mut conn: Conn<S>,
    token: Option<&str>,
    state: &ServerState,
    pairing: Option<crate::pairing_net::PairPeer>,
    first_frame: Duration,
    slot: Slot,
    life: Option<&Life>,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let first = match tokio::time::timeout(first_frame, conn.recv()).await {
        Ok(r) => r?,
        Err(_) => return Err(ServeError::Silent),
    };
    let Some(first) = first else {
        return Ok(());
    };
    match (first.stream_id, first.kind) {
        (STREAM_COMMANDS, 0) => {
            // A pairing request is told apart from an enrollment by its first command, nothing else.
            let pairs = matches!(
                v1::CommandRequest::decode(first.payload.as_slice())
                    .ok()
                    .and_then(|r| r.command),
                Some(
                    command_request::Command::PairRequest(_)
                        | command_request::Command::PairReveal(_)
                )
            );
            if pairs {
                return match pairing {
                    Some(peer) => {
                        crate::pairing_net::serve_pairing(
                            conn,
                            &state.hub,
                            state.ca.as_ref(),
                            first,
                            peer,
                        )
                        .await
                    }
                    // No TLS 1.3 binding to bring: pairing is not possible on this connection.
                    None => Err(ServeError::Refused),
                };
            }
            match &state.ca {
                Some(ca) => serve_enroll(conn, &state.hub, ca, &state.lockout, first).await,
                None => Err(ServeError::Refused),
            }
        }
        (STREAM_EVENTS, kinds::SUBSCRIBE) if token.is_some() => {
            let token = token.unwrap_or_default();
            let role = || state.auth.access(token);
            let ready = || state.auth.access_if_ready(token);
            // Prove the slot only after a live token was checked, including after any store wait.
            if super::client::access_when_ready(
                &role,
                Some(&ready),
                first_frame,
                &|| !state.hub.lease_lapsed(),
                state.hub.store().access_turn(),
            )
            .await
            .is_none()
            {
                return Err(ServeError::Refused);
            }
            slot.proved(now_ms());
            // ADR-0086 step 3: a hub that stepped down serves no window either (the subscribe is refused, an open one ends). Nor
            // does one whose enforced lease lapsed (Amendment E, S4), until a majority is back.
            serve_client_while(
                conn,
                &state.hub,
                first,
                &role,
                Some(&ready),
                &|| !state.hub.lease_lapsed() && !state.hub.superseded_for_window(),
                life,
            )
            .await
        }
        _ => Err(ServeError::Refused),
    }
}

/// One accepted TCP connection, with TLS when `tls` is given. A client certificate that verifies and is not revoked
/// makes it a node (the certificate names it); no certificate makes it an unauthenticated peer.
pub async fn handle_connection(
    state: Arc<ServerState>,
    tcp: tokio::net::TcpStream,
    tls: Option<tokio_rustls::TlsAcceptor>,
) {
    let peer = tcp.peer_addr().ok().map(|a| a.ip());
    let proxy = match state.sessions.as_deref().and_then(|s| s.proxy()) {
        Some(p) => p.current().await.ok().flatten(),
        None => None,
    };
    let trusted = peer.is_some_and(|ip| proxy.is_some_and(|t| t.trusts_peer(ip)));
    let Ok(slot) = state.hub.opening_gate().try_open(peer, now_ms(), trusted) else {
        return;
    };
    let _ = handle(&state, tcp, tls, None, slot).await;
}

/// `leaf_hash` is the hash of the certificate `tls` presents, when the caller knows it (a [`crate::tls::TlsSlot`] does).
pub(super) async fn handle(
    state: &ServerState,
    tcp: tokio::net::TcpStream,
    tls: Option<tokio_rustls::TlsAcceptor>,
    leaf_hash: Option<[u8; 32]>,
    slot: Slot,
) -> Result<(), ServeError> {
    handle_counted(state, tcp, tls, leaf_hash, NODE_SILENCE, slot).await
}

/// Tests: [`handle_counted`] with a slot that counts nothing.
#[cfg(test)]
pub(super) async fn handle_within(
    state: &ServerState,
    tcp: tokio::net::TcpStream,
    tls: Option<tokio_rustls::TlsAcceptor>,
    leaf_hash: Option<[u8; 32]>,
    opening: Duration,
) -> Result<(), ServeError> {
    handle_counted(state, tcp, tls, leaf_hash, opening, Slot::untracked()).await
}

/// [`handle`] where each step of opening a connection (the TLS handshake, the request head, the WebSocket upgrade, an
/// unauthenticated peer's first frame) must be done within `opening`; a peer that stalls in any of them is dropped as a silent
/// node is (ADR-0070, audit F880). The conversation after that keeps its own deadlines. The connection holds `slot` among those
/// still opening (K16) until a node's certificate is admitted or a window's token proves it (its address then signed in), or until
/// it ends.
async fn handle_counted(
    state: &ServerState,
    tcp: tokio::net::TcpStream,
    tls: Option<tokio_rustls::TlsAcceptor>,
    leaf_hash: Option<[u8; 32]>,
    opening: Duration,
    slot: Slot,
) -> Result<(), ServeError> {
    // Who is on the other end: a sign-in from another machine needs the screen password (ADR-0067), the hub's own does not.
    let peer = tcp.peer_addr().ok().map(|a| a.ip());
    let Some(acceptor) = tls else {
        // Without TLS nothing can prove it is a node: only the token path exists (development and tests).
        let Some(tcp) = websocket_only(tcp, peer, state, opening).await? else {
            return Ok(());
        };
        let life = Life::new();
        let (conn, token) = upgrade(Watched::new(tcp, life.clone()), opening).await?;
        let life = life.of(conn.from_browser());
        return serve_unauthenticated_counted(
            conn,
            token.as_deref(),
            state,
            None,
            opening,
            slot,
            Some(&life),
        )
        .await;
    };
    let stream = tokio::time::timeout(opening, acceptor.accept(tcp))
        .await
        .map_err(|_| ServeError::Silent)?
        .map_err(|e| ServeError::Transport(TransportError::Ws(e.to_string())))?;
    // ADR-0086 step 3: for a while after a takeover the acceptor also trusts the CA before; such a certificate is told apart here,
    // with that CA as kept whatever the time (`admits` decides the window).
    let previous_ca = state.hub.previous_ca_kept();
    let identity = crate::tls::identity_with(
        stream.get_ref().1.peer_certificates(),
        previous_ca.as_ref().map(|p| p.pem.as_str()),
    );
    // ADR-0193: a machine's link (it presents a certificate) keeps at most 16 KiB unsent in the kernel, so a command written after
    // preview bytes waits behind that much, not behind every preview connection's credit. A window's socket keeps the kernel's own
    // buffer: alone, the cap dropped full-speed windows in t-5252 (`docs/design/performance.md`). Without the option (Windows) the
    // link is as before.
    if identity.is_some() {
        let _ = agora_platform::limit_unsent(stream.get_ref().0, agora_platform::LINK_UNSENT_BYTES);
    }
    // ADR-0065: a pairing machine presents no certificate; what binds its number to this TLS session is read here.
    let pairing = match (&identity, peer) {
        (None, Some(addr)) => crate::tls::pairing_exporter(stream.get_ref().1).map(|exporter| {
            crate::pairing_net::PairPeer {
                addr,
                exporter,
                leaf_hash,
            }
        }),
        _ => None,
    };
    let Some(stream) = websocket_only(stream, peer, state, opening).await? else {
        return Ok(());
    };
    let Some(id) = identity else {
        let life = Life::new();
        let (conn, token) = upgrade(Watched::new(stream, life.clone()), opening).await?;
        let life = life.of(conn.from_browser());
        return serve_unauthenticated_counted(
            conn,
            token.as_deref(),
            state,
            pairing,
            opening,
            slot,
            Some(&life),
        )
        .await;
    };
    let (conn, _) = upgrade(stream, opening).await?;
    if !admits(&state.hub, &id, previous_ca.as_ref(), now_ms()) {
        // ADR-0086 step 4: a machine whose certificate is known revoked is told so (a standby deletes its copy on it); a read
        // that failed says nothing and the connection is dropped without a word, as before.
        if known_revoked(&state.hub, &id) {
            let mut conn = conn;
            conn.close_with(ErrorCode::AuthDeviceRevoked.as_str()).await;
        }
        return Err(ServeError::Protocol(
            Error::new(ErrorCode::AuthDeviceRevoked).with("device_id", id.node_id.as_str()),
        ));
    }
    // K16: an admitted machine is no longer opening, and its address is signed in.
    let from = slot.ip();
    slot.proved(now_ms());
    // ADR-0085: the first connection with a certificate starts the week after which the machine's older certificates are revoked.
    // Failing to record it must not stop a machine that is allowed in.
    // F2799: not by a hub that stepped down or whose enforced lease lapsed: noting starts the week after which the machine's
    // older certificates are revoked, and such a hub is no one to start it (the machine is told the record, not enrolled).
    if state.hub.fenced().is_none() {
        if let Err(e) = Enrollment::new(state.hub.store()).note_connected(
            &id.node_id,
            &id.serial_hex,
            (!id.from_previous_ca).then_some(&id.key_hash),
            now_ms(),
        ) {
            crate::log_line!("node {}: could not note its certificate: {e:?}", id.node_id);
        }
    }
    let mut conn = conn;
    // The first frame decides; a peer that says nothing is dropped like a silent node (ADR-0070).
    let first = match tokio::time::timeout(NODE_SILENCE, conn.recv()).await {
        Ok(r) => r?,
        Err(_) => return Err(ServeError::Silent),
    };
    let Some(first) = first else {
        return Ok(());
    };
    // ADR-0061: a one-shot question on a connection of its own.
    if (first.stream_id, first.kind) == (STREAM_COMMANDS, 0) {
        return serve_node_query(conn, &state.hub, state.ca.as_ref(), &id, first).await;
    }
    // ADR-0086 step 4: a standby's replication connection says so in its `Hello` (never with a certificate of the CA before a
    // takeover: a standby follows only this hub's own).
    if (first.stream_id, first.kind) == (STREAM_CONTROL, kinds::HELLO)
        && v1::Hello::decode(first.payload.as_slice())
            .is_ok_and(|h| h.role == v1::Role::Standby as i32)
    {
        if id.from_previous_ca {
            return Err(ServeError::Protocol(
                Error::new(ErrorCode::HubStandbyNotAllowed).with("node_id", id.node_id.as_str()),
            ));
        }
        return serve_replica(
            conn,
            first,
            &state.hub,
            &state.support,
            &id.node_id,
            &id.serial_hex,
            from,
            ReplicaTiming::default(),
        )
        .await;
    }
    // Revoking a node ends its connection, not only its next one (checked inside the conversation, so it ends as any other).
    // While the connection is open, only a record that says "revoked" ends it: a store that cannot be read right now is
    // logged and the connection kept (#558 review), where the check at connect time above refuses on any doubt.
    let (hub, cert) = (Arc::clone(&state.hub), id.clone());
    let active = move || {
        // F2799: a machine of the CA before a takeover is taken only inside the takeover window, as at connect time: an
        // open connection ends when the window does (a takeover time that cannot be read takes none).
        if cert.from_previous_ca
            && !hub
                .previous_ca_kept()
                .is_some_and(|p| p.trusted_at(now_ms()))
        {
            return false;
        }
        match Enrollment::new(hub.store()).is_active(&cert.serial_hex) {
            Ok(active) => active,
            Err(_) => {
                crate::log_line!(
                    "node {}: enrollment record unreadable; connection kept",
                    cert.node_id
                );
                true
            }
        }
    };
    serve_node_from(
        conn,
        Some(first),
        &id.node_id,
        &state.hub,
        &state.support,
        NODE_SILENCE,
        Arc::new(active),
    )
    .await
}

/// The WebSocket upgrade of `stream`, done within `opening` (audit F880).
pub(super) async fn upgrade<S>(
    stream: S,
    opening: Duration,
) -> Result<(Conn<S>, Option<String>), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    tokio::time::timeout(opening, agora_protocol::ws::accept_with_token(stream))
        .await
        .map_err(|_| ServeError::Silent)?
        .map_err(ServeError::from)
}

/// How often a live connection is checked against its credential (10 s; `AGORA_RECHECK_MS` shortens it for tests).
pub(super) fn recheck() -> Duration {
    std::env::var("AGORA_RECHECK_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .map_or(Duration::from_secs(10), Duration::from_millis)
}

/// Whether a machine's connection may go on. It reads the store, so an open link asks it through [`still_valid`].
pub type Valid = Arc<dyn Fn() -> bool + Send + Sync>;

/// Completes when `valid` first says no (`Ok`), or when the question itself fails (`Err`: it panicked), which ends the connection too: a
/// machine nobody can ask about does not stay. Asked every [`recheck`], off the runtime's threads (t-13529: a store behind a slow disk
/// kept every idle machine's connection from answering a ping, and all of them left). One question at a time: while one has no answer
/// yet, no other is asked and the connection goes on.
pub(super) async fn still_valid(valid: &Valid) -> Result<(), tokio::task::JoinError> {
    loop {
        tokio::time::sleep(recheck()).await;
        let ask = Arc::clone(valid);
        if !tokio::task::spawn_blocking(move || ask()).await? {
            return Ok(());
        }
    }
}

/// Completes when `valid` first says no. Checked every [`RECHECK`].
pub(super) async fn still(valid: impl Fn() -> bool) {
    loop {
        tokio::time::sleep(recheck()).await;
        if !valid() {
            return;
        }
    }
}

/// Answers plain HTTP requests from the assets; returns the stream (replaying what was read) when it is a WebSocket.
pub(super) async fn websocket_only<S>(
    stream: S,
    peer: Option<std::net::IpAddr>,
    state: &ServerState,
    read: Duration,
) -> Result<Option<crate::web::Rewind<S>>, ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    match crate::web::route_within(
        stream,
        peer,
        state.assets.as_deref(),
        state.sessions.as_deref(),
        read,
    )
    .await
    .map_err(|e| ServeError::Transport(TransportError::Ws(e.to_string())))?
    {
        crate::web::First::WebSocket(s) => Ok(Some(s)),
        crate::web::First::Answered => Ok(None),
    }
}

/// Whether a machine's certificate `id` lets it in at `now_ms`. ADR-0086 step 3: a certificate of the CA before a takeover (`previous`,
/// the CA as kept, told apart whatever the time) counts only inside the takeover window and only when its serial, node ID and key
/// match one enrollment row. The window applies even while the TLS layer still holds the old root. A certificate of this hub's own
/// CA counts by its serial. A failed read lets nobody in.
pub(crate) fn admits(
    hub: &Hub,
    id: &crate::tls::NodeIdentity,
    previous: Option<&crate::hub_record::PreviousCa>,
    now_ms: u64,
) -> bool {
    let enrollment = Enrollment::new(hub.store());
    if id.from_previous_ca {
        previous.is_some_and(|p| p.trusted_at(now_ms))
            && enrollment
                .is_active_with_key(&id.serial_hex, &id.node_id, &id.key_hash)
                .unwrap_or(false)
    } else {
        enrollment.is_active(&id.serial_hex).unwrap_or(false)
    }
}

/// ADR-0086 step 4: whether a certificate of this hub's own CA that [`admits`] refused is known revoked: its row reads `revoked_ms` set,
/// without error. No row is not known revoked (agent-113's review: after a takeover from a copy older than a machine's enrollment, the
/// new hub has no row for a machine nobody revoked, and a standby must not delete its copy over it); a failed read, or a certificate of
/// the CA before a takeover (refused for its window), is not either.
pub(crate) fn known_revoked(hub: &Hub, id: &crate::tls::NodeIdentity) -> bool {
    use rusqlite::OptionalExtension;
    if id.from_previous_ca {
        return false;
    }
    let Ok(conn) = hub.store().lock() else {
        return false;
    };
    let row: Result<Option<Option<i64>>, _> = conn
        .query_row(
            "SELECT revoked_ms FROM devices WHERE serial = ?1",
            [&id.serial_hex],
            |r| r.get(0),
        )
        .optional();
    matches!(row, Ok(Some(Some(_))))
}

/// Accepts connections for as long as the hub runs; each runs on its own task. A failed accept is waited out, never the end (see
/// [`run_with`]).
pub async fn run(
    listener: tokio::net::TcpListener,
    state: Arc<ServerState>,
    tls: Option<tokio_rustls::TlsAcceptor>,
) {
    run_with(listener, state, move || tls.clone().map(|a| (a, None))).await;
}

/// Like [`run`], with a TLS acceptor that can be replaced while the hub runs (a new leaf from the same CA, spec section 5b). Each
/// connection takes the slot's current acceptor when it is accepted and keeps it.
pub async fn run_slot(
    listener: tokio::net::TcpListener,
    state: Arc<ServerState>,
    slot: crate::tls::TlsSlot,
) {
    run_with(listener, state, move || {
        let (acceptor, hash) = slot.current();
        Some((acceptor, Some(hash)))
    })
    .await;
}

pub(super) type Chosen = Option<(tokio_rustls::TlsAcceptor, Option<[u8; 32]>)>;

/// The first and the longest wait after a failed accept.
pub(super) const ACCEPT_RETRY_FIRST: Duration = Duration::from_millis(10);
pub(super) const ACCEPT_RETRY_MAX: Duration = Duration::from_secs(1);

pub(super) async fn run_with(
    listener: tokio::net::TcpListener,
    state: Arc<ServerState>,
    tls: impl Fn() -> Chosen,
) {
    // ADR-0086 step 4 (t-947 4d-4): no standby conversation survives a stop; what the log says of them is settled before anyone is served
    // (a failure is logged, never a reason not to serve).
    let hub = Arc::clone(&state.hub);
    match tokio::task::spawn_blocking(move || hub.settle_standby_following(now_ms())).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => crate::log_line!("standby states not settled: {}", e.0),
        Err(e) => crate::log_line!("standby states not settled: {e}"),
    }
    tokio::select! {
        () = crate::handoff::run(&state.hub) => {}
        () = crate::task_notice::run(&state.hub) => {}
        () = refresh_review_projects(&state.hub) => {}
        () = promote_local_boards(&state.hub) => {}
        () = flush_audit_rollups(Arc::clone(&state.hub)) => {}
        () = send_quota_notices(Arc::clone(&state.hub)) => {}
        () = send_held_notices(Arc::clone(&state.hub)) => {}
        () = end_expired_grants(Arc::clone(&state.hub)) => {}
        () = record_team_refusals(Arc::clone(&state.hub)) => {}
        () = run_shared_flows(Arc::clone(&state.hub)) => {}
        () = accept_connections(listener, Arc::clone(&state), tls) => {}
    }
}

/// ADR-0156 decision 8 (t-2155): every minute, the projects that share their plan limits are looked at, and a route whose state or
/// level changed is told to the agents it concerns (`Hub::quota_notice_tick`), off the runtime's threads (it reads the store).
pub(super) async fn send_quota_notices(hub: Arc<Hub>) {
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut tracker = Some(crate::quota_notices::Tracker::default());
    loop {
        tick.tick().await;
        let (Some(mut t), hub) = (tracker.take(), Arc::clone(&hub)) else {
            continue;
        };
        tracker = tokio::task::spawn_blocking(move || {
            hub.quota_notice_tick(&mut t, now_ms());
            t
        })
        .await
        .ok()
        .or_else(|| Some(crate::quota_notices::Tracker::default()));
    }
}

/// ADR-0173 (t-5974 step 2b): every minute, each shared folder the view keeps as holding is looked at, and the project's leader (or
/// the folder's agents) is told as the tracker says (`Hub::held_notice_tick`), off the runtime's threads (it may restore a board).
pub(super) async fn send_held_notices(hub: Arc<Hub>) {
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut tracker = Some(agora_core::held::NoticeTracker::new());
    loop {
        tick.tick().await;
        let (Some(mut t), hub) = (tracker.take(), Arc::clone(&hub)) else {
            continue;
        };
        tracker = tokio::task::spawn_blocking(move || {
            hub.held_notice_tick(&mut t, now_ms());
            t
        })
        .await
        .ok()
        .or_else(|| Some(agora_core::held::NoticeTracker::new()));
    }
}

/// ADR-0155 slice 2 (t-2128 S7a): every 5 s, a shared board's leader grant past its expiry is ended and stated
/// (`Hub::end_expired_grants`), off the runtime's threads (it writes the store). Only a serving hub runs this loop; a standby runs none.
pub(super) async fn end_expired_grants(hub: Arc<Hub>) {
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let hub = Arc::clone(&hub);
        let _ = tokio::task::spawn_blocking(move || hub.end_expired_grants(now_ms())).await;
    }
}

/// ADR-0174: each time machines' answers to the hub's team statements are owed to the record, they are written
/// (`Hub::write_team_refusals`), off the runtime's threads (it writes the store). Only a serving hub runs this loop; a standby runs none.
pub(super) async fn record_team_refusals(hub: Arc<Hub>) {
    loop {
        hub.team_refusals_owed().await;
        let hub = Arc::clone(&hub);
        let _ = tokio::task::spawn_blocking(move || hub.write_team_refusals(now_ms())).await;
    }
}

/// ADR-0169 Amendment A (t-6269 S3d-2b): every second, the shared projects' enabled flows take their next steps
/// (`Hub::drive_shared_flows`), off the runtime's threads (it writes the store). Only a serving hub runs this loop; a standby runs none.
pub(super) async fn run_shared_flows(hub: Arc<Hub>) {
    // t-6571: the boards of the flows enabled before a restart or a takeover are loaded first, so their runs go on without a call.
    let loading = Arc::clone(&hub);
    let _ = tokio::task::spawn_blocking(move || loading.load_enabled_flow_boards(now_ms())).await;
    let mut tick = tokio::time::interval(crate::hub::FLOW_TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut clock = agora_mesh::flow_stand::Awake::default();
    loop {
        tick.tick().await;
        let driven = Arc::clone(&hub);
        let parted = clock.parted(now_ms(), agora_platform::awake());
        let _ = tokio::task::spawn_blocking(move || {
            if let Some(parted) = parted {
                driven.flows_slept(parted);
            }
            driven.drive_shared_flows(now_ms());
            driven.tick_take_backs(now_ms());
            // ADR-0191 (t-11005): a check no run waits on any more is ended on its machine.
            driven.end_unwaited_checks(now_ms());
        })
        .await;
        // S3d-3b: each give it routed is answered by its machine, or not in time; the run reads the answer under the lock.
        for send in hub.take_flow_sends() {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                let resp = tokio::time::timeout(super::client::COMMAND_DEADLINE, send.reply)
                    .await
                    .ok()
                    .and_then(Result::ok);
                let answer = crate::hub::GiveAnswer::of(resp.as_ref());
                if answer.may_go_later() {
                    use agora_protocol::v1::command_response::Result as R;
                    let why = match resp.as_ref().and_then(|r| r.result.as_ref()) {
                        Some(R::Err(info)) => info.code.as_str(),
                        _ => "no answer",
                    };
                    // Operational log, not UI text. As often as the hub asks again, which grows to a minute.
                    crate::log_line!("flow: {}: the give is put off there ({why})", send.project);
                }
                let _ = tokio::task::spawn_blocking(move || {
                    hub.flow_give_answered(
                        &send.project,
                        &send.reference,
                        &send.before,
                        answer,
                        now_ms(),
                    );
                })
                .await;
            });
        }
        // t-15842: each notice it routed is answered by its machine too: one that machine had no room for is not lost.
        for send in hub.take_notice_sends() {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                let resp = tokio::time::timeout(super::client::COMMAND_DEADLINE, send.reply)
                    .await
                    .ok()
                    .and_then(Result::ok);
                let _ = tokio::task::spawn_blocking(move || {
                    hub.flow_notice_answered(send.owed, resp.as_ref(), now_ms());
                })
                .await;
            });
        }
        // S3d-4b: each check it routed is answered by its machine when the check ends, or counted lost past its time and a margin.
        for send in hub.take_check_sends() {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                let resp = tokio::time::timeout(send.wait, send.reply)
                    .await
                    .ok()
                    .and_then(Result::ok);
                // ADR-0191: answered, so nothing runs there to end; one counted lost is ended there on the next tick.
                if resp.is_some() {
                    hub.check_came_back(&send.run_id);
                }
                let answer = crate::hub::checked_of(resp.as_ref(), &send.run_id);
                // The machine's reason for a refusal, which the run's history line does not carry (t-6991).
                if let Some(why) = crate::hub::refusal_text(resp.as_ref()) {
                    crate::log_line!(
                        "flow: {}: the check was refused there ({why})",
                        send.project
                    );
                }
                let _ = tokio::task::spawn_blocking(move || {
                    hub.flow_check_answered(&send.project, send.run_id, answer, now_ms());
                })
                .await;
            });
        }
    }
}

/// K14: every 5 s, the minutes of terminal input that have closed go into the audit trail, each as one row; a copy taken by another
/// process (`agora hub export`) misses at most the open minute and these 5 s.
/// The rows are written off the runtime's threads (agent-113's review: a busy store must not hold up the connections).
pub(super) async fn flush_audit_rollups(hub: Arc<Hub>) {
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        hub.clipboard.expire(now_ms());
        if hub.spare_memory.due(std::time::Instant::now()) {
            agora_platform::release_idle_memory();
        }
        // K18: decision reports the hub knew nothing about are written after their short wait, on the same tick.
        if hub.audit_rollup_open() == 0 && !hub.holds_decisions() && !hub.counts_refused_sign_ins()
        {
            continue;
        }
        let hub = Arc::clone(&hub);
        let _ = tokio::task::spawn_blocking(move || {
            hub.flush_held_decisions(now_ms(), false);
            hub.flush_refused_sign_ins(std::time::Instant::now(), now_ms(), false);
            hub.flush_audit_rollup(now_ms(), false)
        })
        .await;
    }
}

/// K14: on a stop request, the audit trail's open minutes and the refused sign-ins counted so far are written, waiting at most `within`
/// for the store (a held store must not hold up the stop). `None`: the store did not answer in time, and those are lost as a crash
/// loses them. The rows of ended commands still queued then are counted as lost, in the log.
/// The one row being written at that moment is neither counted nor sure: it is there if the store answers before the process ends.
pub async fn flush_audit_rollups_at_stop(hub: Arc<Hub>, within: Duration) -> Option<usize> {
    let ended = Arc::clone(hub.ended_rows());
    let flushing = tokio::task::spawn_blocking(move || {
        // First: a command's end can release a decision report that waited for it.
        hub.ended_rows().write_queued();
        hub.flush_held_decisions(now_ms(), true);
        hub.flush_refused_sign_ins(std::time::Instant::now(), now_ms(), true);
        hub.flush_audit_rollup(now_ms(), true)
    });
    let flushed = tokio::time::timeout(within, flushing).await;
    if flushed.is_err() {
        ended.give_up();
    }
    flushed.ok()?.ok()
}

pub(super) async fn refresh_review_projects(hub: &Hub) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        if let Err(e) = hub.refresh_task_review_projects(now_ms()) {
            crate::log_line!("task review projects: {e}");
        }
    }
}

pub(super) async fn accept_connections(
    listener: tokio::net::TcpListener,
    state: Arc<ServerState>,
    tls: impl Fn() -> Chosen,
) {
    let mut retry = ACCEPT_RETRY_FIRST;
    let gate = Arc::clone(state.hub.opening_gate());
    // K16: the proxies the owner trusts speak for many visitors and are never counted. The loop reads their rules as last loaded
    // (requests keep them fresh) and never waits on the file; they are loaded once here first.
    let proxies = state.sessions.as_deref().and_then(|s| s.proxy());
    let mut trust = match proxies {
        Some(p) => p.current().await.ok().flatten(),
        None => None,
    };
    loop {
        // Audit F2061: a failed accept is not the listener's end: the process out of file descriptors for a moment (a flood of
        // connections), or a connection that failed before it was taken (accept(2) says to retry those). Ending here dropped the
        // listener and `agora hub` exited 0, which nothing restarts (ADR-0062). The wait keeps a connection that cannot be taken
        // yet from spinning this loop; it doubles while accepts keep failing and starts again after one that works.
        let tcp = match listener.accept().await {
            Ok((tcp, _)) => {
                retry = ACCEPT_RETRY_FIRST;
                tcp
            }
            // One connection that failed before it was taken: the next is taken at once (no wait, so a burst of them holds nobody).
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionAborted
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                continue
            }
            Err(e) => {
                crate::log_line!("hub accept failed: {e}");
                tokio::time::sleep(retry).await;
                retry = (retry * 2).min(ACCEPT_RETRY_MAX);
                continue;
            }
        };
        // K16: an address with too many connections still opening is closed at once, before TLS or a task (the owner's loopback, a
        // trusted proxy and signed-in addresses are never counted). The lock is held for one map lookup, never across an await.
        let peer = tcp.peer_addr().ok().map(|a| a.ip());
        if let Some(now) = proxies.and_then(|p| p.cached()) {
            trust = now;
        }
        let trusted = peer.is_some_and(|ip| trust.as_ref().is_some_and(|t| t.trusts_peer(ip)));
        let slot = match gate.try_open(peer, now_ms(), trusted) {
            Ok(slot) => slot,
            Err(refused) => {
                if let Some(line) = refused.log_line() {
                    crate::log_line!("{line}");
                }
                drop(tcp);
                continue;
            }
        };
        // Small frames (a keystroke, an echo) must leave at once: without this, Nagle's algorithm plus the peer's delayed
        // ACK holds one back for up to 40 ms.
        let _ = tcp.set_nodelay(true);
        let (acceptor, leaf_hash) = match tls() {
            Some((a, h)) => (Some(a), h),
            None => (None, None),
        };
        let state = Arc::clone(&state);
        tokio::spawn(async move {
            let _ = handle(&state, tcp, acceptor, leaf_hash, slot).await;
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod previous_ca_tests {
    use super::admits;
    use crate::hub::Hub;
    use crate::hub_record::PreviousCa;
    use crate::store::SqliteStore;
    use crate::tls::NodeIdentity;

    #[test]
    fn previous_ca_requires_the_enrolled_node_id() {
        let store = SqliteStore::open_in_memory().unwrap();
        let key_hash = [7u8; 32];
        store
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO devices (serial, node_id, enrolled_ms, csr_key_hash)
                 VALUES ('test-serial', 'test-node', 1, ?1)",
                [key_hash.as_slice()],
            )
            .unwrap();
        let hub = Hub::open(store).unwrap();
        let previous = PreviousCa {
            pem: String::new(),
            takeover_at_ms: Some(2),
        };
        let enrolled = NodeIdentity {
            node_id: "test-node".into(),
            serial_hex: "test-serial".into(),
            not_after_secs: 1,
            key_hash,
            from_previous_ca: true,
        };
        assert!(admits(&hub, &enrolled, Some(&previous), 3));
        let inconsistent = NodeIdentity {
            node_id: "another-test-node".into(),
            ..enrolled
        };
        assert!(!admits(&hub, &inconsistent, Some(&previous), 3));
    }
}

#[cfg(test)]
#[path = "opening_cap_tests.rs"]
mod opening_cap_tests;
