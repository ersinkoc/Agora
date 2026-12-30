//! Routing of commands from clients to the node that owns the target (ADR-0029).
//!
//! A node's connection registers here for as long as it lives. A client's command is forwarded unchanged except for
//! its request id (the hub picks a fresh one so two clients cannot collide) and the answer is mapped back. The hub
//! never edits what a command says; the node runs it through the same handler as a local command, with the same policy.
//! The one exception is a terminal's size: several windows may watch one terminal, and the hub sends the node the smallest
//! size any of them asked for, so no window is clipped (ADR-0072, which amends ADR-0029 here; see [`Router::resize`] and
//! docs/specs/protocol.md, "Shared terminal size").

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use agora_protocol::v1::{self, command_request};
use agora_protocol::{Error, ErrorCode};
use tokio::sync::{mpsc, oneshot};

/// What the hub asks a node connection to do.
pub enum ToNode {
    /// A command with where its answer goes. `stream` is 1 (commands) or, for a terminal subscription, the dynamic
    /// stream the node must write that terminal's frames on.
    Command {
        /// Already carries the hub-chosen request id.
        request: Box<v1::CommandRequest>,
        reply: oneshot::Sender<v1::CommandResponse>,
        stream: u32,
    },
    /// End a relayed stream.
    Close { stream: u32 },
    /// ADR-0100 Amendment A: the window watching on `stream` asked for a fresh screen (frame kind 5, an empty `TerminalRepaint`).
    /// `queued` is the relay's own flag: set while this waits on the link, cleared once it is written, so a window that sends many
    /// queues one.
    Repaint {
        stream: u32,
        queued: Arc<AtomicBool>,
    },
}

/// A frame of a hub-originated preview connection on its way to the node (ADR-0088 Amendment A): written on the node's link only
/// while no command waits (input outranks output, ADR-0022), from a queue of [`PREVIEW_QUEUE`] frames per link.
pub struct PreviewOut {
    pub stream: u32,
    pub kind: u8,
    pub payload: Vec<u8>,
}

/// Preview frames one node link holds before a sender waits: at most a credit window (16 × 16 KiB) plus its credit and end frames.
pub const PREVIEW_QUEUE: usize = 32;

/// How long the hub waits for a node to answer a `PreviewConnect`.
const PREVIEW_CONNECT_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// A terminal frame on its way from a node to the client that subscribed.
pub struct RelayFrame {
    pub stream: u32,
    pub kind: u8,
    pub payload: Vec<u8>,
}

/// Frames a client may have queued, over all its relays, before the relay furthest behind is closed (it resubscribes and gets a
/// fresh snapshot).
const RELAY_QUEUE: usize = 512;

/// A window's terminal and chat frames on their way to it: a queue per client stream, drained one frame from each in turn, so a
/// frame of a quiet terminal (a key's echo) never waits behind the backlog of the terminals flooding beside it (ADR-0022, "input
/// beats output"; `docs/design/performance.md`, "Many panes in a real browser"). Holds at most [`RELAY_QUEUE`] frames over all the
/// streams; when full, the stream with the most waiting is the one let go ([`Router::relay_frame`]).
pub struct ClientQueue {
    fair: Mutex<Fair>,
    ready: tokio::sync::Notify,
}

#[derive(Default)]
struct Fair {
    /// Client streams with frames waiting, in the order they are served; each with its frames and whether it is a terminal's.
    streams: std::collections::VecDeque<(u32, bool, std::collections::VecDeque<RelayFrame>)>,
    total: usize,
}

impl ClientQueue {
    fn new() -> Self {
        ClientQueue {
            fair: Mutex::new(Fair::default()),
            ready: tokio::sync::Notify::new(),
        }
    }

    fn fair(&self) -> std::sync::MutexGuard<'_, Fair> {
        self.fair.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Queues `frame`; `Err` with it when [`RELAY_QUEUE`] frames already wait.
    fn push(&self, frame: RelayFrame, terminal: bool) -> Result<(), RelayFrame> {
        let mut q = self.fair();
        if q.total >= RELAY_QUEUE {
            return Err(frame);
        }
        q.total += 1;
        match q.streams.iter_mut().find(|(s, _, _)| *s == frame.stream) {
            Some((_, _, frames)) => frames.push_back(frame),
            None => {
                let stream = frame.stream;
                q.streams
                    .push_back((stream, terminal, std::collections::VecDeque::from([frame])));
            }
        }
        drop(q);
        self.ready.notify_one();
        Ok(())
    }

    /// The client stream with the most frames waiting (the one furthest behind) among those `live` says still have a relay. Frames
    /// of a relay that already ended (a terminal's last output and its exit) are never dropped: the window still needs them. (A
    /// window that subscribes again on the same client stream while those still wait joins their queue; that stream then counts as
    /// live, and letting it go drops the old exit too, which is harmless: the window gets a fresh snapshot.)
    fn longest(&self, live: impl Fn(u32) -> bool) -> Option<u32> {
        let q = self.fair();
        q.streams
            .iter()
            .filter(|(s, _, _)| live(*s))
            .max_by_key(|(_, _, frames)| frames.len())
            .map(|(s, _, _)| *s)
    }

    /// Drops what waits for `stream` (its relay was let go: the client gets a fresh snapshot instead); the terminal bytes dropped.
    fn purge(&self, stream: u32) -> u64 {
        let mut q = self.fair();
        let Some(i) = q.streams.iter().position(|(s, _, _)| *s == stream) else {
            return 0;
        };
        let (_, terminal, frames) = q.streams.remove(i).unwrap_or_default();
        q.total -= frames.len();
        if terminal {
            frames.iter().map(|f| f.payload.len() as u64).sum()
        } else {
            0
        }
    }

    /// The next frame, taking one from each waiting stream in turn.
    pub fn try_recv(&self) -> Option<RelayFrame> {
        let mut q = self.fair();
        let (stream, terminal, mut frames) = q.streams.pop_front()?;
        let frame = frames.pop_front();
        if !frames.is_empty() {
            q.streams.push_back((stream, terminal, frames));
        }
        if frame.is_some() {
            q.total -= 1;
        }
        frame
    }

    /// Waits for the next frame ([`Self::try_recv`]). Always `Some`: the option is for `select!`.
    pub async fn recv(&self) -> Option<RelayFrame> {
        loop {
            let ready = self.ready.notified();
            if let Some(f) = self.try_recv() {
                return Some(f);
            }
            ready.await;
        }
    }
}

/// Where a relay's frames go: a window's fair queue, or a preview link's own channel.
enum Sink {
    Window(Arc<ClientQueue>),
    Preview(mpsc::Sender<RelayFrame>),
}

/// The most commands queued for one node connection and not yet written to it (architecture review R5). The connection's loop
/// writes them as they come, so the queue only grows while a write to the node waits (it gives up after 25 s); this bounds what
/// every client together can pile up behind such a node. A command refused for it was never sent: retrying it is safe.
pub const NODE_QUEUE_MAX: usize = 1024;

struct Link {
    owner: Arc<()>,
    capabilities: Vec<String>,
    tx: mpsc::UnboundedSender<ToNode>,
    load: Arc<LinkLoad>,
    /// Preview frames for this link, and their receiver until the link's loop takes it ([`Registration::preview_queue`]).
    preview_tx: mpsc::Sender<PreviewOut>,
    preview_rx: Option<mpsc::Receiver<PreviewOut>>,
}

/// How much one node connection has to do (`GET /api/metrics`, architecture review R8). Kept with the connection, so a connection
/// that ended or was replaced stops counting at once, whatever it still held.
#[derive(Debug, Default)]
pub struct LinkLoad {
    /// Commands queued for the node and not yet written to it. A node that does not read its connection grows it, up to
    /// `NODE_QUEUE_MAX`: the next command is refused (`node.resource_limit`) before it is queued.
    pub queued: AtomicUsize,
    /// Commands written to the node and not answered yet.
    pub unanswered: AtomicUsize,
}

struct Relay {
    client: ClientId,
    client_stream: u32,
    /// The terminal this relay shows; `None` for a chat.
    terminal: Option<String>,
    /// ADR-0100 Amendment A: a repaint the window asked for waits on the node's link ([`ToNode::Repaint`]).
    repaint_queued: Arc<AtomicBool>,
    to_client: Sink,
    closed: Arc<Mutex<Vec<u32>>>,
}

#[derive(Clone)]
struct ClientId(Arc<()>);

impl PartialEq for ClientId {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ClientId {}

impl Hash for ClientId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.0), state);
    }
}

/// A terminal size: `(cols, rows)`.
pub type Size = (u16, u16);

/// The largest terminal the node accepts (`agora-node` control, `TerminalResize`); a bigger window asks for this.
pub const MAX_COLS: u16 = 1000;
pub const MAX_ROWS: u16 = 1000;

/// What the hub does with a client's `TerminalResize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resize {
    /// Forward it with this size (the smallest of the windows watching the terminal).
    Forward(Size),
    /// The terminal already has the size the windows watching it need: answered by the hub, nothing is sent.
    Unchanged,
    /// Nobody watches the terminal through the hub: forwarded as it is, as before shared sizes.
    PassThrough,
}

/// The sizes windows asked for one terminal, and the size the hub last knew it to have.
#[derive(Default)]
struct Shared {
    /// Client connection → the size it last asked for. Counts only while that client has a relay for the terminal.
    asked: HashMap<ClientId, Size>,
    /// The size the hub last sent the node or saw in the terminal's own resize frame; `None` when unknown.
    applied: Option<Size>,
}

/// The smallest size over the clients in `viewers` that asked for one: the minimum of the columns and, separately, of the rows.
fn smallest(asked: &HashMap<ClientId, Size>, viewers: &HashSet<ClientId>) -> Option<Size> {
    asked
        .iter()
        .filter(|(c, _)| viewers.contains(c))
        .map(|(_, s)| *s)
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))
}

pub struct Router {
    nodes: Mutex<HashMap<String, Link>>,
    /// `(node, stream on the node's connection)` → the client stream it feeds. Locked before `sizes` when both are held.
    relays: Mutex<HashMap<(String, u32), Relay>>,
    /// `(node, terminal id)` → the sizes the windows watching it asked for.
    sizes: Mutex<HashMap<(String, String), Shared>>,
    next: AtomicU64,
    request_epoch: Mutex<u64>,
    next_stream: AtomicU32,
    /// Terminal relays ended because the window's queue was full or gone (`GET /api/metrics`). Chat relays are not counted.
    relays_dropped: AtomicU64,
    /// Bytes of terminal frames passed on to windows (`GET /api/metrics`; a rate of it is the terminals' bytes per second). Chat
    /// frames are not counted.
    terminal_bytes: AtomicU64,
}

impl Default for Router {
    fn default() -> Self {
        Self {
            nodes: Mutex::default(),
            relays: Mutex::default(),
            sizes: Mutex::default(),
            next: AtomicU64::new(0),
            request_epoch: Mutex::new(0),
            next_stream: AtomicU32::new(agora_protocol::frame::FIRST_DYNAMIC_STREAM),
            relays_dropped: AtomicU64::new(0),
            terminal_bytes: AtomicU64::new(0),
        }
    }
}

/// One client connection's end of the relays: terminal frames arrive on `frames`, and `closed` lists client streams the
/// hub ended (the node left, the client was too slow, the terminal exited). Dropping it ends all its relays.
pub struct ClientRelays {
    router: Arc<Router>,
    id: ClientId,
    queue: Arc<ClientQueue>,
    closed: Arc<Mutex<Vec<u32>>>,
}

impl ClientRelays {
    /// Client streams the hub has ended since the last call. What still waits for them in the window's queue is dropped first, so
    /// no frame of an ended relay follows its close (a paced window may not have taken it yet, ADR-0139), and a frame of the old relay
    /// never reaches the new subscription the window makes on the same stream.
    pub fn take_closed(&self) -> Vec<u32> {
        let closed = std::mem::take(&mut *self.closed.lock().unwrap_or_else(|e| e.into_inner()));
        for s in &closed {
            self.router.purged(self.queue.purge(*s));
        }
        closed
    }

    /// The client ended one of its streams.
    pub fn close(&self, client_stream: u32) {
        self.router
            .close_client_stream(&self.id, Some(client_stream));
    }

    /// ADR-0100 Amendment A: the client asked for a fresh screen on the terminal it watches on `client_stream`. Passed on only to a
    /// node whose link agreed `terminal.repaint.v1`, and at most one at a time per relay; a chat's stream, a stream that watches
    /// nothing, or an older node: nothing happens.
    pub fn repaint(&self, client_stream: u32) {
        self.router.repaint_client_stream(&self.id, client_stream);
    }
}

impl Drop for ClientRelays {
    fn drop(&mut self) {
        self.router.close_client_stream(&self.id, None);
    }
}

/// Keeps a node registered; dropping it (the connection ended) unregisters it, unless a newer connection of the same
/// node has replaced it in the meantime.
pub struct Registration {
    router: Arc<Router>,
    node: String,
    owner: Arc<()>,
    load: Arc<LinkLoad>,
}

impl Registration {
    /// This connection's load, for the connection's own loop to keep up to date.
    pub fn load(&self) -> Arc<LinkLoad> {
        Arc::clone(&self.load)
    }

    /// Ends the registration now. Returns whether this was still the node's current connection: `false` when a newer
    /// connection of the same node replaced it, which then stays registered.
    pub fn end(self) -> bool {
        self.release()
    }

    /// The preview frames to write on this connection (taken once by the connection's loop; `None` after that, or when a newer
    /// connection of the node replaced this one).
    pub fn preview_queue(&self) -> Option<mpsc::Receiver<PreviewOut>> {
        let mut g = self.router.nodes.lock().unwrap_or_else(|e| e.into_inner());
        g.get_mut(&self.node)
            .filter(|l| Arc::ptr_eq(&l.owner, &self.owner))
            .and_then(|l| l.preview_rx.take())
    }

    /// The node this registration is for.
    pub fn node(&self) -> &str {
        &self.node
    }

    fn release(&self) -> bool {
        let ours = {
            let mut g = self.router.nodes.lock().unwrap_or_else(|e| e.into_inner());
            let ours = g
                .get(&self.node)
                .is_some_and(|l| Arc::ptr_eq(&l.owner, &self.owner));
            if ours {
                g.remove(&self.node);
            }
            ours
        };
        // The terminals this node was relaying end with it.
        if ours {
            self.router.end_node_relays(&self.node);
        }
        ours
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        // After `end` this finds nothing of its own left and does nothing.
        self.release();
    }
}

impl Router {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Registers a connected node. The receiver yields the commands to forward to it.
    pub fn register(
        self: &Arc<Self>,
        node: &str,
    ) -> (Registration, mpsc::UnboundedReceiver<ToNode>) {
        self.register_with_capabilities(node, vec![])
    }

