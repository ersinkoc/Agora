//! `agora mesh stdio --socket PATH`: the MCP server an agent's client starts, carrying one MCP conversation to that agent's
//! endpoint on the node (`docs/specs/mesh-tools.md`).
//!
//! ADR-0075 decision 6: the node can re-execute or restart while the agent keeps running, so this bridge outlives its connection.
//! When the connection to the agent's socket ends, the bridge
//! - answers every request in flight with `mesh.unavailable` (a JSON-RPC error whose `data` is `{code, params}`), so the agent's
//!   client never waits for an answer that will not come; a request the client cancelled (`notifications/cancelled`) is forgotten
//!   when the cancellation goes out, and gets no answer;
//! - but keeps an open `inbox_wait` that names the message it waits after (`since`), and one that arrives while disconnected, and
//!   sends it again on the new connection with the time it has left, so an agent that waits for mail sees one wait and no error. An
//!   empty list, as at any timeout, when its time runs out first; `mesh.unavailable` after [`HELD_FOR`] without a connection, and at
//!   once when the connection lives but the bridge has no open file left to write to it;
//! - takes a connection that stays open but says nothing for a lost one ([`Silence`]): while a call is open and nothing came for a
//!   minute it asks the node with a `ping` of its own, whose answer the client never sees, and closes the connection when nothing
//!   at all comes for two minutes more. So no call needs a limit of its own, and a long one on a node that answers goes on;
//! - answers other requests that arrive while disconnected with `mesh.unavailable`, at once (a batch's as a batch only where the conversation has
//!   batches, #981), and a line that is not JSON or not a valid request with the JSON-RPC error the node would send (#984);
//! - reconnects to the SAME socket path with bounded exponential backoff, without closing its stdout or exiting, so the client's
//!   session stays open;
//! - on a new connection does what the client did at the start: it replays the client's own `initialize` request (and its
//!   `notifications/initialized`) and swallows the answer, because the node's new connection starts uninitialized. Nothing the
//!   old connection had is carried over: the node decides afresh, and the socket's own checks (owner-only endpoint, the
//!   per-agent identity on Windows) apply to the new connection exactly as to the first.
//!
//! Bound: the bridge keeps retrying while its client keeps stdin open, with the delay doubling from [`FIRST_DELAY`] to
//! [`MAX_DELAY`], and gives up (exits 1, which the client sees as its server ending) after [`MAX_OUTAGE`] without a connection. The
//! endpoint is removed when the agent ends, so a bridge whose agent is gone ends with its client's stdin, not by retrying forever.
//!
//! The first connection (t-6584 follow-up, `docs/reviews/2026-12-17-the-mesh-bridge-waits-for-its-first-connection.md`): a client
//! may start this server while the node restarts or updates. When nothing listens at the path yet, the bridge tries again with the
//! same doubling wait for at most [`FIRST_WAIT`], reading nothing from its client meanwhile (the client's `initialize` waits in the
//! pipe and is the connection's first line once there is one). Any other failure (a server that is not this user's, or whose
//! credentials cannot be read) ends it at once, and after the bound it ends as it did before: so a client is never left with a
//! server that failed only because it started a moment too early.
//!
//! What crosses is untouched: lines from the node go to the client byte for byte. The bridge reads request ids and, of the client's
//! calls, whether one is an `inbox_wait` with a `since` and a `timeout_s` (`agora_mesh::mcp::repeatable_wait_ms`). That call only
//! reads, and `since` says from where, so sending it twice loses and repeats nothing. No tool that changes anything may ever be sent
//! again this way: its first sending may have been carried out.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use agora_mesh::mcp::{
    batch_item, cancelled_id, read_line, repeatable_wait_ms, wait_again, waited_out, BatchItem,
    Line, BATCH_VERSION, INVALID_REQUEST, PARSE_ERROR,
};
use agora_platform::LocalStream;
use agora_protocol::jsonrpc::{app_error, parse_line, to_line, Message};
use agora_protocol::{Error, ErrorCode};

/// The first wait before a new connection attempt.
pub const FIRST_DELAY: Duration = Duration::from_millis(50);
/// The longest wait between attempts.
pub const MAX_DELAY: Duration = Duration::from_secs(2);
/// How long the bridge goes without a connection before it gives up.
pub const MAX_OUTAGE: Duration = Duration::from_secs(15 * 60);
/// How long the bridge waits for its first connection while nothing listens at its path (a node restarting or updating comes back
/// within seconds; the supervisor's crash wait is 30 s).
pub const FIRST_WAIT: Duration = Duration::from_secs(20);
/// How long a new connection may take to answer the replayed `initialize`.
const HANDSHAKE_WAIT: Duration = Duration::from_secs(5);
/// Sleeps are cut into slices of this length so the end of the client's input is noticed.
const SLICE: Duration = Duration::from_millis(25);
/// The most a peer may send as the answer to the replayed `initialize` before it is refused.
const HANDSHAKE_MAX: usize = 1 << 20;

/// How long an `inbox_wait` is kept for the next connection before it is answered `mesh.unavailable`.
pub const HELD_FOR: Duration = Duration::from_secs(60);
/// How many `inbox_wait` calls the bridge keeps: as many as a connection may have open.
const MAX_HELD: usize = 8;
/// The longest line it keeps of one (a real call is about 200 bytes). They are sent again under the link's lock, so all of them must
/// fit in a local socket's buffer even when the node does not read: about 8 KB on macOS.
const HELD_LINE_MAX: usize = 1000;

/// The time between two looks at whether the node still says something ([`Silence`]).
const LOOK_EVERY: Duration = Duration::from_secs(15);
/// After this many looks without a word from the node, while a call is open, the bridge asks it (a minute).
const ASK_AT: u32 = 4;
/// After this many the connection is over (three minutes). The node answers one line after another and holds a single call at most 45 s
/// before the next (`TRANSFER_WAIT`), so one that works says something well before. Only a batch of several such calls could
/// pass this: its answers come in one line.
const OVER_AT: u32 = 12;
/// The id of the bridge's own `ping`: a string no client counts to.
const PING_ID: &str = "agora-bridge-still-there";

/// How long the node has said nothing while it owes an answer, counted in looks and not by a clock: a computer that slept counts one
/// look, not the hours.
#[derive(Default)]
struct Silence {
    heard: u64,
    looks: u32,
}

/// What a look asks for.
#[derive(Debug, PartialEq)]
enum Look {
    Fine,
    Ask,
    Over,
}

impl Silence {
    /// One look: `heard` counts what came from the node, `owed` says that a call is open.
    fn look(&mut self, heard: u64, owed: bool) -> Look {
        if !owed || heard != self.heard {
            *self = Self { heard, looks: 0 };
            return Look::Fine;
        }
        self.looks += 1;
        match self.looks {
            ASK_AT => Look::Ask,
            n if n >= OVER_AT => Look::Over,
            _ => Look::Fine,
        }
    }
}

/// The waits between connection attempts: doubling, capped.
pub struct Backoff {
    next: Duration,
    cap: Duration,
}

impl Backoff {
    pub fn new(first: Duration, cap: Duration) -> Self {
        Self { next: first, cap }
    }

    /// The wait before the next attempt; the one after is twice as long, never more than the cap.
    pub fn wait(&mut self) -> Duration {
        let now = self.next;
        self.next = (self.next * 2).min(self.cap);
        now
    }
}

/// Whether an outage that began `elapsed` ago has lasted past the bound.
pub fn outage_over(elapsed: Duration, bound: Duration) -> bool {
    elapsed >= bound
}

/// What the connection state holds. One lock, so "pending" and "connected" always agree.
struct Link {
    stream: Option<LocalStream>,
    /// Counts connections, so a late failure of an old one is not mistaken for the current one.
    generation: u64,
    /// Requests sent on the current connection and not yet answered, by their id as JSON text. Each value is the request itself,
    /// which carries the id to answer it with.
    pending: BTreeMap<String, Message>,
    /// The client's open `inbox_wait` calls that a new connection is asked again, by id: in flight (then in `pending` too) or kept
    /// while there is no connection. An entry goes with the call's one answer or its cancellation, whichever is first.
    waits: BTreeMap<String, Wait>,
}

