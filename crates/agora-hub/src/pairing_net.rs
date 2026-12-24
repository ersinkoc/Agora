//! Pairing at run time (ADR-0065, `docs/specs/pairing.md`): the connections and the certificate authority around the pure state in
//! [`crate::pairing`]. Everything that decides something is there; this file only does what its answers say.
//!
//! - [`serve_pairing`]: a machine on a TLS connection with no client certificate. `PairRequest`, the challenge, `PairReveal`, then it
//!   waits (on the owning connection, the only place a result is ever sent) for the owner's decision, and gets one certificate or
//!   none.
//! - [`owner_command`]: the owner's `PairOpen`, `PairClose`, `PairStatus`, `PairApprove` and `PairDeny`, from a signed-in window.
//!   Owner only; anyone else gets `auth.forbidden`.
//! - [`WindowFeed`]: the cards an owner's window renders. In memory only: the number is on the wire to that window and nowhere else
//!   (never in the event store, never in a log or an audit row).
//!
//! [`browser_pair`]: a browser asking to sign in, polling and giving up (spec section 6, ADR-0067 Amendment A5.1), over HTTP; the
//! hub's session API calls it and makes the session in its closure.

use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use agora_protocol::frame::{kinds, STREAM_COMMANDS, STREAM_CONTROL, STREAM_EVENTS};
use agora_protocol::v1::{self, command_ok, command_request, command_response};
use agora_protocol::ws::Conn;
use agora_protocol::{Error, ErrorCode, Frame};
use prost::Message;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::ca::{self, Ca};
use crate::enroll::{EnrollError, Enrollment};
use crate::hub::{AuditDisposition, Hub};
use crate::pairing::{Commit, ConnId, Kind, Note, Pairing, Peer, Refusal, Reveal, Verdict};
use crate::server::{error_response, now_ms, ServeError};

/// The pairing state's own clock (spec section 7, T33): milliseconds that only go forward, from a fixed point in this process. Every
/// deadline (the switch's 10 minutes, a session's 5 minutes, the 30 seconds for a reveal) is on it, so a wall clock that is set
/// back cannot keep a window or a request open longer. Windows and the audit trail are given wall time ([`to_wall`]).
fn base() -> &'static (std::time::Instant, u64) {
    static BASE: std::sync::OnceLock<(std::time::Instant, u64)> = std::sync::OnceLock::new();
    BASE.get_or_init(|| (std::time::Instant::now(), now_ms()))
}

/// Now on the pairing clock. Starts at 1000 so that no real time is 0.
pub(crate) fn mono() -> u64 {
    1_000 + u64::try_from(base().0.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// A moment on the pairing clock as hub wall-clock milliseconds, for what a window displays. 0 stays 0.
pub(crate) fn to_wall(mono_ms: u64) -> u64 {
    if mono_ms == 0 {
        return 0;
    }
    base().1.saturating_add(mono_ms.saturating_sub(1_000))
}
use crate::users::{Access, Role};

/// The pairing state shared by every connection of one hub, and the signal that wakes a waiting connection when the owner decided.
pub struct Shared {
    state: Mutex<Pairing>,
    decided: tokio::sync::watch::Sender<u64>,
    /// Makes sure the hub's certificate names the addresses it is reachable at, before the switch opens (spec section 5b).
    names: Mutex<Option<std::sync::Arc<dyn crate::leaf::Provision>>>,
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

impl Shared {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(Pairing::new()),
            decided: tokio::sync::watch::channel(0).0,
            names: Mutex::new(None),
        }
    }

    /// Runs `f` on the state. Keep it short: nothing in it may wait.
    pub fn with<R>(&self, f: impl FnOnce(&mut Pairing) -> R) -> R {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// The hub offers pairing from the moment it knows its own certificate's hash (see [`Pairing::set_leaf`]).
    pub fn enable(&self, leaf_hash: [u8; 32]) {
        self.with(|p| p.set_leaf(leaf_hash));
    }

    pub fn enabled(&self) -> bool {
        self.with(|p| p.enabled())
    }

    /// From now on every `PairOpen` first makes sure the certificate names the hub's addresses, and is refused when it cannot.
    pub fn provision_names(&self, p: std::sync::Arc<dyn crate::leaf::Provision>) {
        *self.names.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
    }

    fn provisioner(&self) -> Option<std::sync::Arc<dyn crate::leaf::Provision>> {
        self.names.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// True while the switch is open (a timeout closes it).
    pub fn is_open(&self) -> bool {
        self.with(|p| p.status(mono()).open)
    }

    /// Tells the connections that wait that something changed (a decision, the switch closing).
    pub fn wake(&self) {
        self.decided.send_modify(|v| *v = v.wrapping_add(1));
    }

    fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.decided.subscribe()
    }
}

/// What the TLS layer knows about a pairing connection: where it came from and its exporter (docs/specs/pairing.md section 5).
#[derive(Debug, Clone, Copy)]
pub struct PairPeer {
    pub addr: IpAddr,
    pub exporter: [u8; 32],
    /// The hash of the certificate this very connection was shown, when the listener knows it (it does when the certificate can be
    /// replaced, spec section 5b); `None` means the hub's current one.
    pub leaf_hash: Option<[u8; 32]>,
}

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

/// Ends the connection's session when the connection ends, however it ends.
struct Guard<'a> {
    hub: &'a Hub,
    conn: ConnId,
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.hub
            .pairing()
            .with(|p| p.connection_closed(self.conn, mono()));
    }
}

fn reply(request_id: &str, result: command_ok::Result) -> v1::CommandResponse {
    v1::CommandResponse {
        request_id: request_id.to_string(),
        result: Some(command_response::Result::Ok(v1::CommandOk {
            result: Some(result),
        })),
    }
}

async fn send<S>(conn: &mut Conn<S>, r: &v1::CommandResponse) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    conn.send(&Frame {
        stream_id: STREAM_COMMANDS,
        kind: 1,
        seq: None,
        payload: r.encode_to_vec(),
    })
    .await?;
    Ok(())
}

async fn refuse<S>(conn: &mut Conn<S>, request_id: &str, e: &Error) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    send(conn, &error_response(request_id, e)).await?;
    conn.close().await;
    Err(ServeError::Refused)
}

pub(crate) fn issue_paired(
    hub: &Hub,
    ca: &Ca,
    node_id: &str,
    csr: &str,
    replace: bool,
    now_ms: u64,
) -> Result<crate::ca::IssuedCert, EnrollError> {
    let cert = Enrollment::new(hub.store()).issue_paired(ca, node_id, csr, replace, now_ms)?;
    hub.replication().flush();
    Ok(cert)
}

fn audit(hub: &Hub, who: &str, action: &str, node: &str, disposition: AuditDisposition<'_>) {
    hub.record_access_audit(
        "",
        now_ms(),
        who,
        action,
        disposition,
        &crate::audit::Target::of_node(node),
    );
}

/// The refusals of the last minute, once a minute, as a rate (section 8): a flood cannot fill the log.
fn report_rates(hub: &Hub) {
    for r in hub.pairing().with(|p| p.take_refusal_rates(mono())) {
        let kind = match r.kind {
            Kind::Machine => "machine",
            Kind::Browser => "browser",
        };
        let from = r.address.map_or_else(|| "*".to_string(), |a| a.to_string());
        audit(
            hub,
            &format!("pair:{from}"),
            "pair.refused",
            kind,
            AuditDisposition::Once(&format!("count={}", r.count)),
        );
    }
}

/// The longest a machine waiting for the owner goes without looking at its session (F810).
const RECHECK: Duration = Duration::from_secs(1);

