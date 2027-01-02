//! The hub's network conversations over real sockets: a node streaming events (acks, gaps, resume), a client with a
//! token (snapshot, live, backlog), enrollment, and the full TLS path where the certificate decides who a peer is.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use agora_hub::ca::{new_device_request, Ca};
use agora_hub::enroll::{Enrollment, Lockout, MAX_FAILURES};
use agora_hub::hub::Hub;
use agora_hub::server::{self, ClientAuth, ServerState};
use agora_hub::store::{EventStore, SqliteStore};
use agora_hub::tls;
use agora_protocol::frame::{kinds, STREAM_COMMANDS, STREAM_CONTROL, STREAM_EVENTS};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, command_ok, command_request, command_response, event::Body};
use agora_protocol::ws::{self, Conn};
use agora_protocol::Frame;
use prost::Message;
use tokio::net::{TcpListener, TcpStream};

struct Tokens;

impl ClientAuth for Tokens {
    fn check(&self, token: &str) -> bool {
        token == "good-token"
    }
}

fn support() -> Support {
    Support {
        generations: vec![1],
        capabilities: vec![],
        required: vec![],
    }
}

fn state(ca: Option<Ca>) -> Arc<ServerState> {
    Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: support(),
        ca,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: None,
        sessions: None,
    })
}

fn f(stream: u32, kind: u8, payload: Vec<u8>) -> Frame {
    Frame {
        stream_id: stream,
        kind,
        seq: None,
        payload,
    }
}

fn event(node: &str, seq: u64, body: Body) -> Vec<u8> {
    v1::Event {
        producer_id: node.into(),
        seq,
        at_ms: seq,
        body: Some(body),
    }
    .encode_to_vec()
}

fn online(node: &str) -> Body {
    Body::NodeOnline(v1::NodeOnline {
        missing_projects: Vec::new(),
        root_step_build: String::new(),
        root_step_command: String::new(),
        agent_namespaces: String::new(),
        agent_namespaces_fix: String::new(),
        release_target: String::new(),
        update_channel: String::new(),
        update_auto: String::new(),
        update_auto_off: String::new(),
        process_run_id: String::new(),
        node_id: node.into(),
        hostname: "h".into(),
        os: "linux".into(),
        build: "b".into(),
        binary: String::new(),
        retained_agent_runs: Vec::new(),
        confinement_sockets: String::new(),
        confinement_offline: String::new(),
    })
}

fn agent(node: &str, id: &str) -> Body {
    Body::AgentStarted(v1::AgentStarted {
        first_run_id: Vec::new(),
        start_grant_id: String::new(),
        parent_run_id: Vec::new(),
        resume_permission_reason: None,
        account_id: String::new(),
        confinement: String::new(),
        confinement_on_restart: String::new(),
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
        kept: 0,
    })
}

/// Subscribes as a window and reads the hub's first frame, which must be the `Welcome` naming the person's role (ADR-0106). [`recv`]
/// refuses any later one.
async fn subscribe<S>(c: &mut Conn<S>, payload: Vec<u8>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    c.send(&f(STREAM_EVENTS, kinds::SUBSCRIBE, payload))
        .await
        .unwrap();
    let first = tokio::time::timeout(Duration::from_secs(10), c.recv())
        .await
        .expect("timeout")
        .unwrap()
        .expect("closed");
    assert!(client_welcome(&first), "the Welcome comes first: {first:?}");
}

/// A `Welcome` that names the person's role: a window's, which comes once and first ([`subscribe`]). A node's names none.
fn client_welcome(f: &Frame) -> bool {
    (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::WELCOME)
        && v1::Welcome::decode(f.payload.as_slice())
            .is_ok_and(|w| w.person_role() != v1::PersonRole::Unspecified)
}

/// The next frame. A window's `Welcome` (ADR-0106) is read once, first, by [`subscribe`]; another one here is a bug.
async fn recv(c: &mut Conn<TcpStream>) -> Frame {
    let f = tokio::time::timeout(Duration::from_secs(10), c.recv())
        .await
        .expect("timeout")
        .unwrap()
        .expect("closed");
    assert!(!client_welcome(&f), "a second Welcome: {f:?}");
    f
}

/// A hub on a loopback port without TLS (the token and enrollment paths).
async fn start(state: Arc<ServerState>) -> std::net::SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(server::run(l, state, None));
    addr
}

async fn dial(addr: std::net::SocketAddr, token: Option<&str>) -> Conn<TcpStream> {
    let s = TcpStream::connect(addr).await.unwrap();
    let url = format!("ws://{addr}/");
    match token {
        Some(t) => ws::connect_with_token(s, &url, t).await.unwrap(),
        None => ws::connect(s, &url).await.unwrap(),
    }
}

/// Drives `serve_node` for `node` over a socket pair, as the TLS layer would after reading the certificate.
async fn node_conn(
    state: &Arc<ServerState>,
    node: &'static str,
) -> (Conn<TcpStream>, tokio::task::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let st = Arc::clone(state);
    let task = tokio::spawn(async move {
        let (s, _) = l.accept().await.unwrap();
        let (conn, _) = ws::accept_with_token(s).await.unwrap();
        let _ = server::serve_node(conn, node, &st.hub, &st.support).await;
    });
    (dial(addr, None).await, task)
}

async fn handshake(c: &mut Conn<TcpStream>) -> v1::ResumeOk {
    let hello = v1::Hello {
        known_hub_epoch: 0,
        hub_record: None,
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: vec![],
        build: "t".into(),
        locale: None,
    };
    c.send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    let w = recv(c).await;
    assert_eq!((w.stream_id, w.kind), (STREAM_CONTROL, kinds::WELCOME));
    c.send(&f(
        STREAM_CONTROL,
        kinds::RESUME,
        v1::Resume::default().encode_to_vec(),
    ))
    .await
    .unwrap();
    let r = recv(c).await;
    assert_eq!((r.stream_id, r.kind), (STREAM_CONTROL, kinds::RESUME_OK));
    v1::ResumeOk::decode(r.payload.as_slice()).unwrap()
}

async fn next_ack(c: &mut Conn<TcpStream>) -> u64 {
    loop {
        let fr = recv(c).await;
        if (fr.stream_id, fr.kind) == (STREAM_EVENTS, kinds::EVENT_ACK) {
            return v1::EventAck::decode(fr.payload.as_slice())
                .unwrap()
                .up_to_seq;
        }
    }
}

async fn closed(c: &mut Conn<TcpStream>) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_secs(5), c.recv()).await,
        Ok(Ok(None) | Err(_))
    )
}

/// t-19067: a link with nothing to acknowledge sleeps until the machine's silence. One event on a quiet link, with nothing after it, is
/// acknowledged at once all the same.
#[tokio::test]
async fn one_event_on_a_sleeping_link_is_acknowledged_at_once() {
    let st = state(None);
    let (mut c, _task) = node_conn(&st, "n").await;
    handshake(&mut c).await;
    for seq in 1..=2 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        c.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("n", seq, online("n")),
        ))
        .await
        .unwrap();
        let acked = tokio::time::timeout(Duration::from_secs(3), next_ack(&mut c)).await;
        assert_eq!(acked.expect("the link slept on"), seq);
    }
}

#[tokio::test]
async fn a_node_streams_events_gets_acks_and_goes_offline_when_it_leaves() {
    let st = state(None);
    let (mut c, task) = node_conn(&st, "laptop").await;
    assert_eq!(handshake(&mut c).await.from_seq, 1);
    for (i, b) in [online("laptop"), agent("laptop", "agent-1")]
        .into_iter()
        .enumerate()
    {
        c.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("laptop", i as u64 + 1, b),
        ))
        .await
        .unwrap();
    }
    assert_eq!(next_ack(&mut c).await, 2);
    let (view, pos) = st.hub.view();
    assert_eq!(
        pos, 4,
        "the hub's NodeLink and published capabilities (ADR-0132), and the node's two events"
    );
    assert!(view.nodes["laptop"].online);
    assert!(view.agents.contains_key("laptop/agent-1"));
    c.close().await;
    task.await.unwrap();
    assert!(!st.hub.view().0.nodes["laptop"].online);
    // ADR-0070: the hub's own presence facts, from this connection: open, then closed.
    assert_eq!(
        links(&st, "laptop"),
        vec![
            (true, v1::NodeLinkReason::Opened, 1),
            (false, v1::NodeLinkReason::Closed, 1)
        ]
    );
}

/// The `NodeLink` facts the hub recorded for `node`, in log order: `(up, reason, generation)`.
fn links(st: &Arc<ServerState>, node: &str) -> Vec<(bool, v1::NodeLinkReason, u64)> {
    let sub = st.hub.subscribe(Some(0)).unwrap();
    sub.backlog
        .all()
        .unwrap()
        .iter()
        .filter_map(|d| match &d.event.body {
            Some(Body::NodeLink(l)) if l.node_id == node => {
                assert_eq!(d.event.producer_id, "hub", "only the hub writes presence");
                Some((
                    l.up,
                    v1::NodeLinkReason::try_from(l.reason).unwrap(),
                    l.generation,
                ))
            }
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_replaced_connection_ending_late_does_not_record_the_node_offline() {
    let st = state(None);
    let (mut old, old_task) = node_conn(&st, "laptop").await;
    let from = handshake(&mut old).await.from_seq;
    old.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("laptop", from, online("laptop")),
    ))
    .await
    .unwrap();
    assert_eq!(next_ack(&mut old).await, from);
    // The machine restarted and is back while the hub still holds its old connection (half-open after a reboot).
    let (mut new, new_task) = node_conn(&st, "laptop").await;
    let from = handshake(&mut new).await.from_seq;
    new.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("laptop", from, online("laptop")),
    ))
    .await
    .unwrap();
    assert_eq!(next_ack(&mut new).await, from);
    old.close().await;
    old_task.await.unwrap();
    assert!(st.hub.router().is_connected("laptop"));
    assert!(
        st.hub.view().0.nodes["laptop"].online,
        "the live connection keeps it online"
    );
    // The old connection's late end is recorded as `replaced` and changes nothing; the newer connection's `up` stands.
    assert_eq!(
        links(&st, "laptop"),
        vec![
            (true, v1::NodeLinkReason::Opened, 1),
            (true, v1::NodeLinkReason::Opened, 2),
            (false, v1::NodeLinkReason::Replaced, 1),
        ]
    );
    // A window that rebuilds its view from the log agrees.
    let rebuilt = agora_hub::projection::View::rebuild(st.hub.store())
        .unwrap()
        .0;
    assert!(rebuilt.nodes["laptop"].online);
    new.close().await;
    new_task.await.unwrap();
    assert!(!st.hub.view().0.nodes["laptop"].online);
}

/// A connection a newer one replaced is ended by the hub. Kept open, a node still talking on it streamed events (its last-seen stayed
/// fresh) while, once the newer connection ended, the router had no link: the machine showed offline and no command or mesh message
/// reached it until the node restarted (gmktec-ubuntu, 2026-12-05). Ended, the node reads the end and dials again.
#[tokio::test]
async fn a_replaced_connection_is_ended_so_the_node_dials_again() {
    let st = state(None);
    let (mut old, old_task) = node_conn(&st, "laptop").await;
    let from = handshake(&mut old).await.from_seq;
    old.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("laptop", from, online("laptop")),
    ))
    .await
    .unwrap();
    assert_eq!(next_ack(&mut old).await, from);
    let (mut new, new_task) = node_conn(&st, "laptop").await;
    handshake(&mut new).await;
    // The old connection reads its end (whatever it was sent before it), within the bound.
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match old.recv().await {
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => return,
            }
        }
    })
    .await;
    assert!(ended.is_ok(), "the hub ends the replaced connection");
    old_task.await.unwrap();
    assert!(st.hub.router().is_connected("laptop"));
    assert!(st.hub.view().0.nodes["laptop"].online);
    assert_eq!(
        links(&st, "laptop"),
        vec![
            (true, v1::NodeLinkReason::Opened, 1),
            (true, v1::NodeLinkReason::Opened, 2),
            (false, v1::NodeLinkReason::Replaced, 1),
        ]
    );
    new.close().await;
    new_task.await.unwrap();
    assert!(!st.hub.view().0.nodes["laptop"].online);
}

/// ADR-0070: a node whose connection ended and that dials again is online again by itself, with no reset of what it runs (a link
/// that goes down and up is not a process start, so no `NodeOnline` is needed or sent).
#[tokio::test]
async fn a_node_that_dials_again_is_online_again_by_itself_and_its_agents_are_untouched() {
    let st = state(None);
    let (mut old, old_task) = node_conn(&st, "laptop").await;
    let from = handshake(&mut old).await.from_seq;
    for (i, b) in [online("laptop"), agent("laptop", "agent-1")]
        .into_iter()
        .enumerate()
    {
        old.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("laptop", from + i as u64, b),
        ))
        .await
        .unwrap();
    }
    assert_eq!(next_ack(&mut old).await, from + 1);
    old.close().await;
    old_task.await.unwrap();
    let view = st.hub.view().0;
    assert!(!view.nodes["laptop"].online);
    assert!(
        view.agents["laptop/agent-1"].running,
        "offline is not finished"
    );
    let (mut new, new_task) = node_conn(&st, "laptop").await;
    assert_eq!(handshake(&mut new).await.from_seq, from + 2);
    let view = st.hub.view().0;
    assert!(
        view.nodes["laptop"].online,
        "online again on the new connection"
    );
    assert!(view.agents["laptop/agent-1"].running, "nothing was reset");
    assert_eq!(view.nodes["laptop"].link_generation, 2);
    new.close().await;
    new_task.await.unwrap();
}

#[tokio::test]
async fn a_gap_is_answered_with_where_to_resume_and_a_reconnect_starts_after_what_is_stored() {
    let st = state(None);
    let (mut c, task) = node_conn(&st, "n").await;
    handshake(&mut c).await;
    c.send(&f(STREAM_EVENTS, kinds::EVENT, event("n", 1, online("n"))))
        .await
        .unwrap();
    c.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n", 3, agent("n", "a")),
    ))
    .await
    .unwrap(); // 2 is missing
    let mut from = None;
    while from.is_none() {
        let fr = recv(&mut c).await;
        if (fr.stream_id, fr.kind) == (STREAM_CONTROL, kinds::RESUME_OK) {
            from = Some(
                v1::ResumeOk::decode(fr.payload.as_slice())
                    .unwrap()
                    .from_seq,
            );
        }
    }
    assert_eq!(from, Some(2));
    c.close().await;
    task.await.unwrap();
    let (mut c2, _t) = node_conn(&st, "n").await;
    assert_eq!(handshake(&mut c2).await.from_seq, 2);
}

#[tokio::test]
async fn a_node_cannot_use_another_nodes_producer_id() {
    let st = state(None);
    let (mut c, task) = node_conn(&st, "honest").await;
    handshake(&mut c).await;
    c.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("victim", 1, online("victim")),
    ))
    .await
    .unwrap();
    // The session refuses and the connection ends; nothing was stored for the victim.
    task.await.unwrap();
    assert_eq!(st.hub.store().acked("victim").unwrap(), 0);
    assert!(!st.hub.view().0.nodes.contains_key("victim"));
}

#[tokio::test]
async fn a_client_needs_a_token_then_gets_a_snapshot_and_live_events_and_can_resume() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 1, online("n1")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;

    for tok in [None, Some("wrong")] {
        let mut c = dial(addr, tok).await;
        // Refused before any Welcome: no subscription is answered.
        let _ = c
            .send(&f(
                STREAM_EVENTS,
                kinds::SUBSCRIBE,
                v1::Subscribe::default().encode_to_vec(),
            ))
            .await;
        assert!(closed(&mut c).await, "{tok:?}");
    }

    let mut c = dial(addr, Some("good-token")).await;
    subscribe(&mut c, v1::Subscribe::default().encode_to_vec()).await;
    let snap = recv(&mut c).await;
    assert_eq!(
        (snap.stream_id, snap.kind),
        (STREAM_EVENTS, kinds::SNAPSHOT)
    );
    let snap = v1::Snapshot::decode(snap.payload.as_slice()).unwrap();
    // The hub's `NodeLink { up }` (ADR-0070) is position 1, its published capabilities (ADR-0132) 2, the node's `NodeOnline` 3.
    assert_eq!((snap.pos, snap.nodes.len()), (3, 1));
    assert_eq!(snap.nodes[0].node_id, "n1");

    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 2, agent("n1", "agent-1")),
    ))
    .await
    .unwrap();
    let live = recv(&mut c).await;
    assert_eq!(live.kind, kinds::POSITIONED_EVENT);
    assert_eq!(
        v1::PositionedEvent::decode(live.payload.as_slice())
            .unwrap()
            .pos,
        4
    );

    let mut c2 = dial(addr, Some("good-token")).await;
    subscribe(
        &mut c2,
        v1::Subscribe {
            after_pos: Some(3),
            ..Default::default()
        }
        .encode_to_vec(),
    )
    .await;
    let fr = recv(&mut c2).await;
    assert_eq!(fr.kind, kinds::POSITIONED_EVENT);
    assert_eq!(
        v1::PositionedEvent::decode(fr.payload.as_slice())
            .unwrap()
            .pos,
        4
    );
}

fn enroll_request(code: &str, node: &str, csr: &str) -> Frame {
    let req = v1::CommandRequest {
        request_id: "r1".into(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::Enroll(v1::EnrollRequest {
            code: code.into(),
            node_id: node.into(),
            csr_pem: csr.into(),
        })),
    };
    f(STREAM_COMMANDS, 0, req.encode_to_vec())
}

async fn enroll(
    addr: std::net::SocketAddr,
    code: &str,
    node: &str,
    csr: &str,
) -> v1::CommandResponse {
    let mut c = dial(addr, None).await;
    c.send(&enroll_request(code, node, csr)).await.unwrap();
    let fr = recv(&mut c).await;
    assert_eq!((fr.stream_id, fr.kind), (STREAM_COMMANDS, 1));
    v1::CommandResponse::decode(fr.payload.as_slice()).unwrap()
}

fn err_code(r: &v1::CommandResponse) -> &str {
    match &r.result {
        Some(command_response::Result::Err(e)) => &e.code,
        _ => "",
    }
}

#[tokio::test]
async fn enrollment_issues_a_certificate_once_and_locks_out_guessing() {
    let ca = Ca::generate("hub ca").unwrap();
    let ca_pem = ca.cert_pem().to_string();
    let st = state(Some(ca));
    let code = Enrollment::new(st.hub.store())
        .create_code(server::now_ms())
        .unwrap();
    let addr = start(Arc::clone(&st)).await;
    let (_, csr) = new_device_request().unwrap();

    assert_eq!(
        err_code(&enroll(addr, "AAAA-AAAA", "laptop", &csr).await),
        "auth.unauthenticated"
    );
    let r = enroll(addr, &code, "laptop", &csr).await;
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::Enroll(e)),
    })) = r.result
    else {
        panic!("{r:?}")
    };
    assert_eq!(e.ca_pem, ca_pem);
    assert!(e.cert_pem.contains("BEGIN CERTIFICATE"));
    assert_eq!(
        err_code(&enroll(addr, &code, "laptop2", &csr).await),
        "auth.unauthenticated",
        "spent"
    );

    let fresh = Enrollment::new(st.hub.store())
        .create_code(server::now_ms())
        .unwrap();
    for _ in 0..MAX_FAILURES {
        enroll(addr, "BBBB-BBBB", "x", &csr).await;
    }
    assert_eq!(
        err_code(&enroll(addr, &fresh, "x", &csr).await),
        "auth.forbidden"
    );
}

#[tokio::test]
async fn an_unauthenticated_peer_can_do_nothing_but_enroll() {
    let st = state(Some(Ca::generate("ca").unwrap()));
    let addr = start(Arc::clone(&st)).await;
    let mut c = dial(addr, None).await;
    let req = v1::CommandRequest {
        request_id: "r".into(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::ProjectList(v1::ProjectList {})),
    };
    c.send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
        .await
        .unwrap();
    let fr = recv(&mut c).await;
    assert_eq!(
        err_code(&v1::CommandResponse::decode(fr.payload.as_slice()).unwrap()),
        "auth.unauthenticated"
    );
    let mut c = dial(addr, None).await;
    c.send(&f(STREAM_EVENTS, kinds::EVENT, event("n", 1, online("n"))))
        .await
        .unwrap();
    assert!(closed(&mut c).await);
    assert!(st.hub.view().0.nodes.is_empty());
}

// ---- the full TLS path ----

type TlsConn = Conn<tokio_rustls::client::TlsStream<TcpStream>>;

fn client_tls(trust: &Ca, cert_key: Option<(String, String)>) -> tokio_rustls::TlsConnector {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    for c in CertificateDer::pem_slice_iter(trust.cert_pem().as_bytes()) {
        roots.add(c.unwrap()).unwrap();
    }
    let b = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots);
    let cfg = match cert_key {
        None => b.with_no_client_auth(),
        Some((cert, key)) => {
            let chain = CertificateDer::pem_slice_iter(cert.as_bytes())
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            b.with_client_auth_cert(
                chain,
                PrivateKeyDer::from_pem_slice(key.as_bytes()).unwrap(),
            )
            .unwrap()
        }
    };
    tokio_rustls::TlsConnector::from(Arc::new(cfg))
}

async fn dial_tls(addr: std::net::SocketAddr, connector: tokio_rustls::TlsConnector) -> TlsConn {
    let tcp = TcpStream::connect(addr).await.unwrap();
    let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
    let tls = connector.connect(name, tcp).await.unwrap();
    ws::connect(tls, &format!("wss://localhost:{}/", addr.port()))
        .await
        .unwrap()
}

/// The next frame. A window's `Welcome` (ADR-0106) is read once, first, by [`subscribe`]; another one here is a bug.
async fn recv_tls(c: &mut TlsConn) -> Frame {
    let f = tokio::time::timeout(Duration::from_secs(10), c.recv())
        .await
        .expect("timeout")
        .unwrap()
        .expect("closed");
    assert!(!client_welcome(&f), "a second Welcome: {f:?}");
    f
}

#[tokio::test]
async fn over_tls_the_certificate_decides_who_a_peer_is_and_revocation_is_immediate() {
    let ca = Ca::generate("hub ca").unwrap();
    let (server_cert, server_key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = tls::acceptor_with(&server_cert, &server_key, ca.cert_pem(), true).unwrap();
    let trust = Ca::from_pem(ca.cert_pem(), &ca.key_pem()).unwrap();
    let st = state(Some(ca));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(server::run(l, Arc::clone(&st), Some(acceptor)));

    // 1. Enroll over TLS with no client certificate.
    let code = Enrollment::new(st.hub.store())
        .create_code(server::now_ms())
        .unwrap();
    let (key_pem, csr) = new_device_request().unwrap();
    let mut c = dial_tls(addr, client_tls(&trust, None)).await;
    c.send(&enroll_request(&code, "tls-node", &csr))
        .await
        .unwrap();
    let r = v1::CommandResponse::decode(recv_tls(&mut c).await.payload.as_slice()).unwrap();
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::Enroll(e)),
    })) = r.result
    else {
        panic!("{r:?}")
    };

    // 2. Reconnect with the certificate: now it is a node, named by the certificate.
    let mut node = dial_tls(
        addr,
        client_tls(&trust, Some((e.cert_pem.clone(), key_pem.clone()))),
    )
    .await;
    let hello = v1::Hello {
        known_hub_epoch: 0,
        hub_record: None,
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: vec![],
        build: "t".into(),
        locale: None,
    };
    node.send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    let w = recv_tls(&mut node).await;
    assert_eq!(
        v1::Welcome::decode(w.payload.as_slice()).unwrap().peer_id,
        "tls-node"
    );
    node.send(&f(
        STREAM_CONTROL,
        kinds::RESUME,
        v1::Resume::default().encode_to_vec(),
    ))
    .await
    .unwrap();
    recv_tls(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("tls-node", 1, online("tls-node")),
    ))
    .await
    .unwrap();
    assert_eq!(recv_tls(&mut node).await.kind, kinds::EVENT_ACK);
    assert!(st.hub.view().0.nodes["tls-node"].online);
    drop(node);

    // 3. Revoke: the very next connection with that certificate is refused.
    Enrollment::new(st.hub.store())
        .revoke("tls-node", server::now_ms())
        .unwrap();
    let mut again = dial_tls(addr, client_tls(&trust, Some((e.cert_pem, key_pem)))).await;
    again
        .send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(5), again.recv()).await,
        Ok(Ok(None) | Err(_))
    ));
}

#[tokio::test]
async fn the_same_port_serves_the_web_app_and_takes_a_browser_style_subscription() {
    use agora_hub::web::{Asset, Assets};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    struct App;
    impl Assets for App {
        fn get(&self, p: &str) -> Option<Asset> {
            (p == "/").then(|| Asset {
                content_type: "text/html; charset=utf-8",
                body: b"<html>app</html>".to_vec(),
            })
        }
    }
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: Some(Arc::new(App)),
        sessions: None,
    });
    let addr = start(st).await;

    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    assert!(out.starts_with("HTTP/1.1 200"), "{out}");
    assert!(out.ends_with("<html>app</html>"));

    // A browser cannot set headers: the token rides in the subprotocol list.
    let tcp = TcpStream::connect(addr).await.unwrap();
    let mut c = ws::connect_with_subprotocol_token(tcp, &format!("ws://{addr}/"), "good-token")
        .await
        .unwrap();
    subscribe(&mut c, v1::Subscribe::default().encode_to_vec()).await;
    let first = recv(&mut c).await;
    assert_eq!(first.kind, kinds::SNAPSHOT);

    let tcp = TcpStream::connect(addr).await.unwrap();
    let mut bad = ws::connect_with_subprotocol_token(tcp, &format!("ws://{addr}/"), "nope")
        .await
        .unwrap();
    // Refused before any Welcome: no subscription is answered.
    let _ = bad
        .send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        ))
        .await;
    assert!(closed(&mut bad).await);
}

fn routed(id: &str, target: &str) -> Frame {
    let req = v1::CommandRequest {
        request_id: id.into(),
        idempotency_key: String::new(),
        target_node: target.into(),
        command: Some(command_request::Command::AgentList(v1::AgentList::default())),
    };
    f(STREAM_COMMANDS, 0, req.encode_to_vec())
}

async fn response(c: &mut Conn<TcpStream>) -> v1::CommandResponse {
    let fr = recv(c).await;
    assert_eq!((fr.stream_id, fr.kind), (STREAM_COMMANDS, 1));
    v1::CommandResponse::decode(fr.payload.as_slice()).unwrap()
}

#[tokio::test]
async fn a_clients_command_is_routed_to_its_node_and_the_answer_comes_back() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 1, online("n1")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;

    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);

    // Unknown node, no target, and enrollment are refused by the hub itself.
    for (id, target, code) in [("a", "nope", "node.unknown"), ("b", "", "node.unknown")] {
        client.send(&routed(id, target)).await.unwrap();
        let r = response(&mut client).await;
        assert_eq!(r.request_id, id);
        assert_eq!(err_code(&r), code);
    }

    client.send(&routed("mine", "n1")).await.unwrap();
    let got = recv(&mut node).await;
    assert_eq!((got.stream_id, got.kind), (STREAM_COMMANDS, 0));
    // `GET /api/metrics` (R8): written to the node and not answered yet.
    assert_eq!(st.hub.router().node_load(), (0, 1));
    let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
    assert_ne!(forwarded.request_id, "mine", "the hub picks the id");
    assert!(matches!(
        forwarded.command,
        Some(command_request::Command::AgentList(_))
    ));
    let answer = v1::CommandResponse {
        request_id: forwarded.request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::AgentList(v1::AgentListResult::default())),
        })),
    };
    node.send(&f(STREAM_COMMANDS, 1, answer.encode_to_vec()))
        .await
        .unwrap();
    let r = response(&mut client).await;
    assert_eq!(r.request_id, "mine", "mapped back to the client's id");
    assert!(matches!(r.result, Some(command_response::Result::Ok(_))));
    // Answered: nothing is waiting any more (the count follows the answer on the node's own loop).
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while st.hub.router().node_load() != (0, 0) {
        assert!(
            std::time::Instant::now() < end,
            "{:?}",
            st.hub.router().node_load()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn a_node_that_leaves_mid_command_gives_the_client_node_offline() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, task) = node_conn(&st, "n2").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n2", 1, online("n2")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    client.send(&routed("x", "n2")).await.unwrap();
    let _ = recv(&mut node).await; // the node got it and never answers
    drop(node);
    let _ = task.await;
    loop {
        let fr = recv(&mut client).await;
        if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
            let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
            assert_eq!(r.request_id, "x");
            assert_eq!(err_code(&r), "node.offline");
            assert_eq!(
                relayed(&r).as_deref(),
                Some("true"),
                "the node had it: it may be done"
            );
            break;
        }
    }
    // And with the node gone, a new command is refused at once.
    client.send(&routed("y", "n2")).await.unwrap();
    loop {
        let fr = recv(&mut client).await;
        if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
            let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
            assert_eq!(err_code(&r), "node.offline");
            assert_eq!(
                relayed(&r).as_deref(),
                Some("false"),
                "it never left the hub"
            );
            break;
        }
    }
}

/// `node.offline`'s `relayed` parameter (t-14077): the command had been handed to the node's connection.
fn relayed(r: &v1::CommandResponse) -> Option<String> {
    let Some(v1::command_response::Result::Err(e)) = &r.result else {
        return None;
    };
    match e.params.get("relayed")?.value.as_ref()? {
        v1::param_value::Value::Str(s) => Some(s.clone()),
        v1::param_value::Value::Int(i) => Some(i.to_string()),
    }
}

async fn post_session(addr: std::net::SocketAddr, code: &str) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let body = format!("{{\"code\":\"{code}\"}}");
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(
        format!(
            "POST /api/session HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let status = out[9..12].parse().unwrap();
    let body = out.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (status, body)
}

#[tokio::test]
async fn signing_in_with_a_code_gives_a_session_token_the_hub_accepts() {
    use agora_hub::signin::{HubSessions, SignIn};
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let sessions = Arc::new(HubSessions::new(Arc::clone(&hub)));
    let st = Arc::new(ServerState {
        hub: Arc::clone(&hub),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(HubSessionsAuth(Arc::clone(&sessions))),
        assets: None,
        sessions: Some(sessions),
    });
    let addr = start(st).await;
    let code = SignIn::new(hub.store(), Arc::new(Lockout::new()))
        .create_code(server::now_ms())
        .unwrap();

    let (status, body) = post_session(addr, &code).await;
    assert_eq!(status, 200, "{body}");
    let token = body
        .split("\"token\":\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string();
    // The code is spent.
    assert_eq!(post_session(addr, &code).await.0, 401);

    // The token opens a client connection; a made-up one does not.
    let tcp = TcpStream::connect(addr).await.unwrap();
    let mut c = ws::connect_with_subprotocol_token(tcp, &format!("ws://{addr}/"), &token)
        .await
        .unwrap();
    subscribe(&mut c, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut c).await.kind, kinds::SNAPSHOT);
    let mut bad = dial(addr, Some("0123456789abcdef0123456789abcdef")).await;
    // Refused before any Welcome: no subscription is answered.
    let _ = bad
        .send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        ))
        .await;
    assert!(closed(&mut bad).await);

    // Guessing is rate limited.
    for _ in 0..6 {
        let _ = post_session(addr, "AAAA-AAAA").await;
    }
    assert_eq!(post_session(addr, "AAAA-AAAA").await.0, 429);
}

struct HubSessionsAuth(Arc<agora_hub::signin::HubSessions>);

impl ClientAuth for HubSessionsAuth {
    fn check(&self, token: &str) -> bool {
        self.0.check(token)
    }
}

async fn post_json(
    addr: std::net::SocketAddr,
    path: &str,
    bearer: Option<&str>,
    body: &serde_json::Value,
) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let body = body.to_string();
    let auth = bearer.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(
        format!(
            "POST {path} HTTP/1.1\r\nHost: hub.test:7443\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let status = out[9..12].parse().unwrap();
    let json = serde_json::from_str(out.split("\r\n\r\n").nth(1).unwrap_or("")).unwrap_or_default();
    (status, json)
}

#[tokio::test]
async fn a_passkey_added_by_a_signed_in_owner_signs_in_later_without_a_code() {
    use agora_hub::passkey::{b64url_encode as b64, SPKI_P256_PREFIX};
    use agora_hub::signin::{HubSessions, SignIn};
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
    use sha2::{Digest, Sha256};
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let sessions = Arc::new(HubSessions::new(Arc::clone(&hub)));
    let st = Arc::new(ServerState {
        hub: Arc::clone(&hub),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(HubSessionsAuth(Arc::clone(&sessions))),
        assets: None,
        sessions: Some(sessions.clone()),
    });
    let addr = start(st).await;
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
    let pair =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap();
    let origin = "https://hub.test:7443";

    // Adding a passkey needs a session.
    let none = serde_json::json!({});
    assert_eq!(
        post_json(addr, "/api/passkey/register-begin", None, &none)
            .await
            .0,
        401
    );
    let code = SignIn::new(hub.store(), Arc::new(Lockout::new()))
        .create_code(server::now_ms())
        .unwrap();
    let (_, body) = post_json(
        addr,
        "/api/session",
        None,
        &serde_json::json!({ "code": code }),
    )
    .await;
    let session = body["token"].as_str().unwrap().to_string();

    let (status, begin) =
        post_json(addr, "/api/passkey/register-begin", Some(&session), &none).await;
    assert_eq!(status, 200);
    assert_eq!(begin["rpId"], "hub.test");
    let cd = serde_json::json!({"type": "webauthn.create", "challenge": begin["challenge"], "origin": origin}).to_string();
    let mut spki = SPKI_P256_PREFIX.to_vec();
    spki.extend_from_slice(pair.public_key().as_ref());
    let reg = serde_json::json!({"id": "cred_1", "publicKey": b64(&spki), "clientDataJSON": b64(cd.as_bytes())});
    assert_eq!(
        post_json(addr, "/api/passkey/register-finish", Some(&session), &reg)
            .await
            .0,
        200
    );

    // Sign in with the passkey alone.
    let (status, begin) = post_json(addr, "/api/passkey/login-begin", None, &none).await;
    assert_eq!(status, 200);
    assert_eq!(begin["ids"], serde_json::json!(["cred_1"]));
    let cd = serde_json::json!({"type": "webauthn.get", "challenge": begin["challenge"], "origin": origin}).to_string();
    let mut auth = Sha256::digest(b"hub.test").to_vec();
    auth.extend_from_slice(&[0x05, 0, 0, 0, 1]);
    let mut signed = auth.clone();
    signed.extend_from_slice(&Sha256::digest(cd.as_bytes()));
    let sig = pair.sign(&rng, &signed).unwrap();
    let assertion = serde_json::json!({"id": "cred_1", "authenticatorData": b64(&auth),
        "clientDataJSON": b64(cd.as_bytes()), "signature": b64(sig.as_ref())});
    let (status, body) = post_json(addr, "/api/passkey/login-finish", None, &assertion).await;
    assert_eq!(status, 200, "{body}");
    let token = body["token"].as_str().unwrap();
    assert!(sessions.check(token));

    // The same assertion cannot be replayed: its challenge is spent.
    assert_eq!(
        post_json(addr, "/api/passkey/login-finish", None, &assertion)
            .await
            .0,
        401
    );
}

#[tokio::test]
async fn a_client_asks_the_hub_for_usage_and_gets_tokens_with_a_price_only_where_one_is_known() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    let usage = |agent: &str, model: &str| {
        Body::AgentUsageReported(v1::AgentUsageReported {
            agent_id: agent.into(),
            model: model.into(),
            input_tokens: 1_000_000,
            output_tokens: 1_000_000,
            ..Default::default()
        })
    };
    let bodies = vec![
        online("n1"),
        agent("n1", "a1"),
        agent("n1", "a2"),
        usage("a1", "anthropic/claude-haiku-4-5"),
        usage("a2", "no-such-model"),
    ];
    for (i, b) in bodies.into_iter().enumerate() {
        let seq = i as u64 + 1;
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, b)))
            .await
            .unwrap();
        next_ack(&mut node).await;
    }
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);

    let ask = |target: &str| {
        let req = v1::CommandRequest {
            request_id: "u".into(),
            idempotency_key: String::new(),
            target_node: target.into(),
            command: Some(command_request::Command::UsageReport(v1::UsageReport {})),
        };
        f(STREAM_COMMANDS, 0, req.encode_to_vec())
    };
    client.send(&ask("")).await.unwrap();
    let r = response(&mut client).await;
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::UsageReport(report)),
    })) = r.result
    else {
        panic!("not a usage report: {r:?}");
    };
    assert_eq!(report.agents.len(), 2);
    let priced = report
        .agents
        .iter()
        .find(|a| a.agent_id == "n1/a1")
        .unwrap();
    let unpriced = report
        .agents
        .iter()
        .find(|a| a.agent_id == "n1/a2")
        .unwrap();
    assert!(priced.micro_usd.is_some_and(|c| c > 0), "{priced:?}");
    assert_eq!(unpriced.micro_usd, None, "no price, no guess");
    assert_eq!(report.total_micro_usd, priced.micro_usd.unwrap());

    // A usage report that names a node is not a routed command.
    client.send(&ask("n1")).await.unwrap();
    assert_eq!(
        err_code(&response(&mut client).await),
        "protocol.invalid_message"
    );
}