    /// Registers the capabilities negotiated on this particular node connection.
    pub fn register_with_capabilities(
        self: &Arc<Self>,
        node: &str,
        capabilities: Vec<String>,
    ) -> (Registration, mpsc::UnboundedReceiver<ToNode>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let (preview_tx, preview_rx) = mpsc::channel(PREVIEW_QUEUE);
        let owner = Arc::new(());
        let load = Arc::new(LinkLoad::default());
        let replaced = self
            .nodes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                node.to_string(),
                Link {
                    owner: Arc::clone(&owner),
                    tx,
                    capabilities,
                    load: Arc::clone(&load),
                    preview_tx,
                    preview_rx: Some(preview_rx),
                },
            )
            .is_some();
        // The terminals the replaced connection was relaying end now: the new connection never writes on their streams,
        // and the clients resubscribe through it.
        if replaced {
            self.end_node_relays(node);
        }
        (
            Registration {
                router: Arc::clone(self),
                node: node.to_string(),
                owner,
                load,
            },
            rx,
        )
    }

    /// A client connection's relay endpoint, and the queue its terminal frames arrive on.
    pub fn client(self: &Arc<Self>) -> (ClientRelays, Arc<ClientQueue>) {
        let queue = Arc::new(ClientQueue::new());
        (
            ClientRelays {
                router: Arc::clone(self),
                id: ClientId(Arc::new(())),
                queue: Arc::clone(&queue),
                closed: Arc::default(),
            },
            queue,
        )
    }

    /// Reserves the stream a node will write a client's terminal (or, with `terminal` `None`, chat) on. Frames the node writes
    /// on it are queued for the client under `client_stream`. A window that comes back to a terminal counts for its size again.
    pub fn open_relay(
        &self,
        node: &str,
        client: &ClientRelays,
        client_stream: u32,
        terminal: Option<&str>,
    ) -> u32 {
        let mut relays = self.relays.lock().unwrap_or_else(|e| e.into_inner());
        let first = agora_protocol::frame::FIRST_DYNAMIC_STREAM;
        let mut stream = self.next_stream.load(Ordering::Relaxed).max(first);
        while relays.keys().any(|(n, s)| n == node && *s == stream) {
            stream = if stream == u32::MAX {
                first
            } else {
                stream + 1
            };
        }
        self.next_stream.store(
            if stream == u32::MAX {
                first
            } else {
                stream + 1
            },
            Ordering::Relaxed,
        );
        relays.insert(
            (node.to_string(), stream),
            Relay {
                client: client.id.clone(),
                client_stream,
                terminal: terminal.map(str::to_string),
                repaint_queued: Arc::default(),
                to_client: Sink::Window(Arc::clone(&client.queue)),
                closed: Arc::clone(&client.closed),
            },
        );
        drop(relays);
        if let Some(t) = terminal {
            self.reshape(node, t);
        }
        stream
    }

    /// A client's `TerminalResize` for `terminal` on `node` (tmux's "smallest" policy). The hub remembers the size of a client
    /// that watches the terminal (has a relay for it) and forwards the smallest columns and the smallest rows over the clients
    /// watching it, only when that differs from what the terminal has. A client that does not watch the terminal has no say
    /// while others watch it (it does not see the screen), and is passed through as before when nobody does (a script).
    /// A zero size is passed through for the node to refuse, as before; a size beyond the node's limits asks for the limit.
    pub fn resize(
        &self,
        client: &ClientRelays,
        node: &str,
        terminal: &str,
        cols: u32,
        rows: u32,
    ) -> Resize {
        if cols == 0 || rows == 0 {
            return Resize::PassThrough;
        }
        let size = (
            u16::try_from(cols).unwrap_or(u16::MAX).min(MAX_COLS),
            u16::try_from(rows).unwrap_or(u16::MAX).min(MAX_ROWS),
        );
        let relays = self.relays.lock().unwrap_or_else(|e| e.into_inner());
        let viewers = viewers(&relays, node, terminal);
        let mut sizes = self.sizes.lock().unwrap_or_else(|e| e.into_inner());
        let key = (node.to_string(), terminal.to_string());
        if !viewers.contains(&client.id) {
            let watched = sizes
                .get(&key)
                .and_then(|s| smallest(&s.asked, &viewers))
                .is_some();
            if watched {
                return Resize::Unchanged;
            }
            // The node gets a size the hub did not choose: from now on it is unknown.
            if let Some(s) = sizes.get_mut(&key) {
                s.applied = None;
            }
            return Resize::PassThrough;
        }
        let shared = sizes.entry(key).or_default();
        shared.asked.insert(client.id.clone(), size);
        match smallest(&shared.asked, &viewers) {
            Some(min) if shared.applied != Some(min) => {
                shared.applied = Some(min);
                Resize::Forward(min)
            }
            _ => Resize::Unchanged,
        }
    }

    /// The set of windows watching `terminal` changed: sends the node the new smallest size when it differs from what the
    /// terminal has. Nothing is sent when no watching window has asked for a size (the terminal keeps the one it has).
    fn reshape(&self, node: &str, terminal: &str) {
        let send = {
            let relays = self.relays.lock().unwrap_or_else(|e| e.into_inner());
            let viewers = viewers(&relays, node, terminal);
            let mut sizes = self.sizes.lock().unwrap_or_else(|e| e.into_inner());
            match sizes.get_mut(&(node.to_string(), terminal.to_string())) {
                Some(shared) => match smallest(&shared.asked, &viewers) {
                    Some(min) if shared.applied != Some(min) => {
                        shared.applied = Some(min);
                        Some(min)
                    }
                    _ => None,
                },
                None => None,
            }
        };
        if let Some((cols, rows)) = send {
            let req = v1::CommandRequest {
                request_id: String::new(),
                idempotency_key: String::new(),
                target_node: String::new(),
                command: Some(command_request::Command::TerminalResize(
                    v1::TerminalResize {
                        terminal_id: terminal.to_string(),
                        cols: cols.into(),
                        rows: rows.into(),
                    },
                )),
            };
            // Nobody waits for this answer: a terminal that is gone stays gone, and the windows see the node's resize frame.
            let _ = self.send(node, req);
        }
    }

    /// How many terminal relays ended because the window could not keep up (or was gone).
    pub fn relays_dropped(&self) -> u64 {
        self.relays_dropped.load(Ordering::Relaxed)
    }

    /// Commands queued for nodes and not yet written, and commands written and not answered yet, over every node connected now.
    pub fn node_load(&self) -> (usize, usize) {
        let nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
        nodes.values().fold((0, 0), |(q, u), l| {
            (
                q.saturating_add(l.load.queued.load(Ordering::Relaxed)),
                u.saturating_add(l.load.unanswered.load(Ordering::Relaxed)),
            )
        })
    }

    /// Bytes of terminal frames passed on to windows so far.
    pub fn terminal_bytes(&self) -> u64 {
        self.terminal_bytes.load(Ordering::Relaxed)
    }

    /// A frame from a node on a dynamic stream: queued for the client. A client whose queue is full is not waited for;
    /// its relay is closed on both sides and it resubscribes. A terminal exit ends the relay after the frame.
    pub fn relay_frame(&self, node: &str, stream: u32, kind: u8, payload: Vec<u8>) {
        let key = (node.to_string(), stream);
        let mut relays = self.relays.lock().unwrap_or_else(|e| e.into_inner());
        let Some(r) = relays.get(&key) else {
            return;
        };
        // The terminal's own size (kind 2, rare) and its end (kind 3) keep the shared-size book right: a size set by a local
        // client is known, so the next change of watchers sends what they need. Output (kind 0) does not get here.
        if kind == 2 || kind == 3 {
            if let Some(t) = &r.terminal {
                let mut sizes = self.sizes.lock().unwrap_or_else(|e| e.into_inner());
                let k = (node.to_string(), t.clone());
                if kind == 3 {
                    sizes.remove(&k);
                } else if let ([c0, c1, r0, r1], Some(s)) = (payload.as_slice(), sizes.get_mut(&k))
                {
                    s.applied = Some((
                        u16::from_le_bytes([*c0, *c1]),
                        u16::from_le_bytes([*r0, *r1]),
                    ));
                }
            }
        }
        if kind == agora_protocol::frame::STREAM_CLOSE {
            if let Some(r) = relays.remove(&key) {
                r.closed
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(r.client_stream);
                drop(relays);
                if let Some(t) = r.terminal {
                    self.reshape(node, &t);
                }
            }
            return;
        }
        let bytes = payload.len() as u64;
        // Only terminal relays count for the terminal metrics (#574 review: a chat snapshot is not terminal output).
        let terminal = r.terminal.is_some();
        let client_stream = r.client_stream;
        let frame = RelayFrame {
            stream: client_stream,
            kind,
            payload,
        };
        // Relays let go here, told to their nodes once the lock is released: (node, node stream, terminal).
        let mut ended: Vec<(String, u32, Option<String>)> = Vec::new();
        let sent = match &r.to_client {
            Sink::Preview(tx) => tx.try_send(frame).is_ok(),
            Sink::Window(q) => {
                let q = Arc::clone(q);
                let client = r.client.clone();
                match q.push(frame, terminal) {
                    Ok(()) => true,
                    // The window is RELAY_QUEUE frames behind: the stream furthest behind is let go. When that is another one, this
                    // frame takes its room, so a quiet terminal never loses its relay to the ones flooding beside it.
                    Err(frame) => {
                        let relay_of = |s: u32| {
                            relays
                                .iter()
                                .find(|(_, v)| v.client == client && v.client_stream == s)
                                .map(|(k, _)| k.clone())
                        };
                        match q.longest(|s| relay_of(s).is_some()) {
                            Some(victim) if victim != client_stream => {
                                if let Some((k, v)) =
                                    relay_of(victim).and_then(|k| relays.remove(&k).map(|v| (k, v)))
                                {
                                    self.let_go(&q, &v);
                                    ended.push((k.0, k.1, v.terminal));
                                }
                                q.push(frame, terminal).is_ok()
                            }
                            _ => false,
                        }
                    }
                }
            }
        };
        if sent && terminal {
            crate::metrics::saturating_add(&self.terminal_bytes, bytes);
        }
        let exited = kind == 3;
        if !sent || exited {
            if let Some(r) = relays.remove(&key) {
                if !sent {
                    if let Sink::Window(q) = &r.to_client {
                        self.let_go(q, &r);
                    } else {
                        r.closed
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(r.client_stream);
                        if terminal {
                            crate::metrics::saturating_add(&self.relays_dropped, 1);
                        }
                    }
                    ended.push((node.to_string(), stream, r.terminal));
                }
            }
        }
        drop(relays);
        for (n, s, t) in ended {
            self.tell_node(&n, ToNode::Close { stream: s });
            if let Some(t) = t {
                self.reshape(&n, &t);
            }
        }
    }

    /// A window's relay `r`, already out of the table, is let go for being too far behind: what waits for it is dropped (the window
    /// gets a fresh snapshot when it subscribes again), its stream is listed as closed, and a terminal's counts as dropped.
    fn let_go(&self, q: &ClientQueue, r: &Relay) {
        self.purged(q.purge(r.client_stream));
        r.closed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(r.client_stream);
        if r.terminal.is_some() {
            crate::metrics::saturating_add(&self.relays_dropped, 1);
        }
    }

    /// Terminal bytes counted as delivered that were dropped from a window's queue before it read them.
    fn purged(&self, bytes: u64) {
        if bytes > 0 {
            let _ = self
                .terminal_bytes
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |b| {
                    Some(b.saturating_sub(bytes))
                });
        }
    }

    /// Ends a relay whose subscription the node refused, or whose command could not be delivered.
    pub fn drop_relay(&self, node: &str, stream: u32) {
        let gone = self
            .relays
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(node.to_string(), stream));
        if let Some(t) = gone.and_then(|r| r.terminal) {
            self.reshape(node, &t);
        }
    }

    fn tell_node(&self, node: &str, msg: ToNode) {
        if let Some(l) = self
            .nodes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(node)
        {
            let _ = l.tx.send(msg);
        }
    }

    /// ADR-0100 Amendment A: see [`ClientRelays::repaint`].
    fn repaint_client_stream(&self, client: &ClientId, client_stream: u32) {
        let found = {
            let relays = self.relays.lock().unwrap_or_else(|e| e.into_inner());
            relays
                .iter()
                .find(|(_, r)| {
                    &r.client == client && r.client_stream == client_stream && r.terminal.is_some()
                })
                .map(|((node, stream), r)| (node.clone(), *stream, Arc::clone(&r.repaint_queued)))
        };
        let Some((node, stream, queued)) = found else {
            return;
        };
        if !self.has_capability(&node, agora_protocol::handshake::TERMINAL_REPAINT_V1) {
            return;
        }
        if !queued.swap(true, Ordering::AcqRel) {
            self.tell_node(&node, ToNode::Repaint { stream, queued });
        }
    }

    /// Ends one client stream (or all of a client's) and tells the nodes to stop writing on them. A window that stopped watching
    /// a terminal (or left) no longer counts for its size: the others get the size they need, which may be bigger.
    fn close_client_stream(&self, client: &ClientId, only: Option<u32>) {
        let (ended, left) = {
            let mut relays = self.relays.lock().unwrap_or_else(|e| e.into_inner());
            let keys: Vec<_> = relays
                .iter()
                .filter(|(_, r)| &r.client == client && only.is_none_or(|s| s == r.client_stream))
                .map(|(k, _)| k.clone())
                .collect();
            let mut left: Vec<(String, String)> = Vec::new();
            for k in &keys {
                if let Some(t) = relays.remove(k).and_then(|r| r.terminal) {
                    left.push((k.0.clone(), t));
                }
            }
            left.sort();
            left.dedup();
            // Its size is forgotten where it no longer watches (a second view of the same terminal keeps it), or everywhere when
            // the connection ended.
            let mut sizes = self.sizes.lock().unwrap_or_else(|e| e.into_inner());
            match only {
                None => {
                    for s in sizes.values_mut() {
                        s.asked.remove(client);
                    }
                }
                Some(_) => {
                    for (node, t) in &left {
                        if !viewers(&relays, node, t).contains(client) {
                            if let Some(s) = sizes.get_mut(&(node.clone(), t.clone())) {
                                s.asked.remove(client);
                            }
                        }
                    }
                }
            }
            // A terminal nobody asked a size for is forgotten (the book stays as small as the terminals being watched).
            sizes.retain(|_, s| !s.asked.is_empty());
            (keys, left)
        };
        for (node, stream) in ended {
            self.tell_node(&node, ToNode::Close { stream });
        }
        for (node, t) in left {
            self.reshape(&node, &t);
        }
    }

    fn end_node_relays(&self, node: &str) {
        let mut relays = self.relays.lock().unwrap_or_else(|e| e.into_inner());
        let keys: Vec<_> = relays.keys().filter(|(n, _)| n == node).cloned().collect();
        for k in keys {
            if let Some(r) = relays.remove(&k) {
                r.closed
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(r.client_stream);
            }
        }
        // A node that comes back may have new terminals of any size: what the hub knew of them is not true any more. The sizes
        // windows asked for stay, and count again when they subscribe through the new connection.
        for (k, s) in self
            .sizes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter_mut()
        {
            if k.0 == node {
                s.applied = None;
            }
        }
    }

    /// The connected nodes that negotiated `capability`, sorted.
    pub fn nodes_with(&self, capability: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .nodes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, l)| l.capabilities.iter().any(|c| c == capability))
            .map(|(n, _)| n.clone())
            .collect();
        out.sort();
        out
    }

    pub(crate) fn has_capability(&self, node: &str, capability: &str) -> bool {
        self.nodes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(node)
            .is_some_and(|link| link.capabilities.iter().any(|cap| cap == capability))
    }

    pub fn is_connected(&self, node: &str) -> bool {
        self.nodes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(node)
    }

    /// Forwards `request` to `node` under a fresh request id; returns the id and where the answer will arrive.
    /// A node that is not connected (or whose connection just ended) is `node.offline`.
    pub fn send(
        &self,
        node: &str,
        request: v1::CommandRequest,
    ) -> Result<oneshot::Receiver<v1::CommandResponse>, Error> {
        self.send_on(node, request, agora_protocol::frame::STREAM_COMMANDS)
    }

    /// Send and capture one negotiated capability from that exact link under the
    /// same router lock. A reconnect cannot change the meaning of its late answer.
    pub(crate) fn send_with_capability(
        &self,
        node: &str,
        request: v1::CommandRequest,
        capability: &str,
    ) -> Result<(oneshot::Receiver<v1::CommandResponse>, bool), Error> {
        self.send_checked(
            node,
            request,
            agora_protocol::frame::STREAM_COMMANDS,
            false,
            agora_protocol::handshake::FLOW_V1,
            Some(capability),
        )
    }

    /// Like [`send`](Self::send), with the stream the node answers a terminal subscription on.
    pub fn send_on(
        &self,
        node: &str,
        request: v1::CommandRequest,
        stream: u32,
    ) -> Result<oneshot::Receiver<v1::CommandResponse>, Error> {
        self.send_checked(
            node,
            request,
            stream,
            false,
            agora_protocol::handshake::FLOW_V1,
            None,
        )
        .map(|(reply, _)| reply)
    }

    /// ADR-0169 Amendment A decision 1 (t-6269 S3d-1b): the hub's own relay of the owner's `FlowEnable` or `FlowStop` of a shared
    /// project, sent only to a node that agreed `flow.shared.v1` (a node's own board's flow needs `flow.v1`: [`send`](Self::send)).
    /// Any other command is refused.
    pub fn send_shared_flow(
        &self,
        node: &str,
        request: v1::CommandRequest,
    ) -> Result<oneshot::Receiver<v1::CommandResponse>, Error> {
        if !matches!(
            request.command,
            Some(
                command_request::Command::FlowEnable(_)
                    | command_request::Command::SpecialistFlowEnable(_)
                    | command_request::Command::FlowStop(_)
            )
        ) {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "command"));
        }
        let need = match request.command.as_ref() {
            Some(command_request::Command::FlowStop(s)) if !s.task_id.is_empty() => {
                agora_protocol::handshake::FLOW_STOP_TASK_V1
            }
            _ => agora_protocol::handshake::FLOW_SHARED_V1,
        };
        self.send_checked(
            node,
            request,
            agora_protocol::frame::STREAM_COMMANDS,
            false,
            need,
            None,
        )
        .map(|(reply, _)| reply)
    }

    /// ADR-0019 Amendment C, C3 step 2 (t-5509): [`send`](Self::send) of a `NodeUpdate` newer than this hub, which the hub found may
    /// go ahead of it ([`crate::Hub::home_update_ahead`]: the node of its own home, a kept release, a hub that restarts into it). Every
    /// other check holds.
    pub fn send_ahead(
        &self,
        node: &str,
        request: v1::CommandRequest,
    ) -> Result<oneshot::Receiver<v1::CommandResponse>, Error> {
        self.send_checked(
            node,
            request,
            agora_protocol::frame::STREAM_COMMANDS,
            true,
            agora_protocol::handshake::FLOW_V1,
            None,
        )
        .map(|(reply, _)| reply)
    }

    /// `flow`: the capability a `FlowEnable` or `FlowStop` needs on the link (`flow.v1` for a node's own board; `flow.shared.v1` for
    /// the hub's relay of a shared project's).
    fn send_checked(
        &self,
        node: &str,
        mut request: v1::CommandRequest,
        stream: u32,
        ahead: bool,
        flow: &'static str,
        capture: Option<&str>,
    ) -> Result<(oneshot::Receiver<v1::CommandResponse>, bool), Error> {
        let offline = || Error::new(ErrorCode::NodeOffline).with("node_id", node);
        let mut epoch = self.request_epoch.lock().unwrap_or_else(|e| e.into_inner());
        let sequence = self.next.fetch_add(1, Ordering::Relaxed);
        request.request_id = if *epoch == 0 {
            format!("h{sequence}")
        } else {
            format!("h{}-{sequence}", *epoch)
        };
        if sequence == u64::MAX {
            *epoch = epoch.saturating_add(1);
        }
        drop(epoch);
        request.target_node.clear();
        let (reply, rx) = oneshot::channel();
        let g = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
        let link = g.get(node).ok_or_else(offline)?;
        let captured =
            capture.is_some_and(|capability| link.capabilities.iter().any(|cap| cap == capability));
        if matches!(
            request.command,
            Some(
                command_request::Command::DirectoryInspect(_)
                    | command_request::Command::AgentLaunch(_)
                    | command_request::Command::WorkspaceQuery(_)
            )
        ) && !link.capabilities.iter().any(|c| c == "workspace.directory")
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", "workspace.directory"));
        }
        // ADR-0053: an older node would answer `capability_missing` itself; the window shows the typed-path form instead.
        if matches!(
            request.command,
            Some(command_request::Command::DirectoryList(_))
        ) && !link.capabilities.iter().any(|c| c == "directory.list")
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", "directory.list"));
        }
        // ADR-0058: a node that cannot switch an agent's mode or model is never sent the command.
        let switch = match &request.command {
            Some(command_request::Command::AgentSetMode(_)) => Some("agent.set_mode"),
            Some(command_request::Command::AgentSetModel(_)) => Some("agent.set_model"),
            // ADR-0060: a node that cannot resume agents is never sent the command.
            Some(command_request::Command::AgentResume(_)) => Some("agent.resume"),
            // ADR-0090: a node that cannot set an option or cancel a turn is never sent the command.
            Some(command_request::Command::AgentSetConfig(_)) => Some("agent.set_config"),
            Some(
                command_request::Command::JobCancel(_) | command_request::Command::JobTailRead(_),
            ) => Some(agora_protocol::handshake::JOB_V1),
            // ADR-0210: a node that cannot pause its agents is never sent the command.
            Some(
                command_request::Command::AgentsPausePreview(_)
                | command_request::Command::AgentsPause(_)
                | command_request::Command::AgentsPauseChange(_)
                | command_request::Command::AgentsResume(_),
            ) => Some(agora_protocol::handshake::AGENTS_PAUSE_V1),
            // ADR-0199 Amendment C: a node that keeps no pictures of its conversations is never asked for one.
            Some(command_request::Command::AgentImageRead(_)) => {
                Some(agora_protocol::handshake::CHAT_IMAGE_READ_V1)
            }
            // ADR-0125 Amendment E: a node that does not know the words of a Return is never sent them.
            Some(command_request::Command::LocalTaskReviewDecide(d))
                if !d.return_note.is_empty() =>
            {
                Some(agora_protocol::handshake::BOARD_REVIEW_NOTE_V1)
            }
            // ADR-0199: an older node would silently drop a prompt's image ids.
            Some(command_request::Command::AgentAttach(_)) => {
                Some(agora_protocol::handshake::AGENT_ATTACH_V1)
            }
            Some(command_request::Command::AgentPrompt(p)) if !p.attachment_ids.is_empty() => {
                Some(agora_protocol::handshake::AGENT_ATTACH_V1)
            }
            Some(command_request::Command::AgentCancelTurn(_)) => Some("agent.cancel_turn"),
            // ADR-0169 Amendment A decision 3 (t-6269 S3d-3b): a flow's give goes only to a node that checks it, which an older one,
            // reading it as a person's dispatch, does not.
            Some(command_request::Command::TaskDispatch(d)) if d.flow_give.is_some() => {
                Some(agora_protocol::handshake::FLOW_SHARED_V1)
            }
            // ADR-0095: a node that cannot dispatch a task is never sent the command.
            Some(command_request::Command::TaskDispatch(_)) => Some("task.dispatch"),
            // ADR-0169 Amendment A decisions 3 and 4 (t-6269 S3d-4b): a shared project's check goes only to a node that runs it for
            // the holder it recorded.
            Some(command_request::Command::FlowCheckRun(_)) => {
                Some(agora_protocol::handshake::FLOW_SHARED_V1)
            }
            // ADR-0191 (t-11005): the writer's end of a check goes only to a node that ends it by its run id; to any other the check
            // runs to its end.
            Some(command_request::Command::FlowCheckEnd(_)) => {
                Some(agora_protocol::handshake::FLOW_CHECK_END_V1)
            }
            // ADR-0196 (t-11156): an offer's address and a browser's close go only to a node that keeps offers and reports browsers.
            Some(command_request::Command::OpenUrlTake(_)) => {
                Some(agora_protocol::handshake::OPEN_URL_V1)
            }
            Some(command_request::Command::BrowserClose(_)) => {
                Some(agora_protocol::handshake::BROWSER_SEEN_V1)
            }
            Some(command_request::Command::GithubPollNow(_)) => {
                Some(agora_protocol::handshake::GITHUB_TRACKING_V1)
            }
            Some(command_request::Command::GithubActionPrepare(_)) => {
                Some(agora_protocol::handshake::GITHUB_ACTION_PREPARE_V1)
            }
            Some(
                command_request::Command::GithubActionExecute(_)
                | command_request::Command::GithubActionStatuses(_),
            ) => Some(agora_protocol::handshake::GITHUB_ACTIONS_V1),
            // ADR-0108: only the hub passes a forget on, and only to a node that removes what it keeps of the agent.
            Some(command_request::Command::AgentForget(_)) => Some("agent.forget.local"),
            // ADR-0142 item 1: installing an agent goes only to a node that offers it (it holds a signed list and its policy allows it).
            Some(
                command_request::Command::AgentPackageList(_)
                | command_request::Command::AgentInstallPlan(_)
                | command_request::Command::AgentInstall(_),
            ) => Some("agents.install"),
            // ADR-0166: an agent's own updater goes only to a node that runs it (its manifest and policy allow it).
            Some(
                command_request::Command::AgentSelfUpdatePlan(_)
                | command_request::Command::AgentSelfUpdate(_),
            ) => Some(agora_protocol::handshake::AGENT_SELF_UPDATE_V1),
            Some(command_request::Command::AgentVersions(_)) => {
                Some(agora_protocol::handshake::AGENT_VERSIONS_V1)
            }
            // ADR-0067 Amendment A3: only a node that verifies and runs it (the one on the hub's own machine) gets it.
            Some(command_request::Command::RemoteAccess(_)) => {
                Some(agora_protocol::handshake::REMOTE_ACCESS_V1)
            }
            // Its Amendment B: the same for the public name of a proxy.
            Some(command_request::Command::RemoteProxy(_)) => {
                Some(agora_protocol::handshake::REMOTE_PROXY_V1)
            }
            // ADR-0170: a start grant goes only to a node that keeps and checks one.
            Some(
                command_request::Command::StartGrantSet(_)
                | command_request::Command::StartGrantEnd(_)
                | command_request::Command::StartedAgentsStop(_),
            ) => Some(agora_protocol::handshake::AGENT_START_GRANT_V1),
            // ADR-0171: a new folder and a clone go only to a node that makes them (its policy allows it).
            Some(command_request::Command::FolderCreate(_)) => {
                Some(agora_protocol::handshake::FILES_FOLDER_CREATE_V1)
            }
            Some(
                command_request::Command::RepoClone(_)
                | command_request::Command::RepoCloneCancel(_),
            ) => Some(agora_protocol::handshake::GIT_CLONE_V1),
            // ADR-0172: a GitHub connect, its plan and its removal go only to a node that reads through its own `gh` login.
            Some(
                command_request::Command::ProjectGithubConnectPlan(_)
                | command_request::Command::ProjectGithubConnect(_)
                | command_request::Command::ProjectGithubDisconnect(_),
            ) => Some(agora_protocol::handshake::GITHUB_GH_READ_V1),
            // ADR-0169 (t-6001): a node's own board's flow goes only to a node whose broker runs flows (S3); the hub's relay of a
            // shared project's only to a node that keeps it (Amendment A, `send_shared_flow`).
            Some(
                command_request::Command::FlowEnable(_)
                | command_request::Command::SpecialistFlowEnable(_)
                | command_request::Command::FlowStop(_),
            ) => Some(flow),
            // ADR-0163 (t-6186, t-6360): the owner's edit of a card on a machine's own board goes only to a node that takes it there.
            Some(command_request::Command::BoardEdit(edit)) => Some(match &edit.edit {
                Some(agora_protocol::v1::board_edit::Edit::Finish(_)) => {
                    agora_protocol::handshake::BOARD_FINISH_V1
                }
                _ => agora_protocol::handshake::BOARD_STAGE_V1,
            }),
            // ADR-0163 (t-6381): and a read of a card there, only to a node that reads its own board for a window.
            Some(command_request::Command::TaskRead(_)) => {
                Some(agora_protocol::handshake::TASK_READ_LOCAL_V1)
            }
            // t-606: a sign-in goes only to a node that keeps pending sign-ins.
            Some(command_request::Command::AgentSignIn(_)) => Some("agent.sign_in.v1"),
            Some(command_request::Command::AgentDefaultLogin(_)) => {
                Some(agora_protocol::handshake::DEFAULT_LOGIN_V1)
            }
            // ADR-0150: a last reply goes only to a node that reads replies.
            Some(command_request::Command::AgentLastReply(_)) => {
                Some(agora_protocol::handshake::LAST_REPLY_V1)
            }
            Some(
                command_request::Command::AgentPromptBound(_)
                | command_request::Command::AgentPromptBoundStatus(_),
            ) => Some(agora_protocol::handshake::BOUND_PREVIEW_FEEDBACK_V1),
            // ADR-0089 decision 4 (M3.3): an older page of a conversation goes only to a node that reads its transcripts for it.
            Some(command_request::Command::ChatHistory(_)) => Some("chat.history.v1"),
            Some(command_request::Command::ChatEarlierHistory(_)) => {
                Some(agora_protocol::handshake::CHAT_EARLIER_HISTORY_V1)
            }
            Some(
                command_request::Command::LocalTaskReviewRead(_)
                | command_request::Command::LocalTaskReviewDecide(_),
            ) => Some(agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1),
            Some(
                command_request::Command::BoardJoinV2(_)
                | command_request::Command::BoardJoinCommit(_),
            ) => Some(agora_protocol::handshake::BOARD_JOIN_V2),
            Some(command_request::Command::TaskAnchorConversationRead(_)) => {
                Some(agora_protocol::handshake::BOARD_TASK_ANCHORS_V1)
            }
            Some(command_request::Command::WorkspaceQuery(ref q))
                if q.operation == "history_at" =>
            {
                Some(agora_protocol::handshake::BOARD_TASK_ANCHORS_V1)
            }
            // ADR-0019 Amendment A: an update goes only to a node that applies updates from the hub (under a supervisor that restarts
            // into one).
            Some(command_request::Command::NodeUpdate(_)) => {
                Some(agora_protocol::handshake::NODE_UPDATE_V1)
            }
            // ADR-0019 Amendment D (t-6297): a restart goes only to a node that offers it (under a supervisor that restarts it, and its
            // policy's `node.restart` on).
            Some(command_request::Command::NodeRestart(_)) => {
                Some(agora_protocol::handshake::NODE_RESTART_V1)
            }
            // ADR-0064 decision 3: the window's clean-up goes only to a node that answers it.
            Some(
                command_request::Command::WorkspacesList(_)
                | command_request::Command::WorkspacesClean(_),
            ) => Some("workspaces.v1"),
            _ => None,
        };
        if let Some(cap) = switch.filter(|cap| !link.capabilities.iter().any(|c| c == cap)) {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", cap));
        }
        // ADR-0199 Amendment B: a prompt of images with no words also needs a node that takes one, on top of `agent.attach.v1` (checked
        // above), so its images are never sent to a node that would drop them or refuse the empty text.
        if matches!(
            &request.command,
            Some(command_request::Command::AgentPrompt(p))
                if p.text.is_empty() && !p.attachment_ids.is_empty()
        ) && !link
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::CHAT_IMAGES_ONLY_V1)
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::CHAT_IMAGES_ONLY_V1));
        }
        // A pinned enable needs both the board's normal flow capability and exact revision support on this same link.
        if matches!(
            request.command,
            Some(command_request::Command::SpecialistFlowEnable(_))
        ) && !link
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::FLOW_SPECIALISTS_V1)
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::FLOW_SPECIALISTS_V1));
        }
        // ADR-0163 Amendment B (step 4): a finish goes to a node that takes one only signed only with the window's signature, as the
        // window sent it; the hub never sends one unsigned there and never drops a signature (a node offering only `board.finish.v1`
        // gets the request as it came).
        if let Some(command_request::Command::BoardEdit(v1::BoardEdit {
            edit: Some(v1::board_edit::Edit::Finish(finish)),
            ..
        })) = &request.command
        {
            if finish.authorization.is_none()
                && link
                    .capabilities
                    .iter()
                    .any(|c| c == agora_protocol::handshake::BOARD_FINISH_SIGNED_V1)
            {
                return Err(Error::new(ErrorCode::ApprovalSignatureInvalid)
                    .with("approval_id", "board.finish"));
            }
        }
        // ADR-0061: endorsements and revocations go only to a node that verifies them.
        if matches!(
            request.command,
            Some(
                command_request::Command::DeviceEndorse(_)
                    | command_request::Command::DeviceRevoke(_)
            )
        ) && !link.capabilities.iter().any(|c| c == "device.trust")
        {
            return Err(
                Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "device.trust")
            );
        }
        // ADR-0019 Amendment A decision 9: never an update to a version newer than this hub's own (nodes never run ahead of their
        // hub), but for the node of its own home on its way to a restart into it (Amendment C, C3 step 2, `ahead`). The node checks the
        // person's signature, its own channel and target, and the release itself.
        if let Some(command_request::Command::NodeUpdate(u)) = &request.command {
            if !ahead && agora_protocol::release::newer(&u.version, env!("CARGO_PKG_VERSION")) {
                return Err(
                    Error::new(ErrorCode::UpdateNotAvailable).with("version", u.version.as_str())
                );
            }
        }
        // ADR-0059: an older node would start the agent without the options it does not know (it would ask after all): refused here
        // instead, so the window says so rather than showing an agent that behaves otherwise than chosen.
        let options = match &request.command {
            Some(command_request::Command::AgentLaunch(a)) => !a.launch_options.is_empty(),
            Some(command_request::Command::AgentStart(a)) => !a.launch_options.is_empty(),
            _ => false,
        };
        if options
            && !link
                .capabilities
                .iter()
                .any(|c| c == "agent.launch_options")
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", "agent.launch_options"));
        }
        // ADR-0066: a start with settings (model, effort) goes only to a node that verifies a signature over them. An older node would
        // start the agent with its own defaults (or, before ADR-0066, ignore the field), so it is refused here instead: never
        // silently dropped.
        let settings = match &request.command {
            Some(command_request::Command::AgentLaunch(a)) => !a.settings.is_empty(),
            Some(command_request::Command::AgentStart(a)) => !a.settings.is_empty(),
            _ => false,
        };
        if settings
            && !link
                .capabilities
                .iter()
                .any(|c| c == "agent.launch_settings")
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", "agent.launch_settings"));
        }
        // ADR-0134 decision 4 (M3.10): the owner's accounts, and a launch that chose one, go only to a node that verifies a signature
        // over them; an older node would start the agent with the kind's account instead, so it is refused here, never dropped.
        let accounts = match &request.command {
            Some(command_request::Command::AgentLaunch(a)) => !a.account_id.is_empty(),
            Some(command_request::Command::AgentAccounts(_)) => true,
            _ => false,
        };
        if accounts && !link.capabilities.iter().any(|c| c == "agent.accounts") {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", "agent.accounts"));
        }
        // ADR-0154: a kind's earlier conversations, and a launch that picked one, go only to a node that verifies a signature over the
        // pick; an older node would start a new conversation instead, so it is refused here, never dropped.
        if matches!(
            &request.command,
            Some(command_request::Command::AgentRestart(_))
        ) && !link.capabilities.iter().any(|c| c == "agent.restart.v1")
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", "agent.restart.v1"));
        }
        if matches!(
            &request.command,
            Some(command_request::Command::AgentPromptLaunch(_))
        ) && !link
            .capabilities
            .iter()
            .any(|c| c == "agent.prompt_launch.v1")
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", "agent.prompt_launch.v1"));
        }
        if matches!(
            &request.command,
            Some(command_request::Command::AgentPromptReview(_))
        ) && !link
            .capabilities
            .iter()
            .any(|c| c == "agent.prompt_review.v1")
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", "agent.prompt_review.v1"));
        }
        let sessions = match &request.command {
            Some(command_request::Command::AgentLaunch(a)) => !a.resume_session_id.is_empty(),
            Some(command_request::Command::AgentSessions(_)) => true,
            _ => false,
        };
        if sessions && !link.capabilities.iter().any(|c| c == "agent.sessions.v1") {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", "agent.sessions.v1"));
        }
        if matches!(
            request.command,
            Some(command_request::Command::BoardJoin(_))
        ) && !link.capabilities.iter().any(|c| c == "board.join")
        {
            return Err(
                Error::new(ErrorCode::ProtocolCapabilityMissing).with("capability", "board.join")
            );
        }
        // ADR-0109: a delivery goes only to a node that negotiated the capability; an older one keeps the best-effort path.
        if matches!(
            request.command,
            Some(command_request::Command::DeliverTaskHandoff(_))
        ) && !link
            .capabilities
            .iter()
            .any(|c| c == agora_protocol::handshake::TASK_HANDOFF_V1)
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", agora_protocol::handshake::TASK_HANDOFF_V1));
        }
        let notice_capability = agora_protocol::handshake::TASK_ACCEPTANCE_NOTICE_V1;
        if matches!(
            request.command,
            Some(command_request::Command::DeliverTaskAcceptanceNotice(_))
        ) && !link.capabilities.iter().any(|c| c == notice_capability)
        {
            return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                .with("capability", notice_capability));
        }
        // Counted before it is queued, so the connection's loop never takes one off before it was counted; refused, without
        // queueing it, when the node already has NODE_QUEUE_MAX waiting (R5).
        if link
            .load
            .queued
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |q| {
                (q < NODE_QUEUE_MAX).then_some(q + 1)
            })
            .is_err()
        {
            return Err(Error::new(ErrorCode::NodeResourceLimit)
                .with("resource", "requests")
                .with("limit", NODE_QUEUE_MAX as i64));
        }
        if link
            .tx
            .send(ToNode::Command {
                request: Box::new(request),
                reply,
                stream,
            })
            .is_err()
        {
            link.load.queued.fetch_sub(1, Ordering::Relaxed);
            return Err(offline());
        }
        Ok((rx, captured))
    }
}