fn sleep_for(until: Option<u64>) -> Duration {
    Duration::from_millis(until.map_or(1_000, |t| t.saturating_sub(mono()).max(1)))
}

/// A machine on a pairing connection. `first` is its first frame, already read. One connection, one pairing, then it is closed.
pub async fn serve_pairing<S>(
    mut conn: Conn<S>,
    hub: &Hub,
    ca: Option<&Ca>,
    first: Frame,
    peer: PairPeer,
) -> Result<(), ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let invalid = |field: &str| {
        ServeError::Protocol(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field))
    };
    if (first.stream_id, first.kind) != (STREAM_COMMANDS, 0) {
        return Err(invalid("frame"));
    }
    let req =
        v1::CommandRequest::decode(first.payload.as_slice()).map_err(|_| invalid("request"))?;
    let r = match req.command {
        Some(command_request::Command::PairRequest(r)) => r,
        // A reveal as a connection's first message names a session this connection cannot own (section 5a).
        Some(command_request::Command::PairReveal(_)) if hub.pairing().enabled() => {
            let me = Peer {
                conn: ConnId(NEXT_CONN.fetch_add(1, Ordering::Relaxed)),
                addr: peer.addr,
            };
            let e = hub.pairing().with(|p| p.unknown(mono(), me)).to_error();
            return refuse(&mut conn, &req.request_id, &e).await;
        }
        _ => return Err(ServeError::Refused),
    };
    if !hub.pairing().enabled() {
        return refuse(
            &mut conn,
            &req.request_id,
            &Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "pairing.v1"),
        )
        .await;
    }
    // F2799: a hub that stepped down, or whose enforced lease lapsed, starts no pairing: it would end in a certificate of its CA.
    if let Some(error) = hub.fenced() {
        return refuse(&mut conn, &req.request_id, &error).await;
    }
    report_rates(hub);
    let me = Peer {
        conn: ConnId(NEXT_CONN.fetch_add(1, Ordering::Relaxed)),
        addr: peer.addr,
    };
    let _guard = Guard { hub, conn: me.conn };
    let who = format!("pair:{}", peer.addr);

    // 1-2. The commitment, then the challenge.
    let started = hub.pairing().with(|p| {
        p.request_on(
            mono(),
            me,
            (peer.exporter, peer.leaf_hash),
            Commit {
                commitment: &r.commitment,
                name: &r.node_name,
                os: &r.os,
                version: &r.version,
            },
        )
    });
    let (pair_id, nonce_h) = match started {
        Ok(v) => v,
        Err(refusal) => return refuse(&mut conn, &req.request_id, &refusal.to_error()).await,
    };
    audit(
        hub,
        &who,
        "pair.request",
        &r.node_name,
        AuditDisposition::Once("ok"),
    );
    send(
        &mut conn,
        &reply(
            &req.request_id,
            command_ok::Result::PairChallenge(v1::PairChallenge {
                pair_id: pair_id.to_vec(),
                nonce_h: nonce_h.to_vec(),
            }),
        ),
    )
    .await?;

    // 3. The reveal, inside its 30 seconds. The session can end before it (its time, the switch closing, an approval of another
    // machine): the state is looked at on every turn, at least once a second, so the machine is told at once and with what ended it
    // (`pair.closed` for a closing, F1460), and pings cannot hold a connection whose session is over (F1461).
    let reveal_id: String;
    let mut ended = hub.pairing().subscribe();
    loop {
        let over = match hub.pairing().with(|p| p.verdict(me.conn, mono())) {
            Verdict::Waiting => None,
            Verdict::Expired => Some(Refusal::Expired),
            _ => Some(Refusal::Closed),
        };
        if let Some(refusal) = over {
            let e = refusal.to_error();
            audit(
                hub,
                &who,
                "pair.reveal",
                &r.node_name,
                AuditDisposition::Once(e.code.as_str()),
            );
            return refuse(&mut conn, &req.request_id, &e).await;
        }
        let wait = sleep_for(hub.pairing().with(|p| p.deadline_of(me.conn))).min(RECHECK);
        let got = tokio::select! {
            // A frame already here comes first: a reveal that arrived is answered as a reveal (under its own id).
            biased;
            got = tokio::time::timeout(wait, conn.recv()) => got,
            _ = ended.changed() => continue,
        };
        match got {
            // Nothing came in time: the state decides at the top of the loop (and counts it).
            Err(_) => {}
            Ok(Ok(Some(f))) if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PING) => {
                conn.send(&Frame {
                    stream_id: STREAM_CONTROL,
                    kind: kinds::PONG,
                    seq: None,
                    payload: f.payload,
                })
                .await?;
            }
            Ok(Ok(Some(f))) => {
                let revealed = if (f.stream_id, f.kind) == (STREAM_COMMANDS, 0) {
                    v1::CommandRequest::decode(f.payload.as_slice())
                        .ok()
                        .and_then(|q| match q.command {
                            Some(command_request::Command::PairReveal(v)) => {
                                Some((q.request_id, v))
                            }
                            _ => None,
                        })
                } else {
                    None
                };
                let Some((rid, v)) = revealed else {
                    let e = hub
                        .pairing()
                        .with(|p| p.violation(me.conn, mono()))
                        .to_error();
                    audit(
                        hub,
                        &who,
                        "pair.reveal",
                        &r.node_name,
                        AuditDisposition::Once(e.code.as_str()),
                    );
                    return refuse(&mut conn, &req.request_id, &e).await;
                };
                // The CSR must parse and be signed by its own key; its hash is of the DER the machine signed.
                let csr_hash = (v.csr_pem.len() <= 8192)
                    .then(|| ca::csr_der(&v.csr_pem).ok())
                    .flatten()
                    .map(|der| <[u8; 32]>::from(Sha256::digest(&der)));
                let done = hub.pairing().with(|p| {
                    p.reveal(
                        mono(),
                        me,
                        Reveal {
                            pair_id: &v.pair_id,
                            nonce_n: &v.nonce_n,
                            csr_pem: &v.csr_pem,
                            csr_hash,
                            node_id_ok: ca::valid_node_id(&r.node_name),
                        },
                    )
                });
                if let Err(refusal) = done {
                    let e = refusal.to_error();
                    audit(
                        hub,
                        &who,
                        "pair.reveal",
                        &r.node_name,
                        AuditDisposition::Once(e.code.as_str()),
                    );
                    return refuse(&mut conn, &rid, &e).await;
                }
                reveal_id = rid;
                break;
            }
            Ok(Ok(None)) | Ok(Err(_)) => return Ok(()),
        }
    }

    // 4-5. The number is on the owner's card; wait for the owner's decision on this connection.
    let mut changed = hub.pairing().subscribe();
    let verdict = loop {
        let v = hub.pairing().with(|p| p.verdict(me.conn, mono()));
        if v != Verdict::Waiting {
            break v;
        }
        // F810: the switch can close without a `wake` (the window's fifth failure, its timeout), so look again at least once a second.
        let wait = sleep_for(hub.pairing().with(|p| p.deadline_of(me.conn))).min(RECHECK);
        tokio::select! {
            _ = changed.changed() => {}
            () = tokio::time::sleep(wait) => {}
            got = conn.recv() => match got {
                Ok(Some(f)) if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PING) => {
                    conn.send(&Frame {
                        stream_id: STREAM_CONTROL,
                        kind: kinds::PONG,
                        seq: None,
                        payload: f.payload,
                    })
                    .await?;
                }
                Ok(Some(_)) => {
                    // Anything but a ping while waiting ends the session.
                    let e = hub.pairing().with(|p| p.violation(me.conn, mono())).to_error();
                    return refuse(&mut conn, &reveal_id, &e).await;
                }
                Ok(None) | Err(_) => return Ok(()),
            },
        }
    };
    match verdict {
        Verdict::Waiting => Ok(()),
        Verdict::Approved(issue) => {
            // Issued or not, the name is let go before anything is written (a machine that stops reading must not hold it).
            let let_go = || hub.pairing().with(|p| p.issued(me.conn));
            let Some(ca) = ca else {
                let_go();
                return refuse(&mut conn, &reveal_id, &Error::new(ErrorCode::Internal)).await;
            };
            // For the frozen tuple only: the CSR must still be the one the commitment covered.
            let same = ca::csr_der(&issue.csr_pem)
                .is_ok_and(|der| <[u8; 32]>::from(Sha256::digest(&der)) == issue.csr_hash);
            if !same {
                let_go();
                return refuse(&mut conn, &reveal_id, &Refusal::Mismatch.to_error()).await;
            }
            let issued = issue_paired(
                hub,
                ca,
                &issue.node_id,
                &issue.csr_pem,
                issue.replace,
                now_ms(),
            );
            let_go();
            match issued {
                Ok(cert) => {
                    hub.record_access_audit(
                        "",
                        now_ms(),
                        &who,
                        "pair.issued",
                        AuditDisposition::Retry(&cert.serial_hex),
                        &crate::audit::Target::of_node(&issue.node_id),
                    );
                    send(
                        &mut conn,
                        &reply(
                            &reveal_id,
                            command_ok::Result::PairResult(v1::PairResult {
                                approved: true,
                                cert_pem: cert.cert_pem,
                                ca_pem: ca.cert_pem().to_string(),
                                // ADR-0065 decision 5 (M7.5): candidates only, as at enrollment (ADR-0061); the owner at the
                                // machine says which ones it trusts.
                                devices: crate::devices::Devices::new(hub.store())
                                    .list_for_node(&issue.node_id)
                                    .unwrap_or_default(),
                            }),
                        ),
                    )
                    .await?;
                    conn.close().await;
                    Ok(())
                }
                Err(EnrollError::NameInUse) => {
                    audit(
                        hub,
                        &who,
                        "pair.issued",
                        &issue.node_id,
                        AuditDisposition::Once("pair.state"),
                    );
                    refuse(
                        &mut conn,
                        &reveal_id,
                        &Refusal::State("name_in_use").to_error(),
                    )
                    .await
                }
                Err(_) => {
                    audit(
                        hub,
                        &who,
                        "pair.issued",
                        &issue.node_id,
                        AuditDisposition::Once("internal"),
                    );
                    refuse(&mut conn, &reveal_id, &Error::new(ErrorCode::Internal)).await
                }
            }
        }
        Verdict::Denied => {
            send(
                &mut conn,
                &reply(
                    &reveal_id,
                    command_ok::Result::PairResult(v1::PairResult::default()),
                ),
            )
            .await?;
            conn.close().await;
            Ok(())
        }
        Verdict::Expired => refuse(&mut conn, &reveal_id, &Refusal::Expired.to_error()).await,
        Verdict::Closed => refuse(&mut conn, &reveal_id, &Refusal::Closed.to_error()).await,
    }
}