fn mesh_post(id: &str, to: &str, origin: &str) -> Frame {
    mesh_post_answering(id, to, origin, "m-1")
}

/// ADR-0074: a post that names its own id (`m-3`) and the message it answers (`reply_to` on `n2`).
fn mesh_post_answering(id: &str, to: &str, origin: &str, reply_to: &str) -> Frame {
    let req = v1::CommandRequest {
        request_id: id.into(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::MeshPost(v1::MeshPost {
            to: to.into(),
            body: "hi".into(),
            origin: origin.into(),
            from_agent: "a1".into(),
            refs: vec!["src/lib.rs".into(), "commit:abc".into()],
            message_id: "m-3".into(),
            reply_to: reply_to.into(),
            reply_to_node: "n2".into(),
            // t-3741: a node that writes a person as its sender; the hub never passes it on.
            from_person: "person:owner".into(),
            from_person_name: "Owner".into(),
            // ADR-0147 Amendment B: a node that writes a channel post's id; only the hub's own fan-out sets one.
            post_id: "5f0c2a9e7d3b41c8a6e1f4b2d9c07a13".into(),
            // ADR-0175 decision 6 (t-6332 B3): an ordinary post carries no node notice (one is checked on its own, below).
            node_notice: String::new(),
            // ADR-0192: a node that marks its post as the owner's message to every agent; only the hub's own copies carry a mark.
            broadcast: Some(v1::BroadcastMark {
                broadcast_id: "0f1e2d3c4b5a69788796a5b4c3d2e1f0".into(),
                wake: true,
            }),
        })),
    };
    f(STREAM_COMMANDS, 0, req.encode_to_vec())
}

/// ADR-0175 decision 6 (t-6332 B3): a node's notice about its agent `w1` for `to`, in `body`'s words.
fn node_notice_post(word: &str, id: &str, to: &str, body: &str) -> Frame {
    let req = v1::CommandRequest {
        request_id: id.into(),
        command: Some(command_request::Command::MeshPost(v1::MeshPost {
            to: to.into(),
            body: body.into(),
            // The hub writes the origin itself, whatever a node says.
            origin: "n9".into(),
            from_agent: "w1".into(),
            reply_to: "m-5".into(),
            reply_to_node: "n2".into(),
            node_notice: word.into(),
            ..Default::default()
        })),
        ..Default::default()
    };
    f(STREAM_COMMANDS, 0, req.encode_to_vec())
}

/// ADR-0175 decision 6 (t-6332 B3): a node's notice goes on only between two nodes that agreed on `mesh.notice.v1`, in a notice's
/// exact words; otherwise it is refused, never passed on as an ordinary message, and a target not connected is `node.offline`.
#[tokio::test]
async fn a_nodes_notice_goes_on_only_between_two_nodes_that_agreed() {
    check_node_notice(
        agora_protocol::handshake::MESH_NOTICE_V1,
        "unread",
        "count=2 route=typed reason=busy",
    )
    .await;
    check_node_notice(
        agora_protocol::handshake::MESH_WAKE_NOTICE_V1,
        "outcome",
        "notice=accepted_waiting count=2 route=host reason=busy",
    )
    .await;
}

/// ADR-0190 Amendment E: the outcome of a typed or prompted notice (no host answered it, the run said so) goes on only between two nodes
/// that also agreed on `mesh.wake_turn.v1`; one that did not gets a host's outcome still, and never this one.
#[tokio::test]
async fn a_begun_turn_is_told_only_between_two_nodes_that_agreed_on_its_word() {
    use agora_protocol::handshake::{MESH_WAKE_NOTICE_V1, MESH_WAKE_TURN_V1};
    let both = [MESH_WAKE_NOTICE_V1, MESH_WAKE_TURN_V1];
    let st = Arc::new(ServerState {
        support: Support {
            generations: vec![1],
            capabilities: both.map(String::from).to_vec(),
            required: vec![],
        },
        ..Arc::into_inner(state(None)).unwrap()
    });
    let _addr = start(Arc::clone(&st)).await;
    let mut conns = Vec::new();
    for (node, offered) in [("n1", &both[..]), ("n2", &both[..]), ("n3", &both[..1])] {
        let (mut c, t) = node_conn(&st, node).await;
        handshake_offering(&mut c, offered).await;
        c.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event(node, 1, online(node)),
        ))
        .await
        .unwrap();
        next_ack(&mut c).await;
        conns.push((c, t));
    }
    let typed = "notice=started count=2 route=typed reason=ok";
    let host = "notice=started count=2 route=host reason=ok";
    // Both ways a machine without the word is in it: the target, the sender.
    for (from, id, to) in [(0, "p1", "n3/c1"), (2, "p2", "n1/a1")] {
        conns[from]
            .0
            .send(&node_notice_post("outcome", id, to, typed))
            .await
            .unwrap();
        assert_eq!(
            err_code(&response(&mut conns[from].0).await),
            "protocol.capability_missing",
            "{id}"
        );
    }
    for (id, to, body, target) in [("p3", "n2/b1", typed, 1), ("p4", "n3/c1", host, 2)] {
        conns[0]
            .0
            .send(&node_notice_post("outcome", id, to, body))
            .await
            .unwrap();
        let got = recv(&mut conns[target].0).await;
        let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
        let Some(command_request::Command::MeshPost(p)) = forwarded.command else {
            panic!("not a mesh post");
        };
        assert_eq!(p.body, body, "{id}");
    }
}

async fn check_node_notice(notices: &str, word: &str, words: &str) {
    let st = Arc::new(ServerState {
        support: Support {
            generations: vec![1],
            capabilities: if word == "outcome" {
                vec![
                    notices.to_string(),
                    agora_protocol::handshake::MESH_NOTICE_V1.to_string(),
                ]
            } else {
                vec![notices.to_string()]
            },
            required: vec![],
        },
        ..Arc::into_inner(state(None)).unwrap()
    });
    let _addr = start(Arc::clone(&st)).await;
    let mut conns = Vec::new();
    for (node, offers) in [("n1", true), ("n2", true), ("n3", false)] {
        let (mut c, t) = node_conn(&st, node).await;
        let offered: &[&str] = if offers {
            &[notices]
        } else if word == "outcome" {
            &[agora_protocol::handshake::MESH_NOTICE_V1]
        } else {
            &[]
        };
        handshake_offering(&mut c, offered).await;
        c.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event(node, 1, online(node)),
        ))
        .await
        .unwrap();
        next_ack(&mut c).await;
        conns.push((c, t));
    }
    // Both agreed: it goes on with its word, from the node the hub saw, answering the message as written.
    conns[0]
        .0
        .send(&node_notice_post(word, "p1", "n2/b1", words))
        .await
        .unwrap();
    let got = recv(&mut conns[1].0).await;
    let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
    let Some(command_request::Command::MeshPost(p)) = forwarded.command else {
        panic!("not a mesh post");
    };
    assert_eq!(
        (
            p.to.as_str(),
            p.origin.as_str(),
            p.from_agent.as_str(),
            p.node_notice.as_str(),
            p.body.as_str()
        ),
        ("b1", "n1", "w1", word, words)
    );
    assert_eq!(
        (p.reply_to.as_str(), p.reply_to_node.as_str()),
        ("m-5", "n2")
    );
    // Other words, a target or a sender that did not agree: refused, nothing sent.
    for (from, id, to, body, code) in [
        (0, "p2", "n2/b1", "hi", "protocol.invalid_message"),
        (0, "p3", "n3/c1", words, "protocol.capability_missing"),
        (2, "p4", "n1/a1", words, "protocol.capability_missing"),
    ] {
        conns[from]
            .0
            .send(&node_notice_post(word, id, to, body))
            .await
            .unwrap();
        assert_eq!(err_code(&response(&mut conns[from].0).await), code, "{id}");
    }
    assert!(command_to_node(&mut conns[1].0, Duration::from_millis(200))
        .await
        .is_none());
    assert!(command_to_node(&mut conns[0].0, Duration::from_millis(200))
        .await
        .is_none());
    // A target known but not connected now: `node.offline`, so the sender tells it again later.
    drop(conns.remove(2));
    until("n3's link to end", || !st.hub.router().is_connected("n3")).await;
    conns[0]
        .0
        .send(&node_notice_post(word, "p5", "n3/c1", words))
        .await
        .unwrap();
    assert_eq!(err_code(&response(&mut conns[0].0).await), "node.offline");
}

#[tokio::test]
async fn a_nodes_mesh_post_is_routed_with_the_origin_the_hub_saw_and_nothing_else_is_accepted_from_a_node(
) {
    let st = state(None);
    let (mut n1, _t1) = node_conn(&st, "n1").await;
    handshake(&mut n1).await;
    n1.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 1, online("n1")),
    ))
    .await
    .unwrap();
    next_ack(&mut n1).await;
    let (mut n2, _t2) = node_conn(&st, "n2").await;
    handshake(&mut n2).await;
    n2.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n2", 1, online("n2")),
    ))
    .await
    .unwrap();
    next_ack(&mut n2).await;

    // n1 claims to be n9; the hub writes n1. The target sees its own agent id, not the `n2/` prefix.
    n1.send(&mesh_post("p1", "n2/b1", "n9")).await.unwrap();
    let got = recv(&mut n2).await;
    assert_eq!((got.stream_id, got.kind), (STREAM_COMMANDS, 0));
    let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
    let Some(command_request::Command::MeshPost(p)) = forwarded.command else {
        panic!("not a mesh post");
    };
    assert_eq!(
        (p.to.as_str(), p.origin.as_str(), p.from_agent.as_str()),
        ("b1", "n1", "a1")
    );
    // t-3741: a node cannot speak for a person; only the hub's own Team chat post names one.
    assert_eq!(
        (p.from_person.as_str(), p.from_person_name.as_str()),
        ("", "")
    );
    assert_eq!(p.post_id, "", "the hub clears a post id a node wrote");
    assert_eq!(
        p.broadcast, None,
        "the hub clears a broadcast mark a node wrote"
    );
    assert_eq!(p.node_notice, "", "an ordinary post stays one");
    assert_eq!(
        p.refs,
        ["src/lib.rs", "commit:abc"],
        "refs travel as written; the receiver qualifies them"
    );
    // ADR-0074: the post's own id and the message it answers travel as written; the hub writes neither.
    assert_eq!(
        (
            p.message_id.as_str(),
            p.reply_to.as_str(),
            p.reply_to_node.as_str()
        ),
        ("m-3", "m-1", "n2")
    );
    let answer = v1::CommandResponse {
        request_id: forwarded.request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk::default())),
    };
    n2.send(&f(STREAM_COMMANDS, 1, answer.encode_to_vec()))
        .await
        .unwrap();
    let r = response(&mut n1).await;
    assert_eq!(r.request_id, "p1", "the answer carries the id n1 chose");
    assert!(matches!(r.result, Some(command_response::Result::Ok(_))));

    // Refusals: an unknown node, itself, a bare id, and any other command.
    for (id, to, code) in [
        ("p2", "nowhere/x", "node.unknown"),
        ("p3", "n1/a2", "protocol.invalid_message"),
        ("p4", "bare", "protocol.invalid_message"),
    ] {
        n1.send(&mesh_post(id, to, "")).await.unwrap();
        let r = response(&mut n1).await;
        assert_eq!((r.request_id.as_str(), err_code(&r)), (id, code));
    }
    // ADR-0074: an id longer than an id may be is refused, never cut.
    n1.send(&mesh_post_answering("p6", "n2/b1", "", &"m".repeat(65)))
        .await
        .unwrap();
    let r = response(&mut n1).await;
    assert_eq!(
        (r.request_id.as_str(), err_code(&r)),
        ("p6", "protocol.invalid_message")
    );
    n1.send(&routed("p5", "n2")).await.unwrap();
    let r = response(&mut n1).await;
    assert_eq!(
        (r.request_id.as_str(), err_code(&r)),
        ("p5", "protocol.invalid_message")
    );
}

/// #915: a mesh post to a machine whose link is dead but not yet found so (the hub still lists it online), and to one the hub
/// already records offline, is answered `node.offline` to the sending node: never left without an answer.
#[tokio::test]
async fn a_mesh_post_to_a_node_whose_link_died_or_ended_is_answered_node_offline() {
    let st = state(None);
    let (mut n1, _t1) = node_conn(&st, "n1").await;
    handshake(&mut n1).await;
    n1.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 1, online("n1")),
    ))
    .await
    .unwrap();
    next_ack(&mut n1).await;
    let silence = Duration::from_millis(400);
    let (mut n2, t2) = node_conn_within(&st, "n2", silence).await;
    let from = handshake(&mut n2).await.from_seq;
    n2.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n2", from, online("n2")),
    ))
    .await
    .unwrap();
    next_ack(&mut n2).await;

    // n2's machine is gone, its connection still open: the hub lists it online and forwards the post to it.
    assert!(st.hub.view().0.nodes["n2"].online);
    n1.send(&mesh_post("p1", "n2/b1", "")).await.unwrap();
    let got = recv(&mut n2).await;
    assert_eq!((got.stream_id, got.kind), (STREAM_COMMANDS, 0));
    // n2 never answers; when the hub finds the link silent, the sender is told.
    let r = response(&mut n1).await;
    assert_eq!(
        (r.request_id.as_str(), err_code(&r)),
        ("p1", "node.offline")
    );
    assert!(t2.await.unwrap(), "n2's link ended for silence");
    assert!(!st.hub.view().0.nodes["n2"].online);

    // Recorded offline (its agents ended with it): answered at once.
    n1.send(&mesh_post("p2", "n2/b1", "")).await.unwrap();
    let r = response(&mut n1).await;
    assert_eq!(
        (r.request_id.as_str(), err_code(&r)),
        ("p2", "node.offline")
    );
}

/// Audit F2060: what the hub adds to a command on its way (its own request id, a post's `origin`) can take one that arrived at the
/// frame limit over it. That one is refused to whoever sent it; the node it was for keeps its connection (it used to be ended).
#[tokio::test]
async fn a_command_the_hub_enlarges_past_the_frame_limit_is_refused_and_its_target_keeps_its_link()
{
    use agora_protocol::frame::DEFAULT_MAX_PAYLOAD;
    let post = |id: &str, to: &str, origin: &str, body: String| v1::CommandRequest {
        request_id: id.into(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::MeshPost(v1::MeshPost {
            to: to.into(),
            body,
            origin: origin.into(),
            from_agent: String::new(),
            refs: Vec::new(),
            ..Default::default()
        })),
    };
    let st = state(None);
    let mut nodes = Vec::new();
    for name in ["n1", "n2"] {
        let (mut c, t) = node_conn(&st, name).await;
        handshake(&mut c).await;
        c.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event(name, 1, online(name)),
        ))
        .await
        .unwrap();
        next_ack(&mut c).await;
        nodes.push((c, t));
    }
    let (mut n2, t2) = nodes.pop().unwrap();
    let (mut n1, _t1) = nodes.pop().unwrap();

    // The largest post n1 can send; forwarded with the hub's id and n1's name as its origin, it no longer fits one frame.
    let mut k = DEFAULT_MAX_PAYLOAD - post("", "n2/b", "", String::new()).encoded_len();
    while post("", "n2/b", "", "x".repeat(k)).encoded_len() > DEFAULT_MAX_PAYLOAD {
        k -= 1;
    }
    assert!(post("h0", "b", "n1", "x".repeat(k)).encoded_len() > DEFAULT_MAX_PAYLOAD);
    let at_limit = post("", "n2/b", "", "x".repeat(k)).encode_to_vec();
    n1.send(&f(STREAM_COMMANDS, 0, at_limit)).await.unwrap();
    let r = response(&mut n1).await;
    assert_eq!(err_code(&r), "protocol.invalid_message");

    // n2 is still connected and gets the next post.
    n1.send(&mesh_post("p2", "n2/b1", "")).await.unwrap();
    let got = recv(&mut n2).await;
    assert_eq!((got.stream_id, got.kind), (STREAM_COMMANDS, 0));
    let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
    assert!(matches!(
        forwarded.command,
        Some(command_request::Command::MeshPost(p)) if p.body == "hi"
    ));
    assert!(!t2.is_finished(), "n2's link is still served");
    assert!(st.hub.view().0.nodes["n2"].online);
}

struct Switch(Arc<std::sync::atomic::AtomicBool>);

impl ClientAuth for Switch {
    fn check(&self, _: &str) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[tokio::test]
async fn a_live_client_connection_ends_when_its_session_stops_being_valid() {
    std::env::set_var("AGORA_RECHECK_MS", "100");
    let valid = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Switch(Arc::clone(&valid))),
        assets: None,
        sessions: None,
    });
    let addr = start(st).await;
    let mut c = dial(addr, Some("any")).await;
    subscribe(&mut c, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut c).await.kind, kinds::SNAPSHOT);
    // Expiry or "sign out everywhere": the connection that was already open goes too.
    valid.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(closed(&mut c).await);
}

/// A token whose person's role can be changed while the connection is open (ADR-0049).
struct Demotable(Arc<std::sync::Mutex<agora_hub::users::Role>>);

impl ClientAuth for Demotable {
    fn check(&self, token: &str) -> bool {
        token == "good-token"
    }
    fn access(&self, token: &str) -> Option<agora_hub::users::Access> {
        self.check(token).then(|| agora_hub::users::Access {
            role: *self.0.lock().unwrap(),
            user: "eda".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        })
    }
}

/// ADR-0067 Amendment A3 (t-6760 step 3): a signed turn on or off of a way in reaches a node only from the unscoped owner and only when
/// it names the node of the hub's own home. Another machine (that offers the capability too), no machine at all, a member and a viewer
/// are refused at the hub (`remote.not_hub_machine`, `auth.forbidden`) and nothing is sent to any node.
#[tokio::test]
async fn a_remote_access_request_reaches_only_the_hubs_own_node_and_only_from_the_owner() {
    use agora_hub::users::Role;
    const CAP: &str = agora_protocol::handshake::REMOTE_ACCESS_V1;
    let role = Arc::new(std::sync::Mutex::new(Role::Owner));
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![CAP.into()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Demotable(Arc::clone(&role))),
        assets: None,
        sessions: None,
    });
    // The hub's own machine is `home`, by its id and a current certificate; `desk` is another machine.
    let ca = Ca::generate("hub ca").unwrap();
    let issue = |node: &str| {
        let mut e = Enrollment::new(st.hub.store());
        let code = e.create_code(1).unwrap();
        let (_, csr) = new_device_request().unwrap();
        e.redeem(&ca, &code, node, &csr, 1).unwrap().cert_pem
    };
    let home_cert = issue("home");
    issue("desk");
    st.hub.set_local_node_source(Box::new(move || {
        Some((b"home".to_vec(), home_cert.clone().into_bytes()))
    }));
    let addr = start(Arc::clone(&st)).await;
    let (mut home, _h) = node_conn(&st, "home").await;
    handshake_offering(&mut home, &[CAP]).await;
    let (mut desk, _d) = node_conn(&st, "desk").await;
    handshake_offering(&mut desk, &[CAP]).await;
    for (conn, name) in [(&mut home, "home"), (&mut desk, "desk")] {
        conn.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event(name, 1, online(name)),
        ))
        .await
        .unwrap();
        next_ack(conn).await;
    }
    let ask = |id: &str, target: &str| {
        f(
            STREAM_COMMANDS,
            0,
            v1::CommandRequest {
                request_id: id.into(),
                idempotency_key: String::new(),
                target_node: target.into(),
                command: Some(command_request::Command::RemoteAccess(
                    v1::RemoteAccess::default(),
                )),
            }
            .encode_to_vec(),
        )
    };
    let silent = Duration::from_millis(400);

    // The owner: another machine and no machine are refused, and neither node hears anything.
    let mut owner = dial(addr, Some("good-token")).await;
    subscribe(&mut owner, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut owner).await.kind, kinds::SNAPSHOT);
    for (id, target) in [("a1", "desk"), ("a2", ""), ("a3", "nobody")] {
        owner.send(&ask(id, target)).await.unwrap();
        let r = response(&mut owner).await;
        assert_eq!(
            (r.request_id.as_str(), err_code(&r)),
            (id, "remote.not_hub_machine"),
            "{r:?}"
        );
    }
    assert!(command_to_node(&mut desk, silent).await.is_none());
    assert!(command_to_node(&mut home, silent).await.is_none());
    // The hub's own node gets it.
    owner.send(&ask("a4", "home")).await.unwrap();
    let got = command_to_node(&mut home, Duration::from_secs(10))
        .await
        .unwrap();
    assert!(matches!(
        got.command,
        Some(command_request::Command::RemoteAccess(_))
    ));
    assert!(command_to_node(&mut desk, silent).await.is_none());
    drop(owner);

    // A member and a viewer are refused before the machine is looked at, even when they name the hub's own node.
    for (who, id) in [(Role::Member, "m1"), (Role::Viewer, "v1")] {
        *role.lock().unwrap() = who;
        let mut client = dial(addr, Some("good-token")).await;
        subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
        assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
        client.send(&ask(id, "home")).await.unwrap();
        let r = response(&mut client).await;
        assert_eq!(
            (r.request_id.as_str(), err_code(&r)),
            (id, "auth.forbidden")
        );
        assert!(
            command_to_node(&mut home, silent).await.is_none(),
            "{who:?}"
        );
    }
}

/// ADR-0039 Amendment F (t-6750): over the wire, a member holding one project is told only that its saved board could not be read
/// (`board.unavailable`, the project id and nothing else), is `auth.forbidden` for a project outside the grant, whether or not that
/// board is damaged, and for EXPORT and RESET of their own; the saved bytes stay as they were.
#[tokio::test]
async fn a_member_learns_that_a_board_of_their_project_is_unreadable_and_nothing_of_another() {
    use v1::BoardRecoverAction as A;
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Scoped),
        assets: None,
        sessions: None,
    });
    let damaged = br#"{"next":2,"tasks":[{"id":"t-1","title":"x","detail":"","depends_on":[],"done":false,"fields":[256]}],"leases":[]}"#.to_vec();
    for project in ["mine", "hidden"] {
        st.hub
            .store()
            .set_setting(&format!("board.{project}"), &damaged)
            .unwrap();
    }
    let addr = start(Arc::clone(&st)).await;
    let mut c = dial(addr, Some("good-token")).await;
    subscribe(&mut c, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut c).await.kind, kinds::SNAPSHOT);
    let ask = |id: &str, project: &str, action: A| {
        f(
            STREAM_COMMANDS,
            0,
            v1::CommandRequest {
                request_id: id.into(),
                idempotency_key: String::new(),
                target_node: String::new(),
                command: Some(command_request::Command::BoardRecover(v1::BoardRecover {
                    project_id: project.into(),
                    action: action as i32,
                    ..Default::default()
                })),
            }
            .encode_to_vec(),
        )
    };
    for (id, project, action, want) in [
        ("s1", "mine", A::Status, "board.unavailable"),
        ("s2", "hidden", A::Status, "auth.forbidden"),
        ("s3", "unknown", A::Status, "auth.forbidden"),
        ("s4", "mine", A::Export, "auth.forbidden"),
        ("s5", "mine", A::Reset, "auth.forbidden"),
    ] {
        c.send(&ask(id, project, action)).await.unwrap();
        let r = response(&mut c).await;
        assert_eq!((r.request_id.as_str(), err_code(&r)), (id, want), "{r:?}");
        if let Some(command_response::Result::Err(e)) = &r.result {
            if want == "board.unavailable" {
                let named: Vec<_> = e.params.keys().map(String::as_str).collect();
                assert_eq!(named, ["project_id"], "{e:?}");
            }
        }
    }
    for project in ["mine", "hidden"] {
        assert_eq!(
            st.hub.store().setting(&format!("board.{project}")).unwrap(),
            Some(damaged.clone())
        );
    }
}

/// ADR-0095 Amendment A (t-2315): a dispatch bound to a node-local board's writer stops at the hub while the target machine has not
/// offered `task.dispatch.local_writer.v1`: an older machine would ignore the writer and give from its current board. The machine here
/// answers nothing, so an answer at all shows it was not forwarded.
#[tokio::test]
async fn a_dispatch_bound_to_a_local_writer_stops_at_the_hub_while_the_machine_does_not_offer_it() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let req = v1::CommandRequest {
        request_id: "d1".into(),
        idempotency_key: String::new(),
        target_node: "n1".into(),
        command: Some(command_request::Command::TaskDispatch(v1::TaskDispatch {
            project_id: "folder:3f9a2c".into(),
            task_id: "t-7".into(),
            agent_id: "agent-2".into(),
            local_board_node_id: "n1".into(),
            ..Default::default()
        })),
    };
    client
        .send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
        .await
        .unwrap();
    let fr = recv(&mut client).await;
    assert_eq!((fr.stream_id, fr.kind), (STREAM_COMMANDS, 1));
    let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
    assert_eq!(err_code(&r), "protocol.capability_missing", "{r:?}");
    let Some(command_response::Result::Err(e)) = &r.result else {
        panic!("{r:?}")
    };
    assert_eq!(
        e.params.get("capability").and_then(|p| p.value.as_ref()),
        Some(&v1::param_value::Value::Str(
            agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1.into()
        )),
        "{e:?}"
    );
}