/// An open `inbox_wait` (see the module doc).
struct Wait {
    request: Message,
    /// When its own time is over.
    ends: Instant,
    /// When it is given up without a connection; `None` while it is in flight.
    given_up: Option<Instant>,
}

/// What the client said that a new connection must hear again.
#[derive(Default)]
struct Hello {
    /// The client's `initialize` request line, as it sent it.
    initialize: Option<Vec<u8>>,
    /// Its `notifications/initialized` line.
    initialized: Option<Vec<u8>>,
    /// The id of that `initialize` request, as JSON text.
    initialize_id: Option<String>,
    /// The node's answer to it settled on the protocol version that has JSON-RPC batches (2025-03-26, #981).
    batches: bool,
}

struct Shared {
    link: Mutex<Link>,
    hello: Mutex<Hello>,
    /// Lines to the client. One lock keeps each line whole.
    out: Mutex<Box<dyn Write + Send>>,
    /// The client closed its input: stop reconnecting and end.
    closed: AtomicBool,
    /// Counts the lines and the connections that came from the node.
    heard: AtomicU64,
    /// A line from the node is on its way to the client: when that takes long, it is the client that does not read.
    delivering: AtomicBool,
    /// Held while a line is written to the node, so the bridge's own never lands inside the client's.
    writing: Arc<Mutex<()>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    /// Writes one line to the client. When the client's output is gone nothing is left to serve, so the bridge ends.
    fn to_client(&self, line: &[u8]) {
        let mut out = lock(&self.out);
        let sent = out
            .write_all(line)
            .and_then(|()| {
                if line.ends_with(b"\n") {
                    Ok(())
                } else {
                    out.write_all(b"\n")
                }
            })
            .and_then(|()| out.flush())
            .is_ok();
        if !sent {
            self.closed.store(true, Ordering::Release);
            std::process::exit(0);
        }
    }

    /// ADR-0158: the node refused this bridge as not the agent's own process or one below it (`mesh.outside_agent`). Every connection
    /// would be refused the same way, so the bridge stops: each request in flight gets that code, and it ends (exit 1), which the
    /// client sees as its server ending.
    fn refused_outside(&self) -> ! {
        let failed = {
            let mut link = lock(&self.link);
            self.closed.store(true, Ordering::Release);
            if let Some(s) = link.stream.take() {
                let _ = s.shutdown();
            }
            let mut failed = std::mem::take(&mut link.pending);
            failed.extend(
                std::mem::take(&mut link.waits)
                    .into_iter()
                    .map(|(id, w)| (id, w.request)),
            );
            failed
        };
        for request in failed.values() {
            if let Message::Request { id, .. } = request {
                let err = app_error(id.clone(), &Error::new(ErrorCode::MeshOutsideAgent));
                self.to_client(to_line(&err).as_bytes());
            }
        }
        std::process::exit(1);
    }

    /// Answers a request the node will not: `mesh.unavailable`, a stable code the client's agent can read.
    fn refuse(&self, request: &Message) {
        if let Message::Request { id, .. } = request {
            let err = app_error(id.clone(), &Error::new(ErrorCode::MeshUnavailable));
            self.to_client(to_line(&err).as_bytes());
        }
    }

    /// Answers a JSON-RPC batch the node will not, reading its values as the node does ([`batch_item`]): each request gets
    /// `mesh.unavailable` when `owed` says it is still this bridge's to answer, notifications get nothing, and in a conversation
    /// with batches (2025-03-26) a value that is not a valid request gets its -32600 and a `notifications/cancelled` in the batch
    /// drops the answer to the request it names, all in one batch. Without batches the client does not read one: each answer is
    /// its own line, and a batch holding no request is one -32600 with id null, as the node would answer it (#981).
    fn refuse_batch(
        &self,
        items: &[serde_json::Value],
        mut owed: impl FnMut(&serde_json::Value) -> bool,
    ) {
        let batches = lock(&self.hello).batches;
        let mut answers: Vec<Message> = Vec::new();
        let mut requests = false;
        for item in items {
            match batch_item(item) {
                BatchItem::Handle {
                    msg: Message::Request { id, .. },
                    ..
                } => {
                    requests = true;
                    if owed(&id) {
                        answers.push(app_error(id, &Error::new(ErrorCode::MeshUnavailable)));
                    }
                }
                BatchItem::Handle { msg, .. } => {
                    if let Some(gone) = cancelled_id(&msg).filter(|_| batches) {
                        answers.retain(
                            |a| !matches!(a, Message::ErrorResponse { id, .. } if id == gone),
                        );
                    }
                }
                // G021: without batches the node answers only a request of the batch (`initialize` in it, -32600 with its id), never
                // a value that is not a valid request, even one whose id can be read (`refuse_batch`).
                BatchItem::Answer(m) => {
                    if batches {
                        answers.push(m);
                    } else if matches!(
                        read_line(&item.to_string()),
                        Line::One(Message::Request { .. })
                    ) {
                        requests = true;
                        answers.push(m);
                    }
                }
                BatchItem::Skip => {}
            }
        }
        if !batches {
            if !requests {
                answers.push(Message::ErrorResponse {
                    id: serde_json::Value::Null,
                    code: INVALID_REQUEST,
                    data: None,
                });
            }
            for answer in &answers {
                self.to_client(to_line(answer).as_bytes());
            }
            return;
        }
        if answers.is_empty() {
            return;
        }
        let answers: Vec<serde_json::Value> = answers
            .iter()
            .filter_map(|a| serde_json::from_str(&to_line(a)).ok())
            .collect();
        self.to_client(serde_json::Value::Array(answers).to_string().as_bytes());
    }