/// One relayed TCP connection to a node's forward, opened by the hub itself (ADR-0088 Amendment A: the hub's preview listener is
/// the only originator; a window's `PreviewConnect` stays refused), or one release binary's stream to the node that fetches it
/// (ADR-0019 Amendment A, [`Router::open_release_stream`]). Frames from the node arrive on [`Self::recv`]; frames to it go
/// through the link's low-priority preview queue. Dropping it ends the stream on both sides.
pub struct PreviewLink {
    router: Arc<Router>,
    node: String,
    stream: u32,
    rx: mpsc::Receiver<RelayFrame>,
    tx: mpsc::Sender<PreviewOut>,
    /// The budgets the node answered with (chunk size, credit window, rate, total).
    pub limits: v1::PreviewConnectResult,
    ended: bool,
}

impl PreviewLink {
    /// The next frame from the node (`PREVIEW_DATA`, `PREVIEW_CREDIT`, `PREVIEW_END`); `None` once the stream ended (the node closed it,
    /// its link ended, or the hub dropped a relay it could not keep up with).
    pub async fn recv(&mut self) -> Option<RelayFrame> {
        let f = self.rx.recv().await;
        if f.is_none() {
            self.ended = true;
        }
        f
    }

    /// A frame from the node already waiting, without waiting: `Ok(None)` when none is, `Err(())` once the stream ended (as
    /// [`Self::recv`] returning `None`).
    #[allow(clippy::result_unit_err)]
    pub fn try_recv(&mut self) -> Result<Option<RelayFrame>, ()> {
        match self.rx.try_recv() {
            Ok(f) => Ok(Some(f)),
            Err(mpsc::error::TryRecvError::Empty) => Ok(None),
            Err(mpsc::error::TryRecvError::Disconnected) => {
                self.ended = true;
                Err(())
            }
        }
    }