/// The owner's pairing commands, answered by the hub. `None` for any other command. Owner only; the hub must offer `pairing.v1`.
/// `PairRequest` and `PairReveal` are a machine's messages and are accepted on a pairing connection only: from a window they are
/// refused as invalid.
pub fn owner_command(
    hub: &Hub,
    who: &Access,
    req: &v1::CommandRequest,
) -> Option<v1::CommandResponse> {
    use command_request::Command as C;
    let action = match &req.command {
        Some(C::PairOpen(_)) => "pair.open",
        Some(C::PairClose(_)) => "pair.close",
        Some(C::PairStatus(_)) => "pair.status",
        Some(C::PairApprove(_)) => "pair.approve",
        Some(C::PairDeny(_)) => "pair.deny",
        Some(C::PairRequest(_) | C::PairReveal(_)) => {
            return Some(error_response(
                &req.request_id,
                &Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "command"),
            ))
        }
        _ => return None,
    };
    let fail = |e: Error| Some(error_response(&req.request_id, &e));
    if !req.target_node.is_empty() {
        return fail(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "target_node"));
    }
    if who.role != Role::Owner {
        audit(
            hub,
            &who.user,
            action,
            "",
            AuditDisposition::Once("auth.forbidden"),
        );
        return fail(Error::new(ErrorCode::AuthForbidden).with("action", action));
    }
    if !hub.pairing().enabled() {
        return fail(
            Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "pairing.v1"),
        );
    }
    report_rates(hub);
    let now = mono();
    let pairing = hub.pairing();
    let status = |p: &mut Pairing| {
        let s = p.status(now);
        command_ok::Result::PairStatus(v1::PairStatusResult {
            open: s.open,
            closes_at_ms: to_wall(s.closes_at_ms),
            pending: s.pending,
        })
    };
    let empty = || command_ok::Result::Empty(v1::Empty {});
    let result: Result<(command_ok::Result, String), Error> = match &req.command {
        Some(C::PairOpen(_)) => {
            // Spec section 5b: the certificate must name the addresses a machine will dial before the switch opens; when it cannot,
            // the switch stays closed and the owner is told which names are missing.
            let leaf = pairing.provisioner().map(|p| p.provision());
            match leaf {
                Some(Err(f)) => Err(Error::new(ErrorCode::PairNamesMissing)
                    .with("reason", f.reason)
                    .with("names", f.names.join(", ").as_str())),
                other => {
                    if let Some(Ok(hash)) = other {
                        pairing.with(|p| p.set_leaf(hash));
                    }
                    Ok((
                        pairing.with(|p| {
                            p.open(now);
                            status(p)
                        }),
                        String::new(),
                    ))
                }
            }
        }
        Some(C::PairClose(_)) => {
            pairing.with(|p| p.close(now));
            pairing.wake();
            Ok((empty(), String::new()))
        }
        Some(C::PairStatus(_)) => Ok((pairing.with(status), String::new())),
        Some(C::PairApprove(a)) => {
            let node = pairing.with(|p| {
                p.tick(mono());
                p.pending_node_id(&a.pair_id).map(str::to_string)
            });
            // A node id that belongs to another machine is refused unless the owner says "replace"; the request stays pending.
            let taken = match (&node, a.replace) {
                (Some(n), false) => Enrollment::new(hub.store()).node_in_use(n),
                _ => Ok(false),
            };
            let node_name = node.clone().unwrap_or_default();
            match taken {
                Err(_) => Err(Error::new(ErrorCode::Internal)),
                Ok(true) => Err(Refusal::State("name_in_use").to_error()),
                Ok(false) => match &a.endorsement {
                    // ADR-0067 Amendment A5.2: the device is registered and its endorsement recorded under the pairing state, only for a
                    // request that can still be approved, and the approval follows in the same step: a refusal of either leaves the
                    // request waiting and nothing registered, so the owner can still allow it for this sign-in only.
                    Some(e) => {
                        approve_trusting(hub, who, &a.pair_id, e).map(|()| (empty(), node_name))
                    }
                    None => pairing
                        .with(|p| p.approve_as(mono(), &a.pair_id, a.replace, &who.user))
                        .map(|()| (empty(), node_name))
                        .map_err(|r| r.to_error()),
                },
            }
        }
        Some(C::PairDeny(d)) => {
            let node = pairing
                .with(|p| p.pending_node_id(&d.pair_id).map(str::to_string))
                .unwrap_or_default();
            pairing
                .with(|p| p.deny(mono(), &d.pair_id))
                .map(|()| (empty(), node))
                .map_err(|r| r.to_error())
        }
        _ => return None,
    };
    match result {
        Ok((ok, node)) => {
            if action != "pair.status" {
                audit(hub, &who.user, action, &node, AuditDisposition::Retry("ok"));
            }
            pairing.wake();
            Some(reply(&req.request_id, ok))
        }
        Err(e) => {
            audit(
                hub,
                &who.user,
                action,
                "",
                AuditDisposition::Once(e.code.as_str()),
            );
            fail(e)
        }
    }
}