    /// Bookkeeping for a line from the node on connection `generation`: the requests it answers (one, or each in a batch of
    /// answers) are no longer in flight, and the answer to the client's `initialize` says whether the conversation has batches.
    fn answered(&self, generation: u64, line: &[u8]) {
        let ids: Vec<serde_json::Value> = match classify(line) {
            Some(Message::Response { id, result }) => {
                let mut hello = lock(&self.hello);
                if hello.initialize_id.as_deref() == Some(id.to_string().as_str()) {
                    hello.batches = result.get("protocolVersion").and_then(|v| v.as_str())
                        == Some(BATCH_VERSION);
                }
                vec![id]
            }
            Some(Message::ErrorResponse { id, .. }) => vec![id],
            None if line.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'[') => {
                serde_json::from_slice::<Vec<serde_json::Value>>(line)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|v| v.get("id").cloned())
                    .collect()
            }
            _ => Vec::new(),
        };
        if ids.is_empty() {
            return;
        }
        let mut link = lock(&self.link);
        if link.generation == generation {
            for id in ids {
                link.pending.remove(&id.to_string());
                link.waits.remove(&id.to_string());
            }
        }
    }

    /// The connection `generation` ended: everything in flight on it is answered with an error, except the waits kept for the next
    /// connection, and the endpoint is shut.
    fn lost(&self, generation: u64) {
        let failed = {
            let mut link = lock(&self.link);
            if link.generation != generation || link.stream.is_none() {
                return;
            }
            if let Some(s) = link.stream.take() {
                let _ = s.shutdown();
            }
            let mut failed = std::mem::take(&mut link.pending);
            failed.retain(|id, _| !link.waits.contains_key(id));
            let given_up = Instant::now() + HELD_FOR;
            for wait in link.waits.values_mut() {
                wait.given_up = Some(given_up);
            }
            failed
        };
        for request in failed.values() {
            self.refuse(request);
        }
    }

    /// Looks at the connection every `every` until the client is gone (see [`Silence`]).
    fn watch(&self, every: Duration) {
        let mut silence = Silence::default();
        while !self.closed.load(Ordering::Acquire) {
            std::thread::sleep(every);
            let (owed, generation) = {
                let link = lock(&self.link);
                let owed = link.stream.is_some() && !link.pending.is_empty();
                (owed, link.generation)
            };
            let owed = owed && !self.delivering.load(Ordering::Acquire);
            match silence.look(self.heard.load(Ordering::Acquire), owed) {
                Look::Fine => {}
                Look::Ask => {
                    if !self.ask() {
                        // Nothing was asked, so nothing is held against the node: the next look tries again.
                        silence.looks -= 1;
                    }
                }
                // Its reader wakes, answers what was in flight and connects again.
                Look::Over => {
                    let link = lock(&self.link);
                    if link.generation == generation {
                        if let Some(s) = link.stream.as_ref() {
                            let _ = s.shutdown();
                        }
                    }
                }
            }
        }
    }

    /// Asks the node whether it is there; `false` when that was not possible. The write has a thread of its own: a node that reads
    /// nothing may hold it. A node that has the client's `initialize` to answer is asked by that.
    fn ask(&self) -> bool {
        let hello = lock(&self.hello).initialize_id.clone();
        let stream = {
            let link = lock(&self.link);
            if hello.is_some_and(|id| link.pending.contains_key(&id)) {
                return true;
            }
            link.stream.as_ref().and_then(|s| s.try_clone().ok())
        };
        let Some(mut w) = stream else {
            return false;
        };
        let ping = to_line(&Message::Request {
            id: PING_ID.into(),
            method: "ping".into(),
            params: serde_json::json!({}),
        });
        let writing = Arc::clone(&self.writing);
        std::thread::Builder::new()
            .spawn(move || {
                let _one = lock(&writing);
                let _ = w
                    .write_all(format!("{}\n", ping.trim_end()).as_bytes())
                    .and_then(|()| w.flush());
            })
            .is_ok()
    }

    /// While there is no connection: answers the kept waits whose own time is over at `now` (an empty list) and those kept long enough
    /// (`mesh.unavailable`).
    fn end_waits(&self, now: Instant) {
        let due: Vec<Wait> = {
            let mut link = lock(&self.link);
            if link.stream.is_some() {
                return;
            }
            let due: Vec<String> = link
                .waits
                .iter()
                .filter(|(_, w)| w.ends <= now || w.given_up.is_some_and(|t| t <= now))
                .map(|(id, _)| id.clone())
                .collect();
            due.iter().filter_map(|id| link.waits.remove(id)).collect()
        };
        for wait in due {
            match &wait.request {
                Message::Request { id, .. } if wait.ends <= now => {
                    self.to_client(to_line(&waited_out(id)).as_bytes());
                }
                request => self.refuse(request),
            }
        }
    }

    /// No node will take the kept waits: each is answered `mesh.unavailable`.
    fn refuse_waits(&self) {
        let waits = std::mem::take(&mut lock(&self.link).waits);
        for wait in waits.values() {
            self.refuse(&wait.request);
        }
    }
}

/// The one way the bridge reaches the node's socket (ADR-0075 decision 6, t-6751): a socket or pipe at this path that another user
/// serves is not the node, so nothing is sent to it. Unix reads the kernel's peer credentials; Windows asks which process serves the
/// pipe and whose token it runs under (a pipe name is global, so another user could have made it first). A peer that cannot be read
/// is refused too. The first connection reports the refusal as any failure; a reconnect counts it as a failed try, as it counts any.
fn connect_to_node(path: &Path) -> std::io::Result<LocalStream> {
    let stream = agora_platform::local_connect(path)?;
    trust_server(stream.server())?;
    Ok(stream)
}

/// Whether the serving process, as read, is this user's.
fn trust_server(peer: std::io::Result<agora_platform::Peer>) -> std::io::Result<()> {
    match peer {
        Ok(p) if p.same_user => Ok(()),
        _ => Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "mesh.socket_not_this_users",
        )),
    }
}