/// ADR-0095 Amendment A (t-2315): once the machine offers `task.dispatch.local_writer.v1`, a bound dispatch reaches it as asked, with
/// no shared-board reference; one that names another writer than its target, an agent of another machine, or a claim to replace stops
/// at the hub, and the machine is sent nothing.
#[tokio::test]
async fn a_bound_dispatch_goes_only_to_its_writer_and_an_agent_there() {
    let caps = [
        "task.dispatch",
        agora_protocol::handshake::TASK_DISPATCH_LOCAL_WRITER_V1,
        agora_protocol::handshake::TASK_DISPATCH_REF_V1,
    ];
    let st = Arc::new(ServerState {
        support: Support {
            generations: vec![1],
            capabilities: caps.iter().map(|c| (*c).to_string()).collect(),
            required: vec![],
        },
        ..Arc::into_inner(state(None)).unwrap()
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake_offering(&mut node, &caps).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 1, online("n1")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let send = |id: &str, d: v1::TaskDispatch| {
        f(
            STREAM_COMMANDS,
            0,
            v1::CommandRequest {
                request_id: id.into(),
                idempotency_key: String::new(),
                target_node: "n1".into(),
                command: Some(command_request::Command::TaskDispatch(d)),
            }
            .encode_to_vec(),
        )
    };
    let bound = v1::TaskDispatch {
        project_id: "folder:3f9a2c".into(),
        task_id: "t-7".into(),
        agent_id: "agent-2".into(),
        local_board_node_id: "n1".into(),
        dispatch_ref: b"from the window".to_vec(),
        ..Default::default()
    };
    for (id, d, code, param) in [
        (
            "other-writer",
            v1::TaskDispatch {
                local_board_node_id: "n2".into(),
                ..bound.clone()
            },
            "protocol.invalid_message",
            ("field", "local_board_node_id"),
        ),
        (
            "other-agent",
            v1::TaskDispatch {
                agent_id: "n2/agent-2".into(),
                ..bound.clone()
            },
            "mesh.recipient_unknown",
            ("to", "n2/agent-2"),
        ),
        (
            "replacing",
            v1::TaskDispatch {
                replace_claim_revision: 3,
                ..bound.clone()
            },
            "protocol.invalid_message",
            ("field", "replace_claim_revision"),
        ),
    ] {
        client.send(&send(id, d)).await.unwrap();
        let fr = recv(&mut client).await;
        assert_eq!((fr.stream_id, fr.kind), (STREAM_COMMANDS, 1));
        let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
        assert_eq!(err_code(&r), code, "{id}: {r:?}");
        let Some(command_response::Result::Err(e)) = &r.result else {
            panic!("{r:?}")
        };
        assert_eq!(
            e.params.get(param.0).and_then(|p| p.value.as_ref()),
            Some(&v1::param_value::Value::Str(param.1.into())),
            "{id}: {e:?}"
        );
    }
    assert!(
        command_to_node(&mut node, Duration::from_millis(300))
            .await
            .is_none(),
        "a refused dispatch reaches the machine"
    );
    client.send(&send("bound", bound)).await.unwrap();
    let forwarded = command_to_node(&mut node, Duration::from_secs(5))
        .await
        .expect("the bound dispatch reaches its writer");
    let Some(command_request::Command::TaskDispatch(d)) = forwarded.command else {
        panic!("{forwarded:?}")
    };
    assert_eq!(
        (
            d.local_board_node_id.as_str(),
            d.agent_id.as_str(),
            d.by_user.is_empty()
        ),
        ("n1", "agent-2", false)
    );
    assert!(
        d.dispatch_ref.is_empty(),
        "a shared-board reference on a local card"
    );
}

/// ADR-0155 (t-2125 slice 2b-1): a team command with no target goes to the machine of the agent it names, once that machine agreed on
/// `team.v1`; an identity of a machine that did not, or a target other than the agent's machine, stops at the hub and nothing is sent.
#[tokio::test]
async fn a_team_command_goes_to_its_agents_machine_only_once_it_agreed_on_teams() {
    let teams = agora_protocol::handshake::TEAM_V1;
    let st = Arc::new(ServerState {
        support: Support {
            generations: vec![1],
            capabilities: vec![teams.to_string()],
            required: vec![],
        },
        ..Arc::into_inner(state(None)).unwrap()
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake_offering(&mut node, &[teams]).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 1, online("n1")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let send = |id: &str, target: &str, machine: &str| {
        f(
            STREAM_COMMANDS,
            0,
            v1::CommandRequest {
                request_id: id.into(),
                idempotency_key: String::new(),
                target_node: target.into(),
                command: Some(command_request::Command::TeamRoleSet(v1::TeamRoleSet {
                    project_id: "folder:3f9a2c".into(),
                    agent: Some(v1::TeamAgentIdentity {
                        node_id: machine.into(),
                        agent_id: "agent-1".into(),
                        first_run_id: vec![1; 16],
                    }),
                    expected_run_id: vec![2; 16],
                    change: Some(v1::team_role_set::Change::Role(v1::TeamRole::Leader as i32)),
                    ..Default::default()
                })),
            }
            .encode_to_vec(),
        )
    };
    for (id, target, machine, code, param) in [
        (
            "older",
            "",
            "n2",
            "protocol.capability_missing",
            ("capability", teams),
        ),
        (
            "elsewhere",
            "n2",
            "n1",
            "protocol.invalid_message",
            ("field", "agent"),
        ),
    ] {
        client.send(&send(id, target, machine)).await.unwrap();
        let fr = recv(&mut client).await;
        assert_eq!((fr.stream_id, fr.kind), (STREAM_COMMANDS, 1));
        let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
        assert_eq!(err_code(&r), code, "{id}: {r:?}");
        let Some(command_response::Result::Err(e)) = &r.result else {
            panic!("{r:?}")
        };
        assert_eq!(
            e.params.get(param.0).and_then(|p| p.value.as_ref()),
            Some(&v1::param_value::Value::Str(param.1.into())),
            "{id}: {e:?}"
        );
    }
    assert!(
        command_to_node(&mut node, Duration::from_millis(300))
            .await
            .is_none(),
        "a refused team command reaches the machine"
    );
    client.send(&send("leader", "", "n1")).await.unwrap();
    let forwarded = command_to_node(&mut node, Duration::from_secs(5))
        .await
        .expect("the team command reaches its agent's machine");
    let Some(command_request::Command::TeamRoleSet(set)) = forwarded.command else {
        panic!("{forwarded:?}")
    };
    assert_eq!(
        set.agent.map(|a| (a.node_id, a.agent_id)),
        Some(("n1".to_string(), "agent-1".to_string()))
    );
}

/// ADR-0155 (t-2125 slice 2b-2b): on a link that agreed on `team.v1` the hub keeps the writer's team: a window gets the writer's
/// delta as it comes but never its full statement, and a window that subscribes later finds the whole team in its snapshot.
#[tokio::test]
async fn a_writers_team_reaches_windows_as_deltas_and_in_the_snapshot_never_as_a_full_statement() {
    let teams = agora_protocol::handshake::TEAM_V1;
    let st = Arc::new(ServerState {
        support: Support {
            generations: vec![1],
            capabilities: vec![teams.to_string()],
            required: vec![],
        },
        ..Arc::into_inner(state(None)).unwrap()
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake_offering(&mut node, &[teams]).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let member = |agent: &str, first: u8, role: v1::TeamRole| v1::TeamMember {
        agent: Some(v1::TeamAgentIdentity {
            node_id: "n1".into(),
            agent_id: agent.into(),
            first_run_id: vec![first; 16],
        }),
        role: role as i32,
        bound_run_id: Vec::new(),
    };
    let change = |version: u64, full: bool, upserted: Vec<v1::TeamMember>| {
        Body::TeamChanged(v1::TeamChanged {
            project_id: "folder:3f9a2c".into(),
            local_board_node_id: "n1".into(),
            team_version: version,
            upserted,
            full,
            ..Default::default()
        })
    };
    for (seq, body) in [
        (1, online("n1")),
        (
            2,
            change(1, true, vec![member("a", 1, v1::TeamRole::Leader)]),
        ),
        (
            3,
            change(2, false, vec![member("b", 2, v1::TeamRole::Reviewer)]),
        ),
    ] {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut node).await;
    }
    let mut delta = None;
    for _ in 0..8 {
        let fr = recv(&mut client).await;
        if fr.kind != kinds::POSITIONED_EVENT {
            continue;
        }
        let ev = v1::PositionedEvent::decode(fr.payload.as_slice())
            .unwrap()
            .event
            .unwrap();
        if let Some(Body::TeamChanged(c)) = ev.body {
            assert!(!c.full, "a node's full statement reached a window");
            delta = Some(c);
            break;
        }
    }
    let delta = delta.expect("the writer's delta reaches the window");
    assert_eq!((delta.team_version, delta.upserted.len()), (2, 1));
    let mut later = dial(addr, Some("good-token")).await;
    subscribe(&mut later, v1::Subscribe::default().encode_to_vec()).await;
    let snap = recv(&mut later).await;
    assert_eq!(snap.kind, kinds::SNAPSHOT);
    let snap = v1::Snapshot::decode(snap.payload.as_slice()).unwrap();
    assert_eq!(snap.team.len(), 1);
    assert_eq!(
        (
            snap.team[0].local_board_node_id.as_str(),
            snap.team[0].team_version,
            snap.team[0].members.len()
        ),
        ("n1", 2, 2)
    );
}

/// ADR-0155 (the slice 2a-2 supplement's second line): a window that set `Subscribe.team_restatements` gets the hub's own full
/// statement of a team when a node's full statement changed the hub's copy, then the writer's deltas; a node's statement that changes
/// nothing brings no restatement.
#[tokio::test]
async fn a_window_that_asks_gets_the_hubs_restatement_once_the_copy_changed() {
    let teams = agora_protocol::handshake::TEAM_V1;
    let st = Arc::new(ServerState {
        support: Support {
            generations: vec![1],
            capabilities: vec![teams.to_string()],
            required: vec![],
        },
        ..Arc::into_inner(state(None)).unwrap()
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake_offering(&mut node, &[teams]).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(
        &mut client,
        v1::Subscribe {
            team_restatements: true,
            ..Default::default()
        }
        .encode_to_vec(),
    )
    .await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let member = |agent: &str, first: u8, role: v1::TeamRole| v1::TeamMember {
        agent: Some(v1::TeamAgentIdentity {
            node_id: "n1".into(),
            agent_id: agent.into(),
            first_run_id: vec![first; 16],
        }),
        role: role as i32,
        bound_run_id: Vec::new(),
    };
    let change = |version: u64, full: bool, upserted: Vec<v1::TeamMember>| {
        Body::TeamChanged(v1::TeamChanged {
            project_id: "folder:3f9a2c".into(),
            local_board_node_id: "n1".into(),
            team_version: version,
            upserted,
            full,
            ..Default::default()
        })
    };
    let lead = member("a", 1, v1::TeamRole::Leader);
    for (seq, body) in [
        (1, online("n1")),
        (2, change(1, true, vec![lead.clone()])),
        // The same team again: the copy does not change, so nothing is restated.
        (3, change(1, true, vec![lead.clone()])),
        (
            4,
            change(2, false, vec![member("b", 2, v1::TeamRole::Reviewer)]),
        ),
    ] {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut node).await;
    }
    let mut got = Vec::new();
    for _ in 0..12 {
        let fr = recv(&mut client).await;
        if fr.kind != kinds::POSITIONED_EVENT {
            continue;
        }
        let ev = v1::PositionedEvent::decode(fr.payload.as_slice())
            .unwrap()
            .event
            .unwrap();
        if let Some(Body::TeamChanged(c)) = ev.body {
            got.push((ev.producer_id, c.team_version, c.full, c.upserted.len()));
            if c.team_version == 2 {
                break;
            }
        }
    }
    assert_eq!(
        got,
        [
            ("hub".to_string(), 1, true, 1),
            ("n1".to_string(), 2, false, 1)
        ],
        "the hub's restatement once, then the writer's delta; never the node's full statement"
    );
}

/// ADR-0155 (t-2931 slice 3d-2, agora-ac's P3): once a machine handed its board of a project to the hub (`Promoted`), its own team
/// statements of that project reach no window, while another machine of the project still writing its own local team is shown.
#[tokio::test]
async fn a_handed_over_machines_team_statement_reaches_no_window_and_another_machines_does() {
    let teams = agora_protocol::handshake::TEAM_V1;
    let st = Arc::new(ServerState {
        support: Support {
            generations: vec![1],
            capabilities: vec![teams.to_string()],
            required: vec![],
        },
        ..Arc::into_inner(state(None)).unwrap()
    });
    let addr = start(Arc::clone(&st)).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(
        &mut client,
        v1::Subscribe {
            team_restatements: true,
            ..Default::default()
        }
        .encode_to_vec(),
    )
    .await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let project = "folder:3f9a2c";
    let lead = |node: &str| v1::TeamMember {
        agent: Some(v1::TeamAgentIdentity {
            node_id: node.into(),
            agent_id: "a".into(),
            first_run_id: vec![1; 16],
        }),
        role: v1::TeamRole::Leader as i32,
        bound_run_id: Vec::new(),
    };
    let change = |node: &str, version: u64| {
        Body::TeamChanged(v1::TeamChanged {
            project_id: project.into(),
            local_board_node_id: node.into(),
            team_version: version,
            upserted: vec![lead(node)],
            ..Default::default()
        })
    };
    let checkout = |node: &str| {
        Body::CheckoutDiscovered(v1::CheckoutDiscovered {
            checkout_id: format!("c-{node}"),
            node_id: node.into(),
            project_id: project.into(),
            path: "/srv/p".into(),
        })
    };
    let (mut one, _t1) = node_conn(&st, "n1").await;
    handshake_offering(&mut one, &[teams]).await;
    for (seq, body) in [
        (1, online("n1")),
        (2, checkout("n1")),
        (3, change("n1", 1)),
        (
            4,
            Body::LocalTaskBoardChanged(v1::LocalTaskBoardChanged {
                team_only: false,
                project_id: project.into(),
                revision: 1,
                state: v1::LocalTaskBoardState::Promoted as i32,
                task: None,
            }),
        ),
        // Sent after the hand-over (an old machine that kept writing): not shown.
        (5, change("n1", 2)),
    ] {
        one.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut one).await;
    }
    let (mut two, _t2) = node_conn(&st, "n2").await;
    handshake_offering(&mut two, &[teams]).await;
    for (seq, body) in [(1, online("n2")), (2, checkout("n2")), (3, change("n2", 1))] {
        two.send(&f(STREAM_EVENTS, kinds::EVENT, event("n2", seq, body)))
            .await
            .unwrap();
        next_ack(&mut two).await;
    }
    let mut got = Vec::new();
    for _ in 0..24 {
        let fr = recv(&mut client).await;
        if fr.kind != kinds::POSITIONED_EVENT {
            continue;
        }
        let ev = v1::PositionedEvent::decode(fr.payload.as_slice())
            .unwrap()
            .event
            .unwrap();
        if let Some(Body::TeamChanged(c)) = ev.body {
            got.push((ev.producer_id.clone(), c.team_version));
            if ev.producer_id == "n2" {
                break;
            }
        }
    }
    assert_eq!(
        got,
        [("n1".to_string(), 1), ("n2".to_string(), 1)],
        "the handed-over machine's later statement reached a window"
    );
    let mut later = dial(addr, Some("good-token")).await;
    subscribe(&mut later, v1::Subscribe::default().encode_to_vec()).await;
    let snap = recv(&mut later).await;
    assert_eq!(snap.kind, kinds::SNAPSHOT);
    let snap = v1::Snapshot::decode(snap.payload.as_slice()).unwrap();
    let writers: Vec<_> = snap
        .team
        .iter()
        .map(|t| t.local_board_node_id.as_str())
        .collect();
    assert_eq!(
        writers,
        ["n2"],
        "the handed-over machine's team left the hub's copy"
    );
}

/// ADR-0156 slice 1 (t-2809): a quota group reaches a machine that agreed on `usage.quota_routes.v1` and stops at the hub for one that
/// did not; a project's quota settings are answered by the hub itself (`share` off when none were set), and unsigned ones are refused.
#[tokio::test]
async fn quota_groups_go_only_to_an_agreeing_machine_and_project_settings_stay_on_the_hub() {
    let routes = agora_protocol::handshake::QUOTA_ROUTES_V1;
    let st = Arc::new(ServerState {
        support: Support {
            generations: vec![1],
            capabilities: vec![routes.to_string()],
            required: vec![],
        },
        ..Arc::into_inner(state(None)).unwrap()
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut agreeing, _t1) = node_conn(&st, "n1").await;
    handshake_offering(&mut agreeing, &[routes]).await;
    let (mut other, _t2) = node_conn(&st, "n2").await;
    handshake_offering(&mut other, &[]).await;
    for (node, id) in [(&mut agreeing, "n1"), (&mut other, "n2")] {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event(id, 1, online(id))))
            .await
            .unwrap();
        next_ack(node).await;
    }
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let ask = |id: &str, target: &str, command: command_request::Command| {
        f(
            STREAM_COMMANDS,
            0,
            v1::CommandRequest {
                request_id: id.into(),
                idempotency_key: String::new(),
                target_node: target.into(),
                command: Some(command),
            }
            .encode_to_vec(),
        )
    };
    let group = command_request::Command::QuotaGroupSet(v1::QuotaGroupSet {
        kind: "claude-code".into(),
        group: "team-max".into(),
        ..Default::default()
    });
    // To a machine that did not agree: refused at the hub, nothing sent.
    client
        .send(&ask("to-n2", "n2", group.clone()))
        .await
        .unwrap();
    let r = v1::CommandResponse::decode(recv(&mut client).await.payload.as_slice()).unwrap();
    assert_eq!(err_code(&r), "protocol.capability_missing", "{r:?}");
    assert!(command_to_node(&mut other, Duration::from_millis(300))
        .await
        .is_none());
    // To one that agreed: forwarded as asked (the machine checks the signature).
    client.send(&ask("to-n1", "n1", group)).await.unwrap();
    let forwarded = command_to_node(&mut agreeing, Duration::from_secs(5))
        .await
        .expect("the group reaches the machine that agreed");
    assert!(matches!(
        &forwarded.command,
        Some(command_request::Command::QuotaGroupSet(g)) if g.group == "team-max"
    ));
    // t-2870: the hub records the word once the machine answers it ok, and only then.
    let word = || st.hub.store().setting("quota.groups.n1").unwrap();
    assert_eq!(word(), None, "nothing before the machine's answer");
    let answer = |id: String, result| {
        f(
            STREAM_COMMANDS,
            1,
            v1::CommandResponse {
                request_id: id,
                result: Some(result),
            }
            .encode_to_vec(),
        )
    };
    agreeing
        .send(&answer(
            forwarded.request_id,
            command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::Empty(v1::Empty {})),
            }),
        ))
        .await
        .unwrap();
    let r = answer_to(&mut client, "to-n1").await;
    assert!(
        matches!(r.result, Some(command_response::Result::Ok(_))),
        "{r:?}"
    );
    let kept = String::from_utf8(word().expect("the word is kept")).unwrap();
    assert!(kept.contains("\"team-max\""), "{kept}");
    // A clear the machine refuses leaves the word as it was.
    let clear = command_request::Command::QuotaGroupClear(v1::QuotaGroupClear {
        kind: "claude-code".into(),
        signed_at_ms: 9,
        ..Default::default()
    });
    client.send(&ask("clear", "n1", clear)).await.unwrap();
    let forwarded = command_to_node(&mut agreeing, Duration::from_secs(5))
        .await
        .expect("the clear reaches the machine");
    agreeing
        .send(&answer(
            forwarded.request_id,
            command_response::Result::Err(
                agora_protocol::Error::new(agora_protocol::ErrorCode::ApprovalSignatureInvalid)
                    .to_info(),
            ),
        ))
        .await
        .unwrap();
    let r = answer_to(&mut client, "clear").await;
    assert_eq!(err_code(&r), "approval.signature_invalid", "{r:?}");
    assert_eq!(String::from_utf8(word().unwrap()).unwrap(), kept);
    // t-2155: the owner reads the words back, and a project that does not share plan limits says so and nothing more.
    client
        .send(&ask(
            "groups",
            "",
            command_request::Command::QuotaGroupsGet(v1::QuotaGroupsGet {}),
        ))
        .await
        .unwrap();
    let r = answer_to(&mut client, "groups").await;
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::QuotaGroups(groups)),
    })) = r.result
    else {
        panic!("{r:?}")
    };
    assert_eq!(
        groups
            .words
            .iter()
            .map(|w| (w.node_id.as_str(), w.kind.as_str(), w.group.as_str()))
            .collect::<Vec<_>>(),
        [("n1", "claude-code", "team-max")]
    );
    client
        .send(&ask(
            "view",
            "",
            command_request::Command::ProjectQuotaViewGet(v1::ProjectQuotaViewGet {
                project_id: "folder:3f9a2c".into(),
            }),
        ))
        .await
        .unwrap();
    let r = answer_to(&mut client, "view").await;
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::ProjectQuotaView(view)),
    })) = r.result
    else {
        panic!("{r:?}")
    };
    assert!(!view.share && view.routes.is_empty() && view.agents.is_empty() && view.now_ms > 0);
    // A project's settings: none set yet, and an unsigned set is refused; neither reaches a machine.
    client
        .send(&ask(
            "get",
            "",
            command_request::Command::ProjectQuotaSettingsGet(v1::ProjectQuotaSettingsGet {
                project_id: "folder:3f9a2c".into(),
            }),
        ))
        .await
        .unwrap();
    let r = v1::CommandResponse::decode(recv(&mut client).await.payload.as_slice()).unwrap();
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::ProjectQuotaSettings(got)),
    })) = r.result
    else {
        panic!("{r:?}")
    };
    assert_eq!(
        (got.project_id.as_str(), got.share, got.routes.len()),
        ("folder:3f9a2c", false, 0)
    );
    client
        .send(&ask(
            "set",
            "",
            command_request::Command::ProjectQuotaSettingsSet(v1::ProjectQuotaSettingsSet {
                project_id: "folder:3f9a2c".into(),
                share: true,
                ..Default::default()
            }),
        ))
        .await
        .unwrap();
    let r = v1::CommandResponse::decode(recv(&mut client).await.payload.as_slice()).unwrap();
    assert_eq!(err_code(&r), "approval.signature_invalid", "{r:?}");
    for node in [&mut agreeing, &mut other] {
        assert!(command_to_node(node, Duration::from_millis(200))
            .await
            .is_none());
    }
}

fn stop_request(id: &str, target: &str) -> Frame {
    let req = v1::CommandRequest {
        request_id: id.into(),
        idempotency_key: String::new(),
        target_node: target.into(),
        command: Some(command_request::Command::AgentStop(v1::AgentStop::default())),
    };
    f(STREAM_COMMANDS, 0, req.encode_to_vec())
}

#[tokio::test]
async fn a_viewer_can_read_but_every_command_that_changes_something_stops_at_the_hub() {
    use agora_hub::users::Role;
    let role = Arc::new(std::sync::Mutex::new(Role::Viewer));
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Demotable(Arc::clone(&role))),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 1, online("n1")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);

    // A viewer's stop is refused by the hub, naming what was refused; the node never hears of it.
    client.send(&stop_request("s1", "n1")).await.unwrap();
    let r = response(&mut client).await;
    assert_eq!(
        (r.request_id.as_str(), err_code(&r)),
        ("s1", "auth.forbidden")
    );
    let Some(command_response::Result::Err(info)) = &r.result else {
        panic!("expected an error");
    };
    assert!(format!("{info:?}").contains("AgentStop"), "{info:?}");

    // Reading goes through.
    client.send(&routed("r1", "n1")).await.unwrap();
    let got = recv(&mut node).await;
    let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
    assert!(matches!(
        forwarded.command,
        Some(command_request::Command::AgentList(_))
    ));

    // A role that changes ends the open connection (the client reconnects into what it may now do). As a member, a stop goes through.
    *role.lock().unwrap() = Role::Member;
    client.send(&stop_request("s2", "n1")).await.unwrap();
    assert!(closed(&mut client).await);
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    client.send(&stop_request("s3", "n1")).await.unwrap();
    let got = recv(&mut node).await;
    let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
    assert!(matches!(
        forwarded.command,
        Some(command_request::Command::AgentStop(_))
    ));
    *role.lock().unwrap() = Role::Viewer;
    client.send(&stop_request("s4", "n1")).await.unwrap();
    assert!(closed(&mut client).await);

    // Everything above is in the audit trail with who asked, what, where and how it ended; a refusal is recorded too.
    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, Some("eda"), 100)
        .unwrap();
    let seen: Vec<(&str, &str, &str)> = rows
        .iter()
        .map(|e| (e.action.as_str(), e.node.as_str(), e.outcome.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            ("AgentStop", "n1", "auth.forbidden"),
            ("AgentList", "n1", "sent"),
            ("AgentStop", "n1", "sent"),
        ]
    );
}

/// ADR-0106: subscribes as a window and reads what the hub sends first, which must be the `Welcome` naming the person's role; the
/// snapshot follows it.
async fn welcomed(c: &mut Conn<TcpStream>) -> v1::PersonRole {
    c.send(&f(
        STREAM_EVENTS,
        kinds::SUBSCRIBE,
        v1::Subscribe::default().encode_to_vec(),
    ))
    .await
    .unwrap();
    let first = tokio::time::timeout(Duration::from_secs(10), c.recv())
        .await
        .expect("timeout")
        .unwrap()
        .expect("closed");
    assert_eq!(
        (first.stream_id, first.kind),
        (STREAM_CONTROL, kinds::WELCOME),
        "the Welcome comes first"
    );
    let w = v1::Welcome::decode(first.payload.as_slice()).unwrap();
    // A window sends no Hello. The capabilities are features of the hub.
    assert_eq!((w.chosen_generation, w.peer_id.as_str()), (1, ""));
    let mut capabilities = vec![
        agora_protocol::handshake::BOARD_EDIT_V1,
        agora_protocol::handshake::BOARD_HISTORY_V1,
        // ADR-0163: To do, Blocked and Reopen.
        agora_protocol::handshake::BOARD_STAGE_V1,
        // ADR-0195: a dependency in Review lets a task start, not finish.
        agora_protocol::handshake::BOARD_REVIEW_DEPS_V1,
        // ADR-0163 Amendment A: Mark done and Send to review.
        agora_protocol::handshake::BOARD_FINISH_V1,
        // ADR-0163 Amendment B (step 4): the hub passes a finish's signature on to a machine's own board.
        agora_protocol::handshake::BOARD_FINISH_SIGNED_V1,
        // ADR-0125 Amendment E: the words of a Return.
        agora_protocol::handshake::BOARD_REVIEW_NOTE_V1,
        // ADR-0155 (t-2125 slice 2b-3b): every window reads its boards' teams.
        agora_protocol::handshake::TEAM_V1,
        // ADR-0156 slice 2 (t-2155): every window may ask for a project's quota view and route advice.
        agora_protocol::handshake::QUOTA_VIEW_V1,
        // ADR-0161 (the hub step): every window is sent the agents' activity lines it may see.
        agora_protocol::handshake::AGENT_ACTIVITY_V1,
        // ADR-0100 Amendment A (t-4606): every window may ask for a fresh screen on a terminal it watches.
        agora_protocol::handshake::TERMINAL_REPAINT_V1,
        // ADR-0164 (t-5567): every window may use the encrypted clipboard of its signed-in devices.
        agora_protocol::handshake::CLIPBOARD_V1,
        // ADR-0164 Amendment B (t-10571): every window may take one clipboard item off every device.
        agora_protocol::handshake::CLIPBOARD_REMOVE_V1,
        // ADR-0039 Amendment F (t-6750): every window may ask whether a board of a project it holds could not be read.
        agora_protocol::handshake::BOARD_RECOVER_NOTICE_V1,
    ];
    // t-3741: the owner and members write in Team chat; a viewer does not.
    if w.person_role() != v1::PersonRole::Viewer {
        capabilities.push(agora_protocol::handshake::TEAM_CHAT_POST_V1);
        capabilities.push(agora_protocol::handshake::AGENT_ATTACH_V1);
    }
    if w.person_role() == v1::PersonRole::Owner {
        capabilities.push(agora_protocol::handshake::TEAM_SPECIALISTS_V1);
        // ADR-0185 step 14 (t-9230): pinned specialist flows, the unscoped owner's.
        capabilities.push(agora_protocol::handshake::FLOW_SPECIALISTS_V1);
        capabilities.push(agora_protocol::handshake::BOUND_PREVIEW_FEEDBACK_V1);
        // ADR-0192 (t-10593): the owner's message to every agent.
        capabilities.push(agora_protocol::handshake::MESH_BROADCAST_V1);
        capabilities.push(agora_protocol::handshake::BOARD_RECOVER_V1);
        capabilities.push(agora_protocol::handshake::QUOTA_SHARE_V1);
        // ADR-0156 slice 3 (t-3205 S9): handing a task on at its checkpoint.
        capabilities.push(agora_protocol::handshake::TASK_TRANSFER_V1);
        // ADR-0156 slice 3 (t-3205 S8b step 2d): and on the shared board, which the hub hands on itself.
        capabilities.push(agora_protocol::handshake::TASK_TRANSFER_SHARED_V1);
        // ADR-0155 slice 2 (t-2128): the leader's permission on the shared board, which the hub keeps itself.
        capabilities.push(agora_protocol::handshake::TEAM_LEADER_GIVE_V1);
        // ADR-0156 slice 3 (t-3205 S11c): and a leader's hand-on when a plan runs out, which the hub carries on the shared board.
        capabilities.push(agora_protocol::handshake::TEAM_MOVE_ON_QUOTA_V1);
        // ADR-0169 Amendment A (t-6269 S3d-5): a shared project's flow, which the hub runs itself.
        capabilities.push(agora_protocol::handshake::FLOW_V1);
        // ADR-0169 Amendment D (t-11088 c3): and several flows on it.
        capabilities.push(agora_protocol::handshake::FLOW_MANY_V1);
        // ADR-0125 Amendment C (t-6479): a shared board's Review on or off.
        capabilities.push(agora_protocol::handshake::TASK_REVIEW_SET_V1);
        // ADR-0019 Amendment C (t-5509 slice 2b): the known releases and keeping one.
        capabilities.push(agora_protocol::handshake::HUB_RELEASES_CHECK_V1);
        // ADR-0073 Amendment A (t-6196): naming a machine.
        capabilities.push(agora_protocol::handshake::NODE_RENAME_V1);
    }
    assert_eq!(w.capabilities, capabilities);
    assert!(w.server_time_ms > 0);
    assert_eq!(recv(c).await.kind, kinds::SNAPSHOT);
    w.person_role()
}

#[tokio::test]
async fn a_window_is_told_its_persons_role_first_and_a_role_change_reconnects_with_the_new_one() {
    use agora_hub::users::Role;
    let role = Arc::new(std::sync::Mutex::new(Role::Owner));
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Demotable(Arc::clone(&role))),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    // One connection per role, each told its own.
    for (r, want) in [
        (Role::Owner, v1::PersonRole::Owner),
        (Role::Member, v1::PersonRole::Member),
        (Role::Viewer, v1::PersonRole::Viewer),
    ] {
        *role.lock().unwrap() = r;
        let mut c = dial(addr, Some("good-token")).await;
        assert_eq!(welcomed(&mut c).await, want, "{r:?}");
    }
    // A member made a viewer while connected: the hub ends the connection (checked once a second, with no command sent), and the
    // next one says viewer. Then made the owner: the same, and owner.
    *role.lock().unwrap() = Role::Member;
    let mut c = dial(addr, Some("good-token")).await;
    assert_eq!(welcomed(&mut c).await, v1::PersonRole::Member);
    *role.lock().unwrap() = Role::Viewer;
    assert!(closed(&mut c).await);
    let mut c = dial(addr, Some("good-token")).await;
    assert_eq!(welcomed(&mut c).await, v1::PersonRole::Viewer);
    *role.lock().unwrap() = Role::Owner;
    assert!(closed(&mut c).await);
    let mut c = dial(addr, Some("good-token")).await;
    assert_eq!(welcomed(&mut c).await, v1::PersonRole::Owner);
}

#[tokio::test]
async fn a_hub_not_in_team_mode_tells_its_window_owner_and_a_node_is_told_no_role() {
    // `Tokens` answers `access` with the trait's default: the one person of a hub not in team mode.
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let mut c = dial(addr, Some("good-token")).await;
    assert_eq!(welcomed(&mut c).await, v1::PersonRole::Owner);

    let (mut node, _t) = node_conn(&st, "n1").await;
    let hello = v1::Hello {
        known_hub_epoch: 0,
        hub_record: None,
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: vec![],
        build: "t".into(),
        locale: None,
    };
    node.send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    let w = recv(&mut node).await;
    assert_eq!((w.stream_id, w.kind), (STREAM_CONTROL, kinds::WELCOME));
    let w = v1::Welcome::decode(w.payload.as_slice()).unwrap();
    assert_eq!(
        (w.person_role(), w.peer_id.as_str()),
        (v1::PersonRole::Unspecified, "n1")
    );
}

/// ADR-0106 Amendment A (t-6367): a window's first frame names the person it signed in as, by the id the hub writes into their own
/// Team chat posts; a hub not in team mode names its owner, and a node's `Welcome` names nobody.
#[tokio::test]
async fn a_window_is_told_who_it_signed_in_as_and_a_node_nobody() {
    let scoped = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Scoped),
        assets: None,
        sessions: None,
    });
    for (st, want) in [(scoped, "eda"), (state(None), "owner")] {
        let addr = start(Arc::clone(&st)).await;
        let mut c = dial(addr, Some("good-token")).await;
        c.send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        ))
        .await
        .unwrap();
        let first = tokio::time::timeout(Duration::from_secs(10), c.recv())
            .await
            .expect("timeout")
            .unwrap()
            .expect("closed");
        assert_eq!(
            (first.stream_id, first.kind),
            (STREAM_CONTROL, kinds::WELCOME)
        );
        let w = v1::Welcome::decode(first.payload.as_slice()).unwrap();
        assert_eq!(w.person_id, want);
    }
    let st = state(None);
    let (mut node, _t) = node_conn(&st, "n1").await;
    let hello = v1::Hello {
        known_hub_epoch: 0,
        hub_record: None,
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: vec![],
        build: "t".into(),
        locale: None,
    };
    node.send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    let w = recv(&mut node).await;
    assert_eq!((w.stream_id, w.kind), (STREAM_CONTROL, kinds::WELCOME));
    let w = v1::Welcome::decode(w.payload.as_slice()).unwrap();
    assert_eq!((w.person_id.as_str(), w.peer_id.as_str()), ("", "n1"));
}

/// A member who was granted one project (ADR-0049).
struct Scoped;

impl ClientAuth for Scoped {
    fn check(&self, token: &str) -> bool {
        token == "good-token"
    }
    fn access(&self, token: &str) -> Option<agora_hub::users::Access> {
        self.check(token).then(|| agora_hub::users::Access {
            role: agora_hub::users::Role::Member,
            user: "eda".into(),
            projects: Some(["n1/mine".to_string()].into()),
            session: String::new(),
            session_key: None,
        })
    }
}

fn started(id: &str, project: &str) -> Body {
    Body::AgentStarted(v1::AgentStarted {
        first_run_id: Vec::new(),
        start_grant_id: String::new(),
        parent_run_id: Vec::new(),
        resume_permission_reason: None,
        account_id: String::new(),
        confinement: String::new(),
        confinement_on_restart: String::new(),
        shared_items: Vec::new(),
        launch_settings: Vec::new(),
        run_id: Vec::new(),
        agent_id: id.into(),
        project_id: project.into(),
        node_id: "n1".into(),
        worktree_id: String::new(),
        kind: "shell".into(),
        level: 2,
        parent_agent_id: String::new(),
        same_process: false,
        launch_options: Vec::new(),
        skips_permissions: false,
        grant_id: String::new(),
        parent_node_id: String::new(),
        parent_node_agent_id: String::new(),
        kept: 0,
    })
}

fn working(id: &str) -> Body {
    Body::AgentStateChanged(v1::AgentStateChanged {
        agent_id: id.into(),
        state: v1::AgentState::Working as i32,
        reported: false,
    })
}

fn stop_of(id: &str, agent: &str) -> Frame {
    let req = v1::CommandRequest {
        request_id: id.into(),
        idempotency_key: String::new(),
        target_node: "n1".into(),
        command: Some(command_request::Command::AgentStop(v1::AgentStop {
            agent_id: agent.into(),
            stop_helpers: false,
        })),
    };
    f(STREAM_COMMANDS, 0, req.encode_to_vec())
}

#[tokio::test]
async fn a_member_never_receives_another_projects_snapshot_events_or_commands() {
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Scoped),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    // ADR-0069: the machine's executable is off its PATH, in a folder named after its user.
    let online_at = |path: &str| {
        Body::NodeOnline(v1::NodeOnline {
            missing_projects: Vec::new(),
            root_step_build: String::new(),
            root_step_command: String::new(),
            agent_namespaces: String::new(),
            agent_namespaces_fix: String::new(),
            release_target: String::new(),
            update_channel: String::new(),
            update_auto: String::new(),
            update_auto_off: String::new(),
            process_run_id: String::new(),
            node_id: "n1".into(),
            hostname: "h".into(),
            os: "linux".into(),
            build: "b".into(),
            binary: path.into(),
            retained_agent_runs: Vec::new(),
            confinement_sockets: String::new(),
            confinement_offline: String::new(),
        })
    };
    for (seq, body) in [
        (1, online_at("/home/eda/Downloads/agora")),
        (2, started("a1", "mine")),
        (3, started("a2", "theirs")),
    ] {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut node).await;
    }

    let mut client = dial(addr, Some("good-token")).await;
    // Asking to replay the log from the start must not replay anyone else's events: the answer is a cut snapshot.
    subscribe(
        &mut client,
        v1::Subscribe {
            after_pos: Some(0),
            ..Default::default()
        }
        .encode_to_vec(),
    )
    .await;
    let fr = recv(&mut client).await;
    assert_eq!(fr.kind, kinds::SNAPSHOT);
    let snap = v1::Snapshot::decode(fr.payload.as_slice()).unwrap();
    let agents: Vec<&str> = snap.agents.iter().map(|a| a.agent_id.as_str()).collect();
    assert_eq!(agents, ["n1/a1"], "{snap:?}");
    // Only the owner sees where the machine's user keeps it: a member gets the file name.
    assert_eq!(snap.nodes[0].binary, "agora");

    // Live: the other project's change is not sent, this one's is (and it is the next frame the client gets).
    for (seq, body) in [(4, working("a2")), (5, working("a1"))] {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut node).await;
    }
    let fr = recv(&mut client).await;
    assert_eq!(fr.kind, kinds::POSITIONED_EVENT);
    let ev = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
    let Some(Body::AgentStateChanged(e)) = ev.event.and_then(|e| e.body) else {
        panic!("expected a state change");
    };
    assert_eq!(e.agent_id, "a1");

    // Commands: the other project's agent and anything machine-wide are refused at the hub; their own goes through.
    for (id, frame) in [
        ("x1", stop_of("x1", "a2")),
        ("x2", routed("x2", "n1")), // AgentList across the machine
    ] {
        client.send(&frame).await.unwrap();
        let r = response(&mut client).await;
        assert_eq!(
            (r.request_id.as_str(), err_code(&r)),
            (id, "auth.forbidden")
        );
    }
    client.send(&stop_of("ok", "a1")).await.unwrap();
    let got = recv(&mut node).await;
    let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
    assert!(
        matches!(&forwarded.command, Some(command_request::Command::AgentStop(s)) if s.agent_id == "a1")
    );

    // A later start of the machine, live: shortened the same way.
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 6, online_at(r"C:\Users\eda\Downloads\agora.exe")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let binary = loop {
        let fr = recv(&mut client).await;
        if fr.kind != kinds::POSITIONED_EVENT {
            continue;
        }
        let ev = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
        if let Some(Body::NodeOnline(n)) = ev.event.and_then(|e| e.body) {
            break n.binary;
        }
    };
    assert_eq!(binary, "agora.exe");
}

/// ADR-0196 (B): the owner's `OpenUrlTake` goes to the agent's machine only when that machine agreed on `open_url.v1`. The answer, an
/// offer's full address, comes back to the window, and the hub keeps none of it: no audit row names it. A machine that did not agree
/// is never sent the take.
#[tokio::test]
async fn a_take_reaches_only_a_machine_that_agreed_and_the_hub_keeps_no_address() {
    let cap = agora_protocol::handshake::OPEN_URL_V1;
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![cap.to_string()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake_offering(&mut node, &[cap]).await;
    let (mut older, _t2) = node_conn(&st, "n2").await;
    handshake_offering(&mut older, &[]).await;
    for (n, conn) in [("n1", &mut node), ("n2", &mut older)] {
        conn.send(&f(STREAM_EVENTS, kinds::EVENT, event(n, 1, online(n))))
            .await
            .unwrap();
        next_ack(conn).await;
    }
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);

    const SECRET: &str = "QSECRET7";
    let url = format!("https://auth.example.com/authorize?state={SECRET}");
    let take = || {
        command_request::Command::OpenUrlTake(v1::OpenUrlTake {
            agent_id: "a1".into(),
            offer_id: "o-1".into(),
        })
    };
    let r = answered(
        &mut client,
        &mut node,
        "take",
        take(),
        command_ok::Result::OpenUrlTaken(v1::OpenUrlTaken { url: url.clone() }),
    )
    .await;
    assert_eq!(r.request_id, "take");
    assert!(
        matches!(&r.result, Some(command_response::Result::Ok(ok))
            if matches!(&ok.result, Some(command_ok::Result::OpenUrlTaken(t)) if t.url == url)),
        "{r:?}"
    );

    client
        .send(&command_frame("older", "n2", take()))
        .await
        .unwrap();
    let r = response(&mut client).await;
    assert_eq!(
        (r.request_id.as_str(), err_code(&r)),
        ("older", "protocol.capability_missing")
    );
    assert!(
        command_to_node(&mut older, Duration::from_millis(300))
            .await
            .is_none(),
        "a machine that did not agree is never sent a take"
    );

    // The answer was taken in (the router's count is back to none waiting); no audit row names the address, whoever it is written
    // for.
    until("the hub to take the answer in", || {
        st.hub.router().node_load() == (0, 0)
    })
    .await;
    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, None, 1000)
        .unwrap();
    assert!(
        !format!("{rows:?}").contains(SECRET),
        "an audit row names the address: {rows:?}"
    );
}

/// A request on the command stream, as a window sends it.
fn command_frame(id: &str, target: &str, command: command_request::Command) -> Frame {
    let req = v1::CommandRequest {
        request_id: id.into(),
        idempotency_key: String::new(),
        target_node: target.into(),
        command: Some(command),
    };
    f(STREAM_COMMANDS, 0, req.encode_to_vec())
}

/// Sends `command` from the window, answers it on the node with `answer`, and returns what the window then gets.
async fn answered(
    client: &mut Conn<TcpStream>,
    node: &mut Conn<TcpStream>,
    id: &str,
    command: command_request::Command,
    answer: command_ok::Result,
) -> v1::CommandResponse {
    client
        .send(&command_frame(id, "n1", command))
        .await
        .unwrap();
    let got = recv(node).await;
    let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
    node.send(&f(
        STREAM_COMMANDS,
        1,
        v1::CommandResponse {
            request_id: forwarded.request_id,
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(answer),
            })),
        }
        .encode_to_vec(),
    ))
    .await
    .unwrap();
    response(client).await
}