    /// Sends one frame to the node, waiting while the link's preview queue is full; `false` when the link is gone.
    pub async fn send(&self, kind: u8, payload: Vec<u8>) -> bool {
        self.tx
            .send(PreviewOut {
                stream: self.stream,
                kind,
                payload,
            })
            .await
            .is_ok()
    }

    /// The stream on the node's link (for logs and tests).
    pub fn stream(&self) -> u32 {
        self.stream
    }
}

impl Drop for PreviewLink {
    fn drop(&mut self) {
        self.router.drop_relay(&self.node, self.stream);
        if !self.ended {
            // The stream's end goes behind its last data on the same queue; when that queue is full, on the command queue instead.
            let close = PreviewOut {
                stream: self.stream,
                kind: agora_protocol::frame::STREAM_CLOSE,
                payload: Vec::new(),
            };
            if self.tx.try_send(close).is_err() {
                self.router.tell_node(
                    &self.node,
                    ToNode::Close {
                        stream: self.stream,
                    },
                );
            }
        }
    }
}

impl Router {
    /// A fresh dynamic stream on `node`'s link held by the hub itself, no window behind it (a preview connection, a release binary):
    /// what the node sends on it arrives on the returned link, what the hub sends goes on `tx`, the link's low-priority preview queue.
    fn hub_stream(self: &Arc<Self>, node: &str, tx: mpsc::Sender<PreviewOut>) -> PreviewLink {
        // The relay holds the only sender of `rx`: when the hub removes it (the node closed the stream, its link ended, the queue
        // overflowed), `recv` ends.
        let (to_hub, rx) = mpsc::channel(RELAY_QUEUE);
        let stream = {
            let mut relays = self.relays.lock().unwrap_or_else(|e| e.into_inner());
            let first = agora_protocol::frame::FIRST_DYNAMIC_STREAM;
            let mut stream = self.next_stream.load(Ordering::Relaxed).max(first);
            while relays.keys().any(|(n, s)| n == node && *s == stream) {
                stream = if stream == u32::MAX {
                    first
                } else {
                    stream + 1
                };
            }
            self.next_stream.store(
                if stream == u32::MAX {
                    first
                } else {
                    stream + 1
                },
                Ordering::Relaxed,
            );
            relays.insert(
                (node.to_string(), stream),
                Relay {
                    client: ClientId(Arc::new(())),
                    client_stream: stream,
                    terminal: None,
                    repaint_queued: Arc::default(),
                    to_client: Sink::Preview(to_hub),
                    closed: Arc::default(),
                },
            );
            stream
        };
        PreviewLink {
            router: Arc::clone(self),
            node: node.to_string(),
            stream,
            rx,
            tx,
            limits: v1::PreviewConnectResult::default(),
            ended: false,
        }
    }

    /// ADR-0019 Amendment A (t-601): a dynamic stream on `node`'s link for one release binary (`ReleaseFetch`, frame kinds 23 to 25),
    /// opened by the hub for the node that asked; `node.offline` when it is not connected. Nothing is sent on it until the node's
    /// first `RELEASE_CREDIT`.
    pub fn open_release_stream(self: &Arc<Self>, node: &str) -> Result<PreviewLink, Error> {
        let tx = {
            let g = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
            let link = g
                .get(node)
                .ok_or_else(|| Error::new(ErrorCode::NodeOffline).with("node_id", node))?;
            link.preview_tx.clone()
        };
        Ok(self.hub_stream(node, tx))
    }

    /// Opens one relayed connection to `forward_id` on `node` (`PreviewConnect` on a fresh dynamic stream of its link). Refused with
    /// `protocol.capability_missing` when the node does not offer `preview.v1`, `node.offline` when it is not connected, the node's
    /// own refusal (`preview.unknown`, `preview.port_refused`, ...) or `node.timeout`.
    pub async fn connect_preview(
        self: &Arc<Self>,
        node: &str,
        forward_id: &str,
    ) -> Result<PreviewLink, Error> {
        let tx = {
            let g = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
            let link = g
                .get(node)
                .ok_or_else(|| Error::new(ErrorCode::NodeOffline).with("node_id", node))?;
            if !link.capabilities.iter().any(|c| c == "preview.v1") {
                return Err(Error::new(ErrorCode::ProtocolCapabilityMissing)
                    .with("capability", "preview.v1"));
            }
            link.preview_tx.clone()
        };
        let mut link = self.hub_stream(node, tx);
        let stream = link.stream;
        let request = v1::CommandRequest {
            command: Some(command_request::Command::PreviewConnect(
                v1::PreviewConnect {
                    forward_id: forward_id.to_string(),
                },
            )),
            ..Default::default()
        };
        // On any refusal `link` is dropped, which forgets the relay (and tells the node, which holds nothing for a refused stream).
        let reply = self.send_on(node, request, stream)?;
        let answer = tokio::time::timeout(PREVIEW_CONNECT_WAIT, reply)
            .await
            .map_err(|_| Error::new(ErrorCode::NodeTimeout).with("node_id", node))?
            .map_err(|_| Error::new(ErrorCode::NodeOffline).with("node_id", node))?;
        match answer.result {
            Some(v1::command_response::Result::Ok(v1::CommandOk {
                result: Some(v1::command_ok::Result::PreviewConnect(limits)),
            })) => {
                link.limits = limits;
                Ok(link)
            }
            // The node's code is enough here: the preview listener answers in HTTP status codes, never in the node's words.
            Some(v1::command_response::Result::Err(e)) => {
                Err(Error::new(ErrorCode::parse(&e.code)))
            }
            _ => Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "result")),
        }
    }
}

/// The client connections that have a relay for `terminal` on `node`.
fn viewers(
    relays: &HashMap<(String, u32), Relay>,
    node: &str,
    terminal: &str,
) -> HashSet<ClientId> {
    relays
        .iter()
        .filter(|((n, _), r)| n == node && r.terminal.as_deref() == Some(terminal))
        .map(|(_, r)| r.client.clone())
        .collect()
}