/// Connects to `path` and does what the client did at the start. `Err` is any failure (or the client ending): the caller waits
/// and tries again. The bytes the peer sent after its answer are returned with the stream, so none is lost. The answer is waited for
/// at most [`HANDSHAKE_WAIT`] and read up to [`HANDSHAKE_MAX`], however the peer sends it, and the wait ends when the client does.
fn connect(
    path: &Path,
    hello: &Mutex<Hello>,
    closed: &AtomicBool,
) -> std::io::Result<(LocalStream, Vec<u8>)> {
    let mut stream = connect_to_node(path)?;
    let (init, ready) = {
        let h = lock(hello);
        (h.initialize.clone(), h.initialized.clone())
    };
    let mut rest = Vec::new();
    if let Some(init) = init {
        stream.set_read_timeout(Some(SLICE))?;
        stream.write_all(&init)?;
        stream.flush()?;
        // The answer belongs to a request the client already had answered: swallow it. Anything but a result means this is not
        // a node that took the handshake, so it is not trusted with the client's calls.
        let begun = Instant::now();
        let mut got = Vec::new();
        let mut chunk = [0u8; 4096];
        let newline = loop {
            if let Some(i) = got.iter().position(|b| *b == b'\n') {
                break i;
            }
            if closed.load(Ordering::Acquire)
                || begun.elapsed() >= HANDSHAKE_WAIT
                || got.len() > HANDSHAKE_MAX
            {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            match stream.read(&mut chunk) {
                Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => got.extend_from_slice(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(e),
            }
        };
        if outside_agent(&got[..newline]) {
            return Err(std::io::Error::other(OutsideAgent));
        }
        let ok = std::str::from_utf8(&got[..newline])
            .ok()
            .and_then(|t| parse_line(t.trim_end()).ok())
            .is_some_and(|m| matches!(m, Message::Response { .. }));
        if !ok {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        rest = got.split_off(newline + 1);
        if let Some(ready) = ready {
            stream.write_all(&ready)?;
            stream.flush()?;
        }
        stream.set_read_timeout(None)?;
    }
    Ok((stream, rest))
}

/// The reader of one bridge: lines from the node to the client, and the reconnecting when the node's end closes.
fn read_node(
    shared: &Arc<Shared>,
    path: &Path,
    mut stream: LocalStream,
    mut generation: u64,
    mut rest: Vec<u8>,
) {
    loop {
        if let Ok(clone) = stream.try_clone() {
            let mut reader = BufReader::new(Cursor::new(std::mem::take(&mut rest)).chain(clone));
            let mut line = Vec::new();
            loop {
                line.clear();
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                shared.delivering.store(true, Ordering::Release);
                shared.heard.fetch_add(1, Ordering::AcqRel);
                // ADR-0158: the node's one answer to a process outside the agent's own; it closes the connection after it.
                if outside_agent(&line) {
                    shared.refused_outside();
                }
                if !own_answer(&line) {
                    shared.answered(generation, &line);
                    shared.to_client(&line);
                }
                shared.delivering.store(false, Ordering::Release);
            }
        }
        shared.lost(generation);
        drop(stream);
        match reconnect(shared, path) {
            Some((s, g, r)) => {
                stream = s;
                generation = g;
                rest = r;
            }
            None => return,
        }
    }
}

/// Tries until it connects, the client ends, or the outage passes its bound.
fn reconnect(shared: &Arc<Shared>, path: &Path) -> Option<(LocalStream, u64, Vec<u8>)> {
    let began = Instant::now();
    let mut backoff = Backoff::new(FIRST_DELAY, MAX_DELAY);
    loop {
        let mut left = backoff.wait();
        while !left.is_zero() {
            if shared.closed.load(Ordering::Acquire) {
                return None;
            }
            let slice = left.min(SLICE);
            std::thread::sleep(slice);
            left -= slice;
            shared.end_waits(Instant::now());
        }
        if shared.closed.load(Ordering::Acquire) {
            return None;
        }
        let connected = connect(path, &shared.hello, &shared.closed);
        if connected
            .as_ref()
            .err()
            .and_then(|e| e.get_ref())
            .is_some_and(|e| e.is::<OutsideAgent>())
        {
            shared.refused_outside();
        }
        // Something answers there and does not take this session: the waits are not kept for it.
        if matches!(&connected, Err(e) if e.kind() == std::io::ErrorKind::InvalidData) {
            shared.refuse_waits();
        }
        if let Ok((stream, rest)) = connected {
            let Ok(mut writer) = stream.try_clone() else {
                continue;
            };
            let mut link = lock(&shared.link);
            // The client may have ended while the handshake ran: `run` shuts the connection it finds, so one installed after that
            // would never be shut.
            if shared.closed.load(Ordering::Acquire) {
                let _ = stream.shutdown();
                return None;
            }
            link.generation += 1;
            shared.heard.fetch_add(1, Ordering::AcqRel);
            link.pending.clear();
            // Before anything else is sent on it, and under the lock, so a cancellation cannot overtake the call it names. One that
            // cannot be written stays kept: the connection is over, and its reader says so.
            let now = Instant::now();
            let mut again = Vec::new();
            for (id, wait) in &mut link.waits {
                wait.given_up = None;
                let left = wait.ends.saturating_duration_since(now).as_millis();
                let left = u64::try_from(left).unwrap_or(u64::MAX).max(1);
                again.push((id.clone(), wait_again(&wait.request, left)));
            }
            for (id, request) in again {
                let mut line = to_line(&request);
                if !line.ends_with('\n') {
                    line.push('\n');
                }
                let _ = writer.write_all(line.as_bytes());
                link.pending.insert(id, request);
            }
            let _ = writer.flush();
            link.stream = Some(writer);
            return Some((stream, link.generation, rest));
        }
        if outage_over(began.elapsed(), MAX_OUTAGE) {
            // The client sees its server end; nothing here can serve it any more.
            shared.refuse_waits();
            shared.closed.store(true, Ordering::Release);
            std::process::exit(1);
        }
    }
}

/// ADR-0158: the node's refusal of a process outside the agent's own (a JSON-RPC error whose `data.code` is `mesh.outside_agent`).
#[derive(Debug)]
struct OutsideAgent;

impl std::fmt::Display for OutsideAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(ErrorCode::MeshOutsideAgent.as_str())
    }
}

impl std::error::Error for OutsideAgent {}

/// Whether `line` is the node's [`OutsideAgent`] refusal.
fn outside_agent(line: &[u8]) -> bool {
    matches!(
        classify(line),
        Some(Message::ErrorResponse { data: Some(d), .. })
            if d.get("code").and_then(|c| c.as_str()) == Some(ErrorCode::MeshOutsideAgent.as_str())
    )
}

/// Whether `line` answers the bridge's own `ping`, in whatever way.
fn own_answer(line: &[u8]) -> bool {
    matches!(
        classify(line),
        Some(Message::Response { id, .. } | Message::ErrorResponse { id, .. }) if id == PING_ID
    )
}

/// What the client's line is, for the bridge's bookkeeping.
fn classify(line: &[u8]) -> Option<Message> {
    std::str::from_utf8(line)
        .ok()
        .and_then(|t| parse_line(t.trim_end()).ok())
}

/// Sends the client's line to the node, or answers it with `mesh.unavailable` when there is no connection.
fn to_node(shared: &Shared, line: &[u8]) {
    let msg = classify(line);
    // Not one valid message: a batch, or a line the node answers with a JSON-RPC error (#981, #984). Blank lines are nothing.
    let other: Option<Line> = match (&msg, line.iter().any(|b| !b.is_ascii_whitespace())) {
        (None, true) => Some(match std::str::from_utf8(line) {
            Ok(text) => read_line(text.trim_end()),
            Err(_) => Line::Refuse(Message::ErrorResponse {
                id: serde_json::Value::Null,
                code: PARSE_ERROR,
                data: None,
            }),
        }),
        _ => None,
    };
    let batch: Option<&Vec<serde_json::Value>> = match &other {
        Some(Line::Batch(items)) => Some(items),
        _ => None,
    };
    match &msg {
        Some(Message::Request { id, method, .. }) if method == "initialize" => {
            let mut hello = lock(&shared.hello);
            hello.initialize = Some(line.to_vec());
            hello.initialize_id = Some(id.to_string());
        }
        Some(Message::Notification { method, .. }) if method == "notifications/initialized" => {
            lock(&shared.hello).initialized = Some(line.to_vec());
        }
        _ => {}
    }
    let batches = lock(&shared.hello).batches;
    let wait_ms = msg
        .as_ref()
        .filter(|_| line.len() <= HELD_LINE_MAX)
        .and_then(repeatable_wait_ms);
    let (writer, generation, tracked, kept) = {
        let mut link = lock(&shared.link);
        let writer = link.stream.as_ref().and_then(|s| s.try_clone().ok());
        let mut tracked = false;
        if let (Some(_), Some(m @ Message::Request { id, .. })) = (&writer, &msg) {
            link.pending.insert(id.to_string(), m.clone());
            tracked = true;
        }
        let mut kept = false;
        // A live connection the bridge cannot write to (no open file left for the copy) asks a kept wait again only when it ends, which
        // may be never: such a wait is answered below like any other call.
        let sendable = writer.is_some() || link.stream.is_none();
        if let (Some(ms), Some(m @ Message::Request { id, .. }), true) = (wait_ms, &msg, sendable) {
            let id = id.to_string();
            if link.waits.len() < MAX_HELD || link.waits.contains_key(&id) {
                let now = Instant::now();
                let wait = Wait {
                    request: m.clone(),
                    ends: now + Duration::from_millis(ms),
                    given_up: writer.is_none().then(|| now + HELD_FOR),
                };
                link.waits.insert(id, wait);
                kept = true;
            }
        }
        // The requests of a batch are in flight too: the node answers each (in an array, or one by one where the conversation
        // has no batches), and the connection's ending answers those it did not. They are not counted in `tracked`, which is only
        // for the single request below. Read in order as the node reads them: where the conversation has batches, a
        // `notifications/cancelled` in the batch drops a request before it, as one on its own line does; where it has none, the
        // node refuses the whole batch and a cancellation in it is inert.
        if let (Some(_), Some(items)) = (&writer, batch) {
            for item in items {
                if let BatchItem::Handle { msg, .. } = batch_item(item) {
                    if let Message::Request { id, .. } = &msg {
                        link.pending.insert(id.to_string(), msg.clone());
                    } else if let Some(id) = cancelled_id(&msg).filter(|_| batches) {
                        link.pending.remove(&id.to_string());
                        link.waits.remove(&id.to_string());
                    }
                }
            }
        }
        // The client gave up on that call: the node sends nothing for it (`docs/specs/mesh-tools.md`), and neither does the
        // connection's ending. Forgotten before the line goes out, so an ending in between cannot answer it.
        if let Some(id) = msg.as_ref().and_then(cancelled_id) {
            link.pending.remove(&id.to_string());
            link.waits.remove(&id.to_string());
        }
        (writer, link.generation, tracked, kept)
    };
    let was_connected = writer.is_some();
    let sent = match writer {
        Some(mut w) => {
            let mut framed = line.to_vec();
            if !framed.ends_with(b"\n") {
                framed.push(b'\n');
            }
            let _one = lock(&shared.writing);
            w.write_all(&framed).and_then(|()| w.flush()).is_ok()
        }
        None => false,
    };
    if sent {
        return;
    }
    // Not delivered. A request is answered here, unless the connection's ending already answered it: that answers every request
    // it still held, and a request this call tracked is one of them while the connection is the same.
    if let Some(m @ Message::Request { id, .. }) = &msg {
        // A kept wait is asked again on the next connection.
        let mine = !kept
            && (!tracked || {
                let mut link = lock(&shared.link);
                link.generation == generation && link.pending.remove(&id.to_string()).is_some()
            });
        if mine {
            shared.refuse(m);
        }
    }
    match &other {
        // A batch's requests the ending of the connection already answered are not answered twice: only those still pending on it
        // (or all, when there was no connection) are.
        Some(Line::Batch(items)) => shared.refuse_batch(items, |id| {
            !was_connected || {
                let mut link = lock(&shared.link);
                link.generation == generation && link.pending.remove(&id.to_string()).is_some()
            }
        }),
        // Not JSON, or not a valid request: the JSON-RPC error the node would have sent.
        Some(Line::Refuse(err)) => shared.to_client(to_line(err).as_bytes()),
        _ => {}
    }
    if was_connected {
        // A failed write means the connection written to is finished: wake its reader so it reconnects. A newer connection is not
        // touched.
        let link = lock(&shared.link);
        if link.generation == generation {
            if let Some(s) = link.stream.as_ref() {
                let _ = s.shutdown();
            }
        }
    }
}

/// Runs the bridge over `input` and `output` against the socket at `path`, whose first connection is `first`.
fn run(
    first: LocalStream,
    path: &Path,
    input: impl Read,
    output: Box<dyn Write + Send>,
) -> ExitCode {
    let Ok(writer) = first.try_clone() else {
        return ExitCode::from(1);
    };
    let shared = Arc::new(Shared {
        link: Mutex::new(Link {
            stream: Some(writer),
            generation: 0,
            pending: BTreeMap::new(),
            waits: BTreeMap::new(),
        }),
        hello: Mutex::new(Hello::default()),
        out: Mutex::new(output),
        closed: AtomicBool::new(false),
        heard: AtomicU64::new(0),
        delivering: AtomicBool::new(false),
        writing: Arc::default(),
    });
    let reader = {
        let (shared, path): (Arc<Shared>, PathBuf) = (Arc::clone(&shared), path.to_path_buf());
        std::thread::spawn(move || read_node(&shared, &path, first, 0, Vec::new()))
    };
    {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || shared.watch(look_every()));
    }
    let mut input = BufReader::new(input);
    let mut line = Vec::new();
    loop {
        line.clear();
        match input.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if shared.closed.load(Ordering::Acquire) {
            break;
        }
        to_node(&shared, &line);
    }
    // The client hung up: stop reconnecting, close the connection so the reader wakes, and end.
    {
        let mut link = lock(&shared.link);
        shared.closed.store(true, Ordering::Release);
        if let Some(s) = link.stream.take() {
            let _ = s.shutdown();
        }
    }
    let _ = reader.join();
    ExitCode::SUCCESS
}