/// ADR-0049 Amendment A (#1049), through a real hub: a member granted `n1/mine` (`/srv/mine`) browses, chooses and starts in it; another
/// project's folder, a folder above it and an escape by `..` stop at the hub; a folder the machine really opened elsewhere (a link
/// inside the project) is refused in place of the machine's answer; the way up from the project's folder is left out.
#[tokio::test]
async fn a_member_browses_and_starts_only_inside_a_project_granted_on_that_machine() {
    let caps = || {
        vec![
            "directory.list".to_string(),
            "workspace.directory".to_string(),
        ]
    };
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: caps(),
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Scoped),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    let hello = v1::Hello {
        known_hub_epoch: 0,
        hub_record: None,
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: caps(),
        build: "t".into(),
        locale: None,
    };
    node.send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    assert_eq!(recv(&mut node).await.kind, kinds::WELCOME);
    node.send(&f(
        STREAM_CONTROL,
        kinds::RESUME,
        v1::Resume::default().encode_to_vec(),
    ))
    .await
    .unwrap();
    assert_eq!(recv(&mut node).await.kind, kinds::RESUME_OK);
    let checkout = |id: &str, project: &str, path: &str| {
        Body::CheckoutDiscovered(v1::CheckoutDiscovered {
            checkout_id: id.into(),
            node_id: "n1".into(),
            project_id: project.into(),
            path: path.into(),
        })
    };
    for (seq, body) in [
        (1, online("n1")),
        (2, checkout("c1", "mine", "/srv/mine")),
        (3, checkout("c2", "theirs", "/srv/theirs")),
    ] {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut node).await;
    }
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let list = |path: &str| {
        command_request::Command::DirectoryList(v1::DirectoryList {
            path: path.into(),
            authorization: None,
        })
    };
    let launch = |path: &str| {
        command_request::Command::AgentLaunch(v1::AgentLaunch {
            path: path.into(),
            project_id: "mine".into(),
            kind: "shell".into(),
            ..Default::default()
        })
    };
    // Refused at the hub, named by the command (#1044's role wording): the node hears nothing.
    for (id, command) in [
        ("x1", list("/srv/theirs")),
        ("x2", list("/srv")),
        ("x3", list("/srv/mine/../theirs")),
        ("x4", list("")),
        ("x5", launch("/srv/theirs")),
    ] {
        client
            .send(&command_frame(id, "n1", command))
            .await
            .unwrap();
        let r = response(&mut client).await;
        assert_eq!(
            (r.request_id.as_str(), err_code(&r)),
            (id, "auth.forbidden")
        );
        let Some(command_response::Result::Err(info)) = &r.result else {
            panic!("expected an error");
        };
        let action = if id == "x5" {
            "AgentLaunch"
        } else {
            "DirectoryList"
        };
        assert_eq!(
            info.params.get("action").and_then(|v| v.value.clone()),
            Some(v1::param_value::Value::Str(action.into())),
            "{info:?}"
        );
    }
    // Inside the project: forwarded, and the machine's answer is checked on its way back.
    let entries = |path: &str, parent: &str| {
        command_ok::Result::DirectoryEntries(v1::DirectoryEntries {
            path: path.into(),
            parent: parent.into(),
            entries: vec![v1::DirectoryEntry {
                name: "api".into(),
                is_git: false,
            }],
            truncated: false,
        })
    };
    let r = answered(
        &mut client,
        &mut node,
        "in",
        list("/srv/mine"),
        entries("/srv/mine", "/srv"),
    )
    .await;
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::DirectoryEntries(e)),
    })) = r.result
    else {
        panic!("expected the listing: {r:?}");
    };
    assert_eq!((e.path.as_str(), e.parent.as_str()), ("/srv/mine", ""));
    assert_eq!(e.entries.len(), 1);
    // `/srv/mine/out` is a link the machine followed to `/etc`: the member gets a refusal, not `/etc`'s folders.
    let r = answered(
        &mut client,
        &mut node,
        "link",
        list("/srv/mine/out"),
        entries("/etc", "/"),
    )
    .await;
    assert_eq!(
        (r.request_id.as_str(), err_code(&r)),
        ("link", "auth.forbidden")
    );
    let r = answered(
        &mut client,
        &mut node,
        "go",
        launch("/srv/mine/api"),
        command_ok::Result::AgentLaunch(v1::AgentLaunchResult {
            agent_id: "a1".into(),
            ..Default::default()
        }),
    )
    .await;
    assert!(
        matches!(r.result, Some(command_response::Result::Ok(_))),
        "{r:?}"
    );

    // The audit trail says how each ended, the refused answer too.
    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, Some("eda"), 100)
        .unwrap();
    let seen: Vec<(&str, &str)> = rows
        .iter()
        .map(|e| (e.action.as_str(), e.outcome.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            ("DirectoryList", "auth.forbidden"),
            ("DirectoryList", "auth.forbidden"),
            ("DirectoryList", "auth.forbidden"),
            ("DirectoryList", "auth.forbidden"),
            ("AgentLaunch", "auth.forbidden"),
            ("DirectoryList", "ok"),
            ("DirectoryList", "auth.forbidden"),
            ("AgentLaunch", "ok"),
        ]
    );
}

/// The next command the machine gets, answered with `answer`; returns what it was.
async fn node_answers(
    node: &mut Conn<TcpStream>,
    answer: command_ok::Result,
) -> command_request::Command {
    let got = recv(node).await;
    let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
    node.send(&f(
        STREAM_COMMANDS,
        1,
        v1::CommandResponse {
            request_id: forwarded.request_id,
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(answer),
            })),
        }
        .encode_to_vec(),
    ))
    .await
    .unwrap();
    forwarded.command.expect("a command")
}

/// t-3777 (ADR-0049), through a real hub: a member granted `n1/mine` gives a grant for its project and its agent, never
/// for the whole machine or another project; sees only those grants of the machine's list; and ends one only after the machine's own
/// list shows it is theirs (the machine ends a grant by its id alone), so another's grant, a helper's and a remote one stay.
/// t-3777: registers device `id` to `user` on the hub, signed with a fresh key, as a window does when it first signs in.
fn register_device(hub: &Hub, user: &str, id: &str) {
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let pair =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
    let public_key = pair.public_key().as_ref().to_vec();
    let (name, at) = ("Browser".to_string(), server::now_ms());
    let message = agora_hub::devices::register_message(id, &name, &public_key, at);
    let signature = pair.sign(&rng, &message).unwrap().as_ref().to_vec();
    let r = v1::DeviceRegister {
        device_id: id.into(),
        name,
        public_key,
        signed_at_ms: at,
        signature,
    };
    agora_hub::devices::Devices::new(hub.store())
        .register(user, &r, at)
        .unwrap();
}

#[tokio::test]
async fn a_member_gives_sees_and_ends_only_the_grants_of_its_own_projects() {
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Scoped),
        assets: None,
        sessions: None,
    });
    // eda's window, and the owner's phone, which signed a grant for eda's project too.
    register_device(&st.hub, "eda", "eda-laptop");
    register_device(&st.hub, "owner", "owner-phone");
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    let hello = v1::Hello {
        known_hub_epoch: 0,
        hub_record: None,
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: vec![],
        build: "t".into(),
        locale: None,
    };
    node.send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    assert_eq!(recv(&mut node).await.kind, kinds::WELCOME);
    node.send(&f(
        STREAM_CONTROL,
        kinds::RESUME,
        v1::Resume::default().encode_to_vec(),
    ))
    .await
    .unwrap();
    assert_eq!(recv(&mut node).await.kind, kinds::RESUME_OK);
    for (seq, body) in [
        (1, online("n1")),
        (2, started("a-mine", "mine")),
        (3, started("a-theirs", "theirs")),
    ] {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut node).await;
    }
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let create = |scope: &str| {
        command_request::Command::GrantCreate(v1::GrantCreate {
            grant_id: format!("g-{scope}"),
            scope: scope.into(),
            commands: vec!["terminal.input".into()],
            expires_at_ms: 1,
            signer_device_id: "eda-laptop".into(),
            signature: vec![1],
        })
    };
    let revoke = |id: &str| {
        command_request::Command::GrantRevoke(v1::GrantRevoke {
            grant_id: id.into(),
        })
    };
    let empty = || command_ok::Result::Empty(v1::Empty {});
    // Refused at the hub: the machine hears nothing.
    for (id, command) in [
        ("x1", create("node")),
        ("x2", create("project:theirs")),
        ("x3", create("agent:a-theirs")),
    ] {
        client
            .send(&command_frame(id, "n1", command))
            .await
            .unwrap();
        let r = response(&mut client).await;
        assert_eq!(
            (r.request_id.as_str(), err_code(&r)),
            (id, "auth.forbidden")
        );
    }
    for (id, scope) in [("c1", "project:mine"), ("c2", "agent:a-mine")] {
        let r = answered(&mut client, &mut node, id, create(scope), empty()).await;
        assert!(
            matches!(r.result, Some(command_response::Result::Ok(_))),
            "{r:?}"
        );
    }
    // The machine's list, as it would answer anyone; the member gets the grants they signed of it.
    let info = |id: &str, scope: &str| v1::GrantInfo {
        grant_id: id.into(),
        scope: scope.into(),
        commands: vec!["terminal.input".into()],
        expires_at_ms: 9,
        signer_device_id: "eda-laptop".into(),
        ..Default::default()
    };
    let owners = v1::GrantInfo {
        signer_device_id: "owner-phone".into(),
        ..info("g-owners", "project:mine")
    };
    let machine_list = || {
        let mut helper = info("approval-1", "agent:a-mine");
        helper.kind = "shell".into();
        helper.folder = "/srv/mine".into();
        command_ok::Result::GrantList(v1::GrantListResult {
            grants: vec![
                info("g-mine", "project:mine"),
                info("g-node", "node"),
                info("g-theirs", "project:theirs"),
                helper,
                owners.clone(),
            ],
            remote_grants: vec![v1::RemoteGrantInfo {
                grant_id: "r-1".into(),
                ..Default::default()
            }],
            start_grants: Vec::new(),
        })
    };
    let r = answered(
        &mut client,
        &mut node,
        "l1",
        command_request::Command::GrantList(v1::GrantList {}),
        machine_list(),
    )
    .await;
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::GrantList(l)),
    })) = r.result
    else {
        panic!("expected the grants: {r:?}");
    };
    let ids: Vec<&str> = l.grants.iter().map(|g| g.grant_id.as_str()).collect();
    assert_eq!(ids, ["g-mine"]);
    assert!(l.remote_grants.is_empty());
    // Ending another's grant (the owner's for this very project too), a helper's, a remote one or an unknown id: the hub reads the
    // machine's list, then refuses; the machine is never asked to end it (the next command it gets is the next list).
    for (id, grant) in [
        ("r1", "g-node"),
        ("r2", "g-theirs"),
        ("r3", "approval-1"),
        ("r4", "r-1"),
        ("r5", "missing"),
        ("r7", "g-owners"),
    ] {
        client
            .send(&command_frame(id, "n1", revoke(grant)))
            .await
            .unwrap();
        let asked = node_answers(&mut node, machine_list()).await;
        assert!(
            matches!(asked, command_request::Command::GrantList(_)),
            "{asked:?}"
        );
        let r = response(&mut client).await;
        assert_eq!(
            (r.request_id.as_str(), err_code(&r)),
            (id, "auth.forbidden"),
            "{grant}"
        );
    }
    // Their own: the list first, then the end itself, and the machine's answer to it reaches the member.
    client
        .send(&command_frame("r6", "n1", revoke("g-mine")))
        .await
        .unwrap();
    let asked = node_answers(&mut node, machine_list()).await;
    assert!(matches!(asked, command_request::Command::GrantList(_)));
    let asked = node_answers(&mut node, empty()).await;
    assert!(
        matches!(&asked, command_request::Command::GrantRevoke(g) if g.grant_id == "g-mine"),
        "{asked:?}"
    );
    let r = response(&mut client).await;
    assert_eq!(r.request_id, "r6");
    assert!(
        matches!(r.result, Some(command_response::Result::Ok(_))),
        "{r:?}"
    );
    // The audit trail says how each ended.
    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, Some("eda"), 100)
        .unwrap();
    let seen: Vec<(&str, &str)> = rows
        .iter()
        .map(|e| (e.action.as_str(), e.outcome.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            ("GrantCreate", "auth.forbidden"),
            ("GrantCreate", "auth.forbidden"),
            ("GrantCreate", "auth.forbidden"),
            ("GrantCreate", "ok"),
            ("GrantCreate", "ok"),
            ("GrantList", "ok"),
            ("GrantRevoke", "auth.forbidden"),
            ("GrantRevoke", "auth.forbidden"),
            ("GrantRevoke", "auth.forbidden"),
            ("GrantRevoke", "auth.forbidden"),
            ("GrantRevoke", "auth.forbidden"),
            ("GrantRevoke", "auth.forbidden"),
            ("GrantRevoke", "ok"),
        ]
    );
    // t-14077: the machine leaves while only its list was asked for. The end itself never left the hub, so nothing may have been done.
    client
        .send(&command_frame("r8", "n1", revoke("g-mine")))
        .await
        .unwrap();
    let asked = recv(&mut node).await;
    assert_eq!(asked.stream_id, STREAM_COMMANDS);
    drop(node);
    let r = response(&mut client).await;
    assert_eq!(
        (r.request_id.as_str(), err_code(&r), relayed(&r).as_deref()),
        ("r8", "node.offline", Some("false"))
    );
}

async fn get_audit(addr: std::net::SocketAddr, token: Option<&str>, query: &str) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let auth = token.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(format!("GET /api/audit{query} HTTP/1.1\r\nHost: x\r\n{auth}\r\n").as_bytes())
        .await
        .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let status = out[9..12].parse().unwrap();
    (
        status,
        out.split("\r\n\r\n").nth(1).unwrap_or("").to_string(),
    )
}

#[tokio::test]
async fn only_the_owner_can_read_the_audit_trail_over_http() {
    use agora_hub::signin::{HubSessions, SignIn};
    use agora_hub::users::{Role, Users};
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let sessions = Arc::new(HubSessions::new(Arc::clone(&hub)));
    let st = Arc::new(ServerState {
        hub: Arc::clone(&hub),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(HubSessionsAuth(Arc::clone(&sessions))),
        assets: None,
        sessions: Some(sessions),
    });
    let addr = start(st).await;
    let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
    let now = server::now_ms();
    let owner = signin
        .redeem(&signin.create_code(now).unwrap(), now)
        .unwrap();
    let eda = Users::new(hub.store())
        .add("Eda", Role::Viewer, now)
        .unwrap();
    let viewer = signin
        .redeem(&signin.create_code_for(Some(&eda.id), now).unwrap(), now)
        .unwrap();

    let audit = agora_hub::audit::Audit::new(hub.store());
    audit
        .record(
            now,
            "owner",
            "approval.decision.run",
            "machine",
            "allowed_once",
        )
        .unwrap();

    // No token and a made-up one are 401; a viewer is 403; the owner gets the rows (the sign-ins and the new person are in them).
    assert_eq!(get_audit(addr, None, "").await.0, 401);
    assert_eq!(get_audit(addr, Some("nope"), "").await.0, 401);
    assert_eq!(get_audit(addr, Some(&viewer), "").await.0, 403);
    let (status, body) = get_audit(addr, Some(&owner), "").await;
    assert_eq!(status, 200, "{body}");
    let rows: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
    let actions: Vec<&str> = rows.iter().map(|r| r["action"].as_str().unwrap()).collect();
    assert_eq!(
        actions,
        ["sign_in", "user.add", "sign_in", "approval.decision.run"]
    );
    assert_eq!(rows.last().unwrap()["outcome"], "allowed_once");
    assert_eq!(rows.last().unwrap()["node"], "machine");
    // Filtering by person and a limit; a malformed query is refused, not guessed at.
    let (_, body) = get_audit(addr, Some(&owner), "?who=eda").await;
    let rows: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
    assert_eq!(rows.len(), 1);
    let (_, body) = get_audit(addr, Some(&owner), "?limit=1").await;
    assert_eq!(
        serde_json::from_str::<Vec<serde_json::Value>>(&body)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(get_audit(addr, Some(&owner), "?bogus=1").await.0, 400);
    assert_eq!(get_audit(addr, Some(&owner), "?who=a%20b").await.0, 400);
    // F519062: a person's id keeps the letters of their name, and a window sends it percent-encoded; a broken escape is refused.
    let ayse = Users::new(hub.store())
        .add("Ayşe K.", Role::Viewer, now)
        .unwrap();
    assert_eq!(ayse.id, "ayşe-k");
    audit
        .record(now, &ayse.id, "AgentStop", "machine", "ok")
        .unwrap();
    let (status, body) = get_audit(addr, Some(&owner), "?who=ay%C5%9Fe-k").await;
    assert_eq!(status, 200, "{body}");
    let rows: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
    let who: Vec<&str> = rows.iter().map(|r| r["who"].as_str().unwrap()).collect();
    assert_eq!(who, ["ayşe-k"]);
    for broken in ["?who=ay%C5", "?who=a%zzb", "?who=a%2", "?who=a%+fb"] {
        assert_eq!(
            get_audit(addr, Some(&owner), broken).await.0,
            400,
            "{broken}"
        );
    }
}

async fn forget_agent(client: &mut Conn<TcpStream>, id: &str) -> v1::CommandResponse {
    let req = v1::CommandRequest {
        request_id: "f".into(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::AgentForget(v1::AgentForget {
            agent_id: id.into(),
        })),
    };
    client
        .send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
        .await
        .unwrap();
    response(client).await
}

#[tokio::test]
async fn a_closed_agent_is_forgotten_for_every_client_but_its_usage_still_counts() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    let bodies = vec![
        online("n1"),
        agent("n1", "a1"),
        Body::AgentUsageReported(v1::AgentUsageReported {
            agent_id: "a1".into(),
            model: "anthropic/claude-haiku-4-5".into(),
            input_tokens: 1_000,
            output_tokens: 2_000,
            ..Default::default()
        }),
    ];
    for (i, b) in bodies.into_iter().enumerate() {
        node.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("n1", i as u64 + 1, b),
        ))
        .await
        .unwrap();
        next_ack(&mut node).await;
    }
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    // It still runs: refused.
    let r = forget_agent(&mut client, "n1/a1").await;
    assert_eq!(err_code(&r), "agent.running");
    // The node says it exited; now the hub forgets it, and says so on the event stream.
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event(
            "n1",
            4,
            Body::AgentExited(v1::AgentExited {
                agent_id: "a1".into(),
                exit_code: 0,
                ..Default::default()
            }),
        ),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    assert_eq!(recv(&mut client).await.kind, kinds::POSITIONED_EVENT); // the exit
    let r = forget_agent(&mut client, "n1/a1").await;
    assert!(
        matches!(r.result, Some(command_response::Result::Ok(_))),
        "{r:?}"
    );
    let heard = recv(&mut client).await;
    let ev = v1::PositionedEvent::decode(heard.payload.as_slice())
        .unwrap()
        .event
        .unwrap();
    assert!(matches!(ev.body, Some(Body::AgentForgotten(ref e)) if e.agent_id == "n1/a1"));

    let missing = forget_agent(&mut client, "n1/missing").await;
    assert_eq!(err_code(&missing), "agent.not_found");

    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, None, 10)
        .unwrap();
    let rows: Vec<_> = rows.iter().filter(|r| r.action == "agent.forget").collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows.iter().map(|r| r.outcome.as_str()).collect::<Vec<_>>(),
        ["agent.running", "ok", "agent.not_found"]
    );
    println!("CONTROL OK: all three forget outcomes were recorded");
    let targets: Vec<_> = rows
        .iter()
        .map(|r| (r.node.as_str(), r.project_id.as_str(), r.agent_id.as_str()))
        .collect();
    let expected = [("n1", "p", "a1"), ("n1", "p", "a1"), ("n1", "", "missing")];
    if targets != expected {
        println!("EXPECTED: {expected:?}\nACTUAL: {targets:?}\nPROBLEM CONFIRMED");
    } else {
        println!("PROBLEM NOT REPRODUCED");
    }
    assert_eq!(targets, expected);

    // A client that arrives now no longer sees the agent, but the hub's usage still counts it.
    let mut later = dial(addr, Some("good-token")).await;
    subscribe(&mut later, v1::Subscribe::default().encode_to_vec()).await;
    let snap = recv(&mut later).await;
    assert_eq!(snap.kind, kinds::SNAPSHOT);
    let snapshot = v1::Snapshot::decode(snap.payload.as_slice()).unwrap();
    assert!(snapshot.agents.is_empty(), "{:?}", snapshot.agents);
    let req = v1::CommandRequest {
        request_id: "u".into(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::UsageReport(v1::UsageReport {})),
    };
    later
        .send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
        .await
        .unwrap();
    let r = response(&mut later).await;
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::UsageReport(report)),
    })) = r.result
    else {
        panic!("not a usage report: {r:?}");
    };
    assert_eq!(
        report.agents.len(),
        1,
        "a forgotten agent's tokens still count"
    );
}

/// ADR-0108: a node's handshake offering `caps`.
async fn handshake_offering(c: &mut Conn<TcpStream>, caps: &[&str]) {
    let hello = v1::Hello {
        known_hub_epoch: 0,
        hub_record: None,
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: caps.iter().map(|c| (*c).to_string()).collect(),
        build: "t".into(),
        locale: None,
    };
    c.send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    assert_eq!(recv(c).await.kind, kinds::WELCOME);
    c.send(&f(
        STREAM_CONTROL,
        kinds::RESUME,
        v1::Resume::default().encode_to_vec(),
    ))
    .await
    .unwrap();
    assert_eq!(recv(c).await.kind, kinds::RESUME_OK);
}

/// The next command the hub sends the node, or `None` when none comes within `wait`.
async fn command_to_node(c: &mut Conn<TcpStream>, wait: Duration) -> Option<v1::CommandRequest> {
    let end = tokio::time::Instant::now() + wait;
    loop {
        let left = end.saturating_duration_since(tokio::time::Instant::now());
        let fr = match tokio::time::timeout(left, c.recv()).await {
            Ok(Ok(Some(fr))) => fr,
            _ => return None,
        };
        if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 0) {
            return Some(v1::CommandRequest::decode(fr.payload.as_slice()).unwrap());
        }
    }
}

/// A client's forget and the hub's answer, past the events the client hears meanwhile.
async fn forget_answer(client: &mut Conn<TcpStream>, id: &str) -> v1::CommandResponse {
    let req = v1::CommandRequest {
        request_id: format!("forget-{id}"),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(command_request::Command::AgentForget(v1::AgentForget {
            agent_id: id.into(),
        })),
    };
    client
        .send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
        .await
        .unwrap();
    loop {
        let fr = recv(client).await;
        if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
            return v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
        }
    }
}

async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = tokio::time::Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(
            tokio::time::Instant::now() < end,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// ADR-0108: a forget of a closed agent whose machine is offline is owed to it; when it connects it is sent the forget (the node's own
/// id), again on the next connection if this one ends before it answers, and once it answers nothing is owed. A machine that does not
/// offer `agent.forget.local` is never sent one.
#[tokio::test]
async fn a_forget_reaches_a_capable_node_when_it_connects_and_is_owed_until_it_answers() {
    const CAP: &str = "agent.forget.local";
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![CAP.into()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    // Each machine ran an agent that has ended, then went away.
    for (node, offers) in [("n1", true), ("n2", false)] {
        let (mut conn, task) = node_conn(&st, node).await;
        handshake_offering(&mut conn, if offers { &[CAP] } else { &[] }).await;
        let exited = Body::AgentExited(v1::AgentExited {
            agent_id: "agent-3".into(),
            exit_code: 0,
            ..Default::default()
        });
        for (i, b) in [online(node), agent(node, "agent-3"), exited]
            .into_iter()
            .enumerate()
        {
            conn.send(&f(
                STREAM_EVENTS,
                kinds::EVENT,
                event(node, i as u64 + 1, b),
            ))
            .await
            .unwrap();
            next_ack(&mut conn).await;
        }
        drop(conn);
        let _ = task.await;
        until("the machine to leave", || {
            !st.hub.router().is_connected(node)
        })
        .await;
    }
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    for id in ["n1/agent-3", "n2/agent-3"] {
        let r = forget_answer(&mut client, id).await;
        assert!(
            matches!(r.result, Some(command_response::Result::Ok(_))),
            "{r:?}"
        );
    }
    assert_eq!(st.hub.forgets().pending("n1"), vec!["agent-3"]);
    assert_eq!(st.hub.forgets().pending("n2"), vec!["agent-3"]);

    // n1 connects and is sent the forget; its connection ends before it answers: still owed.
    let (mut n1, task) = node_conn(&st, "n1").await;
    handshake_offering(&mut n1, &[CAP]).await;
    let sent = command_to_node(&mut n1, Duration::from_secs(10))
        .await
        .unwrap();
    assert!(matches!(
        sent.command,
        Some(command_request::Command::AgentForget(ref f)) if f.agent_id == "agent-3"
    ));
    drop(n1);
    let _ = task.await;
    until("n1 to leave", || !st.hub.router().is_connected("n1")).await;
    assert_eq!(st.hub.forgets().pending("n1"), vec!["agent-3"]);

    // Again on the next connection; this time it answers (here: refused, the agent runs there), and nothing is owed any more.
    let (mut n1, _task) = node_conn(&st, "n1").await;
    handshake_offering(&mut n1, &[CAP]).await;
    let sent = command_to_node(&mut n1, Duration::from_secs(10))
        .await
        .unwrap();
    assert!(matches!(
        sent.command,
        Some(command_request::Command::AgentForget(_))
    ));
    let answer = v1::CommandResponse {
        request_id: sent.request_id,
        result: Some(command_response::Result::Err(
            agora_protocol::Error::new(agora_protocol::ErrorCode::AgentRunning)
                .with("agent_id", "agent-3")
                .to_info(),
        )),
    };
    n1.send(&f(STREAM_COMMANDS, 1, answer.encode_to_vec()))
        .await
        .unwrap();
    until("the answer to settle the forget", || {
        st.hub.forgets().pending("n1").is_empty()
    })
    .await;

    // A forget while it is connected goes at once, and an `ok` settles it. Another machine that offers the capability and is
    // connected is sent nothing: the forget goes to the agent's own machine only.
    let (mut n3, _t3) = node_conn(&st, "n3").await;
    handshake_offering(&mut n3, &[CAP]).await;
    let r = forget_answer(&mut client, "n1/agent-3").await;
    assert!(
        matches!(r.result, Some(command_response::Result::Ok(_))),
        "{r:?}"
    );
    let sent = command_to_node(&mut n1, Duration::from_secs(10))
        .await
        .unwrap();
    assert!(matches!(
        sent.command,
        Some(command_request::Command::AgentForget(_))
    ));
    let ok = v1::CommandResponse {
        request_id: sent.request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::Empty(v1::Empty {})),
        })),
    };
    n1.send(&f(STREAM_COMMANDS, 1, ok.encode_to_vec()))
        .await
        .unwrap();
    until("the ok to settle the forget", || {
        st.hub.forgets().pending("n1").is_empty()
    })
    .await;
    assert!(command_to_node(&mut n3, Duration::from_millis(500))
        .await
        .is_none());
    assert!(st.hub.forgets().pending("n3").is_empty());
    // Each answer is in the audit trail under the hub's own id: its outcome the bare code, the agent and its project in their columns.
    let rows: Vec<(String, String, String, String)> = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, Some(agora_hub::ca::RESERVED_HUB_ID), 100)
        .unwrap()
        .into_iter()
        .filter(|e| e.action == "agent.forget.local")
        .map(|e| (e.node, e.outcome, e.agent_id, e.project_id))
        .collect();
    let row = |outcome: &str| {
        (
            "n1".to_string(),
            outcome.to_string(),
            "agent-3".to_string(),
            "p".to_string(),
        )
    };
    assert_eq!(rows, vec![row("agent.running"), row("ok")]);

    // n2 does not offer the capability: it is never sent the forget, which stays owed.
    let (mut n2, _t2) = node_conn(&st, "n2").await;
    handshake_offering(&mut n2, &[]).await;
    assert!(command_to_node(&mut n2, Duration::from_millis(500))
        .await
        .is_none());
    assert_eq!(st.hub.forgets().pending("n2"), vec!["agent-3"]);
}

const FORGET_CAP: &str = "agent.forget.local";

/// A hub that offers `agent.forget.local`, on `store`.
fn forget_state(store: SqliteStore) -> Arc<ServerState> {
    Arc::new(ServerState {
        hub: Arc::new(Hub::open(store).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![FORGET_CAP.into()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: None,
        sessions: None,
    })
}

/// `n1` ran `agents`, which ended, and went away; then the person forgot them: each is owed to `n1`.
async fn forgets_owed_while_away(st: &Arc<ServerState>, agents: &[&str]) {
    let (mut conn, task) = node_conn(st, "n1").await;
    handshake_offering(&mut conn, &[FORGET_CAP]).await;
    let mut bodies = vec![online("n1")];
    for a in agents {
        bodies.push(agent("n1", a));
        bodies.push(Body::AgentExited(v1::AgentExited {
            agent_id: (*a).into(),
            exit_code: 0,
            ..Default::default()
        }));
    }
    for (i, b) in bodies.into_iter().enumerate() {
        conn.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("n1", i as u64 + 1, b),
        ))
        .await
        .unwrap();
        next_ack(&mut conn).await;
    }
    drop(conn);
    let _ = task.await;
    until("n1 to leave", || !st.hub.router().is_connected("n1")).await;
    for a in agents {
        st.hub.forget_agent(&format!("n1/{a}"), 100).unwrap();
    }
    assert_eq!(st.hub.forgets().pending("n1"), agents.to_vec());
}

/// `n1` connects offering `agent.forget.local` and is sent the forget of `agent`.
async fn forget_sent(
    st: &Arc<ServerState>,
    agent: &str,
) -> (
    Conn<TcpStream>,
    tokio::task::JoinHandle<()>,
    v1::CommandRequest,
) {
    let (mut conn, task) = node_conn(st, "n1").await;
    handshake_offering(&mut conn, &[FORGET_CAP]).await;
    let sent = command_to_node(&mut conn, Duration::from_secs(10))
        .await
        .expect("the forget is sent after the Welcome");
    assert!(
        matches!(sent.command, Some(command_request::Command::AgentForget(ref f)) if f.agent_id == agent),
        "{sent:?}"
    );
    (conn, task, sent)
}

/// The node answers `sent` with `code` (`None`: `ok`), and the hub has taken the answer in (its audit row is written).
async fn answer_forget(
    st: &Arc<ServerState>,
    conn: &mut Conn<TcpStream>,
    sent: v1::CommandRequest,
    code: Option<agora_protocol::ErrorCode>,
) {
    let rows = || {
        agora_hub::audit::Audit::new(st.hub.store())
            .list(0, Some(agora_hub::ca::RESERVED_HUB_ID), 1000)
            .unwrap()
            .into_iter()
            .filter(|e| e.action == "agent.forget.local")
            .count()
    };
    let before = rows();
    let result = match code {
        None => command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::Empty(v1::Empty {})),
        }),
        Some(c) => command_response::Result::Err(
            agora_protocol::Error::new(c)
                .with("node_id", "n1")
                .to_info(),
        ),
    };
    let answer = v1::CommandResponse {
        request_id: sent.request_id,
        result: Some(result),
    };
    conn.send(&f(STREAM_COMMANDS, 1, answer.encode_to_vec()))
        .await
        .unwrap();
    until("the hub to take the answer in", || rows() > before).await;
}

async fn leave(st: &Arc<ServerState>, conn: Conn<TcpStream>, task: tokio::task::JoinHandle<()>) {
    drop(conn);
    let _ = task.await;
    until("n1 to leave", || !st.hub.router().is_connected("n1")).await;
}

/// ADR-0108 amendment A: an answer that says the node could not decide now (`node.offline` from a stopping node, `node.timeout`,
/// `internal`) keeps the forget, which is sent again after the node's next `Welcome`; an `ok` then settles it. A stopping node's
/// `node.offline` also ends this connection's round: the forgets behind it wait for the next one.
#[tokio::test]
async fn a_forget_answered_with_a_passing_failure_is_kept_and_sent_again_after_the_next_welcome() {
    use agora_protocol::ErrorCode;
    for code in [
        ErrorCode::NodeOffline,
        ErrorCode::NodeTimeout,
        ErrorCode::Internal,
    ] {
        let st = forget_state(SqliteStore::open_in_memory().unwrap());
        forgets_owed_while_away(&st, &["agent-3", "agent-4"]).await;
        let (mut conn, task, sent) = forget_sent(&st, "agent-3").await;
        answer_forget(&st, &mut conn, sent, Some(code.clone())).await;
        if code == ErrorCode::NodeOffline {
            assert!(
                command_to_node(&mut conn, Duration::from_millis(500))
                    .await
                    .is_none(),
                "a stopping node is sent no more forgets"
            );
        } else {
            // Another passing failure does not end the round: the next forget goes on this connection (and is settled).
            let sent = command_to_node(&mut conn, Duration::from_secs(10))
                .await
                .unwrap();
            answer_forget(&st, &mut conn, sent, None).await;
        }
        let kept = if code == ErrorCode::NodeOffline {
            vec!["agent-3", "agent-4"]
        } else {
            vec!["agent-3"]
        };
        assert_eq!(st.hub.forgets().pending("n1"), kept, "{code:?}");
        leave(&st, conn, task).await;
        assert_eq!(st.hub.forgets().pending("n1"), kept, "{code:?}");

        // The next connection is sent it again, and an `ok` settles it.
        let (mut conn, _task, sent) = forget_sent(&st, "agent-3").await;
        answer_forget(&st, &mut conn, sent, None).await;
        if code == ErrorCode::NodeOffline {
            let sent = command_to_node(&mut conn, Duration::from_secs(10))
                .await
                .unwrap();
            answer_forget(&st, &mut conn, sent, None).await;
        }
        assert!(st.hub.forgets().pending("n1").is_empty(), "{code:?}");
    }
}

/// ADR-0108 amendment A: an answer that says the node decided drops the forget at once, as before.
#[tokio::test]
async fn a_forget_answered_with_a_decision_is_dropped() {
    use agora_protocol::ErrorCode;
    for code in [
        None,
        Some(ErrorCode::AgentRunning),
        Some(ErrorCode::ProtocolInvalidMessage),
        Some(ErrorCode::ApprovalGrantRequired),
        Some(ErrorCode::NodePolicyDenied),
    ] {
        let st = forget_state(SqliteStore::open_in_memory().unwrap());
        forgets_owed_while_away(&st, &["agent-3"]).await;
        let (mut conn, task, sent) = forget_sent(&st, "agent-3").await;
        answer_forget(&st, &mut conn, sent, code.clone()).await;
        assert!(st.hub.forgets().pending("n1").is_empty(), "{code:?}");
        leave(&st, conn, task).await;
        let (mut conn, _task) = node_conn(&st, "n1").await;
        handshake_offering(&mut conn, &[FORGET_CAP]).await;
        assert!(
            command_to_node(&mut conn, Duration::from_millis(500))
                .await
                .is_none(),
            "{code:?}"
        );
    }
}

/// ADR-0108 amendment A: a node that keeps answering `internal` is not sent the same forget for ever: after the fifth such answer
/// (`forgets::MAX_TRANSIENT`) it is dropped (retention removes the files, as for a forget past the 1000 bound).
#[tokio::test]
async fn a_forget_that_keeps_failing_is_dropped_after_five_passing_failures() {
    let st = forget_state(SqliteStore::open_in_memory().unwrap());
    forgets_owed_while_away(&st, &["agent-3"]).await;
    for i in 1..=agora_hub::forgets::MAX_TRANSIENT {
        let (mut conn, task, sent) = forget_sent(&st, "agent-3").await;
        answer_forget(
            &st,
            &mut conn,
            sent,
            Some(agora_protocol::ErrorCode::Internal),
        )
        .await;
        leave(&st, conn, task).await;
        let left: Vec<&str> = if i < agora_hub::forgets::MAX_TRANSIENT {
            vec!["agent-3"]
        } else {
            vec![]
        };
        assert_eq!(st.hub.forgets().pending("n1"), left, "after {i}");
    }
    let (mut conn, _task) = node_conn(&st, "n1").await;
    handshake_offering(&mut conn, &[FORGET_CAP]).await;
    assert!(command_to_node(&mut conn, Duration::from_millis(500))
        .await
        .is_none());
    // The person forgets it again: it is owed afresh.
    st.hub.forget_agent("n1/agent-3", 200).unwrap();
    assert_eq!(st.hub.forgets().pending("n1"), vec!["agent-3"]);
}

