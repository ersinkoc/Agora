//! ADR-0086 step 4 (t-947 slice 4c1): the standby's side of a replication conversation (docs/specs/protocol.md "Replication"), over a
//! connection already made with the machine's own node certificate (the program dials; tests talk to `server::serve_replica` over an
//! in-memory one). It says what the copy holds, applies what the hub sends to the copy ([`Copy`]), acknowledges each commit, and
//! returns why it ended. It listens on nothing and serves nothing: it only answers the hub on this one connection.
//!
//! The copy is written on the calling task (short SQLite transactions, a snapshot's install): the standby process does nothing else.

use std::time::Duration;

use agora_protocol::frame::{kinds, STREAM_CONTROL, STREAM_EVENTS};
use agora_protocol::ws::{Conn, TransportError};
use agora_protocol::{v1, Frame};
use prost::Message;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::standby_copy::{Copy, Problem};
use crate::store::StoreError;

/// The protocol generation a standby speaks.
pub const GENERATION: u32 = 1;

/// Why a conversation ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Ended {
    /// The connection closed: dial again.
    Closed,
    /// The hub said nothing, not even to a ping, for the silence deadline: dial again.
    Silent,
    /// The hub refused: `ReplicaRefused` (with the owner-signed withdrawal when it sent one), or the reason it closed the connection
    /// with (`auth.device_revoked`, `hub.superseded`, …).
    Refused {
        code: String,
        withdrawal: Option<v1::StandbyGrant>,
    },
    /// A message the copy did not take; the copy is as it was.
    Problem(Problem),
}

/// How long the standby waits for the hub, and how often it pings a hub that says nothing.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub silence: Duration,
    pub ping_every: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            silence: Duration::from_secs(25),
            ping_every: Duration::from_secs(30),
        }
    }
}

#[derive(Debug)]
pub enum FollowError {
    Store(StoreError),
    Transport(TransportError),
}

impl From<StoreError> for FollowError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

fn frame(stream_id: u32, kind: u8, payload: Vec<u8>) -> Frame {
    Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    }
}

async fn send<S>(
    c: &mut Conn<S>,
    kind: u8,
    stream: u32,
    payload: Vec<u8>,
) -> Result<(), FollowError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    c.send(&frame(stream, kind, payload))
        .await
        .map_err(FollowError::Transport)
}

/// What a received frame means for the loop.
enum Next {
    Frame(Frame),
    Ended(Ended),
}

async fn receive<S>(conn: &mut Conn<S>, within: Duration) -> Result<Option<Next>, FollowError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    match tokio::time::timeout(within, conn.recv()).await {
        Err(_) => Ok(None),
        Ok(Ok(Some(f))) => Ok(Some(Next::Frame(f))),
        Ok(Ok(None)) => Ok(Some(Next::Ended(Ended::Closed))),
        Ok(Err(TransportError::Refused(code))) => Ok(Some(Next::Ended(Ended::Refused {
            code,
            withdrawal: None,
        }))),
        Ok(Err(e)) => Err(FollowError::Transport(e)),
    }
}

/// Follows the hub on `conn` until the conversation ends. `acked` is told each acknowledgement sent (the program keeps it for
/// `agora status`).
pub async fn follow<S>(
    conn: &mut Conn<S>,
    copy: &mut Copy,
    timing: Timing,
    acked: &mut (dyn FnMut(&v1::ReplicaAck) + Send),
) -> Result<Ended, FollowError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    follow_heard(conn, copy, timing, acked, &mut || {}).await
}

/// What a standby's replication `Hello` states. `drill` is `AGORA_STATE_AUTO_TAKEOVER`'s value, read only in a program built with
/// `--features test-seams` (t-6793): the automatic-takeover drills run a standby that states what S6c will state. In every other
/// build the argument is not looked at and `hub.auto_takeover.v1` is never in the list.
fn hello_capabilities(drill: Option<&str>) -> Vec<String> {
    #[allow(unused_mut)] // only the drills' build adds to it
    let mut capabilities = vec![
        agora_protocol::handshake::HUB_REPLICA_V1.to_string(),
        // ADR-0086 Amendment D: the copy proves its last event, and the hub's head comes with each events frame.
        agora_protocol::handshake::HUB_REPLICA_HEAD_V1.to_string(),
        // t-3558: where the hub sees the other machines of the group, for a candidate's round of vote requests.
        agora_protocol::handshake::HUB_REPLICA_MEMBERS_V1.to_string(),
    ];
    #[cfg(feature = "test-seams")]
    if drill == Some("1") {
        capabilities.push(agora_protocol::handshake::HUB_AUTO_TAKEOVER_V1.to_string());
    }
    #[cfg(not(feature = "test-seams"))]
    let _ = drill;
    capabilities
}