/// ADR-0067 Amendment A5.2: the owner allowed a browser and trusts its device in the same press. The endorsement must be for exactly the
/// device the pending request carries (its id, key and name), as the hub has verified it. Under the pairing state, so that nothing can
/// end the request in between, the device is registered under the approving person and the endorsement is checked against the
/// approver's own registered device and stored; only then is the request approved. Afterwards the endorsement is carried to the
/// machines like any `DeviceEndorse`. The hub makes and widens nothing: a machine still trusts only a device whose endorser it trusts.
fn approve_trusting(
    hub: &Hub,
    who: &Access,
    pair_id: &[u8],
    e: &v1::DeviceEndorsement,
) -> Result<(), Error> {
    use crate::pairing::Trusting;
    let devices = crate::devices::Devices::new(hub.store());
    let wall = now_ms();
    // The pairing lock is held across the device transaction on purpose: nothing may end the request in between. The transaction is one
    // short write; no code may take the store lock and then the pairing lock (none does today), or this would deadlock.
    hub.pairing()
        .with(|p| {
            p.approve_browser_trusting(mono(), pair_id, &who.user, |device| {
                if e.device_id != device.device_id
                    || e.public_key != device.public_key
                    || e.name != device.name
                {
                    return Err(Refusal::Invalid("endorsement").to_error());
                }
                // One transaction for both: a refused endorsement must not leave the card's key registered.
                devices.register_endorsed(&who.user, device, e, wall)
            })
        })
        .map_err(|t| match t {
            Trusting::Refused(r) => r.to_error(),
            Trusting::Failed(e) => e,
        })?;
    hub.replication().flush();
    crate::server::carry_device_change(
        hub,
        command_request::Command::DeviceEndorse(v1::DeviceEndorse {
            endorsement: Some(e.clone()),
        }),
        &e.nodes,
    );
    audit(
        hub,
        &who.user,
        "pair.trust",
        &e.device_id,
        AuditDisposition::Retry("ok"),
    );
    Ok(())
}

/// What an owner's window is told about pairing, read from the shared state: the cards waiting when it connects, then each change,
/// batched to at most one push a second (section 6). In memory only.
pub struct WindowFeed {
    cursor: u64,
    not_before: u64,
}

fn card_frame(c: &crate::pairing::Card) -> Frame {
    let kind = match c.kind {
        Kind::Machine => v1::PairKind::Machine,
        Kind::Browser => v1::PairKind::Browser,
    };
    Frame {
        stream_id: STREAM_EVENTS,
        kind: kinds::PAIR_REQUESTED,
        seq: None,
        payload: v1::PairRequested {
            pair_id: c.pair_id.to_vec(),
            kind: kind as i32,
            name: c.name.clone(),
            os: c.os.clone(),
            address: c.address.clone(),
            number: c.number.clone(),
            expires_ms: to_wall(c.expires_ms),
            device: c.device.as_deref().cloned(),
        }
        .encode_to_vec(),
    }
}

fn outcome_of(o: crate::pairing::Outcome) -> v1::PairOutcome {
    use crate::pairing::Outcome as O;
    match o {
        O::Approved => v1::PairOutcome::Approved,
        O::Denied => v1::PairOutcome::Denied,
        O::Expired => v1::PairOutcome::Expired,
        O::Closed => v1::PairOutcome::Closed,
    }
}

fn note_frame(n: &Note) -> Frame {
    match n {
        Note::Requested(c) => card_frame(c),
        Note::Decided { pair_id, outcome } => Frame {
            stream_id: STREAM_EVENTS,
            kind: kinds::PAIR_DECIDED,
            seq: None,
            payload: v1::PairDecided {
                pair_id: pair_id.to_vec(),
                outcome: outcome_of(*outcome) as i32,
            }
            .encode_to_vec(),
        },
    }
}

impl WindowFeed {
    /// A window that has just connected: the cards waiting now (one frame each) and the feed for what comes next.
    pub fn start(hub: &Hub) -> (Self, Vec<Frame>) {
        let (cards, cursor) = hub.pairing().with(|p| p.cards(mono()));
        (
            Self {
                cursor,
                not_before: 0,
            },
            cards.iter().map(card_frame).collect(),
        )
    }

    /// What changed since the last call; empty when nothing did or when a push went out less than a second ago.
    pub fn poll(&mut self, hub: &Hub) -> Vec<Frame> {
        let now = mono();
        if now < self.not_before {
            return Vec::new();
        }
        let (notes, next) = hub.pairing().with(|p| p.notes_after(now, self.cursor));
        self.cursor = next;
        if !notes.is_empty() {
            self.not_before = now + 1_000;
        }
        notes.iter().map(note_frame).collect()
    }
}

/// The `device` of a browser's request, read from its proto3 JSON (`DeviceRegister`: `deviceId`, `name`, `publicKey` and `signature` as
/// base64, `signedAtMs` as a number or a decimal string). `None` for anything else; the proof is checked by the caller.
fn device_from_json(v: &serde_json::Value) -> Option<v1::DeviceRegister> {
    let text = |k: &str| v.get(k).and_then(|x| x.as_str());
    let bytes = |k: &str| {
        // Standard or URL-safe, padded or not: proto3 JSON parsers accept all four.
        let raw: String = text(k)?
            .trim_end_matches('=')
            .chars()
            .map(|c| match c {
                '+' => '-',
                '/' => '_',
                c => c,
            })
            .collect();
        crate::passkey::b64url_decode(&raw)
    };
    let signed_at_ms = match v.get("signedAtMs")? {
        serde_json::Value::Number(n) => n.as_u64()?,
        serde_json::Value::String(s) => s.parse().ok()?,
        _ => return None,
    };
    Some(v1::DeviceRegister {
        device_id: text("deviceId")?.to_string(),
        name: text("name")?.to_string(),
        public_key: bytes("publicKey")?,
        signed_at_ms,
        signature: bytes("signature")?,
    })
}