/// ADR-0108 amendment A: a connection that ends before the node answers keeps the forget and does not count (the node may never have
/// received it): after three such ends it is still stored as a plain id, and it still takes `MAX_TRANSIENT` passing failures to drop.
#[tokio::test]
async fn a_connection_lost_before_the_answer_keeps_the_forget_uncounted() {
    let st = forget_state(SqliteStore::open_in_memory().unwrap());
    forgets_owed_while_away(&st, &["agent-3"]).await;
    for _ in 0..3 {
        let (conn, task, _sent) = forget_sent(&st, "agent-3").await;
        leave(&st, conn, task).await;
        assert_eq!(st.hub.forgets().pending("n1"), vec!["agent-3"]);
    }
    let stored = st.hub.store().setting("forget.n1").unwrap().unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&stored).unwrap(),
        serde_json::json!(["agent-3"]),
        "no passing failure counted"
    );
    for i in 1..=agora_hub::forgets::MAX_TRANSIENT {
        let (mut conn, task, sent) = forget_sent(&st, "agent-3").await;
        answer_forget(
            &st,
            &mut conn,
            sent,
            Some(agora_protocol::ErrorCode::Internal),
        )
        .await;
        leave(&st, conn, task).await;
        assert_eq!(
            st.hub.forgets().pending("n1").is_empty(),
            i == agora_hub::forgets::MAX_TRANSIENT,
            "after {i}"
        );
    }
}

/// ADR-0108 amendment A: a kept forget, and how many passing failures it has had, survive a hub restart.
#[tokio::test]
async fn a_kept_forget_and_its_failures_survive_a_hub_restart() {
    let path =
        std::env::temp_dir().join(format!("agora-hub-forget-kept-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    {
        let st = forget_state(SqliteStore::open(&path).unwrap());
        forgets_owed_while_away(&st, &["agent-3"]).await;
        for _ in 0..4 {
            let (mut conn, task, sent) = forget_sent(&st, "agent-3").await;
            answer_forget(
                &st,
                &mut conn,
                sent,
                Some(agora_protocol::ErrorCode::NodeTimeout),
            )
            .await;
            leave(&st, conn, task).await;
        }
        assert_eq!(st.hub.forgets().pending("n1"), vec!["agent-3"]);
    }
    // A new hub on the same store: still owed, and sent after the Welcome; one more passing failure reaches the bound.
    let st = forget_state(SqliteStore::open(&path).unwrap());
    assert_eq!(st.hub.forgets().pending("n1"), vec!["agent-3"]);
    let (mut conn, task, sent) = forget_sent(&st, "agent-3").await;
    answer_forget(
        &st,
        &mut conn,
        sent,
        Some(agora_protocol::ErrorCode::Internal),
    )
    .await;
    leave(&st, conn, task).await;
    assert!(st.hub.forgets().pending("n1").is_empty());
    drop(st);
    let _ = std::fs::remove_file(&path);
}

/// The audit outcome of the newest `AgentList` row, once it is no longer `sent` (or `sent` after `wait`).
async fn agent_list_outcome(st: &ServerState, wait: Duration) -> String {
    let end = tokio::time::Instant::now() + wait;
    loop {
        let rows = agora_hub::audit::Audit::new(st.hub.store())
            .list(0, None, 100)
            .unwrap();
        let outcome = rows
            .iter()
            .rev()
            .find(|r| r.action == "AgentList")
            .map(|r| r.outcome.clone())
            .unwrap_or_default();
        if outcome != "sent" || tokio::time::Instant::now() >= end {
            return outcome;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_command_whose_client_left_still_gets_its_outcome_in_the_audit_trail() {
    // L17: a client that leaves (a page reload, a closed tab) while its command is on its way left the audit row `sent` for good,
    // although the node carried the command out. The row now says how it really ended.
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    for (node_id, answers) in [("n1", true), ("n2", false)] {
        let (mut node, task) = node_conn(&st, node_id).await;
        handshake(&mut node).await;
        node.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event(node_id, 1, online(node_id)),
        ))
        .await
        .unwrap();
        next_ack(&mut node).await;
        let mut client = dial(addr, Some("good-token")).await;
        subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
        assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
        client.send(&routed("gone", node_id)).await.unwrap();
        let got = recv(&mut node).await;
        let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
        drop(client); // the client leaves before the answer
        tokio::time::sleep(Duration::from_millis(200)).await;
        if answers {
            // The node answers after the client left: the command happened.
            let answer = v1::CommandResponse {
                request_id: forwarded.request_id,
                result: Some(command_response::Result::Ok(v1::CommandOk {
                    result: Some(command_ok::Result::AgentList(v1::AgentListResult::default())),
                })),
            };
            node.send(&f(STREAM_COMMANDS, 1, answer.encode_to_vec()))
                .await
                .unwrap();
            assert_eq!(agent_list_outcome(&st, Duration::from_secs(10)).await, "ok");
        } else {
            // The node leaves too, without answering.
            drop(node);
            let _ = task.await;
            assert_eq!(
                agent_list_outcome(&st, Duration::from_secs(10)).await,
                "node.offline"
            );
        }
    }
}

#[tokio::test]
async fn a_command_whose_session_ended_still_gets_its_outcome_in_the_audit_trail() {
    // Sign-out, expiry or a revoked session ends the client's connection from the hub's side (macos's review of L17): the command
    // the node is still carrying out gets its outcome in the audit trail all the same.
    std::env::set_var("AGORA_RECHECK_MS", "100");
    let valid = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Switch(Arc::clone(&valid))),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _task) = node_conn(&st, "n3").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n3", 1, online("n3")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let mut client = dial(addr, Some("any")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    client.send(&routed("revoked", "n3")).await.unwrap();
    let got = recv(&mut node).await;
    let forwarded = v1::CommandRequest::decode(got.payload.as_slice()).unwrap();
    valid.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(closed(&mut client).await);
    let answer = v1::CommandResponse {
        request_id: forwarded.request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::AgentList(v1::AgentListResult::default())),
        })),
    };
    node.send(&f(STREAM_COMMANDS, 1, answer.encode_to_vec()))
        .await
        .unwrap();
    assert_eq!(agent_list_outcome(&st, Duration::from_secs(10)).await, "ok");
}

#[tokio::test]
async fn audit_records_the_routed_project_agent_and_device_outcome() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _task) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    for (i, body) in [
        online("n1"),
        Body::AgentStarted(v1::AgentStarted {
            agent_id: "a1".into(),
            node_id: "n1".into(),
            project_id: "p1".into(),
            ..Default::default()
        }),
        Body::ApprovalRequested(v1::ApprovalRequested {
            approval_id: "ap1".into(),
            agent_id: "a1".into(),
            action: "review".into(),
            ..Default::default()
        }),
    ]
    .into_iter()
    .enumerate()
    {
        node.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("n1", (i + 1) as u64, body),
        ))
        .await
        .unwrap();
        next_ack(&mut node).await;
    }

    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    for (i, accepted) in [false, true, true].into_iter().enumerate() {
        let req = v1::CommandRequest {
            request_id: format!("req-{i}"),
            target_node: "n1".into(),
            idempotency_key: if i == 2 {
                "cached-key".into()
            } else {
                String::new()
            },
            command: Some(command_request::Command::ApprovalResolve(
                v1::ApprovalResolve {
                    approval_id: "ap1".into(),
                    signer_device_id: format!("device-{i}"),
                    ..Default::default()
                },
            )),
        };
        client
            .send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
            .await
            .unwrap();
        let msg = recv(&mut node).await;
        let routed = v1::CommandRequest::decode(msg.payload.as_slice()).unwrap();
        let result = if accepted {
            command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::Empty(v1::Empty {})),
            })
        } else {
            command_response::Result::Err(v1::ErrorInfo {
                code: "approval.signature_invalid".into(),
                ..Default::default()
            })
        };
        let response = v1::CommandResponse {
            request_id: routed.request_id,
            result: Some(result),
        };
        node.send(&f(STREAM_COMMANDS, 1, response.encode_to_vec()))
            .await
            .unwrap();
        assert_eq!(self::response(&mut client).await.request_id, req.request_id);
    }
    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, None, 10)
        .unwrap();
    let rows: Vec<_> = rows
        .iter()
        .filter(|r| r.action == "ApprovalResolve")
        .map(agora_hub::audit::json_value)
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["outcome"], "approval.signature_invalid");
    assert_eq!(rows[1]["outcome"], "ok");
    assert_eq!(rows[2]["outcome"], "ok");
    println!("CONTROL OK: the routed outcomes appear in the audit");
    if rows[1]["project_id"].is_null() {
        println!("PROBLEM CONFIRMED: project, agent and signing device missing from {rows:?}");
    }
    for row in &rows {
        assert_eq!(row["project_id"], "p1");
        assert_eq!(row["agent_id"], "a1");
    }
    assert_eq!(rows[0]["requested_device_id"], "device-0");
    assert_eq!(rows[0]["signer_device_id"], "");
    assert_eq!(rows[1]["requested_device_id"], "device-1");
    assert_eq!(rows[1]["signer_device_id"], "device-1");
    assert_eq!(rows[2]["requested_device_id"], "device-2");
    assert_eq!(rows[2]["signer_device_id"], "");
}

/// ADR-0058: a mode or model switch is never sent to a node that cannot do it, and every switch, refused or sent, is in the audit
/// trail.
#[tokio::test]
async fn a_model_switch_for_a_node_without_it_is_refused_and_audited() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 1, online("n1")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    for (id, command) in [
        (
            "m1",
            command_request::Command::AgentSetModel(v1::AgentSetModel {
                agent_id: "agent-1".into(),
                model: "fake/model-2".into(),
            }),
        ),
        (
            "m2",
            command_request::Command::AgentSetMode(v1::AgentSetMode {
                agent_id: "agent-1".into(),
                mode: "plan".into(),
            }),
        ),
    ] {
        let req = v1::CommandRequest {
            request_id: id.into(),
            idempotency_key: String::new(),
            target_node: "n1".into(),
            command: Some(command),
        };
        client
            .send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
            .await
            .unwrap();
        let r = response(&mut client).await;
        assert_eq!(
            (r.request_id.as_str(), err_code(&r)),
            (id, "protocol.capability_missing")
        );
    }
    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, None, 100)
        .unwrap();
    let seen: Vec<(&str, &str, &str)> = rows
        .iter()
        .map(|e| (e.action.as_str(), e.node.as_str(), e.outcome.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            ("AgentSetModel", "n1", "protocol.capability_missing"),
            ("AgentSetMode", "n1", "protocol.capability_missing"),
        ]
    );
}

/// Like [`node_conn`], with a short silence deadline (the hub's own is `server::NODE_SILENCE`).
async fn node_conn_within(
    state: &Arc<ServerState>,
    node: &'static str,
    silence: Duration,
) -> (Conn<TcpStream>, tokio::task::JoinHandle<bool>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let st = Arc::clone(state);
    let task = tokio::spawn(async move {
        let (s, _) = l.accept().await.unwrap();
        let (conn, _) = ws::accept_with_token(s).await.unwrap();
        matches!(
            server::serve_node_within(conn, node, &st.hub, &st.support, silence).await,
            Err(server::ServeError::Silent)
        )
    });
    (dial(addr, None).await, task)
}

#[tokio::test]
async fn a_node_that_goes_silent_on_an_open_connection_is_closed_and_unreachable_for_commands() {
    let st = state(None);
    let silence = Duration::from_millis(400);
    let (mut c, task) = node_conn_within(&st, "laptop", silence).await;
    let from = handshake(&mut c).await.from_seq;
    c.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("laptop", from, online("laptop")),
    ))
    .await
    .unwrap();
    assert_eq!(next_ack(&mut c).await, from);
    // The hub still answers a ping.
    c.send(&f(STREAM_CONTROL, kinds::PING, b"x".to_vec()))
        .await
        .unwrap();
    let pong = recv(&mut c).await;
    assert_eq!(
        (pong.stream_id, pong.kind, pong.payload.as_slice()),
        (STREAM_CONTROL, kinds::PONG, b"x".as_slice())
    );
    assert!(st.hub.view().0.nodes["laptop"].online);
    // Then nothing: the node froze, but the connection stays open.
    let started = std::time::Instant::now();
    let silent = tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("the hub must end a silent connection")
        .unwrap();
    assert!(silent, "ended for silence");
    assert!(started.elapsed() >= silence / 2);
    // Commands to it fail at once with `node.offline`, and the connection is closed so it dials again as soon as it runs.
    assert!(!st.hub.router().is_connected("laptop"));
    assert!(closed(&mut c).await, "the hub closed the silent connection");
    // ADR-0070: recorded offline as silent, with when it was last heard (the ping, before the silence began).
    let view = st.hub.view().0;
    assert!(!view.nodes["laptop"].online);
    assert_eq!(
        links(&st, "laptop").last().copied(),
        Some((false, v1::NodeLinkReason::Silent, 1))
    );
    let heard = view.nodes["laptop"].last_event_ms;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert!(
        heard <= now.saturating_sub(silence.as_millis() as u64 / 2) && heard + 10_000 > now,
        "last seen {heard} is about when the ping arrived (now {now})"
    );
}

#[tokio::test]
async fn an_idle_node_that_pings_is_never_dropped() {
    // A quarter of the deadline between pings. The deadline is wide enough that a loaded CI runner pausing this test cannot reach
    // it; the ratio is what the test is about.
    idle_node_pinging_every(Duration::from_millis(1600), 4, 6).await;
}

/// ADR-0070 compatibility: a node from before it pings every 15 s against the hub's 25 s deadline (3/5 of it). It is never dropped.
#[tokio::test]
async fn an_old_node_that_pings_every_15_s_is_never_dropped() {
    // 15/25 of the deadline between pings. A 500 ms deadline left 200 ms of slack, which loaded macOS runners used up (the hub
    // closed the link for silence); 2 s leaves 800 ms at the same ratio.
    let silence = Duration::from_millis(2000);
    idle_node_pinging_every(silence, 0, 4).await;
}

/// An idle node that only pings, every `silence / quarters` (or every 3/5 of it when `quarters` is 0), `pings` times.
async fn idle_node_pinging_every(silence: Duration, quarters: u32, pings: u32) {
    let every = if quarters == 0 {
        silence * 3 / 5
    } else {
        silence / quarters
    };
    let st = state(None);
    let (mut c, task) = node_conn_within(&st, "laptop", silence).await;
    let from = handshake(&mut c).await.from_seq;
    c.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("laptop", from, online("laptop")),
    ))
    .await
    .unwrap();
    assert_eq!(next_ack(&mut c).await, from);
    // Several deadlines with nothing on the link but pings.
    for _ in 0..pings {
        tokio::time::sleep(every).await;
        c.send(&f(STREAM_CONTROL, kinds::PING, Vec::new()))
            .await
            .unwrap();
        let pong = recv(&mut c).await;
        assert_eq!((pong.stream_id, pong.kind), (STREAM_CONTROL, kinds::PONG));
    }
    assert!(!task.is_finished());
    assert!(st.hub.view().0.nodes["laptop"].online);
    c.close().await;
    assert!(!task.await.unwrap(), "ended by the node, not for silence");
}

#[tokio::test]
async fn a_window_that_pings_the_hub_gets_a_pong() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let mut c = dial(addr, Some("good-token")).await;
    subscribe(&mut c, v1::Subscribe::default().encode_to_vec()).await;
    let snap = recv(&mut c).await;
    assert_eq!(
        (snap.stream_id, snap.kind),
        (STREAM_EVENTS, kinds::SNAPSHOT)
    );
    c.send(&f(STREAM_CONTROL, kinds::PING, b"w1".to_vec()))
        .await
        .unwrap();
    let pong = recv(&mut c).await;
    assert_eq!(
        (pong.stream_id, pong.kind, pong.payload.as_slice()),
        (STREAM_CONTROL, kinds::PONG, b"w1".as_slice())
    );
}

/// A node frozen past the deadline (a laptop asleep, a stopped process) and then resumed: the hub has closed its connection and
/// recorded it offline (`NodeLink { up: false, silent }`), so the node sees the end of the stream and dials again, and the new
/// connection records it online by itself (ADR-0070), with nothing it runs reset.
#[tokio::test]
async fn a_node_frozen_past_the_deadline_is_disconnected_then_dials_again_and_is_online() {
    let st = state(None);
    let silence = Duration::from_millis(300);
    let (mut c, task) = node_conn_within(&st, "laptop", silence).await;
    let from = handshake(&mut c).await.from_seq;
    for (i, b) in [online("laptop"), agent("laptop", "agent-1")]
        .into_iter()
        .enumerate()
    {
        c.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("laptop", from + i as u64, b),
        ))
        .await
        .unwrap();
    }
    assert_eq!(next_ack(&mut c).await, from + 1);
    // Frozen: nothing read, nothing sent, for longer than the deadline.
    tokio::time::sleep(silence * 3).await;
    assert!(task.await.unwrap(), "ended for silence");
    assert!(!st.hub.router().is_connected("laptop"));
    // Resumed: the first thing the node reads is the end of the connection, so it dials again.
    assert!(closed(&mut c).await, "the hub closed the silent connection");
    let (mut again, task) = node_conn_within(&st, "laptop", silence).await;
    handshake(&mut again).await;
    again
        .send(&f(STREAM_CONTROL, kinds::PING, Vec::new()))
        .await
        .unwrap();
    let pong = recv(&mut again).await;
    assert_eq!((pong.stream_id, pong.kind), (STREAM_CONTROL, kinds::PONG));
    assert!(st.hub.router().is_connected("laptop"));
    assert!(
        st.hub.view().0.nodes["laptop"].online,
        "online again on the new connection"
    );
    assert!(
        st.hub.view().0.agents["laptop/agent-1"].running,
        "its agents are untouched"
    );
    assert_eq!(
        links(&st, "laptop"),
        vec![
            (true, v1::NodeLinkReason::Opened, 1),
            (false, v1::NodeLinkReason::Silent, 1),
            (true, v1::NodeLinkReason::Opened, 2),
        ]
    );
    again.close().await;
    let _ = task.await;
}

fn terminal_cmd(stream: u32, id: &str, command: command_request::Command) -> Frame {
    let req = v1::CommandRequest {
        request_id: id.into(),
        idempotency_key: String::new(),
        target_node: "n9".into(),
        command: Some(command),
    };
    f(stream, 0, req.encode_to_vec())
}

fn subscribe_to(stream: u32, id: &str) -> Frame {
    terminal_cmd(
        stream,
        id,
        command_request::Command::TerminalSubscribe(v1::TerminalSubscribe {
            terminal_id: "t-a".into(),
            format: String::new(),
            history_lines: 0,
        }),
    )
}

fn resize_to(id: &str, cols: u32, rows: u32) -> Frame {
    terminal_cmd(
        STREAM_COMMANDS,
        id,
        command_request::Command::TerminalResize(v1::TerminalResize {
            terminal_id: "t-a".into(),
            cols,
            rows,
        }),
    )
}

/// The next command the node is sent (closes of relayed streams are skipped), answered with an empty ok.
async fn node_command(node: &mut Conn<TcpStream>) -> v1::CommandRequest {
    loop {
        let fr = recv(node).await;
        if fr.kind != 0 || !(fr.stream_id == STREAM_COMMANDS || fr.stream_id >= 3) {
            continue;
        }
        let req = v1::CommandRequest::decode(fr.payload.as_slice()).unwrap();
        let ok = v1::CommandResponse {
            request_id: req.request_id.clone(),
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::Empty(v1::Empty {})),
            })),
        };
        node.send(&f(STREAM_COMMANDS, 1, ok.encode_to_vec()))
            .await
            .unwrap();
        return req;
    }
}

fn size_of(req: &v1::CommandRequest) -> (u32, u32) {
    match &req.command {
        Some(command_request::Command::TerminalResize(t)) => (t.cols, t.rows),
        other => panic!("expected a resize, got {other:?}"),
    }
}

async fn signed_in(addr: std::net::SocketAddr) -> Conn<TcpStream> {
    let mut c = dial(addr, Some("good-token")).await;
    subscribe(&mut c, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut c).await.kind, kinds::SNAPSHOT);
    c
}

/// The answer to `id` on stream 1 (terminal frames in between are skipped).
async fn answer_to(c: &mut Conn<TcpStream>, id: &str) -> v1::CommandResponse {
    loop {
        let fr = recv(c).await;
        if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
            let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
            if r.request_id == id {
                return r;
            }
        }
    }
}

#[tokio::test]
async fn windows_sharing_a_terminal_give_it_the_smallest_size_and_it_grows_back_when_the_small_one_leaves(
) {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n9").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n9", 1, online("n9")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;

    // The big window watches first: its size goes through.
    let mut big = signed_in(addr).await;
    big.send(&subscribe_to(3, "s1")).await.unwrap();
    assert!(matches!(
        node_command(&mut node).await.command,
        Some(command_request::Command::TerminalSubscribe(_))
    ));
    assert!(matches!(
        answer_to(&mut big, "s1").await.result,
        Some(command_response::Result::Ok(_))
    ));
    big.send(&resize_to("r1", 200, 50)).await.unwrap();
    assert_eq!(size_of(&node_command(&mut node).await), (200, 50));
    answer_to(&mut big, "r1").await;

    // A smaller window opens the same terminal: the node is sent the smallest of each.
    let mut small = signed_in(addr).await;
    small.send(&subscribe_to(3, "s2")).await.unwrap();
    node_command(&mut node).await;
    answer_to(&mut small, "s2").await;
    small.send(&resize_to("r2", 100, 60)).await.unwrap();
    assert_eq!(size_of(&node_command(&mut node).await), (100, 50));
    answer_to(&mut small, "r2").await;

    // The big window saying its size again changes nothing: the hub answers, the node hears nothing.
    big.send(&resize_to("r3", 200, 50)).await.unwrap();
    assert!(matches!(
        answer_to(&mut big, "r3").await.result,
        Some(command_response::Result::Ok(_))
    ));

    // The small window closes: the big one gets its own size back, once.
    drop(small);
    assert_eq!(size_of(&node_command(&mut node).await), (200, 50));
    // It reopens and shrinks the terminal again.
    let mut small = signed_in(addr).await;
    small.send(&subscribe_to(3, "s3")).await.unwrap();
    node_command(&mut node).await;
    answer_to(&mut small, "s3").await;
    small.send(&resize_to("r4", 100, 60)).await.unwrap();
    assert_eq!(size_of(&node_command(&mut node).await), (100, 50));
    answer_to(&mut small, "r4").await;
    // Closing only its terminal view does the same as closing the window.
    small
        .send(&f(3, agora_protocol::frame::STREAM_CLOSE, Vec::new()))
        .await
        .unwrap();
    assert_eq!(size_of(&node_command(&mut node).await), (200, 50));
}

/// A window served with the silence deadline `silence`, as `signed_in` on the hub's own port. The task says whether it ended as silent.
async fn window_within(
    st: &Arc<ServerState>,
    silence: Duration,
) -> (Conn<TcpStream>, tokio::task::JoinHandle<bool>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let st = Arc::clone(st);
    let task = tokio::spawn(async move {
        let (s, _) = l.accept().await.unwrap();
        matches!(
            server::serve_window_within(s, &st.hub, silence).await,
            Err(server::ServeError::Silent)
        )
    });
    let mut c = dial(addr, None).await;
    c.send(&f(
        STREAM_EVENTS,
        kinds::SUBSCRIBE,
        v1::Subscribe::default().encode_to_vec(),
    ))
    .await
    .unwrap();
    // `recv` takes no `Welcome`, so the window's is read here.
    let welcome = c.recv().await.unwrap().unwrap();
    assert_eq!(welcome.kind, kinds::WELCOME);
    (c, task)
}

/// F518220: a window whose machine went to sleep keeps its socket open, reads nothing and says nothing. It used to hold a shared
/// terminal at its size without an end; now its connection ends as silent and the others get their size back.
#[tokio::test]
async fn a_window_that_went_silent_no_longer_holds_a_shared_terminal_small() {
    const SILENCE: Duration = Duration::from_secs(2);
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n9").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n9", 1, online("n9")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let mut big = signed_in(addr).await;
    big.send(&subscribe_to(3, "s1")).await.unwrap();
    node_command(&mut node).await;
    answer_to(&mut big, "s1").await;
    big.send(&resize_to("r1", 200, 50)).await.unwrap();
    assert_eq!(size_of(&node_command(&mut node).await), (200, 50));
    answer_to(&mut big, "r1").await;
    let (mut small, ended) = window_within(&st, SILENCE).await;
    small.send(&subscribe_to(3, "s2")).await.unwrap();
    node_command(&mut node).await;
    answer_to(&mut small, "s2").await;
    small.send(&resize_to("r2", 40, 20)).await.unwrap();
    assert_eq!(size_of(&node_command(&mut node).await), (40, 20));
    answer_to(&mut small, "r2").await;

    // From here `small` neither reads nor writes; its socket stays open.
    let back = tokio::time::timeout(SILENCE * 5, node_command(&mut node)).await;
    assert_eq!(back.map(|c| size_of(&c)).ok(), Some((200, 50)));
    assert!(ended.await.unwrap(), "ended as silent");
    drop(small);
}

/// F518220: a window that only listens (an older terminal client never pings) answers the hub's ping by reading, whatever its version, so
/// it stays connected however long nothing happens.
#[tokio::test]
async fn a_window_that_only_reads_stays_connected() {
    const SILENCE: Duration = Duration::from_secs(1);
    let st = state(None);
    let (mut window, served) = window_within(&st, SILENCE).await;
    let until = std::time::Instant::now() + SILENCE * 5;
    while std::time::Instant::now() < until {
        if let Ok(r) = tokio::time::timeout(Duration::from_millis(100), window.recv()).await {
            assert!(r.unwrap().is_some(), "the hub closed a live window");
        }
    }
    assert!(!served.is_finished());
    window
        .send(&f(STREAM_CONTROL, kinds::PING, b"x".to_vec()))
        .await
        .unwrap();
    while recv(&mut window).await.kind != kinds::PONG {}
}

async fn forget_node(client: &mut Conn<TcpStream>, id: &str, target: &str) -> v1::CommandResponse {
    let req = v1::CommandRequest {
        request_id: "fn".into(),
        idempotency_key: String::new(),
        target_node: target.into(),
        command: Some(command_request::Command::NodeForget(v1::NodeForget {
            node_id: id.into(),
            refuse_return: false,
        })),
    };
    client
        .send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
        .await
        .unwrap();
    response(client).await
}

/// ADR-0073: the owner forgets an offline machine; every client hears it. A connected machine is refused, and so is a request that
/// names a target machine (the hub answers it).
#[tokio::test]
async fn an_offline_machine_is_forgotten_for_every_client() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 1, online("n1")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    assert_eq!(
        err_code(&forget_node(&mut client, "n1", "").await),
        "node.online"
    );
    assert_eq!(
        err_code(&forget_node(&mut client, "n1", "n1").await),
        "protocol.invalid_message"
    );
    // The machine goes away; once the hub has it offline, forgetting it works and is heard as an event.
    drop(node);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let r = forget_node(&mut client, "n1", "").await;
        if matches!(r.result, Some(command_response::Result::Ok(_))) {
            break;
        }
        assert_eq!(err_code(&r), "node.online");
        assert!(
            tokio::time::Instant::now() < deadline,
            "the machine never went offline"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (view, _) = st.hub.view();
    assert!(view.nodes["n1"].forgotten);
}

/// The whole raw HTTP response to one request.
async fn raw(addr: std::net::SocketAddr, method: &str, path: &str, token: Option<&str>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let auth = token.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(format!("{method} {path} HTTP/1.1\r\nHost: x\r\n{auth}\r\n").as_bytes())
        .await
        .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    out
}

async fn get_metrics(addr: std::net::SocketAddr, token: Option<&str>) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let auth = token.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(format!("GET /api/metrics HTTP/1.1\r\nHost: x\r\n{auth}\r\n").as_bytes())
        .await
        .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let status = out[9..12].parse().unwrap();
    (
        status,
        out.split("\r\n\r\n").nth(1).unwrap_or("").to_string(),
    )
}

/// R8: `GET /api/metrics` is not there until the hub is started with `--metrics`; then only the owner may read it, and it counts what
/// the hub stored.
#[tokio::test]
async fn only_the_owner_reads_the_hubs_metrics_and_only_when_they_are_on() {
    use agora_hub::signin::{HubSessions, SignIn};
    use agora_hub::users::{Role, Users};
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let sessions = Arc::new(HubSessions::new(Arc::clone(&hub)));
    let st = Arc::new(ServerState {
        hub: Arc::clone(&hub),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(HubSessionsAuth(Arc::clone(&sessions))),
        assets: None,
        sessions: Some(sessions),
    });
    let addr = start(Arc::clone(&st)).await;
    let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
    let now = server::now_ms();
    let owner = signin
        .redeem(&signin.create_code(now).unwrap(), now)
        .unwrap();
    let eda = Users::new(hub.store())
        .add("Eda", Role::Viewer, now)
        .unwrap();
    let viewer = signin
        .redeem(&signin.create_code_for(Some(&eda.id), now).unwrap(), now)
        .unwrap();

    // Off: answered exactly as an unknown path, for GET and HEAD, with or without the owner's token (#562 review).
    for method in ["GET", "HEAD"] {
        for token in [None, Some(owner.as_str())] {
            assert_eq!(
                raw(addr, method, "/api/metrics", token).await,
                raw(addr, method, "/api/nothing", token).await,
                "{method} with token {}",
                token.is_some()
            );
        }
    }
    hub.enable_metrics();
    assert_eq!(get_metrics(addr, None).await.0, 401);
    assert_eq!(get_metrics(addr, Some("nope")).await.0, 401);
    assert_eq!(get_metrics(addr, Some(&viewer)).await.0, 403);

    // A machine sends three events; the owner reads them counted.
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    for (i, b) in [online("n1"), agent("n1", "a1"), agent("n1", "a2")]
        .into_iter()
        .enumerate()
    {
        node.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("n1", i as u64 + 1, b),
        ))
        .await
        .unwrap();
        next_ack(&mut node).await;
    }
    // An approval asked and answered 12 s later on the machine's clock: one wait of 12 s.
    let at = |seq: u64, at_ms: u64, body: Body| {
        v1::Event {
            producer_id: "n1".into(),
            seq,
            at_ms,
            body: Some(body),
        }
        .encode_to_vec()
    };
    let asked = Body::ApprovalRequested(v1::ApprovalRequested {
        approval_id: "ap1".into(),
        agent_id: "a1".into(),
        action: "run_command".into(),
        ..Default::default()
    });
    let answered = Body::ApprovalResolved(v1::ApprovalResolved {
        approval_id: "ap1".into(),
        approved: true,
        ..Default::default()
    });
    for e in [at(4, 100_000, asked), at(5, 112_000, answered)] {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, e)).await.unwrap();
        next_ack(&mut node).await;
    }
    let (status, text) = get_metrics(addr, Some(&owner)).await;
    assert_eq!(status, 200, "{text}");
    for line in [
        "agora_hub_events_ingested_total 5\n",
        "agora_hub_ingest_seconds_count 5\n",
        "agora_hub_lock_wait_seconds_count 5\n",
        "agora_hub_nodes_online 1\n",
        "agora_hub_resyncs_total 0\n",
        "agora_hub_node_commands_queued 0\n",
        "agora_hub_node_commands_unanswered 0\n",
        "agora_hub_approvals_waiting 0\n",
        "agora_hub_approval_wait_seconds_bucket{le=\"5\"} 0\n",
        "agora_hub_approval_wait_seconds_bucket{le=\"15\"} 1\n",
        "agora_hub_approval_wait_seconds_sum 12\n",
        "agora_hub_approval_wait_seconds_count 1\n",
        "agora_hub_relays_dropped_total 0\n",
        "agora_hub_terminal_bytes_total 0\n",
    ] {
        assert!(text.contains(line), "missing {line:?} in:\n{text}");
    }
}

/// An unstarted-metrics hub (or one with them on) that checks tokens against sessions, for the metrics token tests (ADR-0076).
async fn metrics_hub() -> (Arc<Hub>, Arc<ServerState>, std::net::SocketAddr) {
    use agora_hub::signin::HubSessions;
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let sessions = Arc::new(HubSessions::new(Arc::clone(&hub)));
    let st = Arc::new(ServerState {
        hub: Arc::clone(&hub),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(HubSessionsAuth(Arc::clone(&sessions))),
        assets: None,
        sessions: Some(sessions),
    });
    let addr = start(Arc::clone(&st)).await;
    (hub, st, addr)
}

/// ADR-0076: a metrics token reads `/api/metrics` (GET and HEAD) and is refused once revoked or expired; a made-up one, a session of
/// a viewer and no token are refused as before; the owner's session still works.
#[tokio::test]
async fn a_metrics_token_reads_the_numbers_until_it_is_revoked_or_expires() {
    use agora_hub::metrics_token::MetricsTokens;
    use agora_hub::signin::SignIn;
    use agora_hub::users::{Role, Users};
    let (hub, _st, addr) = metrics_hub().await;
    hub.enable_metrics();
    let now = server::now_ms();
    let tokens = MetricsTokens::new(hub.store());
    let live = tokens.create("prom", now, None).unwrap();
    let revoked = tokens.create("old", now, None).unwrap();
    let expired = tokens.create("short", now, Some(now + 1)).unwrap();
    tokens.revoke("old", now).unwrap();
    let signin = SignIn::new(hub.store(), Arc::new(Lockout::new()));
    let owner = signin
        .redeem(&signin.create_code(now).unwrap(), now)
        .unwrap();
    let eda = Users::new(hub.store())
        .add("Eda", Role::Viewer, now)
        .unwrap();
    let viewer = signin
        .redeem(&signin.create_code_for(Some(&eda.id), now).unwrap(), now)
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;

    let (status, text) = get_metrics(addr, Some(&live)).await;
    assert_eq!(status, 200, "{text}");
    assert!(text.contains("agora_hub_events_ingested_total"));
    assert!(raw(addr, "HEAD", "/api/metrics", Some(&live))
        .await
        .starts_with("HTTP/1.1 200"));
    assert_eq!(get_metrics(addr, Some(&owner)).await.0, 200);
    assert_eq!(get_metrics(addr, Some(&viewer)).await.0, 403);
    // Refused as an unknown token: revoked, expired, made up (same shape), no token.
    for t in [Some(revoked.as_str()), Some(expired.as_str())] {
        assert_eq!(get_metrics(addr, t).await.0, 401);
    }
    assert_eq!(get_metrics(addr, Some("agm_0000")).await.0, 401);
    assert_eq!(get_metrics(addr, None).await.0, 401);
    // Revoking is immediate: the very next scrape fails.
    assert_eq!(get_metrics(addr, Some(&live)).await.0, 200);
    MetricsTokens::new(hub.store())
        .revoke("prom", server::now_ms())
        .unwrap();
    assert_eq!(get_metrics(addr, Some(&live)).await.0, 401);
}

/// ADR-0076 item 4: with `--metrics` off, a metrics token is answered exactly as an unknown path, as any other bearer.
#[tokio::test]
async fn with_metrics_off_a_metrics_token_is_answered_as_an_unknown_path() {
    let (hub, _st, addr) = metrics_hub().await;
    let token = agora_hub::metrics_token::MetricsTokens::new(hub.store())
        .create("prom", server::now_ms(), None)
        .unwrap();
    for method in ["GET", "HEAD"] {
        assert_eq!(
            raw(addr, method, "/api/metrics", Some(&token)).await,
            raw(addr, method, "/api/nothing", Some(&token)).await,
        );
    }
}