/// [`follow`], and `heard` is told each frame the hub sends (ADR-0086 Amendment E, t-3558 S1: the standby watches its hub's silences
/// on its monotonic clock, [`crate::lease_watch::SilenceWatch`]).
pub async fn follow_heard<S>(
    conn: &mut Conn<S>,
    copy: &mut Copy,
    timing: Timing,
    acked: &mut (dyn FnMut(&v1::ReplicaAck) + Send),
    heard: &mut (dyn FnMut() + Send),
) -> Result<Ended, FollowError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    #[cfg(feature = "test-seams")]
    let drill = std::env::var("AGORA_STATE_AUTO_TAKEOVER").ok();
    #[cfg(not(feature = "test-seams"))]
    let drill: Option<String> = None;
    let capabilities = hello_capabilities(drill.as_deref());
    let hello = v1::Hello {
        role: v1::Role::Standby as i32,
        protocol_generations: vec![GENERATION],
        capabilities,
        ..Default::default()
    };
    send(conn, kinds::HELLO, STREAM_CONTROL, hello.encode_to_vec()).await?;
    let welcome = match receive(conn, timing.silence).await? {
        None => return Ok(Ended::Silent),
        Some(Next::Ended(e)) => return Ok(e),
        Some(Next::Frame(f)) if (f.stream_id, f.kind) == (STREAM_CONTROL, kinds::WELCOME) => {
            heard();
            v1::Welcome::decode(f.payload.as_slice()).unwrap_or_default()
        }
        Some(Next::Frame(_)) => return Ok(Ended::Closed),
    };
    // Said for each conversation, before the hello is built and the welcome applied: an older hub agrees on nothing new, and this run
    // then keeps the interim (the head as the welcome says it).
    copy.set_head_on_stream(
        welcome
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::HUB_REPLICA_HEAD_V1),
    );
    let members = welcome
        .capabilities
        .iter()
        .any(|c| c == agora_protocol::handshake::HUB_REPLICA_MEMBERS_V1);
    send(
        conn,
        kinds::REPLICA_HELLO,
        STREAM_EVENTS,
        copy.hello()?.encode_to_vec(),
    )
    .await?;
    let mut pinged: Option<tokio::time::Instant> = None;
    // t-6179 F2620: when this standby last sent the hub anything. The hub's lease (ADR-0086 Amendment E) counts a member only while its
    // replication connection sends frames, so a standby that keeps receiving frames it does not answer (a long snapshot's chunks) pings
    // too, as it does when the hub says nothing.
    let mut said = tokio::time::Instant::now();
    loop {
        let wait = match pinged {
            Some(at) => timing.silence.saturating_sub(at.elapsed()),
            None => timing.ping_every,
        };
        let f = match receive(conn, wait).await? {
            Some(Next::Frame(f)) => f,
            Some(Next::Ended(e)) => return Ok(e),
            None if pinged.is_some() => return Ok(Ended::Silent),
            None => {
                send(conn, kinds::PING, STREAM_CONTROL, b"standby".to_vec()).await?;
                pinged = Some(tokio::time::Instant::now());
                said = tokio::time::Instant::now();
                continue;
            }
        };
        pinged = None;
        heard();
        let committed = match (f.stream_id, f.kind) {
            (STREAM_CONTROL, kinds::PONG) => false,
            (STREAM_CONTROL, kinds::PING) => {
                send(conn, kinds::PONG, STREAM_CONTROL, f.payload).await?;
                said = tokio::time::Instant::now();
                false
            }
            (STREAM_EVENTS, kinds::REPLICA_WELCOME) => {
                let Ok(w) = v1::ReplicaWelcome::decode(f.payload.as_slice()) else {
                    return Ok(Ended::Closed);
                };
                if let Err(p) = copy.welcome(&w)? {
                    return Ok(Ended::Problem(p));
                }
                false
            }
            (STREAM_EVENTS, kinds::REPLICA_SNAPSHOT_CHUNK) => {
                let Ok(c) = v1::ReplicaSnapshotChunk::decode(f.payload.as_slice()) else {
                    return Ok(Ended::Closed);
                };
                match copy.snapshot_chunk(&c)? {
                    Ok(installed) => installed,
                    Err(p) => return Ok(Ended::Problem(p)),
                }
            }
            (STREAM_EVENTS, kinds::REPLICA_EVENTS) => {
                let Ok(e) = v1::ReplicaEvents::decode(f.payload.as_slice()) else {
                    return Ok(Ended::Closed);
                };
                match copy.events(&e)? {
                    // The head once the frame's events are committed (kept only when the head was agreed on).
                    Ok(()) => {
                        copy.stream_head(e.head_pos)?;
                        true
                    }
                    Err(p) => return Ok(Ended::Problem(p)),
                }
            }
            (STREAM_EVENTS, kinds::REPLICA_TABLE) => {
                let Ok(t) = v1::ReplicaTable::decode(f.payload.as_slice()) else {
                    return Ok(Ended::Closed);
                };
                match copy.table(t)? {
                    Ok(done) => done,
                    Err(p) => return Ok(Ended::Problem(p)),
                }
            }
            (STREAM_EVENTS, kinds::REPLICA_REFUSED) => {
                let r = v1::ReplicaRefused::decode(f.payload.as_slice()).unwrap_or_default();
                return Ok(Ended::Refused {
                    code: r.error.map(|e| e.code).unwrap_or_default(),
                    withdrawal: r.withdrawal,
                });
            }
            // Taken only where it was agreed on; it moves nothing, so it is not acknowledged.
            (STREAM_EVENTS, kinds::REPLICA_MEMBERS) if members => {
                let Ok(m) = v1::ReplicaMembers::decode(f.payload.as_slice()) else {
                    return Ok(Ended::Closed);
                };
                copy.keep_members(&m);
                false
            }
            // Anything else (a newer hub's frame) is passed over.
            _ => false,
        };
        if committed {
            let ack = copy.marks()?;
            send(conn, kinds::REPLICA_ACK, STREAM_EVENTS, ack.encode_to_vec()).await?;
            said = tokio::time::Instant::now();
            acked(&ack);
        }
        if said.elapsed() >= timing.ping_every {
            send(conn, kinds::PING, STREAM_CONTROL, b"standby".to_vec()).await?;
            said = tokio::time::Instant::now();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