/// A browser's pairing path (spec section 6), over HTTP. `mint` makes a session for the approving owner's user (`None`: the hub's
/// one owner) and returns its token; it is called once, by the poll that proves the request's token and finds it approved.
pub fn browser_pair(
    hub: &Hub,
    op: crate::web::BrowserPairOp<'_>,
    client: &crate::password::Client,
    mint: impl FnOnce(Option<&str>) -> Option<String>,
) -> crate::web::BrowserPairReply {
    use crate::pairing::BrowserState;
    use crate::web::{BrowserPairOp as Op, BrowserPairReply as Reply};
    let pairing = hub.pairing();
    if !pairing.enabled() {
        return Reply::status(404);
    }
    report_rates(hub);
    // The address of the client as the hub works it out (a trusted proxy's header, or the peer); unknown is one shared key, so a
    // proxy that tells nothing can hold one request at a time, not many.
    let addr = client
        .addr
        .unwrap_or(std::net::IpAddr::from([0u8, 0, 0, 0]));
    let refused = |r: Refusal| {
        let e = r.to_error();
        let retry_after = match r {
            Refusal::Limit { seconds } => Some(seconds),
            _ => None,
        };
        let status = match r {
            Refusal::Limit { .. } => 429,
            Refusal::Unknown | Refusal::Closed | Refusal::Expired => 404,
            Refusal::Invalid(_) => 400,
            _ => 409,
        };
        Reply {
            status,
            body: serde_json::json!({ "error": e.code.as_str() }).to_string(),
            session: None,
            retry_after,
        }
    };
    let hex_id = |s: &str| -> Vec<u8> {
        if s.len() != 32 || !s.is_ascii() {
            return Vec::new();
        }
        (0..16)
            .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok())
            .collect::<Option<Vec<u8>>>()
            .unwrap_or_default()
    };
    match op {
        Op::Ask { name, device } => {
            // The device is parsed before anything is made (a malformed one is the page's mistake); its signature is checked inside the
            // pairing state's request, after the limits.
            let device = match device.map(device_from_json) {
                None => None,
                Some(Some(d)) => Some(d),
                Some(None) => return refused(Refusal::Invalid("device")),
            };
            let wall = now_ms();
            match pairing.with(|p| {
                p.browser_request_with(mono(), addr, name, device.map(Box::new), |d| {
                    crate::devices::check_registration(d, wall).is_ok()
                })
            }) {
                Ok(c) => {
                    audit(
                        hub,
                        &format!("pair:{addr}"),
                        "pair.request",
                        "browser",
                        AuditDisposition::Once("ok"),
                    );
                    pairing.wake();
                    Reply {
                    status: 200,
                    body: serde_json::json!({
                        "pairId": c.pair_id.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                        "number": c.number,
                        "pollToken": c.poll_token,
                        "expiresMs": to_wall(c.expires_ms),
                    })
                    .to_string(),
                    session: None,
                    retry_after: None,
                }
                }
                Err(r) => refused(r),
            }
        }
        Op::Poll { id, token } => {
            let id = hex_id(id);
            match pairing.with(|p| p.browser_poll(mono(), addr, &id, token)) {
                Ok(BrowserState::Pending { expires_ms }) => Reply {
                    status: 200,
                    body: serde_json::json!({ "pending": true, "expiresMs": to_wall(expires_ms) })
                        .to_string(),
                    session: None,
                    retry_after: None,
                },
                Ok(BrowserState::Approved { approver }) => {
                    let user =
                        (!approver.is_empty() && approver != "owner").then_some(approver.as_str());
                    match mint(user) {
                        Some(session) => {
                            audit(
                                hub,
                                &format!("pair:{addr}"),
                                "pair.issued",
                                "browser",
                                AuditDisposition::Retry("ok"),
                            );
                            Reply {
                                status: 200,
                                body:
                                    serde_json::json!({ "pending": false, "outcome": "approved" })
                                        .to_string(),
                                session: Some(session),
                                retry_after: None,
                            }
                        }
                        None => {
                            audit(
                                hub,
                                &format!("pair:{addr}"),
                                "pair.issued",
                                "browser",
                                AuditDisposition::Once("internal"),
                            );
                            Reply::status(500)
                        }
                    }
                }
                Ok(other) => {
                    let outcome = match other {
                        BrowserState::Denied => "denied",
                        BrowserState::Closed => "closed",
                        _ => "expired",
                    };
                    Reply {
                        status: 200,
                        body: serde_json::json!({ "pending": false, "outcome": outcome })
                            .to_string(),
                        session: None,
                        retry_after: None,
                    }
                }
                Err(r) => refused(r),
            }
        }
        Op::Cancel { id, token } => {
            let id = hex_id(id);
            match pairing.with(|p| p.browser_cancel(mono(), addr, &id, token)) {
                Ok(()) => {
                    pairing.wake();
                    Reply {
                        status: 200,
                        body: "{}".to_string(),
                        session: None,
                        retry_after: None,
                    }
                }
                Err(r) => refused(r),
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn who(role: Role) -> Access {
        Access {
            role,
            user: "u".into(),
            projects: None,
            session: String::new(),
            session_key: None,
        }
    }

    fn req(c: command_request::Command, target: &str) -> v1::CommandRequest {
        v1::CommandRequest {
            request_id: "r".into(),
            idempotency_key: String::new(),
            target_node: target.into(),
            command: Some(c),
        }
    }

    fn code(r: Option<v1::CommandResponse>) -> ErrorCode {
        match r.unwrap().result.unwrap() {
            command_response::Result::Err(e) => ErrorCode::parse(&e.code),
            command_response::Result::Ok(_) => panic!("expected a refusal"),
        }
    }

    fn all() -> Vec<command_request::Command> {
        use command_request::Command as C;
        vec![
            C::PairOpen(v1::PairOpen {}),
            C::PairClose(v1::PairClose {}),
            C::PairStatus(v1::PairStatus {}),
            C::PairApprove(v1::PairApprove::default()),
            C::PairDeny(v1::PairDeny::default()),
        ]
    }

    fn hub(enabled: bool) -> Hub {
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        if enabled {
            hub.pairing().enable([1; 32]);
        }
        hub
    }

    #[test]
    fn a_pair_request_does_not_retry_a_failed_audit_insert() {
        let hub = hub(true);
        hub.store().fail_next_audit_insert_for_test();
        audit(
            &hub,
            "pair:203.0.113.1",
            "pair.request",
            "example",
            AuditDisposition::Once("ok"),
        );
        assert_eq!(hub.audit_rows_delayed(), 0);
        assert_eq!(hub.audit_rows_lost(), 1);
        assert!(crate::audit::Audit::new(hub.store())
            .list(0, None, 10)
            .unwrap()
            .is_empty());
    }

    /// Browser sign-in: only the owner's window may approve or deny a browser, and a refusal changes nothing.
    #[test]
    fn only_the_owner_decides_a_browser_and_a_member_or_a_viewer_leaves_the_request_waiting() {
        let hub = hub(true);
        let c = hub
            .pairing()
            .with(|p| p.browser_request(mono(), "203.0.113.5".parse().unwrap(), "Chrome on Mac"))
            .unwrap();
        for role in [Role::Member, Role::Viewer] {
            for cmd in [
                command_request::Command::PairApprove(v1::PairApprove {
                    pair_id: c.pair_id.to_vec(),
                    replace: false,
                    endorsement: None,
                }),
                command_request::Command::PairDeny(v1::PairDeny {
                    pair_id: c.pair_id.to_vec(),
                }),
            ] {
                assert_eq!(
                    code(owner_command(&hub, &who(role), &req(cmd, ""))),
                    ErrorCode::AuthForbidden
                );
            }
        }
        assert_eq!(
            hub.pairing().with(|p| p.cards(mono()).0.len()),
            1,
            "still waiting"
        );
        // The owner approves it, and the approval names the owner's user for the session.
        let ok = owner_command(
            &hub,
            &who(Role::Owner),
            &req(
                command_request::Command::PairApprove(v1::PairApprove {
                    pair_id: c.pair_id.to_vec(),
                    replace: false,
                    endorsement: None,
                }),
                "",
            ),
        );
        assert!(matches!(
            ok.unwrap().result.unwrap(),
            command_response::Result::Ok(_)
        ));
        let state = hub.pairing().with(|p| {
            p.browser_poll(
                mono() + 3_000,
                "203.0.113.5".parse().unwrap(),
                &c.pair_id,
                &c.poll_token,
            )
        });
        assert_eq!(
            state,
            Ok(crate::pairing::BrowserState::Approved {
                approver: "u".into()
            })
        );
        let rows = crate::audit::Audit::new(hub.store())
            .list(0, None, 50)
            .unwrap();
        assert!(rows
            .iter()
            .any(|r| r.action == "pair.approve" && r.outcome == "ok" && r.who == "u"));
        assert!(!rows
            .iter()
            .any(|r| format!("{r:?}").contains(&c.poll_token)));
    }

    #[test]
    fn the_pairing_clock_only_goes_forward_and_maps_to_wall_time_for_windows() {
        let a = mono();
        std::thread::sleep(Duration::from_millis(5));
        let b = mono();
        assert!(b > a && a >= 1_000);
        // A moment on the pairing clock is shown as wall time close to now; zero stays zero.
        let wall = to_wall(b);
        assert!(wall.abs_diff(now_ms()) < 2_000, "{wall} vs {}", now_ms());
        assert_eq!(to_wall(0), 0);
    }

    #[test]
    fn a_hub_that_cannot_pair_answers_capability_missing_and_other_commands_are_not_ours() {
        let h = hub(false);
        for c in all() {
            assert_eq!(
                code(owner_command(&h, &who(Role::Owner), &req(c, ""))),
                ErrorCode::ProtocolCapabilityMissing
            );
        }
        assert!(owner_command(
            &h,
            &who(Role::Owner),
            &req(
                command_request::Command::AgentList(v1::AgentList::default()),
                "n"
            )
        )
        .is_none());
    }

    #[test]
    fn a_member_a_viewer_and_a_command_aimed_at_a_node_are_refused_and_nothing_opens() {
        let h = hub(true);
        for role in [Role::Member, Role::Viewer] {
            for c in all() {
                assert_eq!(
                    code(owner_command(&h, &who(role), &req(c, ""))),
                    ErrorCode::AuthForbidden
                );
            }
        }
        for c in all() {
            assert_eq!(
                code(owner_command(&h, &who(Role::Owner), &req(c, "laptop"))),
                ErrorCode::ProtocolInvalidMessage
            );
        }
        assert!(!h.pairing().with(|p| p.status(mono())).open);
        // The refusals are on the audit trail with the code.
        let rows = crate::audit::Audit::new(h.store())
            .list(0, None, 100)
            .unwrap();
        assert!(rows
            .iter()
            .any(|r| r.outcome == "auth.forbidden" && r.action == "pair.open"));
    }

    #[test]
    fn the_owner_opens_reads_and_closes_the_switch() {
        let h = hub(true);
        let o = who(Role::Owner);
        let status = |r: Option<v1::CommandResponse>| match r.unwrap().result.unwrap() {
            command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::PairStatus(s)),
            }) => s,
            other => panic!("{other:?}"),
        };
        let s = status(owner_command(
            &h,
            &o,
            &req(command_request::Command::PairOpen(v1::PairOpen {}), ""),
        ));
        assert!(s.open);
        assert!(s.closes_at_ms > now_ms());
        let s = status(owner_command(
            &h,
            &o,
            &req(command_request::Command::PairStatus(v1::PairStatus {}), ""),
        ));
        assert_eq!((s.open, s.pending), (true, 0));
        owner_command(
            &h,
            &o,
            &req(command_request::Command::PairClose(v1::PairClose {}), ""),
        )
        .unwrap();
        let s = status(owner_command(
            &h,
            &o,
            &req(command_request::Command::PairStatus(v1::PairStatus {}), ""),
        ));
        assert!(!s.open && s.closes_at_ms == 0);
    }

    /// F2799 (14b): the answer a pairing request gets from `hub`, as the error code it carries (`None`: a challenge, or silence).
    async fn pair_request_answer(hub: &std::sync::Arc<Hub>) -> Option<ErrorCode> {
        let (a, b) = tokio::io::duplex(1 << 16);
        let h = std::sync::Arc::clone(hub);
        tokio::spawn(async move {
            let mut conn = agora_protocol::ws::accept(b).await.unwrap();
            let first = conn.recv().await.unwrap().unwrap();
            let peer = PairPeer {
                addr: IpAddr::from([10, 0, 0, 9]),
                exporter: [9; 32],
                leaf_hash: None,
            };
            let _ = serve_pairing(conn, &h, None, first, peer).await;
        });
        let mut m = agora_protocol::ws::connect(a, "ws://localhost/")
            .await
            .unwrap();
        let r = req(
            command_request::Command::PairRequest(v1::PairRequest {
                commitment: vec![9; 32],
                node_name: "m9".into(),
                os: "linux".into(),
                version: "0.0".into(),
            }),
            "",
        );
        m.send(&Frame {
            stream_id: STREAM_COMMANDS,
            kind: 0,
            seq: None,
            payload: r.encode_to_vec(),
        })
        .await
        .unwrap();
        let f = tokio::time::timeout(Duration::from_secs(10), m.recv())
            .await
            .expect("an answer or a close")
            .ok()
            .flatten()?;
        match v1::CommandResponse::decode(f.payload.as_slice())
            .unwrap()
            .result
        {
            Some(command_response::Result::Err(e)) => Some(ErrorCode::parse(&e.code)),
            _ => None,
        }
    }

    /// F2799 (14b): a hub whose enforced lease lapsed starts no pairing (a pairing ends in a certificate of its CA). Control: with the
    /// lease held, the same request is answered with a challenge (no error).
    #[tokio::test]
    async fn a_hub_whose_lease_lapsed_answers_no_pairing_request() {
        let open = |h: &Hub| {
            owner_command(
                h,
                &who(Role::Owner),
                &req(command_request::Command::PairOpen(v1::PairOpen {}), ""),
            )
            .unwrap();
        };
        let held = std::sync::Arc::new(hub(true));
        open(&held);
        assert_eq!(pair_request_answer(&held).await, None, "the control");
        let lapsed = std::sync::Arc::new(hub(true));
        open(&lapsed);
        lapsed.lease_gate().set(true, false);
        assert_eq!(
            pair_request_answer(&lapsed).await,
            Some(ErrorCode::HubLeaseLapsed)
        );
    }

    /// A machine on an in-memory pairing connection that has its challenge and has not revealed yet.
    async fn challenged(hub: &std::sync::Arc<Hub>, last: u8) -> Conn<tokio::io::DuplexStream> {
        let (a, b) = tokio::io::duplex(1 << 16);
        let h = std::sync::Arc::clone(hub);
        tokio::spawn(async move {
            let mut conn = agora_protocol::ws::accept(b).await.unwrap();
            let first = conn.recv().await.unwrap().unwrap();
            let peer = PairPeer {
                addr: IpAddr::from([10, 0, 0, last]),
                exporter: [last; 32],
                leaf_hash: None,
            };
            let _ = serve_pairing(conn, &h, None, first, peer).await;
        });
        let mut m = agora_protocol::ws::connect(a, "ws://localhost/")
            .await
            .unwrap();
        let r = req(
            command_request::Command::PairRequest(v1::PairRequest {
                commitment: vec![last; 32],
                node_name: format!("m{last}"),
                os: "linux".into(),
                version: "0.0".into(),
            }),
            "",
        );
        m.send(&Frame {
            stream_id: STREAM_COMMANDS,
            kind: 0,
            seq: None,
            payload: r.encode_to_vec(),
        })
        .await
        .unwrap();
        let f = m.recv().await.unwrap().unwrap();
        let ok = v1::CommandResponse::decode(f.payload.as_slice()).unwrap();
        assert!(matches!(
            ok.result,
            Some(command_response::Result::Ok(v1::CommandOk {
                result: Some(command_ok::Result::PairChallenge(_))
            }))
        ));
        m
    }

    /// The code of the next answer that is not a pong; the machine pings again after each pong, or after 200 ms without an answer,
    /// while it waits (at most `within`). A ping that cannot be sent (the hub already answered and closed) is not the end: the answer
    /// waiting to be read is.
    async fn answer_while_pinging(
        m: &mut Conn<tokio::io::DuplexStream>,
        within: Duration,
    ) -> Option<ErrorCode> {
        let until = tokio::time::Instant::now() + within;
        while tokio::time::Instant::now() < until {
            let _ = m
                .send(&Frame {
                    stream_id: STREAM_CONTROL,
                    kind: kinds::PING,
                    seq: None,
                    payload: Vec::new(),
                })
                .await;
            let Ok(got) = tokio::time::timeout(Duration::from_millis(200), m.recv()).await else {
                continue;
            };
            let f = got.ok()??;
            if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::PONG) {
                continue;
            }
            return Some(code(Some(
                v1::CommandResponse::decode(f.payload.as_slice()).unwrap(),
            )));
        }
        None
    }

    /// An open hub with one machine that has its challenge and has not revealed, after the switch closed: by the owner's
    /// `PairClose` (`wake`), or in the state with nothing to wake the connection, as its timeout or a fifth failure closes it.
    async fn closed_before_the_reveal(wake: bool) -> Conn<tokio::io::DuplexStream> {
        let h = std::sync::Arc::new(hub(true));
        let o = who(Role::Owner);
        owner_command(
            &h,
            &o,
            &req(command_request::Command::PairOpen(v1::PairOpen {}), ""),
        );
        let m = challenged(&h, 1).await;
        if wake {
            owner_command(
                &h,
                &o,
                &req(command_request::Command::PairClose(v1::PairClose {}), ""),
            );
        } else {
            h.pairing().with(|p| p.close(mono()));
        }
        m
    }

    /// The connection ends soon after the answer (a bounded wait: a regression fails here instead of hanging).
    async fn ends(m: &mut Conn<tokio::io::DuplexStream>) -> bool {
        matches!(
            tokio::time::timeout(Duration::from_secs(4), m.recv()).await,
            Ok(Ok(None) | Err(_))
        )
    }

    /// F1460 (spec sections 2 and 12): a machine that has its challenge but has not revealed when the switch closes is told
    /// `pair.closed`, at once, not `pair.expired` at its 30-second reveal deadline.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_machine_that_has_not_revealed_when_the_switch_closes_is_told_closed_at_once() {
        // Woken by the owner's command, and (within the one-second recheck) with nothing to wake it.
        for wake in [true, false] {
            let mut m = closed_before_the_reveal(wake).await;
            let told = tokio::time::timeout(Duration::from_secs(4), m.recv())
                .await
                .unwrap_or_else(|_| {
                    panic!("not told within 4 s that the switch closed (wake: {wake})")
                })
                .unwrap()
                .unwrap();
            assert_eq!(
                code(Some(
                    v1::CommandResponse::decode(told.payload.as_slice()).unwrap()
                )),
                ErrorCode::PairClosed
            );
            // The hub ended the connection after the answer.
            assert!(ends(&mut m).await);
        }
    }

    /// F1461 (spec sections 7 and 12, "Idle"): a machine whose session ended before its reveal cannot hold its connection open by
    /// pinging; it is answered and the connection ends.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pinging_does_not_hold_open_a_machine_whose_session_ended_before_its_reveal() {
        let mut m = closed_before_the_reveal(true).await;
        assert_eq!(
            answer_while_pinging(&mut m, Duration::from_secs(4)).await,
            Some(ErrorCode::PairClosed),
            "a pinging machine was held open without an answer"
        );
        assert!(ends(&mut m).await);
    }

    #[test]
    fn a_machines_messages_from_a_window_are_invalid_whoever_sends_them() {
        let h = hub(true);
        for c in [
            command_request::Command::PairRequest(v1::PairRequest::default()),
            command_request::Command::PairReveal(v1::PairReveal::default()),
        ] {
            assert_eq!(
                code(owner_command(&h, &who(Role::Owner), &req(c, ""))),
                ErrorCode::ProtocolInvalidMessage
            );
        }
    }
    // ---- ADR-0067 Amendment A5.2: allow and trust in one press ----

    use crate::devices::tests::Key;
    use crate::devices::Devices;
    use crate::password::Client;

    /// Standard base64, padded: what a proto3 JSON writer produces.
    fn b64(bytes: &[u8]) -> String {
        let mut s = crate::passkey::b64url_encode(bytes)
            .replace('-', "+")
            .replace('_', "/");
        while !s.len().is_multiple_of(4) {
            s.push('=');
        }
        s
    }

    fn device_json(d: &v1::DeviceRegister) -> serde_json::Value {
        serde_json::json!({
            "deviceId": d.device_id,
            "name": d.name,
            "publicKey": b64(&d.public_key),
            "signedAtMs": d.signed_at_ms.to_string(),
            "signature": b64(&d.signature),
        })
    }

    fn ask_json(
        hub: &Hub,
        last: u8,
        device: Option<&serde_json::Value>,
    ) -> crate::web::BrowserPairReply {
        browser_pair(
            hub,
            crate::web::BrowserPairOp::Ask {
                name: "Chrome on Mac",
                device,
            },
            &Client::new(Some([203, 0, 113, last].into()), "Chrome/140.0"),
            |_| None,
        )
    }

    fn the_cards(hub: &Hub) -> Vec<crate::pairing::Card> {
        hub.pairing().with(|p| p.cards(mono()).0)
    }

    fn approve_with(
        hub: &Hub,
        role: Role,
        pair_id: &[u8],
        endorsement: Option<v1::DeviceEndorsement>,
    ) -> Option<v1::CommandResponse> {
        owner_command(
            hub,
            &who(role),
            &req(
                command_request::Command::PairApprove(v1::PairApprove {
                    pair_id: pair_id.to_vec(),
                    replace: false,
                    endorsement,
                }),
                "",
            ),
        )
    }

    fn is_ok(r: Option<v1::CommandResponse>) -> bool {
        matches!(r.unwrap().result.unwrap(), command_response::Result::Ok(_))
    }

    /// The owner's own device, registered under their user, and a browser's device that asks to be trusted.
    fn owner_and_browser(hub: &Hub) -> (Key, Key, v1::DeviceRegister) {
        let (owner, new) = (Key::new(), Key::new());
        let at = now_ms();
        Devices::new(hub.store())
            .register("u", &owner.register("tui-04a1b2", "Terminal", at), at)
            .unwrap();
        let device = new.register("web-3fa9c1", "Chrome · macOS", at);
        (owner, new, device)
    }

    fn endorsement_of(owner: &Key, device: &v1::DeviceRegister) -> v1::DeviceEndorsement {
        let mut e = owner.endorse(
            "tui-04a1b2",
            &device.device_id,
            &device.public_key,
            now_ms(),
            86_400_000,
        );
        e.name = device.name.clone();
        e.signature = owner.sign(&crate::devices::endorse_message(&e));
        e
    }

    fn pending_pair_id(hub: &Hub) -> Vec<u8> {
        the_cards(hub)[0].pair_id.to_vec()
    }

    #[test]
    fn a_browsers_device_with_a_good_proof_reaches_the_card_and_a_bad_one_makes_nothing() {
        let hub = hub(true);
        let (_, _, device) = owner_and_browser(&hub);
        let ok = ask_json(&hub, 1, Some(&device_json(&device)));
        assert_eq!(ok.status, 200, "{}", ok.body);
        let cards = the_cards(&hub);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].device.as_deref(), Some(&device));
        // The card frame carries it to the owner's windows.
        let frame = card_frame(&cards[0]);
        let sent = v1::PairRequested::decode(frame.payload.as_slice()).unwrap();
        assert_eq!(sent.device, Some(device.clone()));

        let mut forged = device.clone();
        forged.signature[0] ^= 1;
        let mut skewed = device.clone();
        skewed.signed_at_ms -= 11 * 60_000;
        let mut shortkey = device.clone();
        shortkey.public_key.pop();
        let mut badid = device.clone();
        badid.device_id = "web 3fa9c1".into();
        for (n, bad) in [forged, skewed, shortkey, badid].iter().enumerate() {
            let r = ask_json(&hub, 10 + n as u8, Some(&device_json(bad)));
            assert_eq!(r.status, 400, "{n}: {}", r.body);
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&r.body).unwrap()["error"],
                "protocol.invalid_message"
            );
        }
        // Not an object, a field missing, bytes that are not base64: the page's mistake, no request made.
        for (n, bad) in [
            serde_json::json!("x"),
            serde_json::json!({"deviceId": "web-3fa9c1"}),
            serde_json::json!({"deviceId":"web-3fa9c1","name":"n","publicKey":"***","signedAtMs":"1","signature":"AA=="}),
        ]
        .iter()
        .enumerate()
        {
            let r = ask_json(&hub, 20 + n as u8, Some(bad));
            assert_eq!(r.status, 400, "{n}: {}", r.body);
        }
        assert_eq!(
            the_cards(&hub).len(),
            1,
            "only the good request made a card"
        );
        // A request without one is as before, and its card has none.
        let plain = ask_json(&hub, 30, None);
        assert_eq!(plain.status, 200);
        assert!(the_cards(&hub).iter().any(|c| c.device.is_none()));
    }

    #[test]
    fn the_proof_is_checked_only_after_the_limits() {
        let hub = hub(true);
        let (_, _, device) = owner_and_browser(&hub);
        // Fill the address's one slot; the next request from it is over the limit and is refused before its proof is looked at.
        assert_eq!(ask_json(&hub, 1, None).status, 200);
        let mut forged = device.clone();
        forged.signature[0] ^= 1;
        let r = ask_json(&hub, 1, Some(&device_json(&forged)));
        assert_eq!(r.status, 429, "{}", r.body);
    }

    #[test]
    fn allow_and_trust_registers_the_device_keeps_the_endorsement_and_lets_the_browser_in() {
        let hub = hub(true);
        let (owner, _, device) = owner_and_browser(&hub);
        let created = ask_json(&hub, 1, Some(&device_json(&device)));
        assert_eq!(created.status, 200, "{}", created.body);
        let id = pending_pair_id(&hub);
        assert!(is_ok(approve_with(
            &hub,
            Role::Owner,
            &id,
            Some(endorsement_of(&owner, &device))
        )));
        let devices = Devices::new(hub.store()).list_for("u").unwrap();
        let new = devices
            .iter()
            .find(|d| d.device_id == "web-3fa9c1")
            .expect("registered under the approving person");
        assert_eq!(new.public_key, device.public_key);
        assert_eq!(new.endorsed_by, vec!["tui-04a1b2".to_string()]);
        let rows = crate::audit::Audit::new(hub.store())
            .list(0, None, 50)
            .unwrap();
        assert!(rows
            .iter()
            .any(|r| r.action == "pair.trust" && r.outcome == "ok" && r.who == "u"));
        assert!(rows
            .iter()
            .any(|r| r.action == "pair.approve" && r.outcome == "ok"));
        // The request is approved: the next card list is empty.
        assert!(the_cards(&hub).is_empty());
    }

    #[test]
    fn a_refused_trust_leaves_the_request_waiting_and_the_owner_can_still_allow_the_sign_in_alone()
    {
        let hub = hub(true);
        let (owner, _, device) = owner_and_browser(&hub);
        assert_eq!(ask_json(&hub, 1, Some(&device_json(&device))).status, 200);
        let id = pending_pair_id(&hub);
        let good = endorsement_of(&owner, &device);
        let mut other_id = good.clone();
        other_id.device_id = "web-aaaaaa".into();
        let mut other_key = good.clone();
        other_key.public_key = Key::new().public();
        let mut other_name = good.clone();
        other_name.name = "Something else".into();
        // Each names a device other than the card's, so the hub refuses before it registers anything.
        for (n, e) in [other_id, other_key, other_name].into_iter().enumerate() {
            assert_eq!(
                code(approve_with(&hub, Role::Owner, &id, Some(e))),
                ErrorCode::ProtocolInvalidMessage,
                "{n}"
            );
            assert!(Devices::new(hub.store())
                .list_for("u")
                .unwrap()
                .iter()
                .all(|d| d.device_id != "web-3fa9c1"));
        }
        // Signed by a device this person does not have, and signed wrongly: neither the endorsement nor the card's key is kept (one
        // transaction): a registered device of the person is authority by itself, so a refused trust must not leave one behind.
        let mut stranger_signed = good.clone();
        stranger_signed.endorser_device_id = "tui-ffffff".into();
        let mut forged = good.clone();
        forged.signature[0] ^= 1;
        for e in [stranger_signed, forged] {
            assert!(!is_ok(approve_with(&hub, Role::Owner, &id, Some(e))));
        }
        let listed = Devices::new(hub.store()).list_for("u").unwrap();
        assert!(
            listed.iter().all(|d| d.device_id != "web-3fa9c1"),
            "a refused trust leaves the card's key unregistered: {listed:?}"
        );
        assert_eq!(
            the_cards(&hub).len(),
            1,
            "still waiting after every refusal"
        );
        // An endorsement for a card that carried no device is refused too.
        assert_eq!(ask_json(&hub, 2, None).status, 200);
        let plain = the_cards(&hub)
            .into_iter()
            .find(|c| c.device.is_none())
            .unwrap();
        assert_eq!(
            code(approve_with(
                &hub,
                Role::Owner,
                &plain.pair_id,
                Some(good.clone())
            )),
            ErrorCode::ProtocolInvalidMessage
        );
        // Without the trust, the same press lets the browser in.
        assert!(is_ok(approve_with(&hub, Role::Owner, &id, None)));
        let listed = Devices::new(hub.store()).list_for("u").unwrap();
        assert!(listed.iter().all(|d| d.endorsed_by.is_empty()));
        assert!(
            listed.iter().all(|d| d.device_id != "web-3fa9c1"),
            "the plain approval registers no device"
        );
    }

    #[test]
    fn a_member_or_a_viewer_cannot_trust_a_device() {
        let hub = hub(true);
        let (owner, _, device) = owner_and_browser(&hub);
        assert_eq!(ask_json(&hub, 1, Some(&device_json(&device))).status, 200);
        let id = pending_pair_id(&hub);
        for role in [Role::Member, Role::Viewer] {
            assert_eq!(
                code(approve_with(
                    &hub,
                    role,
                    &id,
                    Some(endorsement_of(&owner, &device))
                )),
                ErrorCode::AuthForbidden
            );
        }
        assert!(Devices::new(hub.store())
            .list_for("u")
            .unwrap()
            .iter()
            .all(|d| d.device_id != "web-3fa9c1"));
        assert_eq!(the_cards(&hub).len(), 1);
    }
}