/// ADR-0076 item 1, negative controls: the token is an unknown token everywhere but `/api/metrics`. Each route answers it as it
/// answers a made-up one, it starts no session, and the WebSocket closes on it.
#[tokio::test]
async fn a_metrics_token_reaches_nothing_but_the_metrics() {
    let (hub, _st, addr) = metrics_hub().await;
    hub.enable_metrics();
    let token = agora_hub::metrics_token::MetricsTokens::new(hub.store())
        .create("prom", server::now_ms(), None)
        .unwrap();
    let status = |r: &str| r[9..12].to_string();
    for (method, path) in [
        ("GET", "/api/audit"),
        ("GET", "/api/audit?since=0"),
        ("DELETE", "/api/session"),
    ] {
        let with = raw(addr, method, path, Some(&token)).await;
        let made_up = raw(addr, method, path, Some("agm_deadbeef")).await;
        assert_eq!(with, made_up, "{method} {path}");
        assert_ne!(status(&with), "200", "{method} {path}: {with}");
    }
    // The routes that act as a signed-in person refuse it like a made-up token.
    for path in ["/api/password", "/api/passkey/add"] {
        let body = serde_json::json!({});
        let (with, _) = post_json(addr, path, Some(&token), &body).await;
        let (made_up, _) = post_json(addr, path, Some("agm_deadbeef"), &body).await;
        assert_eq!(with, made_up, "{path}");
        assert!(matches!(with, 401 | 403 | 404), "{path}: {with}");
    }
    // It is not a session: it cannot sign anything out, and the audit trail stays closed to it.
    assert_eq!(
        status(&raw(addr, "GET", "/api/audit", Some(&token)).await),
        "401"
    );
    // The WebSocket treats it as an unknown token.
    let tcp = TcpStream::connect(addr).await.unwrap();
    let mut c = ws::connect_with_subprotocol_token(tcp, &format!("ws://{addr}/"), &token)
        .await
        .unwrap();
    // Refused before any Welcome: no subscription is answered.
    let _ = c
        .send(&f(
            STREAM_EVENTS,
            kinds::SUBSCRIBE,
            v1::Subscribe::default().encode_to_vec(),
        ))
        .await;
    assert!(closed(&mut c).await);
    // And a scrape did not start or renew any session.
    assert_eq!(get_metrics(addr, Some(&token)).await.0, 200);
    let signin = agora_hub::signin::SignIn::new(hub.store(), Arc::new(Lockout::new()));
    assert!(!signin.check(&token, server::now_ms()));
    assert!(signin.access(&token, server::now_ms()).is_none());
}

/// ADR-0076 item 4: a burst of wrong bearers on `/api/metrics` locks the address out (429), the lockout of the sign-in.
#[tokio::test]
async fn wrong_bearers_on_the_metrics_path_count_toward_the_lockout() {
    let (hub, _st, addr) = metrics_hub().await;
    hub.enable_metrics();
    let mut last = 0;
    for _ in 0..agora_hub::password::ADDRESS_FREE_FAILURES + 1 {
        last = get_metrics(addr, Some("agm_wrong")).await.0;
    }
    assert_eq!(last, 429);
    // Locked out, even a good token waits.
    let token = agora_hub::metrics_token::MetricsTokens::new(hub.store())
        .create("prom", server::now_ms(), None)
        .unwrap();
    assert_eq!(get_metrics(addr, Some(&token)).await.0, 429);
}

/// Integration review F1: a valid metrics token interleaved with wrong tries must not wipe the address's failure count; the wrong
/// ones lock the address out exactly as they do without the token.
#[tokio::test]
async fn a_valid_metrics_token_does_not_clear_the_failures_of_wrong_tries() {
    let (hub, _st, addr) = metrics_hub().await;
    hub.enable_metrics();
    let token = agora_hub::metrics_token::MetricsTokens::new(hub.store())
        .create("prom", server::now_ms(), None)
        .unwrap();
    let mut locked_after = None;
    for round in 1..=agora_hub::password::ADDRESS_FREE_FAILURES + 2 {
        get_metrics(addr, Some("agm_wrong")).await;
        // The wrong try that spends the last free one starts the lockout; the good token then waits too.
        if get_metrics(addr, Some(&token)).await.0 == 429 {
            locked_after = Some(round);
            break;
        }
    }
    assert_eq!(
        locked_after,
        Some(agora_hub::password::ADDRESS_FREE_FAILURES),
        "wrong tries interleaved with a valid token lock out as they do alone"
    );
}

/// #558 review: a certificate revoked between the node's Hello and its Resume ends the connection too (the handshake is watched as
/// the conversation is), and the node is never recorded online.
#[tokio::test]
async fn a_certificate_revoked_during_the_handshake_ends_the_connection() {
    // The recheck of a live connection's certificate, shortened for this test (the default is 10 s).
    std::env::set_var("AGORA_RECHECK_MS", "50");
    let st = state(None);
    let valid = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let (st2, v2) = (Arc::clone(&st), Arc::clone(&valid));
    let task = tokio::spawn(async move {
        let (s, _) = l.accept().await.unwrap();
        let (conn, _) = ws::accept_with_token(s).await.unwrap();
        let check = move || v2.load(std::sync::atomic::Ordering::SeqCst);
        server::serve_node_while(
            conn,
            "n1",
            &st2.hub,
            &st2.support,
            Duration::from_secs(30),
            Arc::new(check),
        )
        .await
    });
    let mut c = dial(addr, None).await;
    let hello = v1::Hello {
        known_hub_epoch: 0,
        hub_record: None,
        role: v1::Role::Node as i32,
        protocol_generations: vec![1],
        capabilities: vec![],
        build: "t".into(),
        locale: None,
    };
    c.send(&f(STREAM_CONTROL, kinds::HELLO, hello.encode_to_vec()))
        .await
        .unwrap();
    let w = recv(&mut c).await;
    assert_eq!((w.stream_id, w.kind), (STREAM_CONTROL, kinds::WELCOME));
    // It holds the connection without resuming; its certificate is revoked meanwhile.
    valid.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(closed(&mut c).await, "the revoked node kept its connection");
    // The hub waits up to 5 s for the close to be answered; this peer just goes away.
    drop(c);
    let ended = tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(&ended, Err(server::ServeError::Protocol(e)) if e.code.as_str() == "auth.device_revoked"),
        "{ended:?}"
    );
    assert!(!st.hub.view().0.nodes.get("n1").is_some_and(|n| n.online));
}

// ADR-0069, #598 cross-review (linux Codex, docs/reviews/0598-privacy-review.md on its review branch): over the real hub, a machine's
// executable kept straight in its user's home never reaches anyone but the owner with that user name in it, by any route.
struct PrivacyProbeAuth {
    role: agora_hub::users::Role,
    scoped: bool,
}

impl ClientAuth for PrivacyProbeAuth {
    fn check(&self, token: &str) -> bool {
        token == "good-token"
    }
    fn access(&self, token: &str) -> Option<agora_hub::users::Access> {
        self.check(token).then(|| agora_hub::users::Access {
            role: self.role,
            user: "reader".into(),
            projects: self.scoped.then(|| ["n1/mine".to_string()].into()),
            session: String::new(),
            session_key: None,
        })
    }
}

async fn probe_online_binary(client: &mut Conn<TcpStream>) -> String {
    loop {
        let fr = recv(client).await;
        assert_eq!(fr.kind, kinds::POSITIONED_EVENT);
        let ev = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
        if let Some(Body::NodeOnline(n)) = ev.event.and_then(|e| e.body) {
            return n.binary;
        }
    }
}

#[tokio::test]
async fn a_machines_user_name_in_its_binary_path_reaches_only_the_owner() {
    use agora_hub::users::Role;
    let mut leaks = Vec::new();
    let mut observations = 0;
    for path in [
        "/home/alice/agora",
        "/Users/alice/agora",
        r"C:\Users\alice\agora.exe",
    ] {
        for (role, scoped) in [
            (Role::Owner, false),
            (Role::Member, false),
            (Role::Member, true),
            (Role::Viewer, false),
            (Role::Viewer, true),
        ] {
            let st = Arc::new(ServerState {
                hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
                support: support(),
                ca: None,
                lockout: Arc::new(Lockout::new()),
                auth: Box::new(PrivacyProbeAuth { role, scoped }),
                assets: None,
                sessions: None,
            });
            let addr = start(Arc::clone(&st)).await;
            let (mut node, task) = node_conn(&st, "n1").await;
            handshake(&mut node).await;
            let online = || {
                Body::NodeOnline(v1::NodeOnline {
                    node_id: "n1".into(),
                    binary: path.into(),
                    ..Default::default()
                })
            };
            node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", 1, online())))
                .await
                .unwrap();
            next_ack(&mut node).await;
            let mut client = dial(addr, Some("good-token")).await;
            subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
            let fr = recv(&mut client).await;
            assert_eq!(fr.kind, kinds::SNAPSHOT);
            let snap = v1::Snapshot::decode(fr.payload.as_slice()).unwrap();
            let mut seen = vec![("snapshot", snap.nodes[0].binary.clone())];
            node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", 2, online())))
                .await
                .unwrap();
            next_ack(&mut node).await;
            seen.push(("live", probe_online_binary(&mut client).await));
            if !scoped {
                let mut replay = dial(addr, Some("good-token")).await;
                subscribe(
                    &mut replay,
                    v1::Subscribe {
                        after_pos: Some(0),
                        ..Default::default()
                    }
                    .encode_to_vec(),
                )
                .await;
                seen.push(("backlog", probe_online_binary(&mut replay).await));
            }
            for (route, shown) in seen {
                observations += 1;
                if role == Role::Owner {
                    assert_eq!(shown, path, "owner full-path control");
                } else if shown.contains("alice") {
                    leaks.push(format!("{role:?} scoped={scoped} {route}: {shown}"));
                } else {
                    let file = if path.ends_with(".exe") {
                        "agora.exe"
                    } else {
                        "agora"
                    };
                    assert_eq!(shown, file, "{role:?} scoped={scoped} {route}");
                }
            }
            task.abort();
        }
    }
    assert_eq!(observations, 39, "all routes and owner controls exercised");
    assert!(
        leaks.is_empty(),
        "{} of 30 nonowner deliveries expose the fixture username: {leaks:?}",
        leaks.len()
    );
}

// #629 cross-review (linux Codex, P2): a history stored before the session refused cross-node records. The rebuilt view reads them
// safely; a reconnecting client must not be handed their stored bodies, and one that applied them before reconnecting is healed.
const SAFE_CHECKPOINT: u64 = 3;
const LAST_FORGED: u64 = 6;

fn seed_legacy(store: &SqliteStore, forged: bool) {
    let seed = |producer: &str, seq: u64, body: Body| {
        store
            .append(producer, seq, seq, &event(producer, seq, body))
            .unwrap();
    };
    seed("n1", 1, online("n1"));
    seed("n1", 2, agent("n1", "a"));
    seed("n2", 1, online("n2"));
    if forged {
        // Bytes the pre-fix session accepted and stored (the new one refuses them, so they go in through storage).
        seed(
            "n2",
            2,
            Body::AgentForgotten(v1::AgentForgotten {
                agent_id: "n1/a".into(),
            }),
        );
        seed(
            "n2",
            3,
            Body::NodeResources(v1::NodeResources {
                node_id: "n1".into(),
                agents_running: 99,
                ..Default::default()
            }),
        );
        seed(
            "n2",
            4,
            Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                checkout_id: "forged".into(),
                node_id: "n1".into(),
                project_id: "p".into(),
                path: "/fixture".into(),
            }),
        );
    } else {
        seed("n2", 2, working("a"));
    }
}

fn legacy_state(forged: bool, auth: Box<dyn ClientAuth + Send + Sync>) -> Arc<ServerState> {
    let store = SqliteStore::open_in_memory().unwrap();
    seed_legacy(&store, forged);
    Arc::new(ServerState {
        // Opening records the machines offline for old clients: hub-written `NodeOffline` events after the stored ones.
        hub: Arc::new(Hub::open_at(store, 100).unwrap()),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth,
        assets: None,
        sessions: None,
    })
}

async fn subscribe_after(
    addr: std::net::SocketAddr,
    after: Option<u64>,
) -> (Conn<TcpStream>, Frame) {
    let mut c = dial(addr, Some("good-token")).await;
    subscribe(
        &mut c,
        v1::Subscribe {
            after_pos: after,
            ..Default::default()
        }
        .encode_to_vec(),
    )
    .await;
    let first = recv(&mut c).await;
    (c, first)
}

#[tokio::test]
async fn a_reconnecting_client_is_never_replayed_a_record_the_session_would_now_refuse() {
    let st = legacy_state(true, Box::new(Tokens));
    let (view, end) = st.hub.view();
    assert_eq!(end, 10, "three stored, three forged, four hub-written");
    // The safe projection the replay must agree with.
    assert!(!view.agents["n1/a"].forgotten);
    assert_eq!(view.nodes["n1"].agents_running, 0);
    assert_eq!(view.checkouts["n2/forged"].0, "n2");
    let addr = start(Arc::clone(&st)).await;

    let (_fresh, first) = subscribe_after(addr, None).await;
    assert_eq!(first.kind, kinds::SNAPSHOT);
    let fresh = v1::Snapshot::decode(first.payload.as_slice()).unwrap();
    assert!(fresh
        .agents
        .iter()
        .any(|a| a.agent_id == "n1/a" && a.running));

    // Before the bad records, and on the last of them (a client that applied them live and reconnects with nothing missing): each
    // gets the clean snapshot, which equals the fresh one.
    for after in [SAFE_CHECKPOINT, LAST_FORGED] {
        let (_c, first) = subscribe_after(addr, Some(after)).await;
        assert_eq!(first.kind, kinds::SNAPSHOT, "resume after {after}");
        let resumed = v1::Snapshot::decode(first.payload.as_slice()).unwrap();
        assert_eq!(resumed, fresh, "resume after {after}");
    }
}

#[tokio::test]
async fn events_from_a_hub_that_opened_over_such_history_replay_once_the_client_has_its_clean_snapshot(
) {
    let st = legacy_state(true, Box::new(Tokens));
    let addr = start(Arc::clone(&st)).await;
    // The snapshot is at the end of the log; a live event after it reaches the client as an ordinary event, and a client that
    // reconnects after it resumes by replay: the barrier is behind it.
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 3, working("a")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let (_c, first) = subscribe_after(addr, Some(LAST_FORGED)).await;
    assert_eq!(
        first.kind,
        kinds::SNAPSHOT,
        "a client at the last refused record may hold a forgery, so it is healed"
    );
    // Position 7 is the hub's own first record after opening: nothing a client could have had from before.
    let (_c, first) = subscribe_after(addr, Some(LAST_FORGED + 1)).await;
    assert!(
        first.kind == kinds::POSITIONED_EVENT,
        "a client past the barrier replays, got kind {}",
        first.kind
    );
}

#[tokio::test]
async fn a_history_with_no_refused_records_replays_unchanged_including_the_hubs_own_events() {
    let st = legacy_state(false, Box::new(Tokens));
    let (_, end) = st.hub.view();
    assert_eq!(end, 8, "four stored, four hub-written");
    let addr = start(Arc::clone(&st)).await;
    // A checkpoint inside the stored events and one on the hub's own `NodeOffline`: both replay, never a snapshot.
    for after in [SAFE_CHECKPOINT, 5] {
        let (mut c, first) = subscribe_after(addr, Some(after)).await;
        let mut seen = Vec::new();
        let mut fr = first;
        loop {
            assert_eq!(fr.kind, kinds::POSITIONED_EVENT, "resume after {after}");
            let p = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
            seen.push((p.pos, p.event.unwrap()));
            if p.pos == end {
                break;
            }
            fr = recv(&mut c).await;
        }
        assert_eq!(seen[0].0, after + 1);
        let offline: Vec<_> = seen
            .iter()
            .filter(|(_, e)| e.producer_id == "hub" && matches!(e.body, Some(Body::NodeOffline(_))))
            .map(|(pos, _)| *pos)
            .collect();
        assert!(
            !offline.is_empty(),
            "the hub's own NodeOffline events are delivered: {seen:?}"
        );
        // Same-node events arrive with the body they were stored with.
        if after == SAFE_CHECKPOINT {
            assert!(matches!(
                &seen[0].1.body,
                Some(Body::AgentStateChanged(e)) if e.agent_id == "a"
            ));
        }
    }
}

#[tokio::test]
async fn a_scoped_client_reconnecting_over_such_history_gets_a_clean_cut_snapshot() {
    let st = legacy_state(true, Box::new(Scoped));
    let addr = start(Arc::clone(&st)).await;
    for after in [Some(SAFE_CHECKPOINT), Some(LAST_FORGED), None] {
        let (_c, first) = subscribe_after(addr, after).await;
        assert_eq!(first.kind, kinds::SNAPSHOT, "resume after {after:?}");
        let snap = v1::Snapshot::decode(first.payload.as_slice()).unwrap();
        // The scoped client sees the machine's agent in its project only; nothing is forgotten or reassigned.
        assert!(
            snap.checkouts
                .iter()
                .all(|c| c.checkout_id != "n2/forged" || c.node_id == "n2"),
            "{snap:?}"
        );
        assert!(snap.nodes.iter().all(|n| n.agents_running == 0), "{snap:?}");
    }
}

// ---- ADR-0067 rung 4: a trusted reverse proxy, over real sockets and the real server loop ----

/// One raw request to a real hub over loopback; the whole answer (the hub closes the connection after it).
async fn raw_request(addr: std::net::SocketAddr, request: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(request.as_bytes()).await.unwrap();
    let mut out = String::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), s.read_to_string(&mut out)).await;
    out
}

fn get_info(headers: &[&str]) -> String {
    format!(
        "GET /api/session HTTP/1.1\r\n{}\r\n\r\n",
        headers.join("\r\n")
    )
}

fn upgrade_request(headers: &[&str]) -> String {
    format!(
        "GET / HTTP/1.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{}\r\n\r\n",
        headers.join("\r\n")
    )
}

/// The file that turns the proxy on is followed by a running hub (on and off, no restart); while it is on, a request from the
/// proxy (loopback here) with a foreign Host is refused, one with the real address header is never the owner, and a WebSocket
/// upgrade is checked like any request. Fake proxy headers only: no tunnel, no network service.
#[tokio::test]
async fn a_running_hub_follows_the_proxy_file_and_checks_what_comes_through_it() {
    use agora_hub::proxy::{ProxyHandle, ProxyTrust, FILE};
    use agora_hub::signin::HubSessions;
    let dir = std::env::temp_dir().join(format!("agora-proxy-server-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(FILE);

    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    agora_hub::password::ScreenPassword::with_iterations(hub.store(), 1_000)
        .set("long enough")
        .unwrap();
    let sessions = Arc::new(HubSessions::new(Arc::clone(&hub)).with_proxy(Arc::new(
        ProxyHandle::watch(file.clone(), |p| std::fs::File::open(p)),
    )));
    let st = Arc::new(ServerState {
        hub: Arc::clone(&hub),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(HubSessionsAuth(Arc::clone(&sessions))),
        assets: None,
        sessions: Some(sessions),
    });
    let addr = start(st).await;
    let status = |out: &str| out.get(9..12).unwrap_or("").to_string();

    // Off by default: nothing is checked, and the owner's browser is the owner.
    let out = raw_request(addr, &get_info(&["Host: evil.example.org"])).await;
    assert_eq!(status(&out), "200", "{out}");
    assert!(out.contains(r#""passwordRequired":false"#), "{out}");

    // The owner turns it on.
    let trust =
        ProxyTrust::new("CF-Connecting-IP", &["agora.example.com".to_string()], &[]).unwrap();
    std::fs::write(&file, trust.render()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let out = raw_request(addr, &get_info(&["Host: evil.example.org"])).await;
        if status(&out) == "421" {
            assert!(out.contains("proxy.host_not_allowed"), "{out}");
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the hub never took the file: {out}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // Through the proxy: the real address comes from the header, and the visitor is not the owner whatever the header says.
    for ip in ["203.0.113.9", "127.0.0.1", "::1"] {
        let out = raw_request(
            addr,
            &get_info(&[
                "Host: agora.example.com",
                &format!("CF-Connecting-IP: {ip}"),
            ]),
        )
        .await;
        assert_eq!(status(&out), "200", "{out}");
        assert!(out.contains(r#""passwordRequired":true"#), "{ip}: {out}");
    }
    // The owner's browser by a loopback name still is the owner.
    let out = raw_request(addr, &get_info(&[&format!("Host: {addr}")])).await;
    assert!(out.contains(r#""passwordRequired":false"#), "{out}");
    // A cross-site page.
    let out = raw_request(
        addr,
        &get_info(&[
            "Host: agora.example.com",
            "Origin: https://evil.example.org",
            "CF-Connecting-IP: 203.0.113.9",
        ]),
    )
    .await;
    assert_eq!(status(&out), "403", "{out}");
    // A WebSocket upgrade: a foreign Host or Origin never reaches the upgrade.
    let out = raw_request(addr, &upgrade_request(&["Host: evil.example.org"])).await;
    assert_eq!(status(&out), "421", "{out}");
    let out = raw_request(
        addr,
        &upgrade_request(&[
            "Host: agora.example.com",
            "Origin: https://evil.example.org",
            "CF-Connecting-IP: 203.0.113.9",
        ]),
    )
    .await;
    assert_eq!(status(&out), "403", "{out}");
    // A dial from this machine (a node or a test) still connects: its Host is the address it dialed.
    let _ok = dial(addr, None).await;

    // The owner turns it off: the hub follows without a restart.
    std::fs::remove_file(&file).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let out = raw_request(addr, &get_info(&["Host: evil.example.org"])).await;
        if status(&out) == "200" {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the hub kept trusting the proxy: {out}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn a_window_that_connects_later_is_sent_the_last_config_and_commands_of_a_running_agent() {
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    let bodies = vec![
        online("n1"),
        agent("n1", "a1"),
        Body::AgentSessionConfig(v1::AgentSessionConfig {
            agent_id: "a1".into(),
            options: vec![v1::SessionConfigOption {
                id: "effort".into(),
                ..Default::default()
            }],
        }),
        Body::AgentCommands(v1::AgentCommands {
            agent_id: "a1".into(),
            commands: vec![v1::AgentCommand {
                name: "review".into(),
                ..Default::default()
            }],
        }),
    ];
    for (i, b) in bodies.into_iter().enumerate() {
        let seq = i as u64 + 1;
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, b)))
            .await
            .unwrap();
        next_ack(&mut node).await;
    }
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    let snap = recv(&mut client).await;
    assert_eq!(snap.kind, kinds::SNAPSHOT);
    let pos = v1::Snapshot::decode(snap.payload.as_slice()).unwrap().pos;
    let mut seen = Vec::new();
    for _ in 0..2 {
        let fr = recv(&mut client).await;
        assert_eq!(fr.kind, kinds::POSITIONED_EVENT);
        let pe = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
        assert_eq!(pe.pos, pos, "at the snapshot's position");
        let e = pe.event.unwrap();
        assert_eq!(e.producer_id, "n1");
        seen.push(e.body.unwrap());
    }
    assert!(
        matches!(&seen[0], Body::AgentSessionConfig(c) if c.agent_id == "a1" && c.options[0].id == "effort")
    );
    assert!(matches!(&seen[1], Body::AgentCommands(c) if c.commands[0].name == "review"));
}

/// The next command the hub sends this node for which `pick` says something, skipping acks and other commands.
async fn next_command<T>(
    c: &mut Conn<TcpStream>,
    pick: impl Fn(command_request::Command) -> Option<T>,
) -> T {
    loop {
        let fr = recv(c).await;
        if (fr.stream_id, fr.kind) != (STREAM_COMMANDS, 0) {
            continue;
        }
        let req = v1::CommandRequest::decode(fr.payload.as_slice()).unwrap();
        if let Some(t) = req.command.and_then(&pick) {
            return t;
        }
    }
}

/// ADR-0115 over real sockets: an older node whose clone's remote is `…/example/Project` and a newer one that folds it to
/// `…/example/project` are one project. The window gets the older node's events with the folded id (as its snapshot has them), the
/// board asks both to join, and the join and a window's start reach the older node in its own spelling.
#[tokio::test]
async fn an_older_and_a_newer_node_with_two_cases_of_one_github_repository_are_one_project() {
    let root = "db6f7d0123456789abcdef0123456789abcdef01";
    let old_id = format!("github.com/example/Project#{root}");
    let folded = format!("github.com/example/project#{root}");
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec!["board.join".into()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);

    let mut nodes = Vec::new();
    for (node, project) in [("old", &old_id), ("new", &folded)] {
        let (mut conn, task) = node_conn(&st, node).await;
        handshake_offering(&mut conn, &["board.join"]).await;
        for (seq, body) in [
            (1, online(node)),
            (
                2,
                Body::CheckoutDiscovered(v1::CheckoutDiscovered {
                    checkout_id: "c".into(),
                    node_id: node.into(),
                    project_id: project.clone(),
                    path: "/src/agora".into(),
                }),
            ),
            (
                3,
                Body::AgentStarted(v1::AgentStarted {
                    project_id: project.clone(),
                    ..match agent(node, "a") {
                        Body::AgentStarted(a) => a,
                        _ => unreachable!(),
                    }
                }),
            ),
        ] {
            conn.send(&f(STREAM_EVENTS, kinds::EVENT, event(node, seq, body)))
                .await
                .unwrap();
        }
        nodes.push((conn, task));
    }

    // The window: every project id it is sent is the folded one.
    let mut seen = 0;
    while seen < 4 {
        let fr = recv(&mut client).await;
        if fr.kind != kinds::POSITIONED_EVENT {
            continue;
        }
        let ev = v1::PositionedEvent::decode(fr.payload.as_slice())
            .unwrap()
            .event
            .unwrap();
        let id = match ev.body {
            Some(Body::CheckoutDiscovered(c)) => c.project_id,
            Some(Body::AgentStarted(a)) => a.project_id,
            _ => continue,
        };
        assert_eq!(id, folded, "from {}", ev.producer_id);
        seen += 1;
    }
    // A window that connects now: the snapshot has one project on both machines.
    let mut later = dial(addr, Some("good-token")).await;
    subscribe(&mut later, v1::Subscribe::default().encode_to_vec()).await;
    let snap = v1::Snapshot::decode(recv(&mut later).await.payload.as_slice()).unwrap();
    assert_eq!(snap.checkouts.len(), 2);
    assert!(snap.checkouts.iter().all(|c| c.project_id == folded));
    assert!(snap.agents.iter().all(|a| a.project_id == folded));

    // The project is shared: both are asked to join its board, each in its own spelling.
    let (mut old, _old_task) = nodes.remove(0);
    let (mut new, _new_task) = nodes.remove(0);
    let join = |c: command_request::Command| match c {
        command_request::Command::BoardJoin(j) => Some(j.project_id),
        _ => None,
    };
    assert_eq!(next_command(&mut old, join).await, old_id);
    assert_eq!(next_command(&mut new, join).await, folded);

    // A window starts an agent in the project it was shown: the older node is asked in its own spelling.
    for (target, conn, want) in [("old", &mut old, &old_id), ("new", &mut new, &folded)] {
        let req = v1::CommandRequest {
            request_id: format!("start-{target}"),
            idempotency_key: String::new(),
            target_node: target.into(),
            command: Some(command_request::Command::AgentStart(v1::AgentStart {
                project_id: folded.clone(),
                kind: "shell".into(),
                ..Default::default()
            })),
        };
        client
            .send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
            .await
            .unwrap();
        let got = next_command(conn, |c| match c {
            command_request::Command::AgentStart(s) => Some(s.project_id),
            _ => None,
        })
        .await;
        assert_eq!(&got, want, "{target}");
    }
}

/// A person of a team hub limited to one project, with the role the test sets.
struct InOneProject(Arc<std::sync::Mutex<agora_hub::users::Role>>);

impl ClientAuth for InOneProject {
    fn check(&self, token: &str) -> bool {
        token == "good-token"
    }
    fn access(&self, token: &str) -> Option<agora_hub::users::Access> {
        self.check(token).then(|| agora_hub::users::Access {
            role: *self.0.lock().unwrap(),
            user: "eda".into(),
            projects: Some(["n1/mine".to_string()].into()),
            session: String::new(),
            session_key: None,
        })
    }
}

fn catalog_request(id: &str, target: &str, command: command_request::Command) -> Frame {
    let req = v1::CommandRequest {
        request_id: id.into(),
        idempotency_key: String::new(),
        target_node: target.into(),
        command: Some(command),
    };
    f(STREAM_COMMANDS, 0, req.encode_to_vec())
}

/// ADR-0113 decision 6: a member or viewer limited to one project reads the theme catalog once the owner turned it on, and only then;
/// while it is off the list says so (no refusal, so no row in the owner's Activity) and a theme is refused. The hub answers both itself.
#[tokio::test]
async fn members_and_viewers_read_the_theme_catalog_only_once_the_owner_turned_it_on() {
    use agora_hub::theme_catalog::{save, set_on, Accepted, Entry};
    use agora_hub::users::Role;
    use command_request::Command as C;
    let role = Arc::new(std::sync::Mutex::new(Role::Viewer));
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(InOneProject(Arc::clone(&role))),
        assets: None,
        sessions: None,
    });
    let data = r#"{"agora-theme": 1, "name": "Harbour", "scheme": "dark", "tokens": {}}"#;
    save(
        st.hub.store(),
        &[Accepted {
            entry: Entry {
                id: "harbour".into(),
                name: "Harbour".into(),
                version: 2,
                author: "Ada".into(),
                licence: "MIT".into(),
                sha256: "a".repeat(64),
                file: "themes/harbour.json".into(),
                added: String::new(),
                popularity: 0,
            },
            data: data.into(),
        }],
        None,
        1_700_000_000_000,
    )
    .unwrap();
    let addr = start(Arc::clone(&st)).await;
    let list = || C::ThemeCatalogList(v1::ThemeCatalogList::default());
    let get = |id: &str| C::ThemeCatalogGet(v1::ThemeCatalogGet { id: id.into() });
    for who in [Role::Viewer, Role::Member] {
        *role.lock().unwrap() = who;
        set_on(st.hub.store(), false, 1).unwrap();
        let mut client = dial(addr, Some("good-token")).await;
        subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
        while recv(&mut client).await.kind != kinds::SNAPSHOT {}

        client
            .send(&catalog_request("l1", "", list()))
            .await
            .unwrap();
        let r = response(&mut client).await;
        let Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::ThemeCatalogList(off)),
        })) = r.result
        else {
            panic!("expected the list: {r:?}");
        };
        assert_eq!(off, v1::ThemeCatalogListResult::default(), "{who:?}");
        client
            .send(&catalog_request("g1", "", get("harbour")))
            .await
            .unwrap();
        assert_eq!(err_code(&response(&mut client).await), "theme.catalog_off");

        set_on(st.hub.store(), true, 2).unwrap();
        client
            .send(&catalog_request("l2", "", list()))
            .await
            .unwrap();
        let r = response(&mut client).await;
        let Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::ThemeCatalogList(on)),
        })) = r.result
        else {
            panic!("expected the list: {r:?}");
        };
        assert!(on.on);
        assert_eq!(on.updated_at_ms, 1_700_000_000_000);
        assert_eq!(on.entries.len(), 1);
        assert_eq!(
            (
                on.entries[0].id.as_str(),
                on.entries[0].version,
                on.entries[0].size as usize
            ),
            ("harbour", 2, data.len())
        );
        client
            .send(&catalog_request("g2", "", get("harbour")))
            .await
            .unwrap();
        let r = response(&mut client).await;
        let Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::ThemeCatalogTheme(theme)),
        })) = r.result
        else {
            panic!("expected the theme: {r:?}");
        };
        assert_eq!(theme.data, data);
        client
            .send(&catalog_request("g3", "", get("nope")))
            .await
            .unwrap();
        assert_eq!(err_code(&response(&mut client).await), "theme.not_found");
        // The hub answers it itself: one that names a machine is refused.
        client
            .send(&catalog_request("l3", "n1", list()))
            .await
            .unwrap();
        assert_eq!(
            err_code(&response(&mut client).await),
            "protocol.invalid_message"
        );
    }
    // Reading the catalog, on or off, wrote no refusal to the owner's Activity.
    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, Some("eda"), 100)
        .unwrap();
    assert!(
        rows.iter().all(|e| e.outcome != "auth.forbidden"),
        "{rows:?}"
    );
}

/// ADR-0119 step 3: a hub whose nodes agreed on `mesh.spawn.remote`.
fn helpers_state() -> Arc<ServerState> {
    Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![agora_protocol::handshake::MESH_SPAWN_REMOTE.into()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Tokens),
        assets: None,
        sessions: None,
    })
}

async fn helper_node(st: &Arc<ServerState>, name: &'static str) -> Conn<TcpStream> {
    let (mut c, t) = node_conn(st, name).await;
    std::mem::forget(t);
    handshake_offering(&mut c, &[agora_protocol::handshake::MESH_SPAWN_REMOTE]).await;
    c.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event(name, 1, online(name)),
    ))
    .await
    .unwrap();
    next_ack(&mut c).await;
    c
}

fn helper_start(id: &str, target: &str, claimed_origin: &str, depth: u32) -> Frame {
    let req = v1::CommandRequest {
        request_id: id.into(),
        command: Some(command_request::Command::HelperStart(v1::HelperStart {
            start_id: vec![7; 16],
            target_node: target.into(),
            kind: "codex".into(),
            folder: "/w".into(),
            from_agent: "agent-3".into(),
            from_run_id: vec![1; 16],
            origin: claimed_origin.into(),
            depth,
            root_node: "n9".into(),
            root_agent: "agent-99".into(),
            root_run_id: vec![9; 16],
            ..Default::default()
        })),
        ..Default::default()
    };
    f(STREAM_COMMANDS, 0, req.encode_to_vec())
}

/// ADR-0170 (t-5861 step 3): a carried start names the asking agent's project as the hub knows it (the agent's running run, as its
/// machine announced it), never as the asking machine claims it: a start grant on the target is for that project. An asker the hub does
/// not know as running names none (so the target decides it as ADR-0119 says).
#[tokio::test]
async fn a_carried_start_names_the_askers_project_as_the_hub_knows_it() {
    let st = helpers_state();
    let mut n1 = helper_node(&st, "n1").await;
    let mut n2 = helper_node(&st, "n2").await;
    let claimed = |id: &str, agent: &str, start: u8| {
        let mut req =
            v1::CommandRequest::decode(helper_start(id, "n2", "", 0).payload.as_slice()).unwrap();
        let Some(command_request::Command::HelperStart(h)) = &mut req.command else {
            panic!("not a helper start");
        };
        h.from_agent = agent.into();
        h.start_id = vec![start; 16];
        h.from_project_id = "github.com/acme/other".into();
        f(STREAM_COMMANDS, 0, req.encode_to_vec())
    };
    let carried_project = |got: v1::CommandRequest| match got.command {
        Some(command_request::Command::HelperStart(h)) => h.from_project_id,
        other => panic!("not a helper start: {other:?}"),
    };
    n1.send(&claimed("p1", "agent-5", 11)).await.unwrap();
    let got = command_to_node(&mut n2, Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(carried_project(got), "");
    // The hub sees agent-3 run in a project on n1: its start names that project, whatever n1 claims.
    n1.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event(
            "n1",
            2,
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-3".into(),
                node_id: "n1".into(),
                kind: "codex".into(),
                project_id: "github.com/acme/shop".into(),
                run_id: vec![1; 16],
                ..Default::default()
            }),
        ),
    ))
    .await
    .unwrap();
    next_ack(&mut n1).await;
    n1.send(&claimed("p2", "agent-3", 12)).await.unwrap();
    let got = command_to_node(&mut n2, Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(carried_project(got), "github.com/acme/shop");
}