/// Whether a failed try means nothing listens at the path yet: the file is not there, or nobody serves it (a socket left over).
/// On Windows a pipe that is not there is `NotFound` (`local_connect` maps `ERROR_FILE_NOT_FOUND` to it), waited for under the same
/// bound; a busy pipe is not (it waits inside its own try, then fails). Worth waiting for; anything else is not (a server that is not
/// this user's, or whose credentials cannot be read).
fn nothing_listens(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
    )
}

/// The first connection: tried again while nothing listens at `path`, with the doubling wait, for at most `bound`; then the last
/// failure. Nothing is read from the client meanwhile, and every try is the one way the bridge connects ([`connect_to_node`]).
fn first_connection(path: &Path, bound: Duration) -> std::io::Result<LocalStream> {
    first_connection_by(bound, || connect_to_node(path))
}

/// [`first_connection`] over `dial`. The bound is a budget for starting tries, on the monotonic clock: a try starts only before it
/// ends (agent-246's read: never one at or after the cutoff), and each sleep takes only what is left of it. A try itself is not cut
/// short: the ones repeated here are quick (a missing socket or pipe), and a busy Windows pipe, which waits up to its own limit
/// inside a try, fails with another error and ends the bridge at once as before. A path that is not a socket at all reads as
/// "nobody serves it" on Linux (`ECONNREFUSED`): it is waited on within the same bound, and nothing is ever sent to it.
fn first_connection_by<T>(
    bound: Duration,
    mut dial: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    let began = Instant::now();
    let mut backoff = Backoff::new(FIRST_DELAY, MAX_DELAY);
    loop {
        match dial() {
            Err(e) if nothing_listens(&e) => {
                let left = bound.saturating_sub(began.elapsed());
                if left.is_zero() {
                    return Err(e);
                }
                std::thread::sleep(backoff.wait().min(left));
                if began.elapsed() >= bound {
                    return Err(e);
                }
            }
            other => return other,
        }
    }
}