/// What a client may ask the hub to forward: everything except enrollment, which only an unauthenticated peer may do
/// and which the hub answers itself.
pub fn forwardable(req: &v1::CommandRequest) -> Result<&str, Error> {
    let job = match &req.command {
        Some(command_request::Command::JobCancel(c)) => Some((&c.node_id, &c.job_id)),
        Some(command_request::Command::JobTailRead(c)) => Some((&c.node_id, &c.job_id)),
        _ => None,
    };
    if let Some((node, id)) = job {
        if node.is_empty() || *node != req.target_node {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "node_id"));
        }
        if id.len() != 16 {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "job_id"));
        }
    }
    match &req.command {
        None => Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "command")),
        // `MeshPost` and `BoardCall` are what a node sends the hub (the hub writes `origin` from the certificate); a client
        // forwarding one would put its own `origin` on a message, so they are not client commands. `BoardJoin` only the hub
        // sends (ADR-0039 amendment B): from a client it would make a node hand over its local work.
        Some(
            command_request::Command::Enroll(_)
            | command_request::Command::MeshPost(_)
            | command_request::Command::BoardCall(_)
            | command_request::Command::BoardJoin(_)
            | command_request::Command::BoardJoinV2(_)
            | command_request::Command::BoardJoinCommit(_)
            // ADR-0109: the hub's own durable handoff delivery; a client forwarding one would place work in an agent's inbox.
            | command_request::Command::DeliverTaskHandoff(_)
            | command_request::Command::DeliverTaskAcceptanceNotice(_)
            | command_request::Command::AcknowledgeTaskHandoff(_)
            | command_request::Command::GithubPollNow(_)
            | command_request::Command::ProjectGithubGet(_)
            | command_request::Command::ProjectGithubInvestigate(_)
            | command_request::Command::ProjectGithubDrafts(_)
            | command_request::Command::ProjectGithubActionPrepare(_)
            | command_request::Command::GithubActionPrepare(_)
            | command_request::Command::GithubActionExecute(_)
            | command_request::Command::GithubActionStatuses(_)
            // ADR-0061: answered or carried by the hub itself, never forwarded as a client's command.
            | command_request::Command::DeviceRegister(_)
            | command_request::Command::DeviceList(_)
            | command_request::Command::DeviceEndorse(_)
            | command_request::Command::DeviceRevoke(_)
            | command_request::Command::DeviceAskApproval(_)
            // ADR-0065: the owner's switch and a machine's pairing messages are the hub's own, never a node's.
            | command_request::Command::PairOpen(_)
            | command_request::Command::PairClose(_)
            | command_request::Command::PairStatus(_)
            | command_request::Command::PairApprove(_)
            | command_request::Command::PairDeny(_)
            | command_request::Command::PairRequest(_)
            | command_request::Command::PairReveal(_)
            // ADR-0085: a machine asks the hub for its own certificate on its own connection; a client has no such thing to forward.
            | command_request::Command::Renew(_)
            // ADR-0122: shared items are the hub's (and a node asks for one on its own connection); never forwarded to a node.
            | command_request::Command::ShareItemPublish(_)
            | command_request::Command::ShareItemList(_)
            | command_request::Command::ShareItemRemove(_)
            | command_request::Command::ShareItemGet(_)
            // ADR-0019 Amendment A (t-601): the releases are the hub's; a binary is a node's to fetch on its own connection.
            | command_request::Command::ReleaseList(_)
            | command_request::Command::ReleaseFetch(_)
            // ADR-0019 Amendment C (t-5509): keeping a release and restarting are the hub's own.
            | command_request::Command::ReleaseKeep(_)
            | command_request::Command::HubRestart(_)
            // ADR-0019 Amendment D and ADR-0073 Amendment A: the hub's plain restart and a machine's name are the hub's own.
            | command_request::Command::HubRestartPlain(_)
            | command_request::Command::NodeRename(_),
        ) => Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "command")),
        Some(_) if req.target_node.is_empty() => {
            Err(Error::new(ErrorCode::NodeUnknown).with("node_id", ""))
        }
        Some(_) => Ok(&req.target_node),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn req(target: &str) -> v1::CommandRequest {
        v1::CommandRequest {
            request_id: "client-1".into(),
            idempotency_key: "k".into(),
            target_node: target.into(),
            command: Some(command_request::Command::AgentList(v1::AgentList::default())),
        }
    }

    #[test]
    fn pairing_commands_are_the_hubs_own_and_never_forwarded_to_a_node() {
        use command_request::Command as C;
        for c in [
            C::PairOpen(v1::PairOpen {}),
            C::PairClose(v1::PairClose {}),
            C::PairStatus(v1::PairStatus {}),
            C::PairApprove(v1::PairApprove::default()),
            C::PairDeny(v1::PairDeny::default()),
            C::PairRequest(v1::PairRequest::default()),
            C::PairReveal(v1::PairReveal::default()),
        ] {
            let mut r = req("laptop");
            r.command = Some(c);
            assert!(forwardable(&r).is_err());
        }
    }

    /// ADR-0019 Amendment A (t-601): the releases are the hub's, and a binary is a node's to fetch on its own connection; a window
    /// never has either forwarded to a node.
    #[test]
    fn release_commands_are_never_forwarded_to_a_node() {
        use command_request::Command as C;
        for c in [
            C::ReleaseList(v1::ReleaseList::default()),
            C::ReleaseFetch(v1::ReleaseFetch::default()),
            C::ReleaseKeep(v1::ReleaseKeep::default()),
            C::HubRestart(v1::HubRestart {}),
            C::HubRestartPlain(v1::HubRestartPlain {}),
            C::NodeRename(v1::NodeRename::default()),
        ] {
            let mut r = req("laptop");
            r.command = Some(c);
            assert!(forwardable(&r).is_err());
        }
    }

    #[test]
    fn a_folder_listing_goes_only_to_a_node_that_can_list() {
        let r = Router::new();
        let (_old, mut old_rx) =
            r.register_with_capabilities("old", vec!["workspace.directory".into()]);
        let (_new, mut new_rx) = r.register_with_capabilities("new", vec!["directory.list".into()]);
        let mut request = req("old");
        request.command = Some(command_request::Command::DirectoryList(
            v1::DirectoryList::default(),
        ));
        assert!(matches!(
            r.send("old", request.clone()),
            Err(e) if e.code == ErrorCode::ProtocolCapabilityMissing
        ));
        assert!(old_rx.try_recv().is_err());
        assert!(r.send("new", request).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    /// ADR-0019 Amendment A (t-645): a window's update goes only to a node that applies updates from the hub, and never to a version
    /// newer than this hub's own; the node checks everything else itself.
    /// ADR-0089 decision 4 (M3.3): an older page of a conversation goes only to a node that reads its transcripts for it.
    #[test]
    fn a_history_page_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) =
            r.register_with_capabilities("new", vec!["chat.history.v1".into()]);
        let page = |node: &str| {
            let mut request = req(node);
            request.command = Some(command_request::Command::ChatHistory(v1::ChatHistory {
                agent_id: "agent-1".into(),
                before_entry_id: 9,
                limit: 50,
            }));
            request
        };
        let refused = r.send("old", page("old")).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(old_rx.try_recv().is_err());
        assert!(r.send("new", page("new")).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    #[test]
    fn earlier_history_never_falls_back_to_live_history_on_an_old_node() {
        let r = Router::new();
        let (_old, mut old_rx) =
            r.register_with_capabilities("old", vec!["chat.history.v1".into()]);
        let cap = agora_protocol::handshake::CHAT_EARLIER_HISTORY_V1;
        let (_new, mut new_rx) = r.register_with_capabilities("new", vec![cap.into()]);
        let command =
            command_request::Command::ChatEarlierHistory(v1::ChatEarlierHistory::default());
        let mut request = req("old");
        request.command = Some(command.clone());
        assert_eq!(
            r.send("old", request.clone()).err().unwrap().code,
            ErrorCode::ProtocolCapabilityMissing
        );
        assert!(old_rx.try_recv().is_err());
        request.target_node = "new".into();
        assert!(r.send("new", request).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    /// ADR-0019 Amendment D (t-6297): a restart goes only to a node that offers it; the node checks the person's signature itself.
    #[test]
    fn a_restart_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let cap = agora_protocol::handshake::NODE_RESTART_V1;
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) = r.register_with_capabilities("new", vec![cap.into()]);
        let restart = |node: &str| {
            let mut request = req(node);
            request.command = Some(command_request::Command::NodeRestart(
                v1::NodeRestart::default(),
            ));
            request
        };
        let refused = r.send("old", restart("old")).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(
            format!("{refused:?}").contains("node.restart.v1"),
            "{refused:?}"
        );
        assert!(old_rx.try_recv().is_err());
        assert!(r.send("new", restart("new")).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    #[test]
    fn an_update_goes_only_to_a_node_that_offers_it_and_never_past_the_hub() {
        let r = Router::new();
        let cap = agora_protocol::handshake::NODE_UPDATE_V1;
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) = r.register_with_capabilities("new", vec![cap.into()]);
        let update = |node: &str, version: &str| {
            let mut request = req(node);
            request.command = Some(command_request::Command::NodeUpdate(v1::NodeUpdate {
                version: version.into(),
                ..Default::default()
            }));
            request
        };
        let refused = r.send("old", update("old", "0.0.1")).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(old_rx.try_recv().is_err());
        let ahead = r.send("new", update("new", "999.0.0")).err().unwrap();
        assert_eq!(ahead.code, ErrorCode::UpdateNotAvailable);
        assert!(new_rx.try_recv().is_err());
        assert!(r
            .send("new", update("new", env!("CARGO_PKG_VERSION")))
            .is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        // ADR-0019 Amendment C, C3 step 2: the update the hub let go ahead of it, still only to a node that offers updates.
        assert!(r.send_ahead("new", update("new", "999.0.0")).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        let refused = r.send_ahead("old", update("old", "999.0.0")).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(old_rx.try_recv().is_err());
    }

    #[test]
    fn a_workspace_clean_up_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) = r.register_with_capabilities("new", vec!["workspaces.v1".into()]);
        for c in [
            command_request::Command::WorkspacesList(v1::WorkspacesList::default()),
            command_request::Command::WorkspacesClean(v1::WorkspacesClean::default()),
        ] {
            let mut request = req("old");
            request.command = Some(c.clone());
            let refused = r.send("old", request).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
            assert!(
                format!("{refused:?}").contains("workspaces.v1"),
                "{refused:?}"
            );
            assert!(old_rx.try_recv().is_err());
            let mut request = req("new");
            request.command = Some(c);
            assert!(r.send("new", request).is_ok());
            assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        }
    }

    #[test]
    fn a_sign_in_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) =
            r.register_with_capabilities("new", vec!["agent.sign_in.v1".into()]);
        let mut request = req("old");
        request.command = Some(command_request::Command::AgentSignIn(
            v1::AgentSignIn::default(),
        ));
        let refused = r.send("old", request).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(old_rx.try_recv().is_err());
        let mut request = req("new");
        request.command = Some(command_request::Command::AgentSignIn(
            v1::AgentSignIn::default(),
        ));
        assert!(r.send("new", request).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    #[test]
    fn installing_an_agent_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) = r.register_with_capabilities("new", vec!["agents.install".into()]);
        for c in [
            command_request::Command::AgentPackageList(v1::AgentPackageList::default()),
            command_request::Command::AgentInstallPlan(v1::AgentInstallPlan::default()),
            command_request::Command::AgentInstall(v1::AgentInstall::default()),
        ] {
            let mut request = req("old");
            request.command = Some(c.clone());
            let refused = r.send("old", request).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
            assert!(
                format!("{refused:?}").contains("agents.install"),
                "{refused:?}"
            );
            assert!(old_rx.try_recv().is_err());
            let mut request = req("new");
            request.command = Some(c);
            assert!(r.send("new", request).is_ok());
            assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        }
    }

    /// ADR-0171: a new folder goes only to a node that offers `files.folder_create.v1`, a clone and its cancel only to one that offers
    /// `git.clone.v1`; neither capability stands in for the other.
    #[test]
    fn a_new_folder_and_a_clone_go_only_to_a_node_that_offers_them() {
        use agora_protocol::handshake::{FILES_FOLDER_CREATE_V1, GIT_CLONE_V1};
        let r = Router::new();
        let (_folders, mut folders_rx) =
            r.register_with_capabilities("folders", vec![FILES_FOLDER_CREATE_V1.into()]);
        let (_clones, mut clones_rx) =
            r.register_with_capabilities("clones", vec![GIT_CLONE_V1.into()]);
        for (c, needs, offers) in [
            (
                command_request::Command::FolderCreate(v1::FolderCreate::default()),
                FILES_FOLDER_CREATE_V1,
                "folders",
            ),
            (
                command_request::Command::RepoClone(v1::RepoClone::default()),
                GIT_CLONE_V1,
                "clones",
            ),
            (
                command_request::Command::RepoCloneCancel(v1::RepoCloneCancel::default()),
                GIT_CLONE_V1,
                "clones",
            ),
        ] {
            let other = if offers == "folders" {
                "clones"
            } else {
                "folders"
            };
            let mut request = req(other);
            request.command = Some(c.clone());
            let refused = r.send(other, request).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
            assert!(format!("{refused:?}").contains(needs), "{refused:?}");
            let mut request = req(offers);
            request.command = Some(c);
            assert!(r.send(offers, request).is_ok());
        }
        assert!(matches!(folders_rx.try_recv(), Ok(ToNode::Command { .. })));
        assert!(folders_rx.try_recv().is_err());
        assert!(matches!(clones_rx.try_recv(), Ok(ToNode::Command { .. })));
        assert!(matches!(clones_rx.try_recv(), Ok(ToNode::Command { .. })));
        assert!(clones_rx.try_recv().is_err());
    }

    #[test]
    fn pinned_enables_need_both_capabilities_on_the_current_link() {
        use agora_protocol::handshake::{FLOW_SHARED_V1, FLOW_SPECIALISTS_V1, FLOW_V1};
        let r = Router::new();
        for (base, shared) in [(FLOW_V1, false), (FLOW_SHARED_V1, true)] {
            for caps in [
                vec![base],
                vec![FLOW_SPECIALISTS_V1],
                vec![base, FLOW_SPECIALISTS_V1],
            ] {
                let supported = caps.len() == 2;
                let (_link, mut inbox) = r.register_with_capabilities(
                    "node",
                    caps.into_iter().map(String::from).collect(),
                );
                let mut request = req("node");
                let enable = v1::SpecialistFlowEnable {
                    expected_team_version: 3,
                    pins: vec![v1::SpecialistFlowBinding {
                        slot: "design".into(),
                        run_id: vec![8; 16],
                        role: Some(v1::SpecialistRevision { id: 1, revision: 2 }),
                    }],
                    ..Default::default()
                };
                request.command = Some(command_request::Command::SpecialistFlowEnable(
                    enable.clone(),
                ));
                let result = if shared {
                    r.send_shared_flow("node", request)
                } else {
                    r.send("node", request)
                };
                if supported {
                    assert!(result.is_ok());
                    let Ok(ToNode::Command { request, .. }) = inbox.try_recv() else {
                        panic!("missing enable")
                    };
                    assert_eq!(
                        request.command,
                        Some(command_request::Command::SpecialistFlowEnable(enable))
                    );
                } else {
                    assert_eq!(
                        result.err().unwrap().code,
                        ErrorCode::ProtocolCapabilityMissing
                    );
                    assert!(inbox.try_recv().is_err());
                }
            }
        }
    }

    /// ADR-0169 (t-6003 S3b-3c): the owner's flow on a machine's own board goes only to a machine that runs its flows (`flow.v1`);
    /// `flow.give.v1` or `flow.check.v1` alone does not stand in for it.
    #[test]
    fn a_flow_goes_only_to_a_node_that_runs_flows() {
        use agora_protocol::handshake::{FLOW_CHECK_V1, FLOW_GIVE_V1, FLOW_V1};
        let r = Router::new();
        let (_runs, mut runs_rx) = r.register_with_capabilities("runs", vec![FLOW_V1.into()]);
        let (_policy, mut policy_rx) =
            r.register_with_capabilities("policy", vec![FLOW_GIVE_V1.into(), FLOW_CHECK_V1.into()]);
        for c in [
            command_request::Command::FlowEnable(v1::FlowEnable::default()),
            command_request::Command::FlowStop(v1::FlowStop::default()),
        ] {
            let mut request = req("policy");
            request.command = Some(c.clone());
            let refused = r.send("policy", request).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
            assert!(format!("{refused:?}").contains(FLOW_V1), "{refused:?}");
            let mut request = req("runs");
            request.command = Some(c);
            assert!(r.send("runs", request).is_ok());
        }
        assert!(policy_rx.try_recv().is_err());
        assert!(matches!(runs_rx.try_recv(), Ok(ToNode::Command { .. })));
        assert!(matches!(runs_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    /// ADR-0163 (t-6186): the owner's edit of a card on a machine's own board goes only to a node that offers `board.stage.v1`; one that
    /// offers only its Review (`board.local_review.v1`) is refused before anything is sent.
    #[test]
    fn a_board_edit_goes_only_to_a_node_that_edits_its_own_board() {
        use agora_protocol::handshake::{BOARD_LOCAL_REVIEW_V1, BOARD_STAGE_V1};
        let r = Router::new();
        let (_edits, mut edits_rx) =
            r.register_with_capabilities("edits", vec![BOARD_STAGE_V1.into()]);
        let (_older, mut older_rx) =
            r.register_with_capabilities("older", vec![BOARD_LOCAL_REVIEW_V1.into()]);
        let edit = command_request::Command::BoardEdit(v1::BoardEdit {
            project_id: "p".into(),
            edit: Some(v1::board_edit::Edit::Create(v1::BoardTaskCreate {
                title: "next".into(),
                stage: v1::TaskStage::Todo as i32,
                ..Default::default()
            })),
        });
        let mut request = req("older");
        request.command = Some(edit.clone());
        let refused = r.send("older", request).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(
            format!("{refused:?}").contains(BOARD_STAGE_V1),
            "{refused:?}"
        );
        let mut request = req("edits");
        request.command = Some(edit);
        assert!(r.send("edits", request).is_ok());
        assert!(older_rx.try_recv().is_err());
        assert!(matches!(edits_rx.try_recv(), Ok(ToNode::Command { .. })));

        // t-6360: Edit::Finish requires `board.finish.v1` specifically, not only `board.stage.v1`.
        let (_finish, mut finish_rx) = r.register_with_capabilities(
            "finish",
            vec![agora_protocol::handshake::BOARD_FINISH_V1.into()],
        );
        let finish_edit = command_request::Command::BoardEdit(v1::BoardEdit {
            project_id: "p".into(),
            edit: Some(v1::board_edit::Edit::Finish(v1::BoardTaskFinish {
                task_id: "t-1".into(),
                target: v1::TaskFinishTarget::Done as i32,
                ..Default::default()
            })),
        });
        let mut req_edits = req("edits");
        req_edits.command = Some(finish_edit.clone());
        let refused = r.send("edits", req_edits).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(
            format!("{refused:?}").contains(agora_protocol::handshake::BOARD_FINISH_V1),
            "{refused:?}"
        );
        assert!(edits_rx.try_recv().is_err());

        let mut req_finish = req("finish");
        req_finish.command = Some(finish_edit);
        assert!(r.send("finish", req_finish).is_ok());
        assert!(matches!(finish_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    /// ADR-0163 Amendment B (step 4): a node that takes a finish only signed is sent one only with the window's signature, which reaches
    /// it unchanged; an unsigned one is refused here and nothing is sent. A node offering only `board.finish.v1` is sent either as it came.
    #[test]
    fn a_finish_goes_to_a_node_that_takes_it_only_signed_only_with_its_signature() {
        use agora_protocol::handshake::{BOARD_FINISH_SIGNED_V1, BOARD_FINISH_V1};
        let r = Router::new();
        let (_signed, mut signed_rx) = r.register_with_capabilities(
            "signed",
            vec![BOARD_FINISH_V1.into(), BOARD_FINISH_SIGNED_V1.into()],
        );
        let (_older, mut older_rx) =
            r.register_with_capabilities("older", vec![BOARD_FINISH_V1.into()]);
        let authorization = v1::DirectoryAuthorization {
            device_id: "dev-1".into(),
            nonce: "a".repeat(32),
            expires_at_ms: 9,
            signature: vec![7; 64],
        };
        let finish = |authorization: Option<v1::DirectoryAuthorization>| {
            let mut request = req("x");
            request.command = Some(command_request::Command::BoardEdit(v1::BoardEdit {
                project_id: "p".into(),
                edit: Some(v1::board_edit::Edit::Finish(v1::BoardTaskFinish {
                    task_id: "t-1".into(),
                    target: v1::TaskFinishTarget::Done as i32,
                    authorization,
                    ..Default::default()
                })),
            }));
            request
        };
        let sent = |rx: &mut mpsc::UnboundedReceiver<ToNode>| match rx.try_recv() {
            Ok(ToNode::Command { request, .. }) => match request.command {
                Some(command_request::Command::BoardEdit(v1::BoardEdit {
                    edit: Some(v1::board_edit::Edit::Finish(finish)),
                    ..
                })) => finish.authorization,
                other => panic!("{other:?}"),
            },
            _ => panic!("no command was sent"),
        };

        let refused = r.send("signed", finish(None)).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ApprovalSignatureInvalid);
        assert!(signed_rx.try_recv().is_err(), "nothing is sent unsigned");
        assert!(r
            .send("signed", finish(Some(authorization.clone())))
            .is_ok());
        assert_eq!(sent(&mut signed_rx), Some(authorization.clone()));

        assert!(r.send("older", finish(None)).is_ok());
        assert_eq!(sent(&mut older_rx), None);
        assert!(r.send("older", finish(Some(authorization.clone()))).is_ok());
        assert_eq!(sent(&mut older_rx), Some(authorization));
    }

    /// ADR-0172: a GitHub connect, its plan and its removal go only to a node that offers `github.gh_read.v1`.
    #[test]
    fn a_github_connect_goes_only_to_a_node_that_reads_through_gh() {
        use agora_protocol::handshake::GITHUB_GH_READ_V1;
        let r = Router::new();
        let (_gh, mut gh_rx) = r.register_with_capabilities("gh", vec![GITHUB_GH_READ_V1.into()]);
        let (_plain, mut plain_rx) = r.register_with_capabilities("plain", vec![]);
        for c in [
            command_request::Command::ProjectGithubConnectPlan(
                v1::ProjectGitHubConnectPlan::default(),
            ),
            command_request::Command::ProjectGithubConnect(v1::ProjectGitHubConnect::default()),
            command_request::Command::ProjectGithubDisconnect(
                v1::ProjectGitHubDisconnect::default(),
            ),
        ] {
            let mut request = req("plain");
            request.command = Some(c.clone());
            let refused = r.send("plain", request).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
            assert!(
                format!("{refused:?}").contains(GITHUB_GH_READ_V1),
                "{refused:?}"
            );
            let mut request = req("gh");
            request.command = Some(c);
            assert!(r.send("gh", request).is_ok());
        }
        for _ in 0..3 {
            assert!(matches!(gh_rx.try_recv(), Ok(ToNode::Command { .. })));
        }
        assert!(gh_rx.try_recv().is_err());
        assert!(plain_rx.try_recv().is_err());
    }

    /// ADR-0166: an agent's own updater goes only to a node that offers `agent.self_update.v1` (a node that runs it), never to one
    /// that only installs from its list.
    #[test]
    fn a_self_update_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register_with_capabilities("old", vec!["agents.install".into()]);
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec![agora_protocol::handshake::AGENT_SELF_UPDATE_V1.into()],
        );
        for c in [
            command_request::Command::AgentSelfUpdatePlan(v1::AgentSelfUpdatePlan::default()),
            command_request::Command::AgentSelfUpdate(v1::AgentSelfUpdate::default()),
        ] {
            let mut request = req("old");
            request.command = Some(c.clone());
            let refused = r.send("old", request).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
            assert!(
                format!("{refused:?}").contains("agent.self_update.v1"),
                "{refused:?}"
            );
            assert!(old_rx.try_recv().is_err());
            let mut request = req("new");
            request.command = Some(c);
            assert!(r.send("new", request).is_ok());
            assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        }
    }

    #[test]
    fn agent_versions_go_only_to_a_node_that_offers_the_query() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register_with_capabilities(
            "old",
            vec![agora_protocol::handshake::AGENT_SELF_UPDATE_V1.into()],
        );
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec![agora_protocol::handshake::AGENT_VERSIONS_V1.into()],
        );
        let versions = |node| {
            let mut request = req(node);
            request.command = Some(command_request::Command::AgentVersions(
                v1::AgentVersions {},
            ));
            request
        };
        assert_eq!(
            r.send("old", versions("old")).err().unwrap().code,
            ErrorCode::ProtocolCapabilityMissing
        );
        assert!(old_rx.try_recv().is_err());
        assert!(r.send("new", versions("new")).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    /// ADR-0067 Amendment A3 (t-6760): a signed turn on or off of a way in goes only to a node that offers `remote.access.v1`.
    #[test]
    fn remote_access_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register_with_capabilities("old", vec!["agents.install".into()]);
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec![agora_protocol::handshake::REMOTE_ACCESS_V1.into()],
        );
        let ask = |node| {
            let mut request = req(node);
            request.command = Some(command_request::Command::RemoteAccess(
                v1::RemoteAccess::default(),
            ));
            request
        };
        assert_eq!(
            r.send("old", ask("old")).err().unwrap().code,
            ErrorCode::ProtocolCapabilityMissing
        );
        assert!(old_rx.try_recv().is_err());
        assert!(r.send("new", ask("new")).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    /// ADR-0067 Amendment B: the public name of a proxy goes only to a node that offers `remote.proxy.v1`, not to one that turns only
    /// Tailscale access on or off.
    #[test]
    fn a_proxys_name_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) =
            r.register_with_capabilities("old", vec!["remote.access.v1".into()]);
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec![agora_protocol::handshake::REMOTE_PROXY_V1.into()],
        );
        let ask = |node| {
            let mut request = req(node);
            request.command = Some(command_request::Command::RemoteProxy(
                v1::RemoteProxy::default(),
            ));
            request
        };
        assert_eq!(
            r.send("old", ask("old")).err().unwrap().code,
            ErrorCode::ProtocolCapabilityMissing
        );
        assert!(old_rx.try_recv().is_err());
        assert!(r.send("new", ask("new")).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    /// ADR-0199 Amendment C and ADR-0125 Amendment E: a picture is asked, and the words of a Return are sent, only where the node offers it;
    /// a decision without words goes on as before.
    #[test]
    fn a_picture_and_a_returns_words_go_only_to_a_node_that_offers_them() {
        use command_request::Command as C;
        let r = Router::new();
        let review = agora_protocol::handshake::BOARD_LOCAL_REVIEW_V1;
        let (_old, mut old_rx) = r.register_with_capabilities("old", vec![review.into()]);
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec![
                review.into(),
                agora_protocol::handshake::CHAT_IMAGE_READ_V1.into(),
                agora_protocol::handshake::BOARD_REVIEW_NOTE_V1.into(),
            ],
        );
        let words = v1::LocalTaskReviewDecide {
            return_note: "Again, please.".into(),
            ..Default::default()
        };
        for command in [
            C::AgentImageRead(v1::AgentImageRead::default()),
            C::LocalTaskReviewDecide(words),
        ] {
            let ask = |node| {
                let mut request = req(node);
                request.command = Some(command.clone());
                request
            };
            assert_eq!(
                r.send("old", ask("old")).err().unwrap().code,
                ErrorCode::ProtocolCapabilityMissing
            );
            assert!(old_rx.try_recv().is_err());
            assert!(r.send("new", ask("new")).is_ok());
            assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        }
        let mut plain = req("old");
        plain.command = Some(C::LocalTaskReviewDecide(Default::default()));
        assert!(r.send("old", plain).is_ok());
        assert!(matches!(old_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    /// ADR-0170: a start grant, its end and the stop of what it started go only to a node that offers `agent.start_grant.v1`.
    #[test]
    fn a_start_grant_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register_with_capabilities("old", vec!["agents.install".into()]);
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec![agora_protocol::handshake::AGENT_START_GRANT_V1.into()],
        );
        for c in [
            command_request::Command::StartGrantSet(v1::StartGrantSet::default()),
            command_request::Command::StartGrantEnd(v1::StartGrantEnd::default()),
            command_request::Command::StartedAgentsStop(v1::StartedAgentsStop::default()),
        ] {
            let mut request = req("old");
            request.command = Some(c.clone());
            let refused = r.send("old", request).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
            assert!(
                format!("{refused:?}").contains("agent.start_grant.v1"),
                "{refused:?}"
            );
            assert!(old_rx.try_recv().is_err());
            let mut request = req("new");
            request.command = Some(c);
            assert!(r.send("new", request).is_ok());
            assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        }
    }

    #[test]
    fn a_resume_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) = r.register_with_capabilities("new", vec!["agent.resume".into()]);
        let resume = Some(command_request::Command::AgentResume(
            v1::AgentResume::default(),
        ));
        let mut request = req("old");
        request.command = resume.clone();
        let refused = r.send("old", request).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(old_rx.try_recv().is_err());
        let mut request = req("new");
        request.command = resume;
        assert!(r.send("new", request).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    /// ADR-0108: the hub passes a forget only to a node that offers `agent.forget.local`; an older one is never sent it.
    #[test]
    fn a_forget_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register_with_capabilities("old", vec!["agent.resume".into()]);
        let (_new, mut new_rx) =
            r.register_with_capabilities("new", vec!["agent.forget.local".into()]);
        let forget = Some(command_request::Command::AgentForget(v1::AgentForget {
            agent_id: "agent-3".into(),
        }));
        let mut request = req("");
        request.command = forget.clone();
        let refused = r.send("old", request.clone()).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(old_rx.try_recv().is_err());
        request.command = forget;
        assert!(r.send("new", request).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    #[test]
    fn a_start_with_launch_options_goes_only_to_a_node_that_knows_them() {
        let r = Router::new();
        let (_old, mut old_rx) =
            r.register_with_capabilities("old", vec!["workspace.directory".into()]);
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec!["workspace.directory".into(), "agent.launch_options".into()],
        );
        let launch = |options: Vec<String>| {
            let mut request = req("old");
            request.command = Some(command_request::Command::AgentLaunch(v1::AgentLaunch {
                launch_options: options,
                ..Default::default()
            }));
            request
        };
        let refused = r
            .send("old", launch(vec!["skip-permissions".into()]))
            .err()
            .unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(old_rx.try_recv().is_err());
        // Without options an older node still gets the start.
        assert!(r.send("old", launch(Vec::new())).is_ok());
        assert!(matches!(old_rx.try_recv(), Ok(ToNode::Command { .. })));
        assert!(r
            .send("new", launch(vec!["skip-permissions".into()]))
            .is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    #[test]
    fn an_account_list_and_a_launch_with_an_account_go_only_to_a_node_that_verifies_them() {
        // ADR-0134 decision 4 (M3.10): an older node would launch with the kind's account; it is refused instead.
        let r = Router::new();
        let (_old, mut old_rx) = r.register_with_capabilities(
            "old",
            vec!["workspace.directory".into(), "agent.launch_settings".into()],
        );
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec!["workspace.directory".into(), "agent.accounts".into()],
        );
        let launch = |node: &str, account: &str| {
            let mut request = req(node);
            request.request_id = format!("launch-{account}");
            request.command = Some(command_request::Command::AgentLaunch(v1::AgentLaunch {
                account_id: account.into(),
                ..Default::default()
            }));
            request
        };
        let list = |node: &str| {
            let mut request = req(node);
            request.request_id = "list".into();
            request.command = Some(command_request::Command::AgentAccounts(v1::AgentAccounts {
                kind: "codex".into(),
                ..Default::default()
            }));
            request
        };
        for account in ["acct-0123456789abcdef", "none"] {
            let refused = r.send("old", launch("old", account)).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        }
        assert_eq!(
            r.send("old", list("old")).err().unwrap().code,
            ErrorCode::ProtocolCapabilityMissing
        );
        assert!(old_rx.try_recv().is_err());
        // Without an account an older node still gets the launch; the node that offers it gets both.
        assert!(r.send("old", launch("old", "")).is_ok());
        assert!(matches!(old_rx.try_recv(), Ok(ToNode::Command { .. })));
        assert!(r.send("new", launch("new", "none")).is_ok());
        assert!(r.send("new", list("new")).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    #[test]
    fn a_picked_conversation_and_its_list_go_only_to_a_node_that_verifies_them() {
        // ADR-0154: an older node would start a new conversation instead of the one picked: refused, never sent.
        let r = Router::new();
        let (_old, mut old_rx) = r.register_with_capabilities(
            "old",
            vec!["workspace.directory".into(), "agent.accounts".into()],
        );
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec!["workspace.directory".into(), "agent.sessions.v1".into()],
        );
        let launch = |node: &str, session: &str| {
            let mut request = req(node);
            request.command = Some(command_request::Command::AgentLaunch(v1::AgentLaunch {
                resume_session_id: session.into(),
                ..Default::default()
            }));
            request
        };
        let list = |node: &str| {
            let mut request = req(node);
            request.command = Some(command_request::Command::AgentSessions(v1::AgentSessions {
                kind: "claude-code".into(),
                path: "/w".into(),
                ..Default::default()
            }));
            request
        };
        for request in [launch("old", "s-1"), list("old")] {
            let refused = r.send("old", request).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        }
        assert!(old_rx.try_recv().is_err());
        assert!(r.send("old", launch("old", "")).is_ok());
        assert!(matches!(old_rx.try_recv(), Ok(ToNode::Command { .. })));
        assert!(r.send("new", launch("new", "s-1")).is_ok());
        assert!(r.send("new", list("new")).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    #[test]
    fn a_start_with_settings_goes_only_to_a_node_that_verifies_them() {
        // ADR-0066: an older node (with or without `agent.launch_options`) is refused, never sent a start whose model it would drop.
        let r = Router::new();
        let (_old, mut old_rx) = r.register_with_capabilities(
            "old",
            vec!["workspace.directory".into(), "agent.launch_options".into()],
        );
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec!["workspace.directory".into(), "agent.launch_settings".into()],
        );
        let setting = vec![v1::LaunchSetting {
            id: "model".into(),
            value: "gpt-6.1-sol".into(),
        }];
        let launch = |settings: Vec<v1::LaunchSetting>| {
            let mut request = req("old");
            request.command = Some(command_request::Command::AgentLaunch(v1::AgentLaunch {
                settings,
                ..Default::default()
            }));
            request
        };
        let refused = r.send("old", launch(setting.clone())).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert!(old_rx.try_recv().is_err());
        let mut start = req("old");
        start.command = Some(command_request::Command::AgentStart(v1::AgentStart {
            settings: setting.clone(),
            ..Default::default()
        }));
        assert!(r.send("old", start).is_err());
        // Without settings an older node still gets the launch; a node that offers the capability gets one with them.
        assert!(r.send("old", launch(Vec::new())).is_ok());
        assert!(matches!(old_rx.try_recv(), Ok(ToNode::Command { .. })));
        assert!(r.send("new", launch(setting)).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    #[test]
    fn a_mode_or_model_switch_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec!["agent.set_mode".into(), "agent.set_model".into()],
        );
        for (command, cap) in [
            (
                command_request::Command::AgentSetMode(v1::AgentSetMode::default()),
                "agent.set_mode",
            ),
            (
                command_request::Command::AgentSetModel(v1::AgentSetModel::default()),
                "agent.set_model",
            ),
        ] {
            let mut request = req("old");
            request.command = Some(command);
            let refused = r.send("old", request.clone()).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
            assert_eq!(
                refused.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(cap.into()))
            );
            assert!(old_rx.try_recv().is_err());
            assert!(r.send("new", request).is_ok());
            assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        }
    }

    /// ADR-0090: the hub forwards each of the two commands only to a node that offers its capability, and refuses it for any other.
    #[test]
    fn a_config_or_cancel_turn_command_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec!["agent.set_config".into(), "agent.cancel_turn".into()],
        );
        for (command, cap) in [
            (
                command_request::Command::AgentSetConfig(v1::AgentSetConfig::default()),
                "agent.set_config",
            ),
            (
                command_request::Command::AgentCancelTurn(v1::AgentCancelTurn::default()),
                "agent.cancel_turn",
            ),
        ] {
            let mut request = req("old");
            request.command = Some(command);
            let refused = r.send("old", request.clone()).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
            assert_eq!(
                refused.params.get("capability"),
                Some(&agora_protocol::ParamValue::Str(cap.into()))
            );
            assert!(old_rx.try_recv().is_err());
            assert!(r.send("new", request).is_ok());
            assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        }
    }

    /// ADR-0210: the four commands of a pause go only to a node that offers `agents.pause.v1`; there is no fallback to single stops.
    #[test]
    fn a_pause_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) =
            r.register_with_capabilities("new", vec!["agents.pause.v1".into()]);
        use command_request::Command as C;
        for command in [
            C::AgentsPausePreview(v1::AgentsPausePreview::default()),
            C::AgentsPause(v1::AgentsPause::default()),
            C::AgentsPauseChange(v1::AgentsPauseChange::default()),
            C::AgentsResume(v1::AgentsResume::default()),
        ] {
            let mut request = req("old");
            request.command = Some(command);
            let refused = r.send("old", request.clone()).err().unwrap();
            assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
            assert!(old_rx.try_recv().is_err());
            assert!(r.send("new", request).is_ok());
            assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        }
    }

    /// ADR-0095: a dispatch goes only to a node that offers `task.dispatch`; to any other the hub refuses it and forwards nothing.
    #[test]
    fn a_task_dispatch_goes_only_to_a_node_that_offers_it() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) = r.register_with_capabilities("new", vec!["task.dispatch".into()]);
        let mut request = req("old");
        request.command = Some(command_request::Command::TaskDispatch(
            v1::TaskDispatch::default(),
        ));
        let refused = r.send("old", request.clone()).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ProtocolCapabilityMissing);
        assert_eq!(
            refused.params.get("capability"),
            Some(&agora_protocol::ParamValue::Str("task.dispatch".into()))
        );
        assert!(old_rx.try_recv().is_err());
        assert!(r.send("new", request).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    #[test]
    fn directory_commands_require_the_negotiated_capability_without_a_legacy_fallback() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) =
            r.register_with_capabilities("new", vec!["workspace.directory".into()]);
        for command in [
            command_request::Command::DirectoryInspect(v1::DirectoryInspect::default()),
            command_request::Command::AgentLaunch(v1::AgentLaunch::default()),
            command_request::Command::WorkspaceQuery(v1::WorkspaceQuery::default()),
        ] {
            let mut request = req("old");
            request.command = Some(command);
            assert!(
                matches!(r.send("old", request.clone()), Err(e) if e.code == ErrorCode::ProtocolCapabilityMissing)
            );
            assert!(old_rx.try_recv().is_err());
            assert!(r.send("new", request).is_ok());
            assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
        }
        assert!(
            r.send("old", req("old")).is_ok(),
            "legacy requests still work"
        );
    }

    #[test]
    fn a_handoff_delivery_goes_only_to_a_node_with_the_capability() {
        let r = Router::new();
        let (_old, mut old_rx) = r.register("old");
        let (_new, mut new_rx) = r.register_with_capabilities(
            "new",
            vec![agora_protocol::handshake::TASK_HANDOFF_V1.into()],
        );
        let mut request = req("old");
        request.command = Some(command_request::Command::DeliverTaskHandoff(
            v1::DeliverTaskHandoff::default(),
        ));
        assert!(
            matches!(r.send("old", request.clone()), Err(e) if e.code == ErrorCode::ProtocolCapabilityMissing
                && e.to_info().params["capability"].value
                    == Some(v1::param_value::Value::Str(agora_protocol::handshake::TASK_HANDOFF_V1.into())))
        );
        assert!(old_rx.try_recv().is_err());
        assert!(r.send("new", request).is_ok());
        assert!(matches!(new_rx.try_recv(), Ok(ToNode::Command { .. })));
    }

    #[tokio::test]
    async fn a_command_reaches_the_registered_node_under_a_hub_id_and_the_answer_returns() {
        let r = Router::new();
        let (_reg, mut rx) = r.register("laptop");
        let answer = r.send("laptop", req("laptop")).unwrap();
        let Some(ToNode::Command { request, reply, .. }) = rx.recv().await else {
            panic!("expected a command");
        };
        assert_ne!(request.request_id, "client-1");
        assert_eq!(request.idempotency_key, "k", "passed through");
        assert_eq!(request.target_node, "", "the node does not need it");
        reply
            .send(v1::CommandResponse {
                request_id: request.request_id.clone(),
                result: None,
            })
            .unwrap();
        assert_eq!(answer.await.unwrap().request_id, request.request_id);
    }

    #[tokio::test]
    async fn a_join_offer_is_captured_on_the_link_that_holds_its_answer() {
        let router = Router::new();
        let (old, mut commands) = router.register_with_capabilities(
            "n",
            vec![agora_protocol::handshake::BOARD_JOIN_REPEAT_V1.into()],
        );
        let (answer, repeat) = router
            .send_with_capability(
                "n",
                req("n"),
                agora_protocol::handshake::BOARD_JOIN_REPEAT_V1,
            )
            .unwrap();
        let Some(ToNode::Command { request, reply, .. }) = commands.recv().await else {
            panic!("expected a command");
        };
        reply
            .send(v1::CommandResponse {
                request_id: request.request_id,
                result: None,
            })
            .unwrap();
        drop(old);
        let (_replacement, _commands) = router.register("n");
        assert!(!router.has_capability("n", agora_protocol::handshake::BOARD_JOIN_REPEAT_V1));
        assert!(repeat, "the answer keeps the asked link's offer");
        assert!(answer.await.is_ok(), "the answer was already in flight");
    }

    #[test]
    fn two_requests_never_share_an_id_and_an_unknown_or_gone_node_is_offline() {
        let r = Router::new();
        let (reg, _rx) = r.register("a");
        drop(r.send("a", req("a")).unwrap());
        assert!(matches!(r.send("b", req("b")), Err(e) if e.code == ErrorCode::NodeOffline));
        drop(reg);
        assert!(!r.is_connected("a"));
        assert!(r.send("a", req("a")).is_err());
    }

    #[test]
    fn a_nodes_queued_commands_are_counted_until_its_connection_takes_them_or_ends() {
        // `GET /api/metrics` (R8): commands waiting for a node that does not read its connection are counted, per connection.
        let r = Router::new();
        let (a, mut rx_a) = r.register("a");
        let (_b, _rx_b) = r.register("b");
        let _keep: Vec<_> = (0..3)
            .map(|i| r.send("a", req(&format!("a{i}"))).unwrap())
            .collect();
        let _keep_b = r.send("b", req("b")).unwrap();
        assert_eq!(r.node_load(), (4, 0));
        // The connection's loop takes one and counts it as written and waiting for its answer (server.rs does this).
        let load = a.load();
        assert!(matches!(rx_a.try_recv(), Ok(ToNode::Command { .. })));
        load.queued.fetch_sub(1, Ordering::Relaxed);
        load.unanswered.store(1, Ordering::Relaxed);
        assert_eq!(r.node_load(), (3, 1));
        // A connection that ends stops counting at once, whatever it still held; a refused send is not counted.
        drop(a);
        assert_eq!(r.node_load(), (1, 0));
        drop(rx_a);
        assert!(r.send("a", req("late")).is_err());
        assert_eq!(r.node_load(), (1, 0));
    }

    #[test]
    fn a_node_that_does_not_take_its_commands_refuses_more_than_the_queue_holds() {
        // R5: a node whose connection is not written to (its loop waits on a write) stops piling up commands at NODE_QUEUE_MAX;
        // the refused one was never queued, so retrying is safe, and taking one makes room again.
        let r = Router::new();
        let (a, mut rx) = r.register("a");
        let _keep: Vec<_> = (0..NODE_QUEUE_MAX)
            .map(|i| r.send("a", req(&format!("q{i}"))).unwrap())
            .collect();
        let refused = r.send("a", req("one-too-many")).unwrap_err();
        assert_eq!(refused.code, ErrorCode::NodeResourceLimit);
        assert_eq!(r.node_load(), (NODE_QUEUE_MAX, 0));
        assert!(matches!(rx.try_recv(), Ok(ToNode::Command { .. })));
        a.load().queued.fetch_sub(1, Ordering::Relaxed);
        assert!(r.send("a", req("again")).is_ok());
        // Another node is not held up by this one.
        let (_b, _rx_b) = r.register("b");
        assert!(r.send("b", req("b")).is_ok());
    }

    #[test]
    fn an_old_connection_ending_does_not_unregister_its_replacement() {
        let r = Router::new();
        let (old, _rx1) = r.register("a");
        let (_new, _rx2) = r.register("a");
        drop(old);
        assert!(r.is_connected("a"));
    }

    /// ADR-0100 Amendment A: a window's repaint goes to the node behind the terminal it watches on that stream, only where the node's
    /// link agreed `terminal.repaint.v1`, and one at a time per relay until the link writes it; a chat stream, a stream that watches
    /// nothing, and an older node get nothing.
    #[test]
    fn a_repaint_reaches_only_a_node_that_agreed_and_one_at_a_time() {
        let word = agora_protocol::handshake::TERMINAL_REPAINT_V1;
        let r = Router::new();
        let (_new, mut new_rx) = r.register_with_capabilities("new", vec![word.into()]);
        let (_old, mut old_rx) = r.register("old");
        let (client, _frames) = r.client();
        let watched = r.open_relay("new", &client, 3, Some("t1"));
        r.open_relay("new", &client, 5, None);
        r.open_relay("old", &client, 7, Some("t2"));

        client.repaint(3);
        client.repaint(3);
        let Ok(ToNode::Repaint { stream, queued }) = new_rx.try_recv() else {
            panic!("a repaint for the watched terminal");
        };
        assert_eq!(stream, watched);
        assert!(new_rx.try_recv().is_err(), "one at a time");
        // Written on the link: the next one goes.
        queued.store(false, Ordering::Release);
        client.repaint(3);
        assert!(
            matches!(new_rx.try_recv(), Ok(ToNode::Repaint { stream, .. }) if stream == watched)
        );

        client.repaint(5);
        client.repaint(9);
        assert!(new_rx.try_recv().is_err(), "a chat or nothing watched");
        client.repaint(7);
        assert!(old_rx.try_recv().is_err(), "an older node");
    }

    #[test]
    fn relays_of_a_replaced_connection_end_when_the_node_reconnects() {
        let r = Router::new();
        let (old, _rx1) = r.register("n");
        let (client, _frames) = r.client();
        r.open_relay("n", &client, 9, None);
        // The new connection never writes on the old one's streams: the client is told at once and resubscribes.
        let (new, _rx2) = r.register("n");
        assert_eq!(client.take_closed(), vec![9]);
        let s = r.open_relay("n", &client, 11, None);
        assert!(!old.end(), "replaced");
        assert!(r.is_connected("n"));
        assert!(client.take_closed().is_empty(), "the new relay lives on");
        r.relay_frame("n", s, 0, vec![1]);
        assert!(new.end(), "current");
        assert_eq!(client.take_closed(), vec![11]);
    }

    #[test]
    fn terminal_frames_reach_the_client_and_a_slow_client_loses_its_relay() {
        let r = Router::new();
        let (_reg, mut node_rx) = r.register("n");
        let (client, frames) = r.client();
        let stream = r.open_relay("n", &client, 7, None);
        r.relay_frame("n", stream, 1, b"snap".to_vec());
        let f = frames.try_recv().unwrap();
        assert_eq!(
            (f.stream, f.kind, f.payload.as_slice()),
            (7, 1, &b"snap"[..])
        );
        // Never reading: the queue fills, the relay ends on both sides.
        for _ in 0..(RELAY_QUEUE + 1) {
            r.relay_frame("n", stream, 0, vec![0]);
        }
        assert_eq!(client.take_closed(), vec![7]);
        assert!(matches!(node_rx.try_recv(), Ok(ToNode::Close { stream: s }) if s == stream));
        // Frames for a relay that is gone are ignored.
        r.relay_frame("n", stream, 0, vec![0]);
    }

    #[test]
    fn only_terminal_relays_count_for_the_terminal_metrics() {
        // #574 review: `GET /api/metrics` counts the bytes of terminal frames that reached a window and the terminal relays let go;
        // a chat relay (snapshot, events) and a frame that was not delivered count for neither.
        let r = Router::new();
        let (_reg, _node_rx) = r.register("n");
        let (client, frames) = r.client();
        let chat = r.open_relay("n", &client, 5, None);
        let term = r.open_relay("n", &client, 6, Some("t-1"));
        r.relay_frame("n", chat, 10, vec![7; 4104]);
        r.relay_frame("n", chat, 11, vec![7; 30]);
        r.relay_frame("n", term, 1, b"snap".to_vec());
        r.relay_frame("n", term, 0, vec![1, 2, 3, 4]);
        while frames.try_recv().is_some() {}
        assert_eq!(r.terminal_bytes(), 8);
        assert_eq!(r.relays_dropped(), 0);

        // A chat relay whose window does not keep up is let go, but is not a terminal relay dropped.
        for _ in 0..=RELAY_QUEUE {
            r.relay_frame("n", chat, 11, vec![0; 3]);
        }
        assert_eq!(client.take_closed(), vec![5]);
        assert_eq!((r.terminal_bytes(), r.relays_dropped()), (8, 0));
        while frames.try_recv().is_some() {}

        // A terminal relay that does not keep up: RELAY_QUEUE frames of 2 bytes reach the queue, the next one ends the relay, and
        // what waited for it is dropped unread (the window subscribes again for a snapshot), so it never counts as delivered.
        for _ in 0..=RELAY_QUEUE {
            r.relay_frame("n", term, 0, vec![0; 2]);
        }
        assert_eq!(client.take_closed(), vec![6]);
        assert_eq!(r.relays_dropped(), 1);
        assert_eq!(r.terminal_bytes(), 8);
        assert!(frames.try_recv().is_none());
    }

    /// ADR-0022 "input beats output" (`docs/design/performance.md`, "Many panes in a real browser"): five terminals of one window
    /// fill its queue; a frame of a sixth, quiet one (a key's echo) takes the room of the terminal furthest behind, which is the one
    /// let go, and comes out after one frame of each other terminal, not after their whole backlog.
    #[test]
    fn a_quiet_terminal_keeps_its_relay_and_its_turn_while_others_flood_the_window() {
        let r = Router::new();
        let (_reg, mut node_rx) = r.register("n");
        let (client, frames) = r.client();
        let floods: Vec<u32> = (1..=5)
            .map(|i| r.open_relay("n", &client, i, Some(&format!("t{i}"))))
            .collect();
        let quiet = r.open_relay("n", &client, 6, Some("t6"));
        // The first terminal is furthest behind by one frame.
        r.relay_frame("n", floods[0], 0, vec![1]);
        for k in 0..RELAY_QUEUE - 1 {
            r.relay_frame("n", floods[k % 5], 0, vec![1]);
        }
        assert!(client.take_closed().is_empty());
        r.relay_frame("n", quiet, 0, b"echo".to_vec());
        assert_eq!(
            client.take_closed(),
            vec![1],
            "the terminal furthest behind is let go"
        );
        assert!(matches!(node_rx.try_recv(), Ok(ToNode::Close { stream: s }) if s == floods[0]));
        let order: Vec<u32> = std::iter::from_fn(|| frames.try_recv())
            .take(5)
            .map(|f| f.stream)
            .collect();
        assert_eq!(
            order,
            vec![2, 3, 4, 5, 6],
            "one frame of each other terminal, then the echo"
        );
        // The quiet terminal still has its relay.
        r.relay_frame("n", quiet, 0, b"more".to_vec());
        assert!(client.take_closed().is_empty());
    }

    /// ADR-0139: a paced window may not have taken a relay's frames when the node closes it; they are dropped as its close is taken, so
    /// no frame of the old relay follows the close or reaches the window's new subscription on the same stream.
    #[test]
    fn frames_still_waiting_for_a_closed_relay_go_with_its_close() {
        let r = Router::new();
        let (_reg, _node_rx) = r.register("n");
        let (client, frames) = r.client();
        let gone = r.open_relay("n", &client, 4, Some("t4"));
        let kept = r.open_relay("n", &client, 5, Some("t5"));
        r.relay_frame("n", gone, 0, b"old".to_vec());
        r.relay_frame("n", kept, 0, b"keep".to_vec());
        r.relay_frame("n", gone, agora_protocol::frame::STREAM_CLOSE, Vec::new());
        assert_eq!(client.take_closed(), vec![4]);
        let left: Vec<u32> = std::iter::from_fn(|| frames.try_recv())
            .map(|f| f.stream)
            .collect();
        assert_eq!(left, vec![5]);
        assert_eq!(
            r.terminal_bytes(),
            4,
            "the dropped frame is not counted as delivered"
        );
    }

    /// The frames of a relay that already ended (a terminal's last output and its exit) are never the ones dropped for room: the
    /// window still needs its exit. The longest live relay is let go instead.
    #[test]
    fn an_ended_terminals_last_frames_are_never_dropped_for_room() {
        let r = Router::new();
        let (_reg, _node_rx) = r.register("n");
        let (client, frames) = r.client();
        let ended = r.open_relay("n", &client, 1, Some("t1"));
        let busy = r.open_relay("n", &client, 2, Some("t2"));
        let quiet = r.open_relay("n", &client, 3, Some("t3"));
        // The ended terminal holds more frames than any other, its exit last; the busy one fills the rest of the queue.
        let held = RELAY_QUEUE / 2 + 10;
        for _ in 0..held {
            r.relay_frame("n", ended, 0, vec![1]);
        }
        r.relay_frame("n", ended, 3, Vec::new());
        for _ in 0..RELAY_QUEUE - held - 1 {
            r.relay_frame("n", busy, 0, vec![1]);
        }
        assert!(client.take_closed().is_empty());
        r.relay_frame("n", quiet, 0, b"echo".to_vec());
        assert_eq!(
            client.take_closed(),
            vec![2],
            "the live terminal furthest behind, not the ended one"
        );
        let all: Vec<RelayFrame> = std::iter::from_fn(|| frames.try_recv()).collect();
        assert!(
            all.iter().any(|f| f.stream == 1 && f.kind == 3),
            "the exit is still delivered"
        );
        assert!(all.iter().any(|f| f.stream == 3), "the echo is delivered");
    }

    #[test]
    fn f373_terminal_bytes_do_not_wrap_after_the_counter_saturates() {
        let r = Router::new();
        r.terminal_bytes.store(u64::MAX, Ordering::Relaxed);
        let (_reg, _node_rx) = r.register("n");
        let (client, _frames) = r.client();
        let stream = r.open_relay("n", &client, 1, Some("terminal"));
        r.relay_frame("n", stream, 0, vec![1]);
        assert_eq!(r.terminal_bytes(), u64::MAX);
    }

    #[test]
    fn terminal_bytes_still_reach_the_counter_maximum() {
        let r = Router::new();
        r.terminal_bytes.store(u64::MAX - 1, Ordering::Relaxed);
        let (_reg, _node_rx) = r.register("n");
        let (client, _frames) = r.client();
        let stream = r.open_relay("n", &client, 1, Some("terminal"));
        r.relay_frame("n", stream, 0, vec![1]);
        assert_eq!(r.terminal_bytes(), u64::MAX);
    }

    #[test]
    fn f374_dropped_terminal_relays_do_not_wrap_after_the_counter_saturates() {
        let r = Router::new();
        r.relays_dropped.store(u64::MAX, Ordering::Relaxed);
        let (_reg, _node_rx) = r.register("n");
        let (client, _frames) = r.client();
        let stream = r.open_relay("n", &client, 1, Some("terminal"));
        for _ in 0..=RELAY_QUEUE {
            r.relay_frame("n", stream, 0, vec![1]);
        }
        assert_eq!(r.relays_dropped(), u64::MAX);
    }

    #[test]
    fn dropped_terminal_relays_still_reach_the_counter_maximum() {
        let r = Router::new();
        r.relays_dropped.store(u64::MAX - 1, Ordering::Relaxed);
        let (_reg, _node_rx) = r.register("n");
        let (client, _frames) = r.client();
        let stream = r.open_relay("n", &client, 1, Some("terminal"));
        for _ in 0..=RELAY_QUEUE {
            r.relay_frame("n", stream, 0, vec![1]);
        }
        assert_eq!(r.relays_dropped(), u64::MAX);
    }

    #[test]
    fn verifies_f373_terminal_byte_saturation_for_single_multi_and_empty_payloads() {
        for (starting, payload, expected) in [
            (u64::MAX, vec![1], u64::MAX),
            (u64::MAX - 2, vec![1, 2, 3], u64::MAX),
            (17, Vec::new(), 17),
        ] {
            let r = Router::new();
            r.terminal_bytes.store(starting, Ordering::Relaxed);
            let (_reg, _node_rx) = r.register("n");
            let (client, _frames) = r.client();
            let stream = r.open_relay("n", &client, 1, Some("terminal"));
            r.relay_frame("n", stream, 0, payload);
            assert_eq!(r.terminal_bytes(), expected);
        }
    }

    #[test]
    fn verifies_f374_drop_saturation_for_max_near_max_and_non_terminal_relays() {
        for (starting, terminal, expected) in [
            (u64::MAX, Some("terminal"), u64::MAX),
            (u64::MAX - 1, Some("terminal"), u64::MAX),
            (9, None, 9),
        ] {
            let r = Router::new();
            r.relays_dropped.store(starting, Ordering::Relaxed);
            let (_reg, _node_rx) = r.register("n");
            let (client, _frames) = r.client();
            let stream = r.open_relay("n", &client, 1, terminal);
            for _ in 0..=RELAY_QUEUE {
                r.relay_frame("n", stream, 0, vec![1]);
            }
            assert_eq!(r.relays_dropped(), expected);
        }
    }

    #[test]
    fn f376_dynamic_stream_ids_never_wrap_into_reserved_streams() {
        let control = Router::new();
        let (_reg, _node_rx) = control.register("n");
        let (client, _frames) = control.client();
        control.next_stream.store(u32::MAX - 1, Ordering::Relaxed);
        assert_eq!(control.open_relay("n", &client, 1, None), u32::MAX - 1);
        assert_eq!(control.open_relay("n", &client, 2, None), u32::MAX);
        println!("CONTROL OK");

        let target = Router::new();
        let (_reg, _node_rx) = target.register("n");
        let (client, _frames) = target.client();
        target.next_stream.store(u32::MAX, Ordering::Relaxed);
        assert_eq!(target.open_relay("n", &client, 1, None), u32::MAX);
        let actual = target.open_relay("n", &client, 2, None);
        let expected = agora_protocol::frame::FIRST_DYNAMIC_STREAM;
        println!("EXPECTED: {expected}");
        println!("ACTUAL: {actual}");
        if actual == expected {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, expected);
    }

    #[test]
    fn verifies_f376_dynamic_stream_allocation_boundaries() {
        let r = Router::new();
        let (_reg, _node_rx) = r.register("n");
        let (client, _frames) = r.client();
        let first = agora_protocol::frame::FIRST_DYNAMIC_STREAM;

        r.next_stream.store(0, Ordering::Relaxed);
        assert_eq!(r.open_relay("n", &client, 1, None), first);

        r.next_stream.store(u32::MAX, Ordering::Relaxed);
        assert_eq!(r.open_relay("n", &client, 2, None), u32::MAX);
        assert_eq!(r.open_relay("n", &client, 3, None), first + 1);

        r.next_stream.store(first, Ordering::Relaxed);
        assert_eq!(r.open_relay("n", &client, 4, None), first + 2);
        println!("FIX VERIFIED");
    }

    #[test]
    fn f377_a_wrapped_connection_id_cannot_let_an_old_registration_end_its_replacement() {
        let control = Router::new();
        let (old, _old_rx) = control.register("n");
        let (_current, _current_rx) = control.register("n");
        drop(old);
        assert!(control.is_connected("n"));
        println!("CONTROL OK");

        let target = Router::new();
        let (old, _old_rx) = target.register("n");
        target.next.store(u64::MAX, Ordering::Relaxed);
        let (_at_max, _max_rx) = target.register("n");
        let (_current, _current_rx) = target.register("n");
        drop(old);
        let actual = target.is_connected("n");
        println!("EXPECTED: true");
        println!("ACTUAL: {actual}");
        if actual {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual);
    }

    #[test]
    fn verifies_f377_registration_ownership_is_unique_across_boundaries() {
        let ordinary = Router::new();
        let (old, _old_rx) = ordinary.register("n");
        let (_current, _current_rx) = ordinary.register("n");
        drop(old);
        assert!(ordinary.is_connected("n"));

        let wrapped = Router::new();
        let (old, _old_rx) = wrapped.register("n");
        wrapped.next.store(u64::MAX, Ordering::Relaxed);
        let (_at_max, _max_rx) = wrapped.register("n");
        let (_current, _current_rx) = wrapped.register("n");
        drop(old);
        assert!(wrapped.is_connected("n"));

        let reordered = Router::new();
        let (oldest, _oldest_rx) = reordered.register("n");
        let (older, _older_rx) = reordered.register("n");
        let (_current, _current_rx) = reordered.register("n");
        drop(older);
        drop(oldest);
        assert!(reordered.is_connected("n"));
        println!("FIX VERIFIED");
    }

    #[test]
    fn f378_a_wrapped_client_id_cannot_let_an_old_client_close_its_replacements_relay() {
        let control = Router::new();
        let (_reg, _node_rx) = control.register("n");
        let (old, _old_frames) = control.client();
        let (current, current_frames) = control.client();
        let stream = control.open_relay("n", &current, 1, None);
        drop(old);
        control.relay_frame("n", stream, 0, vec![1]);
        assert!(current_frames.try_recv().is_some());
        println!("CONTROL OK");

        let target = Router::new();
        let (_reg, _node_rx) = target.register("n");
        target.next.store(0, Ordering::Relaxed);
        let (old, _old_frames) = target.client();
        target.next.store(u64::MAX, Ordering::Relaxed);
        let (_at_max, _max_frames) = target.client();
        let (current, current_frames) = target.client();
        let stream = target.open_relay("n", &current, 1, None);
        drop(old);
        target.relay_frame("n", stream, 0, vec![1]);
        let actual = current_frames.try_recv().is_some();
        println!("EXPECTED: true");
        println!("ACTUAL: {actual}");
        if actual {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(actual);
    }

    #[test]
    fn verifies_f378_client_ownership_cannot_alias() {
        let relay_survives_old_client = |force_boundary: bool, close_one: bool| {
            let r = Router::new();
            let (_reg, _node_rx) = r.register("n");
            let (old, _old_frames) = r.client();
            let old_stream = r.open_relay("n", &old, 7, None);
            if force_boundary {
                r.next.store(u64::MAX, Ordering::Relaxed);
                let (_boundary, _boundary_frames) = r.client();
            }
            let (current, frames) = r.client();
            let current_stream = r.open_relay("n", &current, 8, None);
            if close_one {
                old.close(7);
            } else {
                drop(old);
            }
            r.relay_frame("n", current_stream, 0, vec![1]);
            assert!(frames.try_recv().is_some());
            assert!(!r
                .relays
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains_key(&("n".to_string(), old_stream)));
        };

        relay_survives_old_client(false, false);
        relay_survives_old_client(true, false);
        relay_survives_old_client(true, true);
        println!("FIX VERIFIED");
    }

    #[test]
    fn f379_request_ids_remain_fresh_when_the_u64_sequence_wraps() {
        let r = Router::new();
        let (_reg, mut node_rx) = r.register("n");
        r.next.store(10, Ordering::Relaxed);
        let _first_reply = r.send("n", req("n")).unwrap();
        let first = match node_rx.try_recv().unwrap() {
            ToNode::Command { request, .. } => request.request_id,
            _ => panic!("not a command"),
        };
        let _control_reply = r.send("n", req("n")).unwrap();
        let control = match node_rx.try_recv().unwrap() {
            ToNode::Command { request, .. } => request.request_id,
            _ => panic!("not a command"),
        };
        assert_ne!(first, control);
        println!("CONTROL OK");

        r.next.store(0, Ordering::Relaxed);
        let _baseline_reply = r.send("n", req("n")).unwrap();
        let baseline = match node_rx.try_recv().unwrap() {
            ToNode::Command { request, .. } => request.request_id,
            _ => panic!("not a command"),
        };
        r.next.store(u64::MAX, Ordering::Relaxed);
        let _at_max_reply = r.send("n", req("n")).unwrap();
        let _ = node_rx.try_recv().unwrap();
        let _wrapped_reply = r.send("n", req("n")).unwrap();
        let actual = match node_rx.try_recv().unwrap() {
            ToNode::Command { request, .. } => request.request_id,
            _ => panic!("not a command"),
        };
        println!("EXPECTED: a request id different from {baseline}");
        println!("ACTUAL: {actual}");
        if actual != baseline {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_ne!(actual, baseline);
    }

    #[test]
    fn verifies_f379_request_ids_are_unique_across_sequence_epochs() {
        let r = Router::new();
        let (_reg, mut node_rx) = r.register("n");
        let send_id = |r: &Router, node_rx: &mut mpsc::UnboundedReceiver<ToNode>| {
            let _reply = r.send("n", req("n")).unwrap();
            match node_rx.try_recv().unwrap() {
                ToNode::Command { request, .. } => request.request_id,
                _ => panic!("not a command"),
            }
        };

        assert_eq!(send_id(&r, &mut node_rx), "h0");
        assert_eq!(send_id(&r, &mut node_rx), "h1");

        r.next.store(u64::MAX - 1, Ordering::Relaxed);
        let before_wrap = send_id(&r, &mut node_rx);
        let at_wrap = send_id(&r, &mut node_rx);
        let after_wrap = send_id(&r, &mut node_rx);
        let next_epoch = send_id(&r, &mut node_rx);
        assert_eq!(before_wrap, format!("h{}", u64::MAX - 1));
        assert_eq!(at_wrap, format!("h{}", u64::MAX));
        assert_eq!(after_wrap, "h1-0");
        assert_eq!(next_epoch, "h1-1");
        assert_eq!(
            HashSet::from([before_wrap, at_wrap, after_wrap, next_epoch]).len(),
            4
        );
        println!("FIX VERIFIED");
    }

    #[test]
    fn a_client_going_away_or_a_node_leaving_ends_the_relays() {
        let r = Router::new();
        let (reg, mut node_rx) = r.register("n");
        let (client, _frames) = r.client();
        let s1 = r.open_relay("n", &client, 3, None);
        let s2 = r.open_relay("n", &client, 4, None);
        client.close(3);
        assert!(matches!(node_rx.try_recv(), Ok(ToNode::Close { stream }) if stream == s1));
        drop(reg); // the node leaves: the other relay ends for the client
        assert_eq!(client.take_closed(), vec![4]);
        let _ = s2;
        let (reg2, mut node_rx2) = r.register("n");
        let s3 = r.open_relay("n", &client, 9, None);
        drop(client);
        assert!(matches!(node_rx2.try_recv(), Ok(ToNode::Close { stream }) if stream == s3));
        drop(reg2);
    }

    #[test]
    fn a_terminal_exit_ends_the_relay_after_delivering_it() {
        let r = Router::new();
        let (_reg, _rx) = r.register("n");
        let (client, frames) = r.client();
        let s = r.open_relay("n", &client, 5, None);
        r.relay_frame("n", s, 3, vec![0, 0, 0, 0]);
        assert_eq!(frames.try_recv().unwrap().kind, 3);
        r.relay_frame("n", s, 0, vec![1]);
        assert!(frames.try_recv().is_none(), "nothing after the exit");
    }

    /// The sizes the node was sent since the last call (closes are skipped).
    fn sent_sizes(rx: &mut mpsc::UnboundedReceiver<ToNode>) -> Vec<(String, u32, u32)> {
        let mut out = Vec::new();
        while let Ok(m) = rx.try_recv() {
            if let ToNode::Command { request, .. } = m {
                if let Some(command_request::Command::TerminalResize(t)) = request.command {
                    out.push((t.terminal_id, t.cols, t.rows));
                }
            }
        }
        out
    }

    fn sz(t: &str, cols: u32, rows: u32) -> Vec<(String, u32, u32)> {
        vec![(t.to_string(), cols, rows)]
    }

    #[test]
    fn two_windows_on_one_terminal_get_the_smallest_size_and_only_changes_are_sent() {
        let r = Router::new();
        let (_reg, mut rx) = r.register("n");
        let (small, _f1) = r.client();
        let (big, _f2) = r.client();
        r.open_relay("n", &small, 3, Some("t-a"));
        r.open_relay("n", &big, 3, Some("t-a"));
        assert!(sent_sizes(&mut rx).is_empty(), "nobody asked yet");
        assert_eq!(
            r.resize(&big, "n", "t-a", 200, 50),
            Resize::Forward((200, 50))
        );
        assert_eq!(
            r.resize(&small, "n", "t-a", 100, 60),
            Resize::Forward((100, 50))
        );
        // The same again, or a bigger window growing, changes nothing the terminal needs.
        assert_eq!(r.resize(&small, "n", "t-a", 100, 60), Resize::Unchanged);
        assert_eq!(
            r.resize(&big, "n", "t-a", 220, 70),
            Resize::Forward((100, 60))
        );
        assert_eq!(r.resize(&big, "n", "t-a", 230, 80), Resize::Unchanged);
        // Another terminal is its own book.
        r.open_relay("n", &small, 5, Some("t-b"));
        assert_eq!(
            r.resize(&small, "n", "t-b", 80, 24),
            Resize::Forward((80, 24))
        );
        assert!(
            sent_sizes(&mut rx).is_empty(),
            "the client's own command carries the size"
        );
    }

    #[test]
    fn when_the_small_window_stops_watching_or_leaves_the_others_grow_back() {
        let r = Router::new();
        let (_reg, mut rx) = r.register("n");
        let (small, _f1) = r.client();
        let (big, _f2) = r.client();
        r.open_relay("n", &small, 3, Some("t-a"));
        r.open_relay("n", &big, 4, Some("t-a"));
        r.resize(&big, "n", "t-a", 200, 50);
        r.resize(&small, "n", "t-a", 100, 40);
        small.close(3);
        assert_eq!(sent_sizes(&mut rx), sz("t-a", 200, 50));
        // It comes back: its size was forgotten with its view, so nothing changes until it says it again.
        r.open_relay("n", &small, 6, Some("t-a"));
        assert!(sent_sizes(&mut rx).is_empty());
        assert_eq!(
            r.resize(&small, "n", "t-a", 100, 40),
            Resize::Forward((100, 40))
        );
        // The window closes (its connection ends): the other grows back once.
        drop(small);
        assert_eq!(sent_sizes(&mut rx), sz("t-a", 200, 50));
        // The last one leaving sends nothing: the terminal keeps its size.
        drop(big);
        assert!(sent_sizes(&mut rx).is_empty());
    }

    #[test]
    fn when_a_lagging_small_window_is_dropped_the_others_grow_back() {
        let r = Router::new();
        let (_reg, mut rx) = r.register("n");
        let (small, _f1) = r.client();
        let (big, _f2) = r.client();
        let s_stream = r.open_relay("n", &small, 3, Some("t-a"));
        let _b_stream = r.open_relay("n", &big, 4, Some("t-a"));
        assert_eq!(
            r.resize(&big, "n", "t-a", 200, 50),
            Resize::Forward((200, 50))
        );
        assert_eq!(
            r.resize(&small, "n", "t-a", 100, 40),
            Resize::Forward((100, 40))
        );
        let _ = sent_sizes(&mut rx);
        for _ in 0..=RELAY_QUEUE {
            r.relay_frame("n", s_stream, 0, vec![b'x']);
        }
        assert_eq!(r.relays_dropped(), 1);
        assert_eq!(sent_sizes(&mut rx), sz("t-a", 200, 50));
    }

    #[test]
    fn a_second_view_of_the_same_terminal_in_one_window_keeps_its_size_when_the_first_closes() {
        let r = Router::new();
        let (_reg, mut rx) = r.register("n");
        let (one, _f1) = r.client();
        let (other, _f2) = r.client();
        r.open_relay("n", &one, 3, Some("t-a"));
        r.open_relay("n", &one, 4, Some("t-a"));
        r.open_relay("n", &other, 3, Some("t-a"));
        r.resize(&other, "n", "t-a", 200, 50);
        r.resize(&one, "n", "t-a", 90, 30);
        one.close(3);
        assert!(
            sent_sizes(&mut rx).is_empty(),
            "still watching through stream 4"
        );
        one.close(4);
        assert_eq!(sent_sizes(&mut rx), sz("t-a", 200, 50));
    }

    #[test]
    fn a_window_whose_relay_the_hub_ended_counts_again_when_it_resubscribes() {
        let r = Router::new();
        let (reg, mut rx) = r.register("n");
        let (small, _f1) = r.client();
        let (big, _f2) = r.client();
        r.open_relay("n", &small, 3, Some("t-a"));
        r.open_relay("n", &big, 3, Some("t-a"));
        r.resize(&big, "n", "t-a", 200, 50);
        r.resize(&small, "n", "t-a", 100, 40);
        // The node reconnects: every relay ends and the terminal's size is unknown.
        drop(reg);
        let (_reg2, mut rx2) = r.register("n");
        assert!(sent_sizes(&mut rx).is_empty());
        r.open_relay("n", &big, 7, Some("t-a"));
        assert_eq!(sent_sizes(&mut rx2), sz("t-a", 200, 50));
        r.open_relay("n", &small, 7, Some("t-a"));
        assert_eq!(sent_sizes(&mut rx2), sz("t-a", 100, 40));
    }

    #[test]
    fn a_window_that_does_not_watch_the_terminal_has_no_say_while_others_do() {
        let r = Router::new();
        let (_reg, _rx) = r.register("n");
        let (script, _f1) = r.client();
        let (viewer, _f2) = r.client();
        // Nobody watches through the hub: as before, the size goes as asked (and a zero size is the node's to refuse).
        assert_eq!(r.resize(&script, "n", "t-a", 120, 40), Resize::PassThrough);
        assert_eq!(r.resize(&script, "n", "t-a", 0, 40), Resize::PassThrough);
        r.open_relay("n", &viewer, 3, Some("t-a"));
        assert_eq!(
            r.resize(&script, "n", "t-a", 120, 40),
            Resize::PassThrough,
            "the viewer has not asked yet"
        );
        assert_eq!(
            r.resize(&viewer, "n", "t-a", 100, 30),
            Resize::Forward((100, 30))
        );
        assert_eq!(r.resize(&script, "n", "t-a", 50, 10), Resize::Unchanged);
        assert_eq!(r.resize(&viewer, "n", "t-a", 100, 30), Resize::Unchanged);
    }

    #[test]
    fn a_size_beyond_the_nodes_limits_asks_for_the_limit() {
        let r = Router::new();
        let (_reg, _rx) = r.register("n");
        let (c, _f) = r.client();
        r.open_relay("n", &c, 3, Some("t-a"));
        assert_eq!(
            r.resize(&c, "n", "t-a", 5000, 70_000),
            Resize::Forward((MAX_COLS, MAX_ROWS))
        );
        assert_eq!(r.resize(&c, "n", "t-a", 0, 10), Resize::PassThrough);
        assert_eq!(r.resize(&c, "n", "t-a", 1, 1), Resize::Forward((1, 1)));
    }

    #[test]
    fn a_size_set_elsewhere_is_seen_in_the_terminals_frames_and_corrected_on_the_next_change() {
        let r = Router::new();
        let (_reg, mut rx) = r.register("n");
        let (c, _f) = r.client();
        let s = r.open_relay("n", &c, 3, Some("t-a"));
        assert_eq!(
            r.resize(&c, "n", "t-a", 100, 30),
            Resize::Forward((100, 30))
        );
        // A terminal client on the node's own socket made it bigger: the hub sees the resize frame it relays.
        let mut frame = 140u16.to_le_bytes().to_vec();
        frame.extend_from_slice(&45u16.to_le_bytes());
        r.relay_frame("n", s, 2, frame);
        assert_eq!(
            r.resize(&c, "n", "t-a", 100, 30),
            Resize::Forward((100, 30))
        );
        // The terminal ends: its book goes with it.
        r.relay_frame("n", s, 3, vec![0; 4]);
        assert!(r.sizes.lock().unwrap().is_empty());
        assert!(sent_sizes(&mut rx).is_empty());
    }

    #[test]
    fn a_refused_subscription_no_longer_counts() {
        let r = Router::new();
        let (_reg, mut rx) = r.register("n");
        let (a, _f1) = r.client();
        let (b, _f2) = r.client();
        r.open_relay("n", &a, 3, Some("t-a"));
        r.resize(&a, "n", "t-a", 200, 50);
        let s = r.open_relay("n", &b, 3, Some("t-a"));
        r.resize(&b, "n", "t-a", 80, 20);
        r.drop_relay("n", s);
        assert_eq!(sent_sizes(&mut rx), sz("t-a", 200, 50));
    }

    #[test]
    fn only_commands_with_a_target_are_forwarded() {
        assert!(forwardable(&req("a")).is_ok());
        assert!(forwardable(&req("")).is_err());
        let mut e = req("a");
        e.command = Some(command_request::Command::Enroll(
            v1::EnrollRequest::default(),
        ));
        assert!(forwardable(&e).is_err());
        e.command = None;
        assert!(forwardable(&e).is_err());
        // What a node says to the hub is not something a client may forward (it would choose its own `origin`).
        e.command = Some(command_request::Command::MeshPost(v1::MeshPost::default()));
        assert!(forwardable(&e).is_err());
        e.command = Some(command_request::Command::BoardCall(v1::BoardCall::default()));
        assert!(forwardable(&e).is_err());
        e.command = Some(command_request::Command::BoardJoin(v1::BoardJoin::default()));
        assert!(forwardable(&e).is_err());
        e.command = Some(command_request::Command::BoardJoinV2(
            v1::BoardJoinV2::default(),
        ));
        assert!(forwardable(&e).is_err());
        e.command = Some(command_request::Command::BoardJoinCommit(
            v1::BoardJoinCommit::default(),
        ));
        assert!(forwardable(&e).is_err());
        e.command = Some(command_request::Command::DeliverTaskHandoff(
            v1::DeliverTaskHandoff::default(),
        ));
        assert!(forwardable(&e).is_err());
    }

    /// #574 review: the relay path before and after the terminal counters (`cargo test --release -p agora-hub --lib
    /// relay_path_cost -- --ignored --nocapture`). Each window has a terminal relay; every round the node writes one frame to each.
    #[test]
    #[ignore = "measurement"]
    fn relay_path_cost() {
        for (clients, size) in [(1usize, 64usize), (1, 4096), (8, 64), (8, 4096), (32, 4096)] {
            let r = Router::new();
            let (_reg, _node_rx) = r.register("n");
            let mut windows = Vec::new();
            for c in 0..clients {
                let (client, frames) = r.client();
                let s = r.open_relay("n", &client, 7, Some(&format!("t-{c}")));
                windows.push((client, frames, s));
            }
            let frames_total = 2_000_000 / clients.max(1);
            let mut best = f64::MAX;
            for _ in 0..5 {
                let start = std::time::Instant::now();
                for i in 0..frames_total {
                    for (_, _, s) in &windows {
                        r.relay_frame("n", *s, 0, vec![0u8; size]);
                    }
                    if i % 256 == 255 {
                        for (_, rx, _) in &mut windows {
                            while rx.try_recv().is_some() {}
                        }
                    }
                }
                let ns = start.elapsed().as_nanos() as f64 / (frames_total * clients) as f64;
                best = best.min(ns);
            }
            println!("relay_path clients={clients} payload={size}B best_of_5={best:.1} ns/frame");
        }
    }

    /// ADR-0088 Amendment A: the hub opens a preview connection itself, on a fresh stream; frames go both ways; the stream ends on
    /// both sides however it ends.
    #[tokio::test]
    async fn the_hub_opens_a_preview_connection_and_its_frames_go_both_ways() {
        use agora_protocol::frame::STREAM_CLOSE;
        let r = Router::new();
        let (_old, _old_rx) = r.register("old");
        assert!(matches!(
            r.connect_preview("old", "fwd-1").await,
            Err(e) if e.code == ErrorCode::ProtocolCapabilityMissing
        ));
        assert!(
            matches!(r.connect_preview("gone", "fwd-1").await, Err(e) if e.code == ErrorCode::NodeOffline)
        );
        let (reg, mut commands) = r.register_with_capabilities("mac", vec!["preview.v1".into()]);
        let mut previews = reg.preview_queue().unwrap();
        assert!(reg.preview_queue().is_none(), "taken once");
        // The node: answers the connect with its budgets.
        let node = tokio::spawn(async move {
            let Some(ToNode::Command {
                request,
                reply,
                stream,
            }) = commands.recv().await
            else {
                panic!("no connect");
            };
            assert!(
                matches!(&request.command, Some(command_request::Command::PreviewConnect(c)) if c.forward_id == "fwd-1")
            );
            assert!(stream >= agora_protocol::frame::FIRST_DYNAMIC_STREAM);
            let ok = v1::CommandOk {
                result: Some(v1::command_ok::Result::PreviewConnect(
                    v1::PreviewConnectResult {
                        max_chunk_bytes: 16384,
                        window_bytes: 262144,
                        ..Default::default()
                    },
                )),
            };
            reply
                .send(v1::CommandResponse {
                    request_id: request.request_id,
                    result: Some(v1::command_response::Result::Ok(ok)),
                })
                .unwrap();
            (stream, commands)
        });
        let mut link = r.connect_preview("mac", "fwd-1").await.unwrap();
        let (stream, mut commands) = node.await.unwrap();
        assert_eq!((link.stream(), link.limits.window_bytes), (stream, 262144));
        // Hub → node: on the preview queue, never the command queue.
        assert!(link.send(20, b"GET / HTTP/1.1\r\n\r\n".to_vec()).await);
        let out = previews.recv().await.unwrap();
        assert_eq!((out.stream, out.kind, out.payload.len()), (stream, 20, 18));
        assert!(commands.try_recv().is_err());
        // Node → hub: what the link's loop relays arrives on the connection.
        r.relay_frame("mac", stream, 20, b"HTTP/1.1 200 OK\r\n\r\n".to_vec());
        let f = link.recv().await.unwrap();
        assert_eq!((f.kind, f.payload.len()), (20, 19));
        // The node ends the stream: `recv` ends, and dropping the link sends nothing more.
        r.relay_frame("mac", stream, STREAM_CLOSE, Vec::new());
        assert!(link.recv().await.is_none());
        drop(link);
        assert!(
            previews.try_recv().is_err(),
            "no close after the node's own"
        );
        // The hub drops a live one: its close follows its data on the preview queue.
        let node = tokio::spawn(async move {
            let Some(ToNode::Command {
                request,
                reply,
                stream,
            }) = commands.recv().await
            else {
                panic!()
            };
            let ok = v1::CommandOk {
                result: Some(v1::command_ok::Result::PreviewConnect(
                    v1::PreviewConnectResult::default(),
                )),
            };
            reply
                .send(v1::CommandResponse {
                    request_id: request.request_id,
                    result: Some(v1::command_response::Result::Ok(ok)),
                })
                .unwrap();
            (stream, commands)
        });
        let link = r.connect_preview("mac", "fwd-1").await.unwrap();
        let (stream2, mut commands) = node.await.unwrap();
        assert_ne!(stream2, stream);
        assert!(link.send(20, b"x".to_vec()).await);
        drop(link);
        assert_eq!(previews.recv().await.map(|p| p.kind), Some(20));
        assert_eq!(
            previews.recv().await.map(|p| (p.stream, p.kind)),
            Some((stream2, STREAM_CLOSE))
        );
        r.relay_frame("mac", stream2, 20, b"late".to_vec()); // nothing holds it any more: dropped quietly
                                                             // A refusal from the node is its code.
        let node = tokio::spawn(async move {
            let Some(ToNode::Command { request, reply, .. }) = commands.recv().await else {
                panic!()
            };
            reply
                .send(v1::CommandResponse {
                    request_id: request.request_id,
                    result: Some(v1::command_response::Result::Err(v1::ErrorInfo {
                        code: "preview.unknown".into(),
                        params: Default::default(),
                    })),
                })
                .unwrap();
        });
        assert!(
            matches!(r.connect_preview("mac", "fwd-x").await, Err(e) if e.code == ErrorCode::PreviewUnknown)
        );
        node.await.unwrap();
        // The node's link ends: a live connection's `recv` ends.
        let (_reg2, mut commands2) = r.register_with_capabilities("pc", vec!["preview.v1".into()]);
        let node = tokio::spawn(async move {
            let Some(ToNode::Command { request, reply, .. }) = commands2.recv().await else {
                panic!()
            };
            let ok = v1::CommandOk {
                result: Some(v1::command_ok::Result::PreviewConnect(
                    v1::PreviewConnectResult::default(),
                )),
            };
            reply
                .send(v1::CommandResponse {
                    request_id: request.request_id,
                    result: Some(v1::command_response::Result::Ok(ok)),
                })
                .unwrap();
        });
        let mut link = r.connect_preview("pc", "fwd-2").await.unwrap();
        node.await.unwrap();
        drop(_reg2);
        assert!(link.recv().await.is_none());
    }
}