/// ADR-0119 decision 2 and Amendment A: the hub writes the origin and root, carries the depth floor, and remembers the effective
/// depth for the helper's own starts. The hub relays the first answer and carries the result back only for a start it carried.
#[tokio::test]
async fn a_helper_start_is_carried_with_the_origin_and_chain_the_hub_vouches_for() {
    let st = helpers_state();
    let mut n1 = helper_node(&st, "n1").await;
    let mut n2 = helper_node(&st, "n2").await;
    n1.send(&helper_start("s1", "n2", "n9", 2)).await.unwrap();
    let got = command_to_node(&mut n2, Duration::from_secs(5))
        .await
        .unwrap();
    let Some(command_request::Command::HelperStart(h)) = got.command else {
        panic!("not a helper start");
    };
    assert_eq!(
        (
            h.origin.as_str(),
            h.depth,
            h.root_node.as_str(),
            h.root_agent.as_str(),
            h.root_run_id.clone()
        ),
        ("n1", 2, "n1", "agent-3", vec![1; 16])
    );
    let accepted = v1::CommandResponse {
        request_id: got.request_id,
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::HelperStartAccepted(
                v1::HelperStartAccepted {
                    approval_id: "ap-1".into(),
                    ttl_ms: 600_000,
                    ..Default::default()
                },
            )),
        })),
    };
    n2.send(&f(STREAM_COMMANDS, 1, accepted.encode_to_vec()))
        .await
        .unwrap();
    let r = response(&mut n1).await;
    assert_eq!(r.request_id, "s1");
    assert!(matches!(
        r.result,
        Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::HelperStartAccepted(_))
        }))
    ));
    // The result: from n2 to n1, `from_node` written by the hub; a result for a start never carried is dropped.
    let result = |id: &str, start: u8| {
        let req = v1::CommandRequest {
            request_id: id.into(),
            command: Some(command_request::Command::HelperStartResult(
                v1::HelperStartResult {
                    start_id: vec![start; 16],
                    to_node: "n1".into(),
                    agent_id: "agent-7".into(),
                    from_node: "forged".into(),
                    ..Default::default()
                },
            )),
            ..Default::default()
        };
        f(STREAM_COMMANDS, 0, req.encode_to_vec())
    };
    n2.send(&result("r0", 3)).await.unwrap();
    assert!(matches!(
        response(&mut n2).await.result,
        Some(command_response::Result::Ok(_))
    ));
    assert!(command_to_node(&mut n1, Duration::from_millis(300))
        .await
        .is_none());
    n2.send(&result("r1", 7)).await.unwrap();
    let carried = command_to_node(&mut n1, Duration::from_secs(5))
        .await
        .unwrap();
    let Some(command_request::Command::HelperStartResult(res)) = carried.command else {
        panic!("not a result");
    };
    assert_eq!(
        (res.from_node.as_str(), res.agent_id.as_str()),
        ("n2", "agent-7")
    );
    // The hub sees agent-7 start new on n2 under exactly n1's agent-3 (review of step 3, finding 2): now it is in n1's chain.
    n2.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event(
            "n2",
            2,
            Body::AgentStarted(v1::AgentStarted {
                agent_id: "agent-7".into(),
                node_id: "n2".into(),
                kind: "codex".into(),
                parent_node_id: "n1".into(),
                parent_node_agent_id: "agent-3".into(),
                ..Default::default()
            }),
        ),
    ))
    .await
    .unwrap();
    next_ack(&mut n2).await;
    // Both an older node (zero) and a lower nonzero floor keep the recorded depth of the helper.
    for (id, floor, start) in [("s2", 0, 8), ("s5", 1, 9)] {
        let deeper = helper_start(id, "n1", "", floor);
        let mut req = v1::CommandRequest::decode(deeper.payload.as_slice()).unwrap();
        let Some(command_request::Command::HelperStart(h)) = &mut req.command else {
            panic!("not a helper start");
        };
        h.from_agent = "agent-7".into();
        h.start_id = vec![start; 16];
        n2.send(&f(STREAM_COMMANDS, 0, req.encode_to_vec()))
            .await
            .unwrap();
        let got = command_to_node(&mut n1, Duration::from_secs(5))
            .await
            .unwrap();
        let Some(command_request::Command::HelperStart(h)) = got.command else {
            panic!("not a helper start");
        };
        assert_eq!(
            (
                h.origin.as_str(),
                h.depth,
                h.root_node.as_str(),
                h.root_agent.as_str()
            ),
            ("n2", 3, "n1", "agent-3")
        );
    }
    // Refusals: itself and an unknown machine.
    for (id, target, code) in [
        ("s3", "n1", "protocol.invalid_message"),
        ("s4", "nowhere", "node.unknown"),
    ] {
        n1.send(&helper_start(id, target, "", 0)).await.unwrap();
        let r = response(&mut n1).await;
        assert_eq!((r.request_id.as_str(), err_code(&r)), (id, code));
    }
}

#[tokio::test]
async fn a_session_ended_from_the_persons_list_closes_its_live_connection() {
    // ADR-0067 rung 5: ending a session from "Where you're signed in" ends the window that holds it, at its next check.
    std::env::set_var("AGORA_RECHECK_MS", "100");
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let signin = agora_hub::signin::SignIn::new(hub.store(), Arc::new(Lockout::new()));
    let now = agora_hub::server::now_ms();
    let here = signin
        .redeem(&signin.create_code(now).unwrap(), now)
        .unwrap();
    let there = signin
        .redeem(&signin.create_code(now).unwrap(), now)
        .unwrap();
    let st = Arc::new(ServerState {
        hub: Arc::clone(&hub),
        support: support(),
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(agora_hub::signin::HubSessions::new(Arc::clone(&hub))),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let mut kept = dial(addr, Some(&here)).await;
    subscribe(&mut kept, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut kept).await.kind, kinds::SNAPSHOT);
    let mut ended = dial(addr, Some(&there)).await;
    subscribe(&mut ended, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut ended).await.kind, kinds::SNAPSHOT);

    let rows = signin.own_sessions(&here, now).unwrap().unwrap();
    let other = rows.iter().find(|r| !r.current).unwrap();
    assert!(signin.end_own(&here, &other.handle, now).unwrap().is_some());
    assert!(closed(&mut ended).await);
    assert!(signin.check(&here, agora_hub::server::now_ms()));
}

/// ADR-0019 Amendment A decision 9: the owner's snapshot marks the node of the hub's own home, by the id and certificate in that
/// home, never by the address a node links from: here every node links over loopback, as one behind `agora hub ssh`'s forward does.
#[tokio::test]
async fn the_owners_snapshot_marks_only_the_node_of_the_hubs_own_home() {
    let st = state(None);
    let ca = Ca::generate("hub ca").unwrap();
    let issue = |node: &str| {
        let mut e = Enrollment::new(st.hub.store());
        let code = e.create_code(server::now_ms()).unwrap();
        let (_, csr) = new_device_request().unwrap();
        e.redeem(&ca, &code, node, &csr, server::now_ms())
            .unwrap()
            .cert_pem
    };
    let home_cert = issue("laptop");
    let source = Arc::new(std::sync::Mutex::new(Some((
        b"laptop\n".to_vec(),
        home_cert.replace('\n', "\r\n").into_bytes(),
    ))));
    let read = Arc::clone(&source);
    st.hub
        .set_local_node_source(Box::new(move || read.lock().unwrap().clone()));
    let addr = start(Arc::clone(&st)).await;
    let mut nodes = Vec::new();
    for (i, id) in ["laptop", "vps"].into_iter().enumerate() {
        let (mut node, t) = node_conn(&st, id).await;
        handshake(&mut node).await;
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event(id, 1, online(id))))
            .await
            .unwrap();
        next_ack(&mut node).await;
        nodes.push((node, t, i));
    }
    let marks = || async {
        let mut c = dial(addr, Some("good-token")).await;
        subscribe(&mut c, v1::Subscribe::default().encode_to_vec()).await;
        let snap = v1::Snapshot::decode(recv(&mut c).await.payload.as_slice()).unwrap();
        let mut m: Vec<(String, bool)> = snap
            .nodes
            .into_iter()
            .map(|n| (n.node_id, n.hub_local))
            .collect();
        m.sort();
        m
    };
    assert_eq!(
        marks().await,
        [("laptop".into(), true), ("vps".into(), false)]
    );
    // Another machine enrolls with the same id (a join code can name any id): the certificate in this home is no longer the newest.
    let _elsewhere = issue("laptop");
    assert_eq!(
        marks().await,
        [("laptop".into(), false), ("vps".into(), false)]
    );
    // No local node, or a garbled one: nothing is marked.
    for garbled in [
        None,
        Some((b"lap top".to_vec(), home_cert.clone().into_bytes())),
        Some((b"vps".to_vec(), b"not a certificate".to_vec())),
    ] {
        *source.lock().unwrap() = garbled;
        assert_eq!(
            marks().await,
            [("laptop".into(), false), ("vps".into(), false)]
        );
    }
}

/// Signs every window in with one role and project scope.
struct As(
    agora_hub::users::Role,
    Option<std::collections::BTreeSet<String>>,
);

impl ClientAuth for As {
    fn check(&self, token: &str) -> bool {
        token == "good-token"
    }
    fn access(&self, token: &str) -> Option<agora_hub::users::Access> {
        self.check(token).then(|| agora_hub::users::Access {
            role: self.0,
            user: "eda".into(),
            projects: self.1.clone(),
            session: String::new(),
            session_key: None,
        })
    }
}

/// ADR-0019 Amendment A decision 9 (review of f7f1727f7): a member, a viewer and a scoped window never get the mark of the hub's own
/// machine, only the owner does.
#[tokio::test]
async fn only_the_owners_window_gets_the_hub_local_mark() {
    use agora_hub::users::Role;
    for (role, projects, marked) in [
        (Role::Owner, None, true),
        (Role::Member, None, false),
        (Role::Viewer, None, false),
        (Role::Member, Some(["laptop/p".to_string()].into()), false),
    ] {
        let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
        let st = Arc::new(ServerState {
            hub,
            support: support(),
            ca: None,
            lockout: Arc::new(Lockout::new()),
            auth: Box::new(As(role, projects.clone())),
            assets: None,
            sessions: None,
        });
        let ca = Ca::generate("hub ca").unwrap();
        let mut e = Enrollment::new(st.hub.store());
        let code = e.create_code(server::now_ms()).unwrap();
        let (_, csr) = new_device_request().unwrap();
        let cert = e
            .redeem(&ca, &code, "laptop", &csr, server::now_ms())
            .unwrap()
            .cert_pem;
        st.hub.set_local_node_source(Box::new(move || {
            Some((b"laptop".to_vec(), cert.clone().into_bytes()))
        }));
        let addr = start(Arc::clone(&st)).await;
        let (mut node, _t) = node_conn(&st, "laptop").await;
        handshake(&mut node).await;
        node.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("laptop", 1, online("laptop")),
        ))
        .await
        .unwrap();
        next_ack(&mut node).await;
        let mut c = dial(addr, Some("good-token")).await;
        subscribe(&mut c, v1::Subscribe::default().encode_to_vec()).await;
        let snap = v1::Snapshot::decode(recv(&mut c).await.payload.as_slice()).unwrap();
        let got = snap
            .nodes
            .iter()
            .any(|n| n.node_id == "laptop" && n.hub_local);
        assert_eq!(got, marked, "{role:?} {projects:?}");
    }
}

/// ADR-0019 Amendment A decision 9 (review of f7f1727f7): the mark rides only snapshots, so an owner who resumes from before the hub saw
/// it change gets a snapshot with the new mark, and one who resumes after that a replay.
#[tokio::test]
async fn an_owner_resuming_across_a_change_of_the_hub_local_mark_gets_a_snapshot() {
    let st = state(None);
    let ca = Ca::generate("hub ca").unwrap();
    let issue = |node: &str| {
        let mut e = Enrollment::new(st.hub.store());
        let code = e.create_code(server::now_ms()).unwrap();
        let (_, csr) = new_device_request().unwrap();
        e.redeem(&ca, &code, node, &csr, server::now_ms())
            .unwrap()
            .cert_pem
    };
    let cert = issue("laptop");
    st.hub.set_local_node_source(Box::new(move || {
        Some((b"laptop".to_vec(), cert.clone().into_bytes()))
    }));
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "laptop").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("laptop", 1, online("laptop")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let first = |after: Option<u64>| async move {
        let mut c = dial(addr, Some("good-token")).await;
        subscribe(
            &mut c,
            v1::Subscribe {
                after_pos: after,
                ..Default::default()
            }
            .encode_to_vec(),
        )
        .await;
        recv(&mut c).await
    };
    let snap = first(None).await;
    assert_eq!(snap.kind, kinds::SNAPSHOT);
    let snap = v1::Snapshot::decode(snap.payload.as_slice()).unwrap();
    assert!(snap
        .nodes
        .iter()
        .any(|n| n.node_id == "laptop" && n.hub_local));
    let seen = snap.pos;
    // Two things happen; a resume from after the first look (past the first of them) is a replay of the second.
    for (seq, id) in [(2, "agent-1"), (3, "agent-2")] {
        node.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("laptop", seq, agent("laptop", id)),
        ))
        .await
        .unwrap();
        next_ack(&mut node).await;
    }
    assert_eq!(first(Some(seen + 1)).await.kind, kinds::POSITIONED_EVENT);
    // The same id enrolls elsewhere: the mark changes, and a window that synced before it takes a snapshot without the mark.
    let _elsewhere = issue("laptop");
    let again = first(Some(seen + 1)).await;
    assert_eq!(again.kind, kinds::SNAPSHOT);
    let again = v1::Snapshot::decode(again.payload.as_slice()).unwrap();
    assert!(again.nodes.iter().all(|n| !n.hub_local));
}

/// ADR-0161: the owner and one member, on one hub.
struct OwnerAndMember;

impl ClientAuth for OwnerAndMember {
    fn check(&self, token: &str) -> bool {
        token == "owner-token" || Scoped.check(token)
    }
    fn access(&self, token: &str) -> Option<agora_hub::users::Access> {
        match token {
            "owner-token" => Some(agora_hub::users::Access {
                role: agora_hub::users::Role::Owner,
                user: "owner".into(),
                projects: None,
                session: String::new(),
                session_key: None,
            }),
            _ => Scoped.access(token),
        }
    }
}

/// ADR-0161, through a real hub: an agent's activity line reaches a window exactly where the agent's state does. The owner's window
/// has every running agent's line in its snapshot (`AgentSnapshot.activity`) and is sent each new line; a member granted `n1/mine`
/// has only that project's, and is never sent another project's line.
#[tokio::test]
async fn an_activity_line_reaches_the_windows_that_see_its_agent_and_no_other() {
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![agora_protocol::handshake::AGENT_ACTIVITY_V1.into()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(OwnerAndMember),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    node.send(&f(
        STREAM_CONTROL,
        kinds::HELLO,
        v1::Hello {
            role: v1::Role::Node as i32,
            protocol_generations: vec![1],
            capabilities: vec![agora_protocol::handshake::AGENT_ACTIVITY_V1.into()],
            build: "t".into(),
            ..Default::default()
        }
        .encode_to_vec(),
    ))
    .await
    .unwrap();
    let w = recv(&mut node).await;
    assert_eq!((w.stream_id, w.kind), (STREAM_CONTROL, kinds::WELCOME));
    node.send(&f(
        STREAM_CONTROL,
        kinds::RESUME,
        v1::Resume::default().encode_to_vec(),
    ))
    .await
    .unwrap();
    assert_eq!(recv(&mut node).await.kind, kinds::RESUME_OK);
    async fn send_event(node: &mut Conn<TcpStream>, seq: &mut u64, body: Body) {
        *seq += 1;
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", *seq, body)))
            .await
            .unwrap();
        next_ack(node).await;
    }
    let mut seq = 0;
    let activity = |agent: &str, path: &str| {
        f(
            STREAM_EVENTS,
            kinds::AGENT_ACTIVITY,
            v1::AgentActivity {
                agent_id: agent.into(),
                tool_kind: v1::ToolKind::Edit as i32,
                path: path.into(),
                since_ms: 1,
                ..Default::default()
            }
            .encode_to_vec(),
        )
    };
    let kept = |hub: &Hub, key: &str| {
        hub.view()
            .0
            .agents
            .get(key)
            .is_some_and(|a| a.activity.is_some())
    };
    send_event(&mut node, &mut seq, online("n1")).await;
    send_event(&mut node, &mut seq, started("a1", "mine")).await;
    send_event(&mut node, &mut seq, started("a2", "theirs")).await;
    node.send(&activity("a1", "src/a1.rs")).await.unwrap();
    node.send(&activity("a2", "src/a2.rs")).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !(kept(&st.hub, "n1/a1") && kept(&st.hub, "n1/a2")) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the hub keeps both lines");

    // The snapshots: the owner's has both lines, the member's only its project's agent, with its line.
    let lines_of = |snap: &v1::Snapshot| {
        let mut v: Vec<(String, String)> = snap
            .agents
            .iter()
            .map(|a| {
                (
                    a.agent_id.clone(),
                    a.activity
                        .as_ref()
                        .map(|l| l.path.clone())
                        .unwrap_or_default(),
                )
            })
            .collect();
        v.sort();
        v
    };
    let mut owner = dial(addr, Some("owner-token")).await;
    subscribe(&mut owner, v1::Subscribe::default().encode_to_vec()).await;
    let fr = recv(&mut owner).await;
    assert_eq!(fr.kind, kinds::SNAPSHOT);
    assert_eq!(
        lines_of(&v1::Snapshot::decode(fr.payload.as_slice()).unwrap()),
        [
            ("n1/a1".to_string(), "src/a1.rs".to_string()),
            ("n1/a2".into(), "src/a2.rs".into())
        ]
    );
    let mut member = dial(addr, Some("good-token")).await;
    subscribe(&mut member, v1::Subscribe::default().encode_to_vec()).await;
    let fr = recv(&mut member).await;
    assert_eq!(fr.kind, kinds::SNAPSHOT);
    assert_eq!(
        lines_of(&v1::Snapshot::decode(fr.payload.as_slice()).unwrap()),
        [("n1/a1".to_string(), "src/a1.rs".to_string())]
    );

    // Live: two agents start, one in each project, and each says what it does.
    send_event(&mut node, &mut seq, started("a3", "mine")).await;
    send_event(&mut node, &mut seq, started("a4", "theirs")).await;
    node.send(&activity("a3", "src/a3.rs")).await.unwrap();
    node.send(&activity("a4", "src/a4.rs")).await.unwrap();
    let activity_of =
        |fr: &Frame| (fr.stream_id, fr.kind) == (STREAM_EVENTS, kinds::AGENT_ACTIVITY);
    // A window sent a snapshot is sent only what changed after it: a3's and a4's lines.
    let mut got = std::collections::BTreeMap::new();
    while !(got.contains_key("n1/a3") && got.contains_key("n1/a4")) {
        let fr = recv(&mut owner).await;
        if activity_of(&fr) {
            let l = v1::AgentActivity::decode(fr.payload.as_slice()).unwrap();
            assert_eq!(l.node_id, "n1");
            got.insert(l.agent_id, l.path);
        }
    }
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got["n1/a3"], "src/a3.rs");
    assert_eq!(got["n1/a4"], "src/a4.rs");
    // The member: a3's line, and nothing of a4's up to a later change, sent after more than one look.
    tokio::time::sleep(Duration::from_millis(1_000)).await;
    send_event(&mut node, &mut seq, working("a1")).await;
    let mut lines = Vec::new();
    loop {
        let fr = recv(&mut member).await;
        if activity_of(&fr) {
            lines.push(
                v1::AgentActivity::decode(fr.payload.as_slice())
                    .unwrap()
                    .agent_id,
            );
            continue;
        }
        if fr.kind != kinds::POSITIONED_EVENT {
            continue;
        }
        let ev = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
        if matches!(ev.event.and_then(|e| e.body), Some(Body::AgentStateChanged(e)) if e.agent_id == "a1")
        {
            break;
        }
    }
    // A line may come again (a look that waited for an agent the window had not met yet sends the lines newer than it again): never
    // another project's, and not a1's, unchanged since the snapshot.
    let lines: std::collections::BTreeSet<String> = lines.into_iter().collect();
    assert_eq!(lines, ["n1/a3".to_string()].into(), "{lines:?}");

    // A line the node sent ahead of its agent's AgentStarted (a backlog, a resume), on a link that then goes quiet: the hub tries it
    // again at the agent's next turn and the window gets it.
    node.send(&activity("a5", "src/a5.rs")).await.unwrap();
    send_event(&mut node, &mut seq, started("a5", "mine")).await;
    let line = tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            let fr = recv(&mut owner).await;
            if activity_of(&fr) {
                let l = v1::AgentActivity::decode(fr.payload.as_slice()).unwrap();
                if l.agent_id == "n1/a5" {
                    return l;
                }
            }
        }
    })
    .await
    .expect("the line tried again reaches the window");
    assert_eq!(line.path, "src/a5.rs");
}

/// t-3741 (hub step), through a real hub: a member granted `n1/mine` writes in `mine`'s Team chat. Their post to everyone reaches
/// n1's agent of `mine` only (n2 runs one too, and agreed, but the member holds nothing there), and `delivered_to` counts it; the
/// post is sent as the hub's, naming the person; their window is shown the record; a direct post to n2's agent is the same answer as
/// one to an agent that does not exist; each is one audit row naming the project and the recipient, never the text.
#[tokio::test]
async fn a_members_team_chat_post_reaches_only_the_agents_they_could_give_a_task_to() {
    let team_chat = agora_protocol::handshake::TEAM_CHAT_POST_V1;
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![team_chat.to_string()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(Scoped),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut n1, _t1) = node_conn(&st, "n1").await;
    handshake_offering(&mut n1, &[team_chat]).await;
    for (seq, body) in [
        (1, online("n1")),
        (2, started("a1", "mine")),
        (3, started("a2", "theirs")),
    ] {
        n1.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut n1).await;
    }
    let (mut n2, _t2) = node_conn(&st, "n2").await;
    handshake_offering(&mut n2, &[team_chat]).await;
    let b1 = match started("b1", "mine") {
        Body::AgentStarted(a) => Body::AgentStarted(v1::AgentStarted {
            node_id: "n2".into(),
            ..a
        }),
        _ => unreachable!(),
    };
    for (seq, body) in [(1, online("n2")), (2, b1)] {
        n2.send(&f(STREAM_EVENTS, kinds::EVENT, event("n2", seq, body)))
            .await
            .unwrap();
        next_ack(&mut n2).await;
    }

    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let post = |id: &str, to: &str| {
        command_frame(
            id,
            "",
            command_request::Command::TeamChatPost(v1::TeamChatPost {
                project_id: "mine".into(),
                to_agent_id: to.into(),
                body: "secret words".into(),
            }),
        )
    };
    // The answer, past the events the window hears meanwhile (the record of its own post among them).
    async fn answer(
        client: &mut Conn<TcpStream>,
        id: &str,
    ) -> (v1::CommandResponse, Vec<v1::PersonMessagePosted>) {
        let mut seen = Vec::new();
        loop {
            let fr = recv(client).await;
            if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
                let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
                assert_eq!(r.request_id, id);
                return (r, seen);
            }
            if fr.kind == kinds::POSITIONED_EVENT {
                let ev = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
                if let Some(Body::PersonMessagePosted(m)) = ev.event.and_then(|e| e.body) {
                    seen.push(m);
                }
            }
        }
    }

    // The member's window is shown its post's record (it may come before or after the answer).
    let mut shown = Vec::new();
    client.send(&post("c1", "")).await.unwrap();
    let (r, seen) = answer(&mut client, "c1").await;
    shown.extend(seen);
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::TeamChatPosted(posted)),
    })) = r.result
    else {
        panic!("not posted: {r:?}");
    };
    assert_eq!(
        (posted.message_id.as_str(), posted.delivered_to),
        ("p-1", 1)
    );
    let sent = command_to_node(&mut n1, Duration::from_secs(5))
        .await
        .expect("n1 gets it");
    let Some(command_request::Command::MeshPost(p)) = sent.command else {
        panic!("not a mesh post");
    };
    assert_eq!(
        (
            p.to.as_str(),
            p.body.as_str(),
            p.origin.as_str(),
            p.from_agent.as_str(),
            p.from_person.as_str()
        ),
        ("a1", "[#team] secret words", "hub", "", "person:eda")
    );
    assert!(
        command_to_node(&mut n2, Duration::from_millis(300))
            .await
            .is_none(),
        "n2's agent is not the member's to reach"
    );
    client.send(&post("c2", "n2/b1")).await.unwrap();
    let (r, seen) = answer(&mut client, "c2").await;
    shown.extend(seen);
    assert_eq!(err_code(&r), "mesh.recipient_unknown");
    client.send(&post("c3", "n1/nobody")).await.unwrap();
    let (r, seen) = answer(&mut client, "c3").await;
    shown.extend(seen);
    assert_eq!(err_code(&r), "mesh.recipient_unknown");
    assert!(command_to_node(&mut n2, Duration::from_millis(300))
        .await
        .is_none());
    // One that names a machine is refused, and audited (agora-ac's n1).
    client
        .send(&command_frame(
            "c4",
            "n1",
            command_request::Command::TeamChatPost(v1::TeamChatPost {
                project_id: "mine".into(),
                to_agent_id: String::new(),
                body: "secret words".into(),
            }),
        ))
        .await
        .unwrap();
    let (r, seen) = answer(&mut client, "c4").await;
    shown.extend(seen);
    assert_eq!(err_code(&r), "protocol.invalid_message");
    // A retry with its key answers the first post, sends nothing again and writes no row (agora-ac's n3).
    let keyed = |id: &str| {
        let req = v1::CommandRequest {
            request_id: id.into(),
            idempotency_key: "k1".into(),
            target_node: String::new(),
            command: Some(command_request::Command::TeamChatPost(v1::TeamChatPost {
                project_id: "mine".into(),
                to_agent_id: "n1/a1".into(),
                body: "secret again".into(),
            })),
        };
        f(STREAM_COMMANDS, 0, req.encode_to_vec())
    };
    let mut answers = Vec::new();
    for id in ["c5", "c6"] {
        client.send(&keyed(id)).await.unwrap();
        let (r, seen) = answer(&mut client, id).await;
        shown.extend(seen);
        let Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::TeamChatPosted(posted)),
        })) = r.result
        else {
            panic!("not posted: {r:?}");
        };
        answers.push((posted.message_id, posted.delivered_to));
    }
    assert_eq!(answers, [("p-2".to_string(), 1), ("p-2".to_string(), 1)]);
    assert!(command_to_node(&mut n1, Duration::from_secs(5))
        .await
        .is_some());
    assert!(
        command_to_node(&mut n1, Duration::from_millis(300))
            .await
            .is_none(),
        "the retry sent nothing"
    );
    // The records may trail the answers.
    while shown.len() < 2 {
        let fr = recv(&mut client).await;
        if fr.kind == kinds::POSITIONED_EVENT {
            let ev = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
            if let Some(Body::PersonMessagePosted(m)) = ev.event.and_then(|e| e.body) {
                shown.push(m);
            }
        }
    }
    assert_eq!(
        shown
            .iter()
            .map(|m| (m.message_id.as_str(), m.person_id.as_str(), m.delivered_to))
            .collect::<Vec<_>>(),
        [("p-1", "eda", 1), ("p-2", "eda", 1)]
    );

    let rows: Vec<_> = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, Some("eda"), 100)
        .unwrap()
        .into_iter()
        .filter(|e| e.action == "TeamChatPost")
        .collect();
    assert_eq!(
        rows.iter()
            .map(|e| (
                e.outcome.as_str(),
                e.project_id.as_str(),
                e.agent_id.as_str()
            ))
            .collect::<Vec<_>>(),
        [
            ("ok", "mine", "everyone"),
            ("mesh.recipient_unknown", "mine", "n2/b1"),
            ("mesh.recipient_unknown", "mine", "n1/nobody"),
            ("protocol.invalid_message", "mine", "everyone"),
            ("ok", "mine", "n1/a1"),
        ]
    );
    assert!(
        !format!("{rows:?}").contains("secret"),
        "the text is never in the audit"
    );
    // A window of theirs opened later is shown the post in its snapshot.
    let mut later = dial(addr, Some("good-token")).await;
    subscribe(&mut later, v1::Subscribe::default().encode_to_vec()).await;
    let fr = recv(&mut later).await;
    assert_eq!(fr.kind, kinds::SNAPSHOT);
    let snap = v1::Snapshot::decode(fr.payload.as_slice()).unwrap();
    let kept: Vec<(String, String)> = snap
        .recent_messages
        .into_iter()
        .filter_map(|p| match p.event.and_then(|e| e.body) {
            Some(Body::PersonMessagePosted(m)) => Some((m.message_id, m.body)),
            _ => None,
        })
        .collect();
    assert_eq!(
        kept,
        [
            ("p-1".to_string(), "secret words".to_string()),
            ("p-2".to_string(), "secret again".to_string())
        ]
    );
}

/// ADR-0192 (t-10593), through a real hub: the owner's message to every agent reaches n1's agent marked (n1 agreed
/// `mesh.broadcast.v1`) and n2's as a plain person's post (n2 agreed only `team_chat.post.v1`); the owner's windows are shown its record,
/// live and in a later snapshot, a member's never; a member's attempt and one naming a machine are refused; each is one audit row, never
/// the text.
#[tokio::test]
async fn the_owners_message_to_every_agent_reaches_both_machines_and_only_the_owners_windows() {
    let team_chat = agora_protocol::handshake::TEAM_CHAT_POST_V1;
    let broadcast = agora_protocol::handshake::MESH_BROADCAST_V1;
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![team_chat.to_string(), broadcast.to_string()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(OwnerAndMember),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut n1, _t1) = node_conn(&st, "n1").await;
    handshake_offering(&mut n1, &[team_chat, broadcast]).await;
    for (seq, body) in [(1, online("n1")), (2, started("a1", "mine"))] {
        n1.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut n1).await;
    }
    let (mut n2, _t2) = node_conn(&st, "n2").await;
    handshake_offering(&mut n2, &[team_chat]).await;
    let b1 = match started("b1", "theirs") {
        Body::AgentStarted(a) => Body::AgentStarted(v1::AgentStarted {
            node_id: "n2".into(),
            ..a
        }),
        _ => unreachable!(),
    };
    for (seq, body) in [(1, online("n2")), (2, b1)] {
        n2.send(&f(STREAM_EVENTS, kinds::EVENT, event("n2", seq, body)))
            .await
            .unwrap();
        next_ack(&mut n2).await;
    }

    let mut owner = dial(addr, Some("owner-token")).await;
    subscribe(&mut owner, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut owner).await.kind, kinds::SNAPSHOT);
    let mut member = dial(addr, Some("good-token")).await;
    subscribe(&mut member, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut member).await.kind, kinds::SNAPSHOT);
    let ask = |id: &str, target: &str| {
        command_frame(
            id,
            target,
            command_request::Command::BroadcastPost(v1::BroadcastPost {
                scope: None,
                body: "secret to all".into(),
                wake: true,
                deadline_ms: 0,
            }),
        )
    };
    // The answer, past the events the window hears meanwhile (the records among them).
    async fn answer(
        client: &mut Conn<TcpStream>,
        id: &str,
    ) -> (v1::CommandResponse, Vec<v1::BroadcastRecord>) {
        let mut seen = Vec::new();
        loop {
            let fr = recv(client).await;
            if (fr.stream_id, fr.kind) == (STREAM_COMMANDS, 1) {
                let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
                assert_eq!(r.request_id, id);
                return (r, seen);
            }
            if fr.kind == kinds::POSITIONED_EVENT {
                let ev = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
                if let Some(Body::BroadcastPosted(m)) = ev.event.and_then(|e| e.body) {
                    seen.push(m);
                }
            }
        }
    }

    member.send(&ask("m1", "")).await.unwrap();
    let (r, _) = answer(&mut member, "m1").await;
    assert_eq!(err_code(&r), "auth.forbidden");
    owner.send(&ask("o1", "n1")).await.unwrap();
    let (r, mut shown) = answer(&mut owner, "o1").await;
    assert_eq!(err_code(&r), "protocol.invalid_message");
    owner.send(&ask("o2", "")).await.unwrap();
    let (r, seen) = answer(&mut owner, "o2").await;
    shown.extend(seen);
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::BroadcastPosted(posted)),
    })) = r.result
    else {
        panic!("not posted: {r:?}");
    };
    assert_eq!((posted.delivered_to, posted.waiting_nodes), (2, 0));
    let copy = |c: v1::CommandRequest| match c.command {
        Some(command_request::Command::MeshPost(p)) => p,
        other => panic!("not a mesh post: {other:?}"),
    };
    let one = copy(
        command_to_node(&mut n1, Duration::from_secs(5))
            .await
            .expect("n1 gets it"),
    );
    let two = copy(
        command_to_node(&mut n2, Duration::from_secs(5))
            .await
            .expect("n2 gets it"),
    );
    for (p, to) in [(&one, "a1"), (&two, "b1")] {
        assert_eq!(
            (
                p.to.as_str(),
                p.body.as_str(),
                p.origin.as_str(),
                p.from_person.as_str()
            ),
            (to, "[#all] secret to all", "hub", "person:owner")
        );
    }
    assert_eq!(one.post_id, two.post_id);
    assert_eq!(
        one.broadcast,
        Some(v1::BroadcastMark {
            broadcast_id: posted.broadcast_id.clone(),
            wake: true,
        })
    );
    assert_eq!(two.broadcast, None, "n2 did not agree the mark");
    // The owner's window is shown the record (it may trail the answer).
    while shown.is_empty() {
        let fr = recv(&mut owner).await;
        if fr.kind == kinds::POSITIONED_EVENT {
            let ev = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
            if let Some(Body::BroadcastPosted(m)) = ev.event.and_then(|e| e.body) {
                shown.push(m);
            }
        }
    }
    assert_eq!(
        shown
            .iter()
            .map(|m| (
                m.broadcast_id.as_str(),
                m.person_id.as_str(),
                m.delivered_to,
                m.body.as_str()
            ))
            .collect::<Vec<_>>(),
        [(posted.broadcast_id.as_str(), "owner", 2, "secret to all")]
    );
    // The member's window is never sent it.
    let end = tokio::time::Instant::now() + Duration::from_millis(500);
    while let Ok(Ok(Some(fr))) = tokio::time::timeout(
        end.saturating_duration_since(tokio::time::Instant::now()),
        member.recv(),
    )
    .await
    {
        if fr.kind == kinds::POSITIONED_EVENT {
            let ev = v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap();
            assert!(
                !matches!(
                    ev.event.and_then(|e| e.body),
                    Some(Body::BroadcastPosted(_))
                ),
                "a member's window is sent the owner's broadcast"
            );
        }
    }

    let rows: Vec<_> = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, None, 100)
        .unwrap()
        .into_iter()
        .filter(|e| e.action == "BroadcastPost")
        .collect();
    assert_eq!(
        rows.iter()
            .map(|e| (e.who.as_str(), e.outcome.as_str(), e.agent_id.as_str()))
            .collect::<Vec<_>>(),
        [
            ("eda", "auth.forbidden", ""),
            ("owner", "protocol.invalid_message", "everyone"),
            ("owner", "ok", "everyone"),
        ]
    );
    assert!(
        !format!("{rows:?}").contains("secret"),
        "the text is never in the audit"
    );
    // A window opened later: the owner's snapshot keeps the record, a member's does not.
    let kept = |snap: v1::Snapshot| {
        snap.recent_messages
            .into_iter()
            .filter_map(|p| match p.event.and_then(|e| e.body) {
                Some(Body::BroadcastPosted(m)) => Some(m.broadcast_id),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for (token, want) in [
        ("owner-token", vec![posted.broadcast_id.clone()]),
        ("good-token", vec![]),
    ] {
        let mut later = dial(addr, Some(token)).await;
        subscribe(&mut later, v1::Subscribe::default().encode_to_vec()).await;
        let fr = recv(&mut later).await;
        assert_eq!(fr.kind, kinds::SNAPSHOT);
        assert_eq!(
            kept(v1::Snapshot::decode(fr.payload.as_slice()).unwrap()),
            want,
            "{token}"
        );
    }
}

/// ADR-0192 section 3 (t-10594): a machine that is away when the owner writes to every agent is counted as waiting; when it links again
/// before the deadline it is handed the copy once, with the post's own id and mark, and a later link of it gets nothing more. A late
/// delivery writes no audit row.
#[tokio::test]
async fn a_message_to_every_agent_waits_for_a_machine_that_is_away_and_reaches_it_once_when_it_is_back(
) {
    let broadcast = agora_protocol::handshake::MESH_BROADCAST_V1;
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![broadcast.to_string()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(OwnerAndMember),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut n1, _t1) = node_conn(&st, "n1").await;
    handshake_offering(&mut n1, &[broadcast]).await;
    for (seq, body) in [(1, online("n1")), (2, started("a1", "mine"))] {
        n1.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut n1).await;
    }
    let (mut n2, task) = node_conn(&st, "n2").await;
    handshake_offering(&mut n2, &[broadcast]).await;
    let b1 = match started("b1", "theirs") {
        Body::AgentStarted(a) => Body::AgentStarted(v1::AgentStarted {
            node_id: "n2".into(),
            ..a
        }),
        _ => unreachable!(),
    };
    for (seq, body) in [(1, online("n2")), (2, b1)] {
        n2.send(&f(STREAM_EVENTS, kinds::EVENT, event("n2", seq, body)))
            .await
            .unwrap();
        next_ack(&mut n2).await;
    }
    // n2 goes away; its agent still runs there as far as the hub knows.
    drop(n2);
    let _ = task.await;
    until("n2 to leave", || !st.hub.router().is_connected("n2")).await;

    let mut owner = dial(addr, Some("owner-token")).await;
    subscribe(&mut owner, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut owner).await.kind, kinds::SNAPSHOT);
    owner
        .send(&command_frame(
            "o1",
            "",
            command_request::Command::BroadcastPost(v1::BroadcastPost {
                scope: None,
                body: "back soon".into(),
                wake: false,
                deadline_ms: 0,
            }),
        ))
        .await
        .unwrap();
    let posted = loop {
        let fr = recv(&mut owner).await;
        if (fr.stream_id, fr.kind) != (STREAM_COMMANDS, 1) {
            continue;
        }
        let r = v1::CommandResponse::decode(fr.payload.as_slice()).unwrap();
        let Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::BroadcastPosted(posted)),
        })) = r.result
        else {
            panic!("not posted: {r:?}");
        };
        break posted;
    };
    assert_eq!((posted.delivered_to, posted.waiting_nodes), (1, 1));
    let copy = |c: Option<v1::CommandRequest>| match c.and_then(|c| c.command) {
        Some(command_request::Command::MeshPost(p)) => p,
        other => panic!("not a mesh post: {other:?}"),
    };
    let live = copy(command_to_node(&mut n1, Duration::from_secs(5)).await);
    assert_eq!(live.to, "a1");

    // n2 comes back: its agent is handed the same post, once.
    let (mut n2, task) = node_conn(&st, "n2").await;
    handshake_offering(&mut n2, &[broadcast]).await;
    let late = copy(command_to_node(&mut n2, Duration::from_secs(5)).await);
    assert_eq!(
        (
            late.to.as_str(),
            late.body.as_str(),
            late.from_person.as_str()
        ),
        ("b1", "[#all] back soon", "person:owner")
    );
    assert_eq!(late.post_id, live.post_id);
    assert_eq!(
        late.broadcast,
        Some(v1::BroadcastMark {
            broadcast_id: posted.broadcast_id.clone(),
            wake: false,
        })
    );
    drop(n2);
    let _ = task.await;
    until("n2 to leave again", || !st.hub.router().is_connected("n2")).await;
    let (mut n2, _t2) = node_conn(&st, "n2").await;
    handshake_offering(&mut n2, &[broadcast]).await;
    assert!(
        command_to_node(&mut n2, Duration::from_millis(500))
            .await
            .is_none(),
        "handed once"
    );
    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, None, 100)
        .unwrap()
        .into_iter()
        .filter(|e| e.action == "BroadcastPost")
        .count();
    assert_eq!(rows, 1, "a late delivery writes no audit row");
}