/// [`FIRST_WAIT`], or in a debug build only `AGORA_TEST_BRIDGE_FIRST_WAIT_MS` (milliseconds, at most [`FIRST_WAIT`]), so a test
/// with no node does not wait 20 s (`crates/agora/tests/node_start_step.rs`). A release build has neither the variable's name nor
/// the code that reads it.
#[cfg(debug_assertions)]
fn first_wait() -> Duration {
    std::env::var("AGORA_TEST_BRIDGE_FIRST_WAIT_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(FIRST_WAIT, |ms| Duration::from_millis(ms).min(FIRST_WAIT))
}

/// The bound described above: always [`FIRST_WAIT`] in a release build.
#[cfg(not(debug_assertions))]
fn first_wait() -> Duration {
    FIRST_WAIT
}

/// [`LOOK_EVERY`], or in a debug build only `AGORA_TEST_BRIDGE_LOOK_MS` (milliseconds), so a test does not wait three minutes. A
/// release build has neither the variable's name nor the code that reads it.
#[cfg(debug_assertions)]
fn look_every() -> Duration {
    std::env::var("AGORA_TEST_BRIDGE_LOOK_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(LOOK_EVERY, |ms| Duration::from_millis(ms).min(LOOK_EVERY))
}

/// Always [`LOOK_EVERY`] in a release build.
#[cfg(not(debug_assertions))]
fn look_every() -> Duration {
    LOOK_EVERY
}

/// `agora mesh stdio`: `Err` is the failure of the first connection (after [`first_connection`]'s wait), which the caller reports
/// as for any command.
pub fn mesh_stdio(path: &Path) -> Result<ExitCode, std::io::Error> {
    let first = first_connection(path, first_wait())?;
    Ok(run(
        first,
        path,
        std::io::stdin().lock(),
        Box::new(std::io::stdout()),
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// A silent node is asked once and then left; any word, or nothing owed, starts the count again.
    #[test]
    fn silence_is_counted_only_while_an_answer_is_owed_and_nothing_comes() {
        let mut s = Silence::default();
        for _ in 0..100 {
            assert_eq!(s.look(0, false), Look::Fine);
        }
        let seen = |s: &mut Silence, heard, n: u32| -> Vec<Look> {
            (0..n).map(|_| s.look(heard, true)).collect()
        };
        let all = seen(&mut s, 0, OVER_AT);
        assert_eq!(all.iter().filter(|l| **l == Look::Ask).count(), 1);
        assert_eq!(all[ASK_AT as usize - 1], Look::Ask);
        assert_eq!(all.last(), Some(&Look::Over));
        assert_eq!(all.iter().filter(|l| **l == Look::Over).count(), 1);
        // It answered: a whole count again.
        assert!(!seen(&mut s, 1, OVER_AT).contains(&Look::Over));
        assert_eq!(s.look(1, true), Look::Over);
        assert_eq!(s.look(1, false), Look::Fine);
        assert_eq!(s.look(1, true), Look::Fine);
    }

    /// ADR-0075 decision 6: a socket another user serves is not the node. The refusal is a failed try, never a connection.
    #[test]
    fn a_server_that_is_not_this_user_is_refused_and_this_user_is_taken() {
        let peer = |same_user| Ok(agora_platform::Peer { pid: 1, same_user });
        assert!(trust_server(peer(true)).is_ok());
        let refused = trust_server(peer(false)).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(refused.to_string(), "mesh.socket_not_this_users");
        // Credentials that cannot be read are no proof either.
        let unread = trust_server(Err(std::io::Error::other("no credentials"))).unwrap_err();
        assert_eq!(unread.kind(), std::io::ErrorKind::PermissionDenied);
    }

    /// The real path: a node of this user (a listener in this process) is connected to, through the check the bridge uses.
    #[test]
    fn the_bridge_connects_to_a_socket_this_user_serves() {
        let path = Sock::new(format!("agora-bridge-own-{}.sock", std::process::id()));
        let listener = agora_platform::local_listen(&path).unwrap();
        let client = connect_to_node(&path).unwrap();
        let _node = listener.accept().unwrap();
        drop(client);
    }

    /// t-6584 follow-up: a bridge started while nothing listens at its path (the node restarting) connects once the endpoint is
    /// there, within the bound, instead of ending at once and leaving its client without its mesh server.
    #[test]
    fn the_first_connection_waits_for_an_endpoint_that_comes() {
        let path = Sock::new(format!("agora-bridge-first-{}.sock", std::process::id()));
        let later = {
            let path = path.to_path_buf();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                let listener = agora_platform::local_listen(&path).unwrap();
                let node = listener.accept().unwrap();
                (listener, node)
            })
        };
        let began = Instant::now();
        if let Err(e) = first_connection(&path, Duration::from_secs(10)) {
            panic!("no first connection: {e}");
        }
        assert!(began.elapsed() >= Duration::from_millis(250));
        let _served = later.join().unwrap();
    }

    /// The bound: with nothing ever listening, the first connection's failure comes back after it, not before and not much after.
    #[test]
    fn the_first_connection_gives_up_after_its_bound() {
        let path = Sock::new(format!("agora-bridge-none-{}.sock", std::process::id()));
        let began = Instant::now();
        let Err(e) = first_connection(&path, Duration::from_millis(400)) else {
            panic!("connected with nothing listening");
        };
        assert!(nothing_listens(&e), "{e:?}");
        let took = began.elapsed();
        assert!(took >= Duration::from_millis(400), "{took:?}");
        assert!(took < Duration::from_secs(3), "{took:?}");
    }

    /// agent-246's read: no try starts at or after the cutoff, and the failure comes back at it. What is proved is when tries start,
    /// not how many fit: a slow runner oversleeps (CI's macOS run 50000114328 slept 200 ms for a 50 ms wait and made two tries in 300
    /// ms), so the bound leaves room for a few and only two are asked for. The loop without the check after its last sleep dials at
    /// the cutoff and fails here.
    #[test]
    fn no_try_starts_after_the_bound() {
        let began = Instant::now();
        let mut tries = Vec::new();
        let bound = Duration::from_secs(1);
        let got: std::io::Result<()> = first_connection_by(bound, || {
            tries.push(began.elapsed());
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        });
        assert!(got.is_err());
        assert!(tries.len() >= 2, "{tries:?}");
        assert!(tries.iter().all(|t| *t < bound), "{tries:?}");
        assert!(began.elapsed() >= bound);
        assert!(began.elapsed() < bound + Duration::from_secs(2));
    }

    /// agent-246's read: a path that is not a socket at all. Whether the first try says "nobody serves it" (Linux) or something
    /// else, the bridge ends within the bound and never writes to it.
    #[test]
    fn a_path_that_is_not_a_socket_is_never_written_and_ends_within_the_bound() {
        let path = Sock::new(format!("agora-bridge-file-{}.sock", std::process::id()));
        std::fs::write(&*path, b"keep").unwrap();
        let began = Instant::now();
        assert!(first_connection(&path, Duration::from_millis(300)).is_err());
        assert!(began.elapsed() < Duration::from_secs(3));
        assert_eq!(std::fs::read(&*path).unwrap(), b"keep");
    }

    /// Only "nothing listens" is waited for: a server that is not this user's, or one whose credentials cannot be read, ends the
    /// bridge at once as before.
    #[test]
    fn only_a_missing_listener_is_waited_for() {
        use std::io::{Error, ErrorKind};
        assert!(nothing_listens(&Error::from(ErrorKind::NotFound)));
        assert!(nothing_listens(&Error::from(ErrorKind::ConnectionRefused)));
        let refused = trust_server(Ok(agora_platform::Peer {
            pid: 1,
            same_user: false,
        }))
        .unwrap_err();
        assert!(!nothing_listens(&refused));
        assert!(!nothing_listens(&Error::from(ErrorKind::InvalidInput)));
    }

    /// The real bound is 20 s, and it is what the bridge uses unless a debug build's test asks for less (the variable is not set
    /// in this test's environment).
    #[test]
    fn the_first_wait_is_twenty_seconds() {
        assert_eq!(FIRST_WAIT, Duration::from_secs(20));
        if std::env::var_os("AGORA_TEST_BRIDGE_FIRST_WAIT_MS").is_none() {
            assert_eq!(first_wait(), FIRST_WAIT);
        }
    }

    #[test]
    fn the_waits_double_and_stop_at_the_cap() {
        let mut b = Backoff::new(Duration::from_millis(50), Duration::from_secs(2));
        let waits: Vec<u128> = (0..10).map(|_| b.wait().as_millis()).collect();
        assert_eq!(
            waits,
            [50, 100, 200, 400, 800, 1600, 2000, 2000, 2000, 2000]
        );
    }

    #[test]
    fn an_outage_ends_at_its_bound_and_not_before() {
        assert!(!outage_over(
            MAX_OUTAGE - Duration::from_millis(1),
            MAX_OUTAGE
        ));
        assert!(outage_over(MAX_OUTAGE, MAX_OUTAGE));
    }

    /// A bridge with no connection to the node, and what it wrote to the client.
    fn disconnected() -> (Shared, Arc<Mutex<Vec<u8>>>) {
        struct Capture(Arc<Mutex<Vec<u8>>>);
        impl Write for Capture {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                lock(&self.0).extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let shared = Shared {
            link: Mutex::new(Link {
                stream: None,
                generation: 0,
                pending: BTreeMap::new(),
                waits: BTreeMap::new(),
            }),
            hello: Mutex::new(Hello::default()),
            out: Mutex::new(Box::new(Capture(Arc::clone(&seen)))),
            closed: AtomicBool::new(false),
            heard: AtomicU64::new(0),
            delivering: AtomicBool::new(false),
            writing: Arc::default(),
        };
        (shared, seen)
    }

    fn written(seen: &Arc<Mutex<Vec<u8>>>) -> String {
        String::from_utf8(lock(seen).clone()).unwrap()
    }

    /// JSON-RPC 2.0: a notification never gets a reply, not even an error, so while the node is away only a request is answered
    /// (`mesh.unavailable`).
    #[test]
    fn while_disconnected_a_request_is_answered_and_a_notification_is_not() {
        let (shared, seen) = disconnected();
        to_node(
            &shared,
            br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#,
        );
        to_node(
            &shared,
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        );
        assert_eq!(written(&seen), "", "a notification got a reply");
        to_node(
            &shared,
            br#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{}}"#,
        );
        let out = written(&seen);
        assert_eq!(out.lines().count(), 1, "{out}");
        let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        assert_eq!(reply["id"], 7);
        assert!(reply.get("error").is_some(), "{out}");
        assert!(out.contains("mesh.unavailable"), "{out}");
    }

    /// A cancelled call is the client's to forget (MCP): the node sends nothing for it, and when the connection ends the bridge
    /// must not answer it either. Only the calls still waiting get `mesh.unavailable`.
    #[test]
    fn a_cancelled_call_gets_no_answer_when_the_connection_ends() {
        let path = Sock::new(format!("agora-bridge-cancel-{}.sock", std::process::id()));
        let listener = agora_platform::local_listen(&path).unwrap();
        let client = agora_platform::local_connect(&path).unwrap();
        let node = listener.accept().unwrap();
        let (shared, seen) = disconnected();
        lock(&shared.link).stream = Some(client.try_clone().unwrap());
        for line in [
            &br#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"ask"}}"#[..],
            br#"{"jsonrpc":"2.0","id":"s","method":"tools/call","params":{"name":"agent_wait"}}"#,
            br#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"ask"}}"#,
            br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":5}}"#,
            br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"s"}}"#,
            // Not a call it sent with this id (a number, not the string "6"): nothing is forgotten.
            br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"6"}}"#,
        ] {
            to_node(&shared, line);
        }
        // The node got all six lines, the cancellations included.
        let mut got = BufReader::new(node);
        for _ in 0..6 {
            let mut l = String::new();
            got.read_line(&mut l).unwrap();
            assert!(l.ends_with('\n'), "{l:?}");
        }
        assert_eq!(lock(&shared.link).pending.len(), 1);
        shared.lost(0);
        let out = written(&seen);
        assert_eq!(out.lines().count(), 1, "{out}");
        let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        assert_eq!(reply["id"], 6, "{out}");
        assert!(out.contains("mesh.unavailable"), "{out}");
        drop(listener);
        let _ = std::fs::remove_file(&path);
    }

    fn wait_call(id: u64, args: &str) -> Vec<u8> {
        format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"inbox_wait","arguments":{args}}}}}"#)
            .into_bytes()
    }

    /// A wait that names the message it waits after is kept while there is no node: its own time gives an empty list, a longer outage
    /// `mesh.unavailable`, a cancellation nothing. What cannot be asked again is answered at once.
    #[test]
    fn a_wait_kept_while_disconnected_ends_once() {
        let (shared, seen) = disconnected();
        let began = Instant::now();
        to_node(&shared, &wait_call(1, r#"{"since":"m-7","timeout_s":30}"#));
        to_node(&shared, &wait_call(2, r#"{"since":"m-7"}"#));
        to_node(&shared, &wait_call(3, r#"{"since":"m-7"}"#));
        to_node(
            &shared,
            br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3}}"#,
        );
        shared.end_waits(began + Duration::from_secs(29));
        assert_eq!(written(&seen), "", "still waiting");
        shared.end_waits(Instant::now() + Duration::from_secs(31));
        let out = written(&seen);
        let empty: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        assert_eq!(empty["id"], 1, "{out}");
        assert_eq!(empty["result"]["content"][0]["text"], "[]", "{out}");
        assert_eq!(empty["result"]["isError"], false, "{out}");
        shared.end_waits(Instant::now() + HELD_FOR);
        shared.end_waits(Instant::now() + HELD_FOR * 100);
        let out = written(&seen);
        let lines: Vec<serde_json::Value> = out
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "{out}");
        assert_eq!(lines[1]["id"], 2, "{out}");
        assert!(unavailable_reply(&lines[1]), "{out}");

        for args in [
            "{}",
            r#"{"since":null}"#,
            r#"{"since":"nope"}"#,
            r#"{"since":"m-7","timeout_s":"x"}"#,
            &format!(
                r#"{{"since":"m-7","note":"{}"}}"#,
                "x".repeat(HELD_LINE_MAX)
            ),
        ] {
            let before = written(&seen).lines().count();
            to_node(&shared, &wait_call(9, args));
            let out = written(&seen);
            assert_eq!(out.lines().count(), before + 1, "{args}: {out}");
        }
        // The ninth is not kept.
        for id in 20..=28 {
            to_node(&shared, &wait_call(id, r#"{"since":"m-7"}"#));
        }
        let out = written(&seen);
        let last: serde_json::Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
        assert_eq!(last["id"], 28, "{out}");
        assert_eq!(lock(&shared.link).waits.len(), MAX_HELD);
    }

    /// A batch: nothing for one made only of notifications, and one error per request (none for its notifications) otherwise.
    #[test]
    fn while_disconnected_a_batch_of_notifications_gets_no_reply() {
        let (shared, seen) = disconnected();
        lock(&shared.hello).batches = true;
        to_node(
            &shared,
            br#"[{"jsonrpc":"2.0","method":"notifications/cancelled"},{"jsonrpc":"2.0","method":"notifications/cancelled"}]"#,
        );
        assert_eq!(written(&seen), "");
        to_node(
            &shared,
            br#"[{"jsonrpc":"2.0","method":"notifications/cancelled"},{"jsonrpc":"2.0","id":3,"method":"tools/list"}]"#,
        );
        let out = written(&seen);
        let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        let items = reply.as_array().unwrap();
        assert_eq!(items.len(), 1, "{out}");
        assert_eq!(items[0]["id"], 3);
    }

    /// #984: while the node is away the bridge answers what the node would: a line that is not JSON is -32700 with id null, and
    /// one that is not a valid request is -32600 (with its id when one can be read); an empty batch is -32600; a blank line and
    /// a response from the client get nothing.
    #[test]
    fn while_disconnected_a_line_that_is_not_a_request_gets_the_json_rpc_error() {
        let (shared, seen) = disconnected();
        for (line, id, code) in [
            (
                &b"{\"jsonrpc\":\"2.0\",\"id\":4,\"method\""[..],
                serde_json::Value::Null,
                -32700,
            ),
            (b"\xff\xfe\n", serde_json::Value::Null, -32700),
            (
                br#"{"jsonrpc":"1.0","id":5,"method":"ping"}"#,
                serde_json::json!(5),
                -32600,
            ),
            (b"[]", serde_json::Value::Null, -32600),
        ] {
            lock(&seen).clear();
            to_node(&shared, line);
            let out = written(&seen);
            assert_eq!(out.lines().count(), 1, "{out}");
            let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
            assert_eq!(reply["id"], id, "{out}");
            assert_eq!(reply["error"]["code"], code, "{out}");
        }
        lock(&seen).clear();
        to_node(&shared, b"   \n");
        to_node(&shared, br#"{"jsonrpc":"2.0","id":9,"result":{}}"#);
        assert_eq!(written(&seen), "");
    }

    /// #981: a client whose conversation has no batches (2025-06-18) does not read one, so while the node is away the requests of a
    /// batch it sent are each answered on their own line.
    #[test]
    fn while_disconnected_a_batch_without_batching_gets_one_line_per_request() {
        let (shared, seen) = disconnected();
        to_node(
            &shared,
            br#"[{"jsonrpc":"2.0","id":3,"method":"ping"},{"jsonrpc":"2.0","method":"notifications/progress"},{"jsonrpc":"2.0","id":4,"method":"tools/list"}]"#,
        );
        let out = written(&seen);
        let replies: Vec<serde_json::Value> = out
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(replies.len(), 2, "{out}");
        for (reply, id) in replies.iter().zip([3, 4]) {
            assert_eq!(reply["id"], id, "{out}");
            assert_eq!(reply["error"]["code"], -32000, "{out}");
            assert_eq!(reply["error"]["data"]["code"], "mesh.unavailable", "{out}");
            assert_eq!(reply["error"]["message"], "mesh.unavailable", "{out}");
        }
        // Only notifications: one -32600 with id null, as the node answers such a batch, so the line is not met with silence.
        lock(&seen).clear();
        to_node(
            &shared,
            br#"[{"jsonrpc":"2.0","method":"notifications/progress"}]"#,
        );
        let out = written(&seen);
        let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        assert!(
            reply["id"].is_null() && reply["error"]["code"] == -32600,
            "{out}"
        );
    }

    /// G021: without batches a value of the batch that is not a valid request gets nothing of its own, even when its id can be read,
    /// as from the node (`agora_mesh::mcp::refuse_batch`): such a batch with no request is one -32600 with id null. `initialize` in
    /// a batch is a request and keeps its -32600 with its id.
    #[test]
    fn while_disconnected_a_batch_without_batching_answers_invalid_values_as_the_node() {
        let node = |line: &[u8]| -> Vec<serde_json::Value> {
            let items: Vec<serde_json::Value> = serde_json::from_slice(line).unwrap();
            agora_mesh::mcp::refuse_batch(&items)
                .iter()
                .map(|m| serde_json::from_str(to_line(m).trim_end()).unwrap())
                .collect()
        };
        for line in [
            &br#"[{"jsonrpc":"1.0","id":5,"method":"ping"}]"#[..],
            br#"[{"jsonrpc":"2.0","id":[1],"method":"ping"},{"jsonrpc":"2.0","method":"notifications/progress"}]"#,
            br#"[{"jsonrpc":"2.0","id":6,"method":"initialize","params":{}}]"#,
        ] {
            let (shared, seen) = disconnected();
            to_node(&shared, line);
            let bridge: Vec<serde_json::Value> = written(&seen)
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect();
            assert_eq!(bridge, node(line), "{}", String::from_utf8_lossy(line));
        }
        // With a request in it, the request alone is answered (mesh.unavailable while the node is away).
        let (shared, seen) = disconnected();
        to_node(
            &shared,
            br#"[{"jsonrpc":"1.0","id":5,"method":"ping"},{"jsonrpc":"2.0","id":7,"method":"ping"}]"#,
        );
        let out = written(&seen);
        assert_eq!(out.lines().count(), 1, "{out}");
        let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        assert_eq!(reply["id"], 7, "{out}");
        assert!(out.contains("mesh.unavailable"), "{out}");
    }

    /// #981: the requests of a batch sent to the node are in flight like single ones: the node's array answers them, and when the
    /// connection ends only the one still unanswered gets `mesh.unavailable`. The answer to `initialize` says whether the
    /// conversation has batches.
    #[test]
    fn a_batch_in_flight_is_answered_when_the_connection_ends() {
        let path = Sock::new(format!("agora-bridge-batch-{}.sock", std::process::id()));
        let listener = agora_platform::local_listen(&path).unwrap();
        let client = agora_platform::local_connect(&path).unwrap();
        let node = listener.accept().unwrap();
        let (shared, seen) = disconnected();
        lock(&shared.link).stream = Some(client.try_clone().unwrap());
        to_node(
            &shared,
            br#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        );
        shared.answered(
            0,
            br#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":"2025-03-26"}}"#,
        );
        assert!(lock(&shared.hello).batches);
        to_node(
            &shared,
            br#"[{"jsonrpc":"2.0","id":1,"method":"ping"},{"jsonrpc":"2.0","method":"notifications/progress"},{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"ask"}}]"#,
        );
        let mut got = BufReader::new(node.try_clone().unwrap());
        let mut l = String::new();
        for _ in 0..2 {
            l.clear();
            got.read_line(&mut l).unwrap();
        }
        assert!(l.starts_with('['), "{l:?}");
        assert_eq!(lock(&shared.link).pending.len(), 2);
        shared.answered(0, br#"[{"jsonrpc":"2.0","id":1,"result":{}}]"#);
        assert_eq!(lock(&shared.link).pending.len(), 1);
        shared.lost(0);
        let out = written(&seen);
        assert_eq!(out.lines().count(), 1, "{out}");
        let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        assert_eq!(reply["id"], 2, "{out}");
        assert!(out.contains("mesh.unavailable"), "{out}");
        drop(listener);
        let _ = std::fs::remove_file(&path);
    }

    /// A test socket's path. The socket and the `.lock` beside it (which a listener leaves on purpose) go when it drops; before,
    /// every run left `agora-bridge-*.sock.lock` files in the temp folder.
    struct Sock(PathBuf);

    impl Sock {
        fn new(name: String) -> Self {
            let s = Self(std::env::temp_dir().join(name));
            s.remove();
            s
        }

        fn remove(&self) {
            let mut lock = self.0.as_os_str().to_owned();
            lock.push(".lock");
            let _ = std::fs::remove_file(&self.0);
            let _ = std::fs::remove_file(lock);
        }
    }

    impl std::ops::Deref for Sock {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl AsRef<std::path::Path> for Sock {
        fn as_ref(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for Sock {
        fn drop(&mut self) {
            self.remove();
        }
    }

    /// A bridge connected to a test node socket at `path`; the node's end is returned so it stays open.
    fn connected(name: &str) -> (Shared, Arc<Mutex<Vec<u8>>>, LocalStream, Sock) {
        let path = Sock::new(format!("agora-bridge-{name}-{}.sock", std::process::id()));
        let listener = agora_platform::local_listen(&path).unwrap();
        let client = agora_platform::local_connect(&path).unwrap();
        let node = listener.accept().unwrap();
        let (shared, seen) = disconnected();
        lock(&shared.link).stream = Some(client);
        drop(listener);
        (shared, seen, node, path)
    }

    /// Codex review of #992: in a 2025-03-26 conversation the node handles a batch's values in order, so a request cancelled by a
    /// `notifications/cancelled` later in the same batch gets nothing from the node, and must get nothing from the bridge when the
    /// connection ends. Where the conversation has no batches the node refuses the whole batch, so a cancellation in it is inert.
    #[test]
    fn a_request_cancelled_inside_its_batch_gets_no_answer_when_the_connection_ends() {
        let (shared, seen, node, path) = connected("cancel-batch");
        lock(&shared.hello).batches = true;
        to_node(
            &shared,
            br#"[{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"ask"}},{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}},{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"ask"}}]"#,
        );
        shared.lost(0);
        let out = written(&seen);
        assert_eq!(out.lines().count(), 1, "{out}");
        let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        assert_eq!(reply["id"], 8, "{out}");
        drop(node);

        let (shared, seen, node, _) = connected("cancel-refused");
        to_node(
            &shared,
            br#"[{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"ask"}},{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}]"#,
        );
        shared.lost(0);
        let out = written(&seen);
        let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        assert_eq!(reply["id"], 7, "{out}");
        drop(node);
        let _ = std::fs::remove_file(&path);
    }

    /// Codex review of #992: while disconnected in a 2025-03-26 conversation, a batch is answered as the node answers one: each
    /// value that is not a valid request gets -32600 in the array, each request `mesh.unavailable`, notifications nothing, and a
    /// request the batch itself cancels nothing.
    #[test]
    fn while_disconnected_invalid_values_of_a_batch_get_errors_in_the_array() {
        let (shared, seen) = disconnected();
        lock(&shared.hello).batches = true;
        to_node(&shared, br#"[1,{"foo":1}]"#);
        let out = written(&seen);
        let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        let items = reply
            .as_array()
            .unwrap_or_else(|| panic!("not an array: {out}"));
        assert_eq!(items.len(), 2, "{out}");
        assert!(
            items
                .iter()
                .all(|i| i["id"].is_null() && i["error"]["code"] == -32600),
            "{out}"
        );
        lock(&seen).clear();
        to_node(
            &shared,
            br#"[{"jsonrpc":"2.0","id":3,"method":"ping"},"x",{"jsonrpc":"2.0","method":"notifications/progress"},{"jsonrpc":"2.0","id":5,"method":"ping"},{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":5}}]"#,
        );
        let out = written(&seen);
        let reply: serde_json::Value = serde_json::from_str(out.trim_end()).unwrap();
        let items = reply
            .as_array()
            .unwrap_or_else(|| panic!("not an array: {out}"));
        assert_eq!(items.len(), 2, "{out}");
        assert_eq!(items[0]["id"], 3, "{out}");
        assert!(unavailable_reply(&items[0]), "{out}");
        assert_eq!(
            (items[1]["id"].clone(), items[1]["error"]["code"].clone()),
            (serde_json::Value::Null, serde_json::json!(-32600)),
            "{out}"
        );
    }

    fn unavailable_reply(v: &serde_json::Value) -> bool {
        v["error"]["data"]["code"] == "mesh.unavailable"
    }
}
