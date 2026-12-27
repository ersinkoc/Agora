//! The hub's network service: turns connections into protocol conversations (ADR-0011, ADR-0026, ADR-0027).
//!
//! Three kinds of peer, decided by what the connection proved, never by what it says:
//! - a **node** (TLS client certificate from the hub CA, not revoked): handshake, resume, then events. The producer id
//!   is the certificate's node id. The hub acknowledges what it has stored ([`EventAck`]) after each batch and when idle;
//! - a **client** (a bearer token the [`ClientAuth`] accepts): subscribes and gets a snapshot or the backlog, then live
//!   events;
//! - an **unauthenticated peer on TLS**: may do exactly one thing, enroll (`EnrollRequest` with a one-time code).
//!
//! Anything else is closed. The functions here take an established [`Conn`], so they are tested over plain WebSocket and
//! run over TLS in production.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agora_protocol::frame::{
    kinds, DEFAULT_MAX_PAYLOAD, FIRST_DYNAMIC_STREAM, STREAM_CLOSE, STREAM_COMMANDS,
    STREAM_CONTROL, STREAM_EVENTS,
};
use agora_protocol::handshake::Support;
use agora_protocol::v1::{self, command_ok, command_request, command_response};
use agora_protocol::ws::{Conn, TransportError};
use agora_protocol::{Error, ErrorCode, Frame};
use futures_util::FutureExt;
use prost::Message;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::ca::Ca;
use crate::ended_rows::Record;
use crate::enroll::{EnrollError, Enrollment, Lockout};
use crate::hub::Hub;
use crate::projection::View;
use crate::session::{Ingest, NodeSession, SessionError};
use crate::store::{SqliteStore, StoreError};

mod accept;
mod bound_feedback;
mod client;
mod commands;
#[cfg(test)]
mod fenced_tls_tests;
mod github_prepare;
mod life;
mod node;
mod node_calls;
mod replica;
#[cfg(test)]
mod security_replication_tests;
mod settings;
mod task_transfer;

use crate::dispatch::command_name;
use accept::*;
pub use accept::{
    flush_audit_rollups_at_stop, handle_connection, run, run_slot, serve_enroll,
    serve_unauthenticated, serve_unauthenticated_with, ServerState, Valid,
};
use client::*;
pub use client::{serve_client, serve_client_as, serve_window_within, snapshot_of, ClientAuth};
use commands::*;
pub use life::{CLIENT_SILENCE, TERMINAL_CLIENT_SILENCE};
use node::*;
pub use node::{serve_node, serve_node_while, serve_node_within};
use node_calls::*;
pub(crate) use node_calls::{board_notice, team_notice, MAX_BOARD_RESULT};
#[cfg(test)]
pub(crate) use replica::Held;
pub(crate) use replica::Replication;
pub use replica::{serve_replica, ReplicaTiming, STANDBY_STALL};
pub use settings::HUB_RECORD_CAPABILITY;
use settings::*;
pub(crate) use settings::{
    carry_device_change, error_response, personal_notices_command, plugin_command,
    settings_command, take_record_offer,
};

/// HTTP keeps its own response while the command completion path checks the committed change.
pub(crate) async fn complete_web_revocation(hub: &Arc<Hub>, action: &'static str) {
    if !hub.replication().attached() {
        return;
    }
    let hub = Arc::clone(hub);
    // Completion setup reads the store, so run it on a blocking worker, then await the acknowledgement asynchronously.
    let completion = tokio::task::spawn_blocking(move || {
        let committed = v1::CommandResponse {
            result: Some(command_response::Result::Ok(v1::CommandOk::default())),
            ..Default::default()
        };
        replica::after_standby(&hub, action, committed)
    })
    .await;
    if let Ok(replica::Answer::Later(reply)) = completion {
        let _ = reply.await;
    }
}

/// The certificate maintenance thread announces successful revocations to attached standbys.
pub fn revoke_superseded(hub: &Hub, now_ms: u64) -> Result<usize, EnrollError> {
    let revoked = Enrollment::new(hub.store()).revoke_superseded(now_ms)?;
    if revoked != 0 {
        hub.replication().flush();
    }
    Ok(revoked)
}

/// Idle time after which pending acknowledgements are sent, and the longest an event waits for its ack.
const ACK_IDLE: Duration = Duration::from_millis(50);
/// Acknowledge at least every this many events while a node streams without pause.
const ACK_BATCH: u32 = 64;
/// Amortize dispatch when frames are already available, with a bounded turn on the writer.
const WRITE_BATCH: usize = 16;
const WRITE_BATCH_BYTES: usize = 64 << 10;
/// How often live events are pushed to a client.
const PUSH: Duration = Duration::from_millis(20);
/// A node connection on which nothing at all arrived for this long is closed and the node recorded offline (`NodeLink { up: false,
/// reason: silent }`, ADR-0070), although the operating system may still call the connection open (a frozen node, a laptop that
/// slept, a NAT that forgot the connection). When the node dials again, the new connection records it online by itself.
/// A node pings every 10 s (`agora_node::uplink_client::PING_EVERY`), so an idle but healthy node is never dropped; the node
/// uses the same deadline for the hub (`SILENCE_DEADLINE`). Two and a half pings: one late ping is not enough.
pub const NODE_SILENCE: Duration = Duration::from_millis(25_000);

#[derive(Debug)]
pub enum ServeError {
    Transport(TransportError),
    Protocol(Error),
    Store(StoreError),
    EventWriter(tokio::task::JoinError),
    /// The peer did something this role may not do.
    Refused,
    /// Nothing arrived from the peer for its deadline, or a frame could not be sent for as long (see [`NODE_SILENCE`]).
    Silent,
    /// t-6238: a node's event at `seq` differs from the one the hub holds there ([`SessionError::Divergent`]); the link ends.
    Divergent {
        seq: u64,
    },
}

impl From<TransportError> for ServeError {
    fn from(e: TransportError) -> Self {
        Self::Transport(e)
    }
}

impl From<SessionError> for ServeError {
    fn from(e: SessionError) -> Self {
        match e {
            SessionError::Protocol(e) => Self::Protocol(e),
            SessionError::Store(e) => Self::Store(e),
            SessionError::Divergent { seq } => Self::Divergent { seq },
        }
    }
}

impl From<StoreError> for ServeError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn frame(stream_id: u32, kind: u8, payload: Vec<u8>) -> Frame {
    Frame {
        stream_id,
        kind,
        seq: None,
        payload,
    }
}

fn invalid(field: &str) -> ServeError {
    ServeError::Protocol(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", field))
}

async fn expect<S>(conn: &mut Conn<S>, stream: u32, kind: u8) -> Result<Frame, ServeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    match conn.recv().await? {
        Some(f) if f.stream_id == stream && f.kind == kind => Ok(f),
        Some(_) => Err(invalid("frame")),
        None => Err(ServeError::Refused),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod ended_rows_tests;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod event_run_tests;