/// ADR-0166 step 3, through a real hub: a running updater's output lines reach the owner's window only, named after the link's node
/// whatever the frame says; a member's window is sent none of them, nor the stored outcome. A node link that did not agree on
/// `agent.self_update.v1` has its lines dropped.
#[tokio::test]
async fn an_updaters_lines_and_outcome_reach_the_owners_window_only() {
    let self_update = agora_protocol::handshake::AGENT_SELF_UPDATE_V1;
    let st = Arc::new(ServerState {
        hub: Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap()),
        support: Support {
            generations: vec![1],
            capabilities: vec![self_update.into()],
            required: vec![],
        },
        ca: None,
        lockout: Arc::new(Lockout::new()),
        auth: Box::new(OwnerAndMember),
        assets: None,
        sessions: None,
    });
    let addr = start(Arc::clone(&st)).await;
    async fn link(
        st: &Arc<ServerState>,
        name: &'static str,
        caps: &[&str],
    ) -> (Conn<TcpStream>, tokio::task::JoinHandle<()>) {
        let (mut node, t) = node_conn(st, name).await;
        node.send(&f(
            STREAM_CONTROL,
            kinds::HELLO,
            v1::Hello {
                role: v1::Role::Node as i32,
                protocol_generations: vec![1],
                capabilities: caps.iter().map(|c| c.to_string()).collect(),
                build: "t".into(),
                ..Default::default()
            }
            .encode_to_vec(),
        ))
        .await
        .unwrap();
        let w = recv(&mut node).await;
        assert_eq!((w.stream_id, w.kind), (STREAM_CONTROL, kinds::WELCOME));
        node.send(&f(
            STREAM_CONTROL,
            kinds::RESUME,
            v1::Resume::default().encode_to_vec(),
        ))
        .await
        .unwrap();
        assert_eq!(recv(&mut node).await.kind, kinds::RESUME_OK);
        node.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event(name, 1, online(name)),
        ))
        .await
        .unwrap();
        next_ack(&mut node).await;
        (node, t)
    }
    let line = |id: &str, seq: u64, text: &str| {
        f(
            STREAM_EVENTS,
            kinds::AGENT_SELF_UPDATE_OUTPUT,
            v1::AgentSelfUpdateOutput {
                update_id: id.into(),
                node_id: "someone-else".into(),
                seq,
                stderr: false,
                line: text.into(),
                cut: false,
            }
            .encode_to_vec(),
        )
    };
    let (mut n1, _t1) = link(&st, "n1", &[self_update]).await;
    let (mut n2, _t2) = link(&st, "n2", &[]).await;
    let mut owner = dial(addr, Some("owner-token")).await;
    subscribe(&mut owner, v1::Subscribe::default().encode_to_vec()).await;
    while recv(&mut owner).await.kind != kinds::SNAPSHOT {}
    let mut member = dial(addr, Some("good-token")).await;
    subscribe(&mut member, v1::Subscribe::default().encode_to_vec()).await;
    while recv(&mut member).await.kind != kinds::SNAPSHOT {}

    // n2 did not agree: its line is dropped. n1's two lines reach the owner, named after n1.
    n2.send(&line("su-1-0", 1, "from n2")).await.unwrap();
    n1.send(&line("su-1-0", 1, "Checking for updates..."))
        .await
        .unwrap();
    n1.send(&line("su-1-0", 2, "Updated to 2.0.0"))
        .await
        .unwrap();
    let is_line =
        |fr: &Frame| (fr.stream_id, fr.kind) == (STREAM_EVENTS, kinds::AGENT_SELF_UPDATE_OUTPUT);
    let mut got = Vec::new();
    while got.len() < 2 {
        let fr = recv(&mut owner).await;
        if is_line(&fr) {
            got.push(v1::AgentSelfUpdateOutput::decode(fr.payload.as_slice()).unwrap());
        }
    }
    assert!(got.iter().all(|l| l.node_id == "n1"), "{got:?}");
    assert_eq!(
        got.iter().map(|l| l.line.as_str()).collect::<Vec<_>>(),
        ["Checking for updates...", "Updated to 2.0.0"]
    );

    // The outcome is stored: the owner is sent it, the member is not (the next event it is sent is n1's later one).
    n1.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event(
            "n1",
            2,
            Body::AgentSelfUpdateFinished(v1::AgentSelfUpdateFinished {
                update_id: "su-1-0".into(),
                node_id: "n1".into(),
                kind: "claude-code".into(),
                from_version: "1.0.0".into(),
                to_version: "2.0.0".into(),
                ..Default::default()
            }),
        ),
    ))
    .await
    .unwrap();
    next_ack(&mut n1).await;
    n1.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 3, started("a1", "mine")),
    ))
    .await
    .unwrap();
    next_ack(&mut n1).await;
    let body_of = |fr: &Frame| {
        (fr.kind == kinds::POSITIONED_EVENT)
            .then(|| v1::PositionedEvent::decode(fr.payload.as_slice()).unwrap())
            .and_then(|pe| pe.event)
            .and_then(|e| e.body)
    };
    loop {
        let fr = recv(&mut owner).await;
        assert!(
            !is_line(&fr)
                || v1::AgentSelfUpdateOutput::decode(fr.payload.as_slice())
                    .unwrap()
                    .node_id
                    == "n1"
        );
        if let Some(Body::AgentSelfUpdateFinished(done)) = body_of(&fr) {
            assert_eq!(done.to_version, "2.0.0");
            break;
        }
    }
    loop {
        let fr = recv(&mut member).await;
        assert!(!is_line(&fr), "a member's window is sent an updater's line");
        match body_of(&fr) {
            Some(Body::AgentSelfUpdateFinished(_)) => {
                panic!("a member's window is sent the outcome")
            }
            Some(Body::AgentStarted(a)) if a.agent_id == "a1" => break,
            _ => {}
        }
    }
}

/// ADR-0019 Amendment C (t-5509 slice 2b): the owner's window keeps a known release through the hub's own path. A version not known
/// is answered at once; a known one is answered when the keeper is done, while the window's connection goes on serving; a refused
/// keep comes back as its code. Each is in the audit trail, the started ones `sent` first and then finished with their answer.
#[tokio::test]
async fn a_windows_release_keep_is_answered_when_kept_and_audited_both_times() {
    let st = state(None);
    let dir = std::env::temp_dir().join(format!("agora-hub-window-keep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let known = agora_hub::releases::known_dir(&dir);
    let manifest = |at: &std::path::Path, version: &str| {
        std::fs::create_dir_all(at).unwrap();
        std::fs::write(
            at.join("agora-manifest.json"),
            format!(
                "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"stable\",\"published_ms\":1,\"targets\":[{{\"target\":\"x86_64-unknown-linux-gnu\",\"file\":\"agora-x86_64-unknown-linux-gnu\",\"size\":3,\"sha256\":\"{}\"}}]}}\n",
                "b".repeat(64)
            ),
        )
        .unwrap();
        std::fs::write(at.join("agora-manifest.json.sig"), "sig").unwrap();
    };
    manifest(&known.join("999.0.0"), "999.0.0");
    st.hub
        .keep_releases_in(dir.clone(), |d, r| std::fs::File::open(d.join(r)));
    // The keeper waits for the test's word, then keeps the release (here: its folder) or refuses it.
    let (go, wait) = std::sync::mpsc::channel::<Result<(), agora_protocol::Error>>();
    let wait = std::sync::Mutex::new(wait);
    let kept_dir = dir.clone();
    st.hub.keep_known_releases_with(Arc::new(move |v: &str| {
        wait.lock().unwrap().recv().unwrap()?;
        manifest(&kept_dir.join(v), v);
        Ok(())
    }));
    let addr = start(Arc::clone(&st)).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let keep = |id: &str, version: &str| {
        let req = v1::CommandRequest {
            request_id: id.into(),
            command: Some(command_request::Command::ReleaseKeep(v1::ReleaseKeep {
                version: version.into(),
            })),
            ..Default::default()
        };
        f(STREAM_COMMANDS, 0, req.encode_to_vec())
    };

    client.send(&keep("k1", "998.0.0")).await.unwrap();
    let r = response(&mut client).await;
    assert_eq!(
        (r.request_id.as_str(), err_code(&r)),
        ("k1", "update.not_available")
    );

    client.send(&keep("k2", "999.0.0")).await.unwrap();
    // While it downloads, the window is served: a second keep is answered at once.
    client.send(&keep("k3", "999.0.0")).await.unwrap();
    let r = response(&mut client).await;
    assert_eq!((r.request_id.as_str(), err_code(&r)), ("k3", "update.busy"));
    go.send(Ok(())).unwrap();
    let r = response(&mut client).await;
    assert_eq!(r.request_id, "k2");
    let Some(command_response::Result::Ok(v1::CommandOk {
        result: Some(command_ok::Result::ReleaseKeep(k)),
    })) = r.result
    else {
        panic!("expected the kept release: {r:?}");
    };
    assert_eq!(k.release.unwrap().version, "999.0.0");

    // A refused keep: another known version, the keeper's code in the answer.
    manifest(&known.join("999.1.0"), "999.1.0");
    client.send(&keep("k4", "999.1.0")).await.unwrap();
    go.send(Err(agora_protocol::Error::new(
        agora_protocol::ErrorCode::UpdateSignature,
    )
    .with("what", "manifest")))
        .unwrap();
    let r = response(&mut client).await;
    assert_eq!(
        (r.request_id.as_str(), err_code(&r)),
        ("k4", "update.signature")
    );

    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, None, 100)
        .unwrap();
    let mut seen: Vec<(&str, &str)> = rows
        .iter()
        .filter(|e| e.action == "ReleaseKeep")
        .map(|e| (e.action.as_str(), e.outcome.as_str()))
        .collect();
    seen.sort();
    assert_eq!(
        seen,
        [
            ("ReleaseKeep", "ok"),
            ("ReleaseKeep", "update.busy"),
            ("ReleaseKeep", "update.not_available"),
            ("ReleaseKeep", "update.signature"),
        ],
        "{rows:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn agent_images_follow_project_scope_and_only_the_asking_window_gets_the_path() {
    use agora_protocol::handshake::AGENT_ATTACH_V1;
    use command_request::Command as C;
    let st = Arc::new(ServerState {
        support: Support {
            capabilities: vec![AGENT_ATTACH_V1.into()],
            ..support()
        },
        auth: Box::new(OwnerAndMember),
        ..Arc::into_inner(state(None)).unwrap()
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake_offering(&mut node, &[AGENT_ATTACH_V1]).await;
    for (i, body) in [online("n1"), started("a1", "mine"), started("a2", "theirs")]
        .into_iter()
        .enumerate()
    {
        node.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event("n1", i as u64 + 1, body),
        ))
        .await
        .unwrap();
        next_ack(&mut node).await;
    }
    let mut member = dial(addr, Some("good-token")).await;
    let mut owner = dial(addr, Some("owner-token")).await;
    for c in [&mut member, &mut owner] {
        subscribe(c, v1::Subscribe::default().encode_to_vec()).await;
        assert_eq!(recv(c).await.kind, kinds::SNAPSHOT);
    }
    let id = vec![42; 16];
    let chunk = |agent: &str| {
        C::AgentAttach(v1::AgentAttach {
            agent_id: agent.into(),
            attachment_id: id.clone(),
            mime: "image/gif".into(),
            index: 0,
            total: 1,
            size: 6,
            data: b"GIF89a".to_vec(),
        })
    };
    member
        .send(&catalog_request("other", "n1", chunk("a2")))
        .await
        .unwrap();
    assert_eq!(err_code(&response(&mut member).await), "auth.forbidden");
    let result = command_ok::Result::AgentAttach(v1::AgentAttachResult {
        attachment_id: id.clone(),
        complete: true,
        name: "secret.gif".into(),
        path: "/private/secret.gif".into(),
        size: 6,
    });
    member
        .send(&catalog_request("same", "n1", chunk("a1")))
        .await
        .unwrap();
    assert_eq!(node_answers(&mut node, result.clone()).await, chunk("a1"));
    let reply = response(&mut member).await;
    assert_eq!(reply.request_id, "same");
    assert_eq!(
        reply.result,
        Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(result)
        }))
    );
    // A second window with the same local request id sees only its own reply.
    owner.send(&routed("same", "n1")).await.unwrap();
    assert!(matches!(
        node_answers(&mut node, command_ok::Result::Empty(v1::Empty {})).await,
        C::AgentList(_)
    ));
    assert!(matches!(
        response(&mut owner).await.result,
        Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(command_ok::Result::Empty(_))
        }))
    ));
    let prompt = C::AgentPrompt(v1::AgentPrompt {
        agent_id: "a1".into(),
        text: "private-caption".into(),
        attachment_ids: vec![id, vec![7; 16]],
    });
    member
        .send(&catalog_request("prompt", "n1", prompt.clone()))
        .await
        .unwrap();
    assert_eq!(
        node_answers(&mut node, command_ok::Result::Empty(v1::Empty {})).await,
        prompt
    );
    assert_eq!(response(&mut member).await.request_id, "prompt");
    let rows = agora_hub::audit::Audit::new(st.hub.store())
        .list(0, Some("eda"), 100)
        .unwrap();
    for action in ["AgentAttach[bytes=6]", "AgentPrompt[images=2]"] {
        assert!(
            rows.iter().any(|r| r.action == action
                && r.agent_id == "a1"
                && r.node == "n1"
                && r.outcome == "ok"),
            "{rows:?}"
        );
    }
    for private in ["secret.gif", "GIF89a", "image/gif", "private-caption"] {
        assert!(!format!("{rows:?}").contains(private));
    }
}

#[tokio::test]
async fn agent_images_require_negotiation_but_plain_prompts_still_work() {
    use command_request::Command as C;
    let st = state(None);
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake(&mut node).await;
    node.send(&f(
        STREAM_EVENTS,
        kinds::EVENT,
        event("n1", 1, online("n1")),
    ))
    .await
    .unwrap();
    next_ack(&mut node).await;
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let prompt = |attachment_ids| {
        C::AgentPrompt(v1::AgentPrompt {
            agent_id: "a1".into(),
            text: "message".into(),
            attachment_ids,
        })
    };
    for cmd in [
        C::AgentAttach(v1::AgentAttach {
            agent_id: "a1".into(),
            ..Default::default()
        }),
        prompt(vec![vec![42; 16]]),
    ] {
        client
            .send(&catalog_request("image", "n1", cmd))
            .await
            .unwrap();
        let reply = response(&mut client).await;
        assert_eq!(err_code(&reply), "protocol.capability_missing");
        assert!(format!("{reply:?}").contains(agora_protocol::handshake::AGENT_ATTACH_V1));
    }
    client
        .send(&catalog_request("plain", "n1", prompt(vec![])))
        .await
        .unwrap();
    assert_eq!(
        node_answers(&mut node, command_ok::Result::Empty(v1::Empty {})).await,
        prompt(vec![])
    );
    assert_eq!(response(&mut client).await.request_id, "plain");
}

/// ADR-0199 Amendment B: a prompt of images with no words goes only to a node that offers `chat.images_only.v1` and `agent.attach.v1`;
/// to a node that lacks either it is refused before it is sent, naming the one missing, while a prompt with words and images still goes
/// to a node that takes images.
#[tokio::test]
async fn agent_images_only_prompts_go_only_to_a_node_that_takes_them() {
    use agora_protocol::handshake::{AGENT_ATTACH_V1, CHAT_IMAGES_ONLY_V1};
    use command_request::Command as C;
    let st = Arc::new(ServerState {
        support: Support {
            capabilities: vec![AGENT_ATTACH_V1.into(), CHAT_IMAGES_ONLY_V1.into()],
            ..support()
        },
        ..Arc::into_inner(state(None)).unwrap()
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut older, _t1) = node_conn(&st, "n1").await;
    handshake_offering(&mut older, &[AGENT_ATTACH_V1]).await;
    let (mut newer, _t2) = node_conn(&st, "n2").await;
    handshake_offering(&mut newer, &[AGENT_ATTACH_V1, CHAT_IMAGES_ONLY_V1]).await;
    // Never a node's offer (the node step offers both together); the hub must not lean on that.
    let (mut odd, _t3) = node_conn(&st, "n3").await;
    handshake_offering(&mut odd, &[CHAT_IMAGES_ONLY_V1]).await;
    for (node, name) in [(&mut older, "n1"), (&mut newer, "n2"), (&mut odd, "n3")] {
        node.send(&f(
            STREAM_EVENTS,
            kinds::EVENT,
            event(name, 1, online(name)),
        ))
        .await
        .unwrap();
        next_ack(node).await;
    }
    let mut client = dial(addr, Some("good-token")).await;
    subscribe(&mut client, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut client).await.kind, kinds::SNAPSHOT);
    let prompt = |text: &str| {
        C::AgentPrompt(v1::AgentPrompt {
            agent_id: "a1".into(),
            text: text.into(),
            attachment_ids: vec![vec![42; 16]],
        })
    };
    client
        .send(&catalog_request("bare", "n1", prompt("")))
        .await
        .unwrap();
    let reply = response(&mut client).await;
    assert_eq!(err_code(&reply), "protocol.capability_missing");
    assert!(format!("{reply:?}").contains(CHAT_IMAGES_ONLY_V1));
    client
        .send(&catalog_request("bare", "n3", prompt("")))
        .await
        .unwrap();
    let reply = response(&mut client).await;
    assert_eq!(err_code(&reply), "protocol.capability_missing");
    assert!(format!("{reply:?}").contains(AGENT_ATTACH_V1));
    client
        .send(&catalog_request("worded", "n1", prompt("look")))
        .await
        .unwrap();
    assert_eq!(
        node_answers(&mut older, command_ok::Result::Empty(v1::Empty {})).await,
        prompt("look")
    );
    assert_eq!(response(&mut client).await.request_id, "worded");
    client
        .send(&catalog_request("bare", "n2", prompt("")))
        .await
        .unwrap();
    assert_eq!(
        node_answers(&mut newer, command_ok::Result::Empty(v1::Empty {})).await,
        prompt("")
    );
    assert_eq!(response(&mut client).await.request_id, "bare");
}

/// ADR-0199 Amendment C: a viewer reads a picture of a conversation in their project, one piece at a time on a connection; an agent of
/// another project is refused at the hub.
#[tokio::test]
async fn a_viewer_reads_a_conversations_pictures_one_at_a_time() {
    use agora_hub::users::Role;
    use agora_protocol::handshake::CHAT_IMAGE_READ_V1;
    use command_request::Command as C;
    let role = Arc::new(std::sync::Mutex::new(Role::Viewer));
    let st = Arc::new(ServerState {
        support: Support {
            capabilities: vec![CHAT_IMAGE_READ_V1.into()],
            ..support()
        },
        auth: Box::new(InOneProject(Arc::clone(&role))),
        ..Arc::into_inner(state(None)).unwrap()
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, _task) = node_conn(&st, "n1").await;
    handshake_offering(&mut node, &[CHAT_IMAGE_READ_V1]).await;
    for (seq, body) in [
        (1, online("n1")),
        (2, started("a1", "mine")),
        (3, started("a2", "theirs")),
    ] {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut node).await;
    }
    let mut viewer = dial(addr, Some("good-token")).await;
    subscribe(&mut viewer, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut viewer).await.kind, kinds::SNAPSHOT);
    let read = |agent: &str, index| {
        C::AgentImageRead(v1::AgentImageRead {
            agent_id: agent.into(),
            attachment_id: vec![1; 16],
            index,
        })
    };
    let piece = || {
        command_ok::Result::AgentImageRead(v1::AgentImageReadResult {
            mime: "image/png".into(),
            size: 3,
            total: 1,
            data: vec![1, 2, 3],
        })
    };
    let theirs = catalog_request("theirs", "n1", read("a2", 0));
    viewer.send(&theirs).await.unwrap();
    assert_eq!(err_code(&response(&mut viewer).await), "auth.forbidden");
    for (id, index) in [("first", 0), ("second", 1)] {
        let request = catalog_request(id, "n1", read("a1", index));
        viewer.send(&request).await.unwrap();
    }
    let refused = response(&mut viewer).await;
    assert_eq!(refused.request_id, "second");
    assert_eq!(err_code(&refused), "node.resource_limit");
    assert_eq!(node_answers(&mut node, piece()).await, read("a1", 0));
    let first = response(&mut viewer).await;
    assert_eq!(first.request_id, "first");
    assert!(format!("{first:?}").contains("image/png"));
    // Answered: the next one goes.
    let next = catalog_request("next", "n1", read("a1", 1));
    viewer.send(&next).await.unwrap();
    assert_eq!(node_answers(&mut node, piece()).await, read("a1", 1));
    assert_eq!(response(&mut viewer).await.request_id, "next");
}

#[tokio::test]
async fn agent_images_are_denied_to_viewers_and_never_queued_for_an_offline_node() {
    use agora_hub::users::Role;
    use agora_protocol::handshake::AGENT_ATTACH_V1;
    use command_request::Command as C;
    let role = Arc::new(std::sync::Mutex::new(Role::Viewer));
    let st = Arc::new(ServerState {
        support: Support {
            capabilities: vec![AGENT_ATTACH_V1.into()],
            ..support()
        },
        auth: Box::new(InOneProject(Arc::clone(&role))),
        ..Arc::into_inner(state(None)).unwrap()
    });
    let addr = start(Arc::clone(&st)).await;
    let (mut node, task) = node_conn(&st, "n1").await;
    handshake_offering(&mut node, &[AGENT_ATTACH_V1]).await;
    for (seq, body) in [(1, online("n1")), (2, started("a1", "mine"))] {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(&mut node).await;
    }
    let mut viewer = dial(addr, Some("good-token")).await;
    subscribe(&mut viewer, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut viewer).await.kind, kinds::SNAPSHOT);
    let chunk = catalog_request(
        "upload",
        "n1",
        C::AgentAttach(v1::AgentAttach {
            agent_id: "a1".into(),
            attachment_id: vec![1; 16],
            mime: "image/gif".into(),
            size: 6,
            index: 0,
            total: 1,
            data: b"GIF89a".to_vec(),
        }),
    );
    let prompt = catalog_request(
        "prompt",
        "n1",
        C::AgentPrompt(v1::AgentPrompt {
            agent_id: "a1".into(),
            text: "look".into(),
            attachment_ids: vec![vec![1; 16]],
        }),
    );
    for request in [&chunk, &prompt] {
        viewer.send(request).await.unwrap();
        assert_eq!(err_code(&response(&mut viewer).await), "auth.forbidden");
    }
    assert_eq!(st.hub.router().node_load(), (0, 0));
    drop(viewer);
    *role.lock().unwrap() = Role::Member;
    let mut member = dial(addr, Some("good-token")).await;
    subscribe(&mut member, v1::Subscribe::default().encode_to_vec()).await;
    assert_eq!(recv(&mut member).await.kind, kinds::SNAPSHOT);
    drop(node);
    let _ = task.await;
    member.send(&chunk).await.unwrap();
    assert_eq!(
        err_code(&answer_to(&mut member, "upload").await),
        "node.offline"
    );
    assert_eq!(st.hub.router().node_load(), (0, 0));
    let (mut node, _t) = node_conn(&st, "n1").await;
    handshake_offering(&mut node, &[AGENT_ATTACH_V1]).await;
    // The first forwarded command on reconnect is a fresh request, not the failed upload.
    member.send(&prompt).await.unwrap();
    assert!(matches!(
        node_command(&mut node).await.command,
        Some(C::AgentPrompt(_))
    ));
}

mod jobs {
    use super::*;
    use agora_hub::users::Role;
    use agora_protocol::handshake::JOB_V1;
    use command_request::Command as C;

    fn change(id: u8, agent: &str) -> Body {
        Body::JobChanged(v1::JobChanged {
            job_id: vec![id; 16],
            agent_id: agent.into(),
            job_class: v1::JobClass::Test as i32,
            state: v1::JobState::Running as i32,
            note: "unit tests".into(),
            ..Default::default()
        })
    }
    fn read(id: u8) -> C {
        C::JobTailRead(v1::JobTailRead {
            node_id: "n1".into(),
            job_id: vec![id; 16],
        })
    }
    fn cancel() -> C {
        C::JobCancel(v1::JobCancel {
            node_id: "n1".into(),
            job_id: vec![1; 16],
        })
    }
    fn tail() -> command_ok::Result {
        command_ok::Result::JobTail(v1::JobTailReadResult {
            tail: format!("{}x", "ü".repeat(2500)),
            cut: false,
        })
    }
    async fn publish(node: &mut Conn<TcpStream>, seq: u64, body: Body) {
        node.send(&f(STREAM_EVENTS, kinds::EVENT, event("n1", seq, body)))
            .await
            .unwrap();
        next_ack(node).await;
    }
    async fn send(client: &mut Conn<TcpStream>, cmd: C) {
        client
            .send(&catalog_request("job", "n1", cmd))
            .await
            .unwrap();
    }
    async fn submit_answer(node: &mut Conn<TcpStream>, request_id: String) {
        let response = v1::CommandResponse {
            request_id,
            result: Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(tail()),
            })),
        };
        node.send(&f(STREAM_COMMANDS, 1, response.encode_to_vec()))
            .await
            .unwrap();
    }
    #[tokio::test]
    async fn jobs_scoped_snapshots_reads_and_cancel_use_the_agents_project() {
        for role in [Role::Viewer, Role::Member] {
            let st = Arc::new(ServerState {
                auth: Box::new(InOneProject(Arc::new(std::sync::Mutex::new(role)))),
                support: Support {
                    capabilities: vec![JOB_V1.into()],
                    ..support()
                },
                ..Arc::into_inner(state(None)).unwrap()
            });
            let addr = start(Arc::clone(&st)).await;
            let (mut node, _t) = node_conn(&st, "n1").await;
            handshake_offering(&mut node, &[JOB_V1]).await;
            for (i, b) in [
                online("n1"),
                started("a1", "mine"),
                started("a2", "other"),
                change(1, "a1"),
                change(2, "a2"),
            ]
            .into_iter()
            .enumerate()
            {
                publish(&mut node, i as u64 + 1, b).await;
            }
            let mut c = dial(addr, Some("good-token")).await;
            subscribe(&mut c, vec![]).await;
            let snap = v1::Snapshot::decode(recv(&mut c).await.payload.as_slice()).unwrap();
            let n = &snap.nodes[0];
            assert!(n
                .capabilities
                .as_ref()
                .unwrap()
                .names
                .iter()
                .any(|v| v == JOB_V1));
            assert_eq!(n.jobs.len(), 1);
            assert_eq!(n.jobs[0].agent_id, "a1");
            for cmd in [read(2), read(3), cancel()] {
                send(&mut c, cmd).await;
                assert_eq!(err_code(&response(&mut c).await), "auth.forbidden");
            }
            assert_eq!(st.hub.router().node_load(), (0, 0));
            send(&mut c, read(1)).await;
            assert_eq!(node_answers(&mut node, tail()).await, read(1));
            let Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::JobTail(t)),
            })) = response(&mut c).await.result
            else {
                panic!("missing tail")
            };
            assert!(t.cut);
            assert_eq!(t.tail, format!("{}x", "ü".repeat(2047)));
            // Losing the agent between request and reply invalidates the pending read.
            send(&mut c, read(1)).await;
            let pending = command_to_node(&mut node, Duration::from_secs(10))
                .await
                .unwrap();
            let moved = if role == Role::Viewer {
                started("a1", "other")
            } else {
                Body::AgentExited(v1::AgentExited {
                    agent_id: "a1".into(),
                    ..Default::default()
                })
            };
            publish(&mut node, 6, moved).await;
            submit_answer(&mut node, pending.request_id).await;
            assert_eq!(err_code(&answer_to(&mut c, "job").await), "auth.forbidden");
            let rows = agora_hub::audit::Audit::new(st.hub.store())
                .list(0, None, 100)
                .unwrap();
            assert!(!format!("{rows:?}").contains('ü'));
            // The unknown job is still audited on the machine, without guessing an agent or project.
            assert!(rows.iter().any(|r| r.action == "JobTailRead"
                && r.node == "n1"
                && r.outcome == "auth.forbidden"
                && r.agent_id.is_empty()
                && r.project_id.is_empty()));
            assert!(rows.iter().any(|r| r.action == "JobTailRead"
                && r.outcome == "ok"
                && r.agent_id == "a1"
                && r.project_id == "mine"));
        }
    }

    #[tokio::test]
    async fn jobs_owner_cancel_and_read_require_a_negotiated_matching_node() {
        for offered in [false, true] {
            let st = Arc::new(ServerState {
                support: Support {
                    capabilities: vec![JOB_V1.into()],
                    ..support()
                },
                ..Arc::into_inner(state(None)).unwrap()
            });
            let addr = start(Arc::clone(&st)).await;
            let (mut node, _t) = node_conn(&st, "n1").await;
            handshake_offering(&mut node, if offered { &[JOB_V1] } else { &[] }).await;
            for (i, b) in [online("n1"), started("a1", "mine"), change(1, "a1")]
                .into_iter()
                .enumerate()
            {
                publish(&mut node, i as u64 + 1, b).await;
            }
            let mut c = dial(addr, Some("good-token")).await;
            subscribe(&mut c, vec![]).await;
            let snap = v1::Snapshot::decode(recv(&mut c).await.payload.as_slice()).unwrap();
            let n = &snap.nodes[0];
            assert_eq!(
                n.capabilities
                    .as_ref()
                    .is_some_and(|c| c.names.iter().any(|v| v == JOB_V1)),
                offered
            );
            assert_eq!(n.jobs.len(), usize::from(offered));
            for bad in [
                C::JobCancel(v1::JobCancel {
                    node_id: "n2".into(),
                    job_id: vec![1; 16],
                }),
                C::JobTailRead(v1::JobTailRead {
                    node_id: "n1".into(),
                    job_id: vec![1; 15],
                }),
            ] {
                send(&mut c, bad).await;
                assert_eq!(
                    err_code(&response(&mut c).await),
                    "protocol.invalid_message"
                );
            }
            for (cmd, answer) in [
                (read(1), tail()),
                (cancel(), command_ok::Result::Empty(v1::Empty {})),
            ] {
                send(&mut c, cmd.clone()).await;
                if offered {
                    assert_eq!(node_answers(&mut node, answer).await, cmd);
                    assert!(matches!(
                        response(&mut c).await.result,
                        Some(command_response::Result::Ok(_))
                    ));
                } else {
                    assert_eq!(
                        err_code(&response(&mut c).await),
                        "protocol.capability_missing"
                    );
                }
            }
        }
    }
}
