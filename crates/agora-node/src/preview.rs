//! ADR-0088 build step 2: the node's table of preview forwards (`docs/specs/preview.md`).
//!
//! A forward is a named, time-limited permission to reach one port on this machine's loopback (`127.0.0.1` or `::1`) from the window.
//! This module holds the forwards and enforces the rules the hub can never widen: the port is 1024..=65535 and none of the node's own
//! ports (the hub on this machine, the hub link, the panel), it answers on the loopback when it is opened, at most [`MAX_FORWARDS`] are
//! open, and each ends at its expiry, when closed, or when the node stops (forwards are never restored).
//!
//! Who may open one is decided before this module is reached: the owner on the node's control socket, or a person whose device signed
//! a `preview-action-v1` open the node verified ([`crate::grants::Grants::preview_action`]). An agent can only raise a suggestion.

use std::collections::{BTreeMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agora_protocol::v1;
use agora_protocol::{Error, ErrorCode};

/// At most this many forwards are open on one node (`preview.limit`).
pub const MAX_FORWARDS: usize = 8;
/// `expires_seconds` 0 means this: 8 hours.
pub const DEFAULT_SECONDS: u32 = 28_800;
/// The longest a forward lasts, whatever the open asked for: 24 hours.
pub const MAX_SECONDS: u32 = 86_400;
/// Ports below this are refused (`privileged`) unless the owner's policy names them ([`PortPolicy`], ADR-0088 decision 3).
pub const FIRST_UNPRIVILEGED_PORT: u32 = 1024;

/// ADR-0088 decision 3: what the owner's policy file says about preview ports. It only moves the node's own rules where the owner
/// says so, and never the node's own ports, which stay refused; the hub cannot set it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortPolicy {
    /// Ports below 1024 that may be forwarded (`preview.privileged_ports = 80, 443`).
    pub privileged: std::collections::BTreeSet<u16>,
    /// Ports and ranges never forwarded, whoever asks (`preview.denied_ports = 5432, 6379, 9000-9100`): `denied`.
    pub denied: Vec<(u16, u16)>,
    /// A deny the node could not read (an entry not understood, or a policy file it cannot read) denies every port: a typo in a
    /// rule that refuses must never leave the port it meant open.
    pub deny_all: bool,
    /// ADR-0088 Amendment B: `preview.notice_ports = off`: the node does not suggest the ports agents start listening on (the mesh
    /// tool `preview_suggest` still works).
    pub notice_off: bool,
}

impl PortPolicy {
    /// One policy line's value, as a list of ports (`privileged`) or of ports and ranges (`denied`), each entry with or without
    /// quotes; `false` when an entry is not understood. Such an entry of `privileged` adds nothing (the rest still count); one of
    /// `denied` denies every port ([`Self::deny_all`]). `preview.notice_ports` is `on` or `off` (Amendment B); another value leaves
    /// it on and is not understood.
    pub fn take(&mut self, key: &str, value: &str) -> bool {
        if key == "preview.notice_ports" {
            // A value it does not understand leaves the noticing on, as it was.
            return match value.trim().trim_matches(['"', '\'']).trim() {
                "on" => {
                    self.notice_off = false;
                    true
                }
                "off" => {
                    self.notice_off = true;
                    true
                }
                _ => false,
            };
        }
        let mut ok = true;
        let unquoted = |e: &str| {
            let e = e.trim();
            e.strip_prefix('"')
                .and_then(|x| x.strip_suffix('"'))
                .or_else(|| e.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
                .unwrap_or(e)
                .trim()
                .to_string()
        };
        for entry in value.split(',').map(unquoted).filter(|e| !e.is_empty()) {
            let entry = entry.as_str();
            let port = |s: &str| {
                let s = s.trim();
                (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| s.parse::<u16>().ok())
                    .flatten()
                    .filter(|p| *p != 0)
            };
            match key {
                "preview.privileged_ports" => match port(entry) {
                    Some(p) if u32::from(p) < FIRST_UNPRIVILEGED_PORT => {
                        self.privileged.insert(p);
                    }
                    _ => ok = false,
                },
                _ => {
                    let range = match entry.split_once('-') {
                        Some((a, b)) => port(a).zip(port(b)).filter(|(a, b)| a <= b),
                        None => port(entry).map(|p| (p, p)),
                    };
                    match range {
                        Some(r) => self.denied.push(r),
                        None => {
                            ok = false;
                            self.deny_all = true;
                        }
                    }
                }
            }
        }
        ok
    }

    fn denies(&self, port: u16) -> bool {
        self.deny_all || self.denied.iter().any(|(a, b)| (*a..=*b).contains(&port))
    }
}
/// How long the open waits for the port to answer on each loopback address.
pub(crate) const PROBE: Duration = Duration::from_millis(500);
/// How many ended forwards are remembered, so a late connect hears `preview.expired` rather than `preview.unknown`.
const REMEMBERED: usize = 32;

/// Where one of the node's own ports is written. Read again at every open: the hub or the panel on this machine may start after the
/// node, or move to another port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortSource {
    /// A file holding a socket address a server on this machine listens on (`127.0.0.1:7443`, `0.0.0.0:7443`): the hub's `listen`.
    Listen(PathBuf),
    /// A file holding a port number alone: the panel's `panel-port`.
    Port(PathBuf),
    /// A folder whose file names are ports: the desktop app's tunnels (`<home>/desktop/tunnels/<port>`), one per running app.
    PortDir(PathBuf),
    /// The common name a hub's CA carries (`agora_hub::ca::HUB_CA_NAME`, passed in by the binary): a port that shows a certificate
    /// issued under that name is refused even when the node cannot read that hub's CA. A name match, not a proof; it only refuses.
    HubIssuer(String),
    /// A file holding the hub's address as the node dials it (`wss://host:port`, the link's `url`): its port counts when the host is
    /// this machine, or when the node cannot tell.
    HubUrl(PathBuf),
    /// A hub CA certificate (PEM): the hub's own `ca.pem`, the link's `ca.pem`. A port that answers a TLS handshake with a
    /// certificate this CA signed is a hub, wherever its `listen` file is (another home, a write that failed): the node's own.
    HubCa(PathBuf),
}

/// The sources for a home laid out the default way: `<home>/hub/listen`, `<home>/link/url` and `<home>/link/panel-port`.
pub fn default_sources(home: &std::path::Path) -> Vec<PortSource> {
    vec![
        PortSource::Listen(home.join("hub").join("listen")),
        PortSource::HubUrl(home.join("link").join("url")),
        PortSource::Port(home.join("link").join("panel-port")),
        PortSource::PortDir(home.join("desktop").join("tunnels")),
        PortSource::HubCa(home.join("hub").join("ca.pem")),
        PortSource::HubCa(home.join("link").join("ca.pem")),
    ]
}

/// What an open, a close or the clock changed, for `PreviewChanged` (the indicator and the audit trail: the port, never the content).
pub type Changed = Vec<v1::PreviewForward>;

/// At most this many connections are relayed to one forward at a time; one more is ended at once with `BUDGET` (the maintainer's
/// choice, 2026-11-27: no new error code). A browser opens six to ten for a page.
pub const MAX_CONNECTIONS_PER_FORWARD: usize = 32;
/// At most this many connections are relayed by the node at a time, all forwards together (each runs two threads).
pub const MAX_CONNECTIONS: usize = 64;
/// How often, at most, a connection's port is probed again for a hub's certificate (the file-based check runs at every connect).
const REPROBE: Duration = Duration::from_secs(5);

/// What a connection is held to (`PreviewConnectResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budgets {
    /// The largest `PREVIEW_DATA` payload either side may send.
    pub chunk: u32,
    /// The credit each side starts with, in bytes.
    pub window: u32,
    /// Bytes per second on one connection, both directions together; 0 is no limit.
    pub rate: u32,
    /// Bytes over one forward's life, every connection and both directions together; 0 is no limit.
    pub total: u64,
}

impl Default for Budgets {
    fn default() -> Self {
        Self {
            chunk: 16_384,
            window: 262_144,
            rate: 0,
            total: 0,
        }
    }
}

/// What the live connections of one forward share: whether it ended (and why), how many connections it has, and its bytes so far.
#[derive(Debug, Default)]
pub struct Live {
    /// 0 while the forward is open; otherwise the `PreviewCloseReason` it ended with.
    ended: std::sync::atomic::AtomicI32,
    connections: std::sync::atomic::AtomicUsize,
    bytes: std::sync::atomic::AtomicU64,
}

impl Live {
    /// Why the forward ended, `None` while it is open.
    pub fn ended(&self) -> Option<v1::PreviewCloseReason> {
        match self.ended.load(Ordering::Acquire) {
            0 => None,
            r => Some(
                v1::PreviewCloseReason::try_from(r).unwrap_or(v1::PreviewCloseReason::Unspecified),
            ),
        }
    }

    /// Counts `n` more bytes; whether the forward is still within `total` (0: no limit).
    pub fn count(&self, n: u64, total: u64) -> bool {
        let now = self.bytes.fetch_add(n, Ordering::AcqRel).saturating_add(n);
        total == 0 || now <= total
    }
}

/// The right to relay one connection to a forward; the counts go down when it is dropped.
pub struct Lease {
    pub port: u16,
    pub live: Arc<Live>,
    pub budgets: Budgets,
    /// Over [`MAX_CONNECTIONS_PER_FORWARD`] or [`MAX_CONNECTIONS`]: the connection is accepted and ended at once with `BUDGET`.
    pub over_budget: bool,
    all: Arc<std::sync::atomic::AtomicUsize>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.live.connections.fetch_sub(1, Ordering::AcqRel);
        self.all.fetch_sub(1, Ordering::AcqRel);
    }
}

/// One forward the table holds.
#[derive(Debug, Clone)]
struct Forward {
    port: u16,
    opened_at_ms: u64,
    expires_at_ms: u64,
    creator: String,
    live: Arc<Live>,
    /// When the port was last probed for a hub's certificate.
    probed: std::time::Instant,
}

impl Forward {
    /// Its view as it ends, and the live connections told why.
    fn end(
        &self,
        id: &str,
        state: v1::PreviewState,
        reason: v1::PreviewCloseReason,
    ) -> v1::PreviewForward {
        self.live.ended.store(reason as i32, Ordering::Release);
        self.view(id, state, reason)
    }

    fn view(
        &self,
        id: &str,
        state: v1::PreviewState,
        reason: v1::PreviewCloseReason,
    ) -> v1::PreviewForward {
        v1::PreviewForward {
            forward_id: id.to_string(),
            port: u32::from(self.port),
            opened_at_ms: self.opened_at_ms,
            expires_at_ms: self.expires_at_ms,
            creator: self.creator.clone(),
            state: state as i32,
            close_reason: reason as i32,
        }
    }
}

impl Table {
    /// The error for an id that is not open: `preview.expired` when it ended by expiry lately, `preview.unknown` otherwise.
    fn missing(&self, forward_id: &str) -> Error {
        let code = if self.expired.iter().any(|id| id == forward_id) {
            ErrorCode::PreviewExpired
        } else {
            ErrorCode::PreviewUnknown
        };
        Error::new(code).with("forward_id", forward_id)
    }
}

#[derive(Default)]
struct Table {
    open: BTreeMap<String, Forward>,
    /// Ids that ended by expiry, newest last.
    expired: VecDeque<String>,
}

/// The node's forwards. One per node, shared by the control socket and (through it) the hub's commands.
pub struct Previews {
    table: Mutex<Table>,
    sources: Mutex<Vec<PortSource>>,
    budgets: Mutex<Budgets>,
    ports: Mutex<PortPolicy>,
    /// Connections relayed now, all forwards together.
    connections: Arc<std::sync::atomic::AtomicUsize>,
}

impl Previews {
    pub fn new(sources: Vec<PortSource>) -> Self {
        Self {
            table: Mutex::new(Table::default()),
            sources: Mutex::new(sources),
            budgets: Mutex::new(Budgets::default()),
            ports: Mutex::new(PortPolicy::default()),
            connections: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    /// The owner's port rules (read from the policy file when the node starts).
    pub fn set_port_policy(&self, ports: PortPolicy) {
        *self.ports.lock().unwrap_or_else(|e| e.into_inner()) = ports;
    }

    /// How many connections are relayed now, all forwards together.
    pub fn relayed(&self) -> usize {
        self.connections.load(Ordering::Acquire)
    }

    /// The budgets new connections are held to (tests use small ones).
    pub fn set_budgets(&self, budgets: Budgets) {
        *self.budgets.lock().unwrap_or_else(|e| e.into_inner()) = budgets;
    }

    /// The right to relay one connection to `forward_id`: `preview.expired` or `preview.unknown` when it is not open. The port is
    /// checked again first (the node's own ports at every connect, a hub's certificate at most every [`REPROBE`]): a forward whose
    /// port became one of the node's own ends with `POLICY` and the connect is `preview.port_refused {reason: node_port}`. What
    /// changed comes back whatever the outcome, so an expiry or that end is always announced.
    pub fn connect(&self, forward_id: &str, now_ms: u64) -> (Result<Lease, Error>, Changed) {
        let mut changed = self.sweep(now_ms);
        let found = {
            let t = self.table();
            match t.open.get(forward_id) {
                Some(f) => Ok((f.port, f.probed.elapsed() >= REPROBE)),
                None => Err(t.missing(forward_id)),
            }
        };
        let (port, probe_due) = match found {
            Ok(x) => x,
            Err(e) => return (Err(e), changed),
        };
        let own = self.own_ports().contains(&port) || (probe_due && self.is_a_hub(port));
        let mut t = self.table();
        let Some(f) = t.open.get_mut(forward_id) else {
            // Closed while the port was checked.
            let e = t.missing(forward_id);
            return (Err(e), changed);
        };
        if probe_due {
            f.probed = std::time::Instant::now();
        }
        if own {
            if let Some(f) = t.open.remove(forward_id) {
                changed.push(f.end(
                    forward_id,
                    v1::PreviewState::Closed,
                    v1::PreviewCloseReason::Policy,
                ));
            }
            let e = Error::new(ErrorCode::PreviewPortRefused)
                .with("port", i64::from(port))
                .with("reason", "node_port");
            return (Err(e), changed);
        }
        let live = Arc::clone(&f.live);
        drop(t);
        let mine = live.connections.fetch_add(1, Ordering::AcqRel) + 1;
        let all = self.connections.fetch_add(1, Ordering::AcqRel) + 1;
        let lease = Lease {
            port,
            live,
            budgets: *self.budgets.lock().unwrap_or_else(|e| e.into_inner()),
            over_budget: mine > MAX_CONNECTIONS_PER_FORWARD || all > MAX_CONNECTIONS,
            all: Arc::clone(&self.connections),
        };
        (Ok(lease), changed)
    }

    /// Adds places where the node's own ports are written (the binary knows its home's real layout).
    pub fn add_sources(&self, more: impl IntoIterator<Item = PortSource>) {
        let mut s = self.sources.lock().unwrap_or_else(|e| e.into_inner());
        for src in more {
            if !s.contains(&src) {
                s.push(src);
            }
        }
    }

    fn table(&self) -> std::sync::MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Opens a forward to `port` for `seconds` (0: [`DEFAULT_SECONDS`]; capped at [`MAX_SECONDS`]) by `creator` (a device id, or
    /// `owner`). Every rule is checked here, whoever asks. The forward and what changed (the forwards that expired meanwhile, then
    /// the new one).
    pub fn open(
        &self,
        port: u32,
        seconds: u32,
        creator: &str,
        now_ms: u64,
    ) -> Result<(v1::PreviewForward, Changed), Error> {
        let p = match self.refusal(port) {
            Ok(p) => p,
            Err(reason) => {
                return Err(Error::new(ErrorCode::PreviewPortRefused)
                    .with("port", i64::from(port))
                    .with("reason", reason))
            }
        };
        let mut changed = self.sweep(now_ms);
        let mut t = self.table();
        if t.open.len() >= MAX_FORWARDS {
            return Err(Error::new(ErrorCode::PreviewLimit).with("limit", MAX_FORWARDS as i64));
        }
        let seconds = match seconds {
            0 => DEFAULT_SECONDS,
            s => s.min(MAX_SECONDS),
        };
        // Unguessable (review of 6221f9c9): whoever may route to this node learns an id only where the forward is shown, never by
        // counting. Drawn again in the (astronomically unlikely) case it names a forward the table still knows.
        let id = loop {
            let id = new_forward_id()?;
            if !t.open.contains_key(&id) && !t.expired.contains(&id) {
                break id;
            }
        };
        let f = Forward {
            port: p,
            opened_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(u64::from(seconds) * 1000),
            creator: creator.to_string(),
            live: Arc::new(Live::default()),
            probed: std::time::Instant::now(),
        };
        let view = f.view(
            &id,
            v1::PreviewState::Open,
            v1::PreviewCloseReason::Unspecified,
        );
        t.open.insert(id, f);
        changed.push(view.clone());
        Ok((view, changed))
    }

    /// ADR-0088 decision 3: the port as `u16` when a forward may go to it, else the reason it is refused (`preview.port_refused`'s
    /// `reason`): `invalid`, `privileged`, `node_port`, `denied`, `not_loopback`. The checks of an open, and (Amendment B) of a port
    /// the node noticed before it suggests it. Without the table's lock: a probe waits up to a second, and a list or a close must not
    /// wait for it.
    pub fn refusal(&self, port: u32) -> Result<u16, &'static str> {
        let Some(p) = u16::try_from(port).ok().filter(|p| *p != 0) else {
            return Err("invalid");
        };
        let (privileged_ok, denied) = {
            let ports = self.ports.lock().unwrap_or_else(|e| e.into_inner());
            (ports.privileged.contains(&p), ports.denies(p))
        };
        if port < FIRST_UNPRIVILEGED_PORT && !privileged_ok {
            return Err("privileged");
        }
        if self.own_ports().contains(&p) {
            return Err("node_port");
        }
        // Before the hub probe, which connects to the port: a port the owner denies is not contacted at all.
        if denied {
            return Err("denied");
        }
        if self.is_a_hub(p) {
            return Err("node_port");
        }
        if !answers_on_loopback(p) {
            return Err("not_loopback");
        }
        Ok(p)
    }

    /// Amendment B: whether an open forward goes to `port` now (a noticed port that is already forwarded is not suggested).
    pub fn forwards(&self, port: u16) -> bool {
        self.table().open.values().any(|f| f.port == port)
    }

    /// Amendment B: whether the owner left the node's noticing of listening ports on (`preview.notice_ports`, default `on`).
    pub fn notices_ports(&self) -> bool {
        !self
            .ports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .notice_off
    }

    /// Closes one forward, or with `all` every open one ("Close all previews"). `all` with an id, or neither, is
    /// `protocol.invalid_message {field: forward_id}`; an id that is not open (never opened, closed, expired) is `preview.unknown`.
    pub fn close(&self, forward_id: &str, all: bool, now_ms: u64) -> Result<Changed, Error> {
        if all == !forward_id.is_empty() {
            return Err(Error::new(ErrorCode::ProtocolInvalidMessage).with("field", "forward_id"));
        }
        if !all && !self.table().open.contains_key(forward_id) {
            return Err(Error::new(ErrorCode::PreviewUnknown).with("forward_id", forward_id));
        }
        let mut changed = self.sweep(now_ms);
        let mut t = self.table();
        let ids: Vec<String> = if all {
            t.open.keys().cloned().collect()
        } else if t.open.contains_key(forward_id) {
            vec![forward_id.to_string()]
        } else {
            // Sweeping just expired this forward; report its expiry instead of discarding `changed`.
            return Ok(changed);
        };
        for id in ids {
            if let Some(f) = t.open.remove(&id) {
                changed.push(f.end(
                    &id,
                    v1::PreviewState::Closed,
                    v1::PreviewCloseReason::Closed,
                ));
            }
        }
        Ok(changed)
    }

    /// The open forwards, by id, and what expired since the last look.
    pub fn list(&self, now_ms: u64) -> (Vec<v1::PreviewForward>, Changed) {
        let changed = self.sweep(now_ms);
        let t = self.table();
        let open = t
            .open
            .iter()
            .map(|(id, f)| {
                f.view(
                    id,
                    v1::PreviewState::Open,
                    v1::PreviewCloseReason::Unspecified,
                )
            })
            .collect();
        (open, changed)
    }

    /// The port of an open forward: `preview.expired` when its expiry passed, `preview.unknown` otherwise; with what changed.
    pub fn target(&self, forward_id: &str, now_ms: u64) -> (Result<u16, Error>, Changed) {
        let changed = self.sweep(now_ms);
        let t = self.table();
        let r = match t.open.get(forward_id) {
            Some(f) => Ok(f.port),
            None => Err(t.missing(forward_id)),
        };
        (r, changed)
    }

    /// Ends every forward whose expiry has passed; what ended. The node calls it on a timer so an expiry is announced even when
    /// nobody asks.
    pub fn sweep(&self, now_ms: u64) -> Changed {
        let mut t = self.table();
        let gone: Vec<String> = t
            .open
            .iter()
            .filter(|(_, f)| f.expires_at_ms <= now_ms)
            .map(|(id, _)| id.clone())
            .collect();
        let mut changed = Vec::new();
        for id in gone {
            if let Some(f) = t.open.remove(&id) {
                changed.push(f.end(
                    &id,
                    v1::PreviewState::Expired,
                    v1::PreviewCloseReason::Expired,
                ));
                t.expired.push_back(id);
                if t.expired.len() > REMEMBERED {
                    t.expired.pop_front();
                }
            }
        }
        changed
    }

    /// Ends every open forward because the node stops; what ended (`NODE_STOPPED`).
    pub fn stop_all(&self) -> Changed {
        let mut t = self.table();
        std::mem::take(&mut t.open)
            .into_iter()
            .map(|(id, f)| {
                f.end(
                    &id,
                    v1::PreviewState::Closed,
                    v1::PreviewCloseReason::NodeStopped,
                )
            })
            .collect()
    }

    /// Whether `p` answers like a hub this node knows: a TLS handshake on a loopback address shows a certificate one of the
    /// [`PortSource::HubCa`] certificates signed. A port that speaks no TLS, or shows another certificate, is not one.
    fn is_a_hub(&self, p: u16) -> bool {
        let (cas, issuers): (Vec<Vec<u8>>, Vec<String>) = {
            let sources = self.sources.lock().unwrap_or_else(|e| e.into_inner());
            let cas = sources
                .iter()
                .filter_map(|s| match s {
                    PortSource::HubCa(path) => read_ca(path),
                    _ => None,
                })
                .collect();
            let issuers = sources
                .iter()
                .filter_map(|s| match s {
                    PortSource::HubIssuer(n) => Some(n.clone()),
                    _ => None,
                })
                .collect();
            (cas, issuers)
        };
        if cas.is_empty() && issuers.is_empty() {
            return false;
        }
        loopback_order(p)
            .iter()
            .filter_map(|a| shown_certificate(*a))
            .any(|leaf| cas.iter().any(|ca| signed_by(&leaf, ca)) || issued_under(&leaf, &issuers))
    }

    /// The node's own ports, read now from every source. A source that cannot be read names no port (the file is not there when the
    /// hub or the panel does not run on this machine).
    fn own_ports(&self) -> Vec<u16> {
        let sources = self
            .sources
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut out = Vec::new();
        for s in &sources {
            match s {
                PortSource::Listen(path) => {
                    if let Some(a) =
                        read_small(path).and_then(|t| t.trim().parse::<SocketAddr>().ok())
                    {
                        out.push(a.port());
                    }
                }
                PortSource::Port(path) => {
                    if let Some(p) = read_small(path).and_then(|t| t.trim().parse::<u16>().ok()) {
                        out.push(p);
                    }
                }
                PortSource::PortDir(dir) => {
                    if let Ok(entries) = std::fs::read_dir(dir) {
                        out.extend(entries.flatten().take(256).filter_map(|e| {
                            e.file_name().to_str().and_then(|n| n.parse::<u16>().ok())
                        }));
                    }
                }
                PortSource::HubCa(_) | PortSource::HubIssuer(_) => {}
                PortSource::HubUrl(path) => {
                    if let Some((host, port)) = read_small(path).as_deref().and_then(url_host_port)
                    {
                        if !surely_elsewhere(&host, port) {
                            out.push(port);
                        }
                    }
                }
            }
        }
        out
    }
}

/// The first certificate (DER) of a PEM file of at most 64 KiB.
fn read_ca(path: &std::path::Path) -> Option<Vec<u8>> {
    use rustls::pki_types::pem::PemObject;
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 64 * 1024 {
        return None;
    }
    let pem = std::fs::read(path).ok()?;
    let der = rustls::pki_types::CertificateDer::pem_slice_iter(&pem)
        .next()?
        .ok()?;
    Some(der.as_ref().to_vec())
}

/// Whether `leaf`'s issuer has one of `names` as its common name.
fn issued_under(leaf: &[u8], names: &[String]) -> bool {
    let Ok((_, cert)) = x509_parser::parse_x509_certificate(leaf) else {
        return false;
    };
    let found = cert
        .issuer()
        .iter_common_name()
        .filter_map(|cn| cn.as_str().ok())
        .any(|cn| names.iter().any(|n| n == cn));
    found
}

/// Whether `leaf` is `ca` itself or carries a signature `ca`'s key made.
fn signed_by(leaf: &[u8], ca: &[u8]) -> bool {
    if leaf == ca {
        return true;
    }
    let (Ok((_, leaf)), Ok((_, ca))) = (
        x509_parser::parse_x509_certificate(leaf),
        x509_parser::parse_x509_certificate(ca),
    ) else {
        return false;
    };
    leaf.verify_signature(Some(ca.public_key())).is_ok()
}

/// The certificate a TLS server on `addr` shows, if it speaks TLS: the handshake is started and given up as soon as the certificate
/// arrives (nothing is sent after it, no key is trusted). `None` when nothing answers, the program is not a TLS server, or it does not
/// answer within [`PROBE`].
fn shown_certificate(addr: SocketAddr) -> Option<Vec<u8>> {
    use std::io::Write;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let seen = Arc::new(Seen {
        provider: Arc::clone(&provider),
        leaf: Mutex::new(None),
    });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .dangerous()
        .with_custom_certificate_verifier(
            Arc::clone(&seen) as Arc<dyn rustls::client::danger::ServerCertVerifier>
        )
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::IpAddress(addr.ip().into());
    let mut conn = rustls::ClientConnection::new(Arc::new(config), name).ok()?;
    let mut sock = TcpStream::connect_timeout(&addr, PROBE).ok()?;
    sock.set_read_timeout(Some(PROBE)).ok()?;
    sock.set_write_timeout(Some(PROBE)).ok()?;
    // A few rounds at most: the client hello, then the server's flight, which carries the certificate.
    for _ in 0..8 {
        if conn.complete_io(&mut sock).is_err() || !conn.is_handshaking() {
            break;
        }
    }
    let _ = sock.flush();
    let leaf = seen.leaf.lock().unwrap_or_else(|e| e.into_inner()).take();
    leaf
}

/// A verifier that only remembers the server's certificate and then ends the handshake. Used by [`shown_certificate`] alone: it
/// trusts nothing, since the connection is closed before any byte of data.
#[derive(Debug)]
struct Seen {
    provider: Arc<rustls::crypto::CryptoProvider>,
    leaf: Mutex<Option<Vec<u8>>>,
}

impl rustls::client::danger::ServerCertVerifier for Seen {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        *self.leaf.lock().unwrap_or_else(|e| e.into_inner()) = Some(end_entity.as_ref().to_vec());
        // Ends the handshake here: the probe has what it came for.
        Err(rustls::Error::General("preview probe".into()))
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("preview probe".into()))
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("preview probe".into()))
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// A new forward id: `fwd-` and 128 random bits in hex. `preview.unavailable {reason: random}` in the unlikely case the system gives
/// no random bytes.
fn new_forward_id() -> Result<String, Error> {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 16];
    ring::rand::SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| Error::new(ErrorCode::PreviewUnavailable).with("reason", "random"))?;
    Ok(format!(
        "fwd-{}",
        b.iter().map(|x| format!("{x:02x}")).collect::<String>()
    ))
}

/// A file of at most 4 KiB as text; `None` when it is missing, larger, or not text.
fn read_small(path: &std::path::Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 4096 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// The host and port of `wss://host:port/...` (`ws://` too; a bracketed IPv6 host loses its brackets). The port defaults to 443
/// for `wss` and 80 for `ws`.
fn url_host_port(url: &str) -> Option<(String, u16)> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    let default = match scheme {
        "wss" | "https" => 443,
        "ws" | "http" => 80,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    let valid_port = |p: &str| {
        (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse::<u16>().ok())
            .flatten()
            .filter(|&port| port != 0)
    };
    if let Some(v6) = authority.strip_prefix('[') {
        let (host, after) = v6.split_once(']')?;
        host.parse::<Ipv6Addr>().ok()?;
        let port = match after.strip_prefix(':') {
            Some(p) => valid_port(p)?,
            None if after.is_empty() => default,
            None => return None,
        };
        return Some((host.to_string(), port));
    }
    if authority.contains(['[', ']']) {
        return None;
    }
    match authority.rsplit_once(':') {
        Some((host, p)) if !host.is_empty() && !host.contains(':') => {
            Some((host.to_string(), valid_port(p)?))
        }
        Some(_) => None,
        None if !authority.is_empty() => Some((authority.to_string(), default)),
        None => None,
    }
}

/// Whether `host` is certainly not this machine: it resolves, and none of its addresses is a loopback address or one of this machine's
/// own. When the node cannot tell (no answer from the resolver, the interfaces cannot be listed) the port counts as the node's own.
fn surely_elsewhere(host: &str, port: u16) -> bool {
    if host.eq_ignore_ascii_case("localhost") || host.is_empty() {
        return false;
    }
    let Ok(own) = agora_platform::interface_addresses() else {
        return false;
    };
    let addrs: Vec<IpAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![ip],
        Err(_) => match (host, port).to_socket_addrs() {
            Ok(a) => a.map(|a| a.ip()).collect(),
            Err(_) => return false,
        },
    };
    !addrs.is_empty()
        && addrs.iter().all(|ip| {
            let ip = canonical(*ip);
            !ip.is_loopback() && !ip.is_unspecified() && !own.iter().any(|o| canonical(o.ip) == ip)
        })
}

/// An IPv4-mapped IPv6 address as the IPv4 address it is.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

/// The loopback addresses a connection to `port` tries, in the order `localhost` resolves on this machine. Only the two literal
/// loopback addresses are ever used: a resolver that answers `localhost` with anything else changes nothing but the order.
pub fn loopback_order(port: u16) -> [SocketAddr; 2] {
    let v4 = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    let v6 = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), port);
    let v6_first = ("localhost", port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.find(|a| a.ip().is_loopback()))
        .is_some_and(|a| a.is_ipv6());
    if v6_first {
        [v6, v4]
    } else {
        [v4, v6]
    }
}

/// Whether something accepts a connection on `port` on either loopback address.
fn answers_on_loopback(port: u16) -> bool {
    loopback_order(port)
        .iter()
        .any(|a| TcpStream::connect_timeout(a, PROBE).is_ok())
}

/// ADR-0088: what a device signs for a `PreviewOpen` sent through the hub: the domain `preview-action-v1`, one NUL byte, then the
/// node, `open`, the port, the requested seconds (0 for the default, as the request carries it), the nonce and the signature's expiry,
/// each as `F(x)` = decimal byte length, `:`, `x`. Shared vectors: `schema/fixtures/signing/preview-action-v1.json`.
pub fn signed_message(
    node: &str,
    port: u32,
    seconds: u32,
    nonce: &str,
    expires_at_ms: u64,
) -> Vec<u8> {
    let mut out = b"preview-action-v1\0".to_vec();
    for part in [
        node,
        "open",
        &port.to_string(),
        &seconds.to_string(),
        nonce,
        &expires_at_ms.to_string(),
    ] {
        out.extend_from_slice(part.len().to_string().as_bytes());
        out.push(b':');
        out.extend_from_slice(part.as_bytes());
    }
    out
}

/// ADR-0088: an agent's `preview_suggest`, raised as `PreviewSuggested` (a card with Open for the person; no authority). The same port
/// from the same agent is said once a minute at most (a repeat is taken quietly), and an agent says at most
/// [`SUGGESTIONS_PER_HOUR`] different ones an hour (`mesh.rate_limited` beyond). One repeat within the minute is said: the first with
/// a note after the port was said without one (the node's own notice, ADR-0088 Amendment B, has none), so the agent's words reach the
/// card the window keeps for that port.
pub struct Suggestions {
    say: SaySuggestion,
    /// Per agent: each port said, when, and whether it was said with a note.
    recent: Mutex<BTreeMap<String, VecDeque<Said>>>,
}

/// One suggestion said: the port, when, and whether it had a note.
type Said = (u32, std::time::Instant, bool);

/// Records one suggestion: the agent's id, the port, the note.
pub type SaySuggestion = Box<dyn Fn(&str, u32, &str) + Send + Sync>;

/// Different suggestions one agent raises in an hour.
pub const SUGGESTIONS_PER_HOUR: usize = 10;

impl Suggestions {
    /// `say(agent id, port, note)` records the event.
    pub fn new(say: SaySuggestion) -> Self {
        Self {
            say,
            recent: Mutex::new(BTreeMap::new()),
        }
    }

    fn suggest_at(
        &self,
        agent: &str,
        port: u32,
        note: &str,
        now: std::time::Instant,
    ) -> Result<(), ErrorCode> {
        let mut recent = self.recent.lock().unwrap_or_else(|e| e.into_inner());
        // Older than an hour is forgotten, and an agent with nothing left is dropped, so the table holds only the last hour.
        recent.retain(|_, said| {
            while said
                .front()
                .is_some_and(|(_, at, _)| now.duration_since(*at) >= Duration::from_secs(3600))
            {
                said.pop_front();
            }
            !said.is_empty()
        });
        let mine = recent.entry(agent.to_string()).or_default();
        let noted = !note.is_empty();
        if let Some(said) = mine
            .iter_mut()
            .rev()
            .find(|(p, at, _)| *p == port && now.duration_since(*at) < Duration::from_secs(60))
        {
            // Said within the minute: taken quietly, unless it now brings the note it lacked (once).
            if !noted || said.2 {
                return Ok(());
            }
            said.2 = true;
            drop(recent);
            (self.say)(agent, port, note);
            return Ok(());
        }
        if mine.len() >= SUGGESTIONS_PER_HOUR {
            return Err(ErrorCode::MeshRateLimited);
        }
        mine.push_back((port, now, noted));
        drop(recent);
        (self.say)(agent, port, note);
        Ok(())
    }
}

impl crate::mesh_server::PreviewSuggest for Suggestions {
    fn suggest(&self, agent: &agora_core::AgentId, port: u32, note: &str) -> Result<(), ErrorCode> {
        self.suggest_at(agent.as_str(), port, note, std::time::Instant::now())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A free loopback port between 20000 and 30000, outside every system's ephemeral range (Linux 32768+, macOS and Windows 49152+), so no
    /// `:0` bind of another test running at once is given it (t-832 F2290; the rule of `agora`'s `panelcmd` tests): each call starts its
    /// search 97 apart from a per-process counter, and the port is bound and dropped to check that it is free right then.
    fn quiet_port() -> u16 {
        static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let start = (std::process::id() % 10_000 + call.wrapping_mul(97) % 10_000) % 10_000;
        (0..10_000u32)
            // At most 29999, so the cast keeps every value.
            .map(|i| (20_000 + (start + i) % 10_000) as u16)
            .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
            .expect("a free port between 20000 and 30000")
    }

    fn listener() -> (TcpListener, u16) {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let p = l.local_addr().unwrap().port();
        (l, p)
    }

    fn code(e: &Error) -> &str {
        e.code.as_str()
    }

    fn reason(e: &Error) -> Option<&str> {
        match e.params.get("reason") {
            Some(agora_protocol::ParamValue::Str(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    #[test]
    fn signed_bytes_follow_the_shared_vectors() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/signing/preview-action-v1.json");
        let doc: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let cases = doc["cases"].as_array().unwrap();
        assert!(cases.len() >= 3);
        for c in cases {
            let bytes = signed_message(
                c["node"].as_str().unwrap(),
                u32::try_from(c["port"].as_u64().unwrap()).unwrap(),
                u32::try_from(c["expires_seconds"].as_u64().unwrap()).unwrap(),
                c["nonce"].as_str().unwrap(),
                c["expires"].as_u64().unwrap(),
            );
            let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, c["hex"].as_str().unwrap(), "{}", c["name"]);
        }
    }

    #[test]
    fn an_open_names_its_port_and_creator_and_lasts_eight_hours_unless_asked() {
        let (_l, port) = listener();
        let p = Previews::new(Vec::new());
        let (f, changed) = p.open(u32::from(port), 0, "owner", 1_000).unwrap();
        assert!(
            f.forward_id.starts_with("fwd-") && f.forward_id.len() == 4 + 32,
            "{}",
            f.forward_id
        );
        assert_eq!((f.port, f.creator.as_str()), (u32::from(port), "owner"));
        assert_eq!(f.expires_at_ms, 1_000 + 28_800_000);
        assert_eq!(f.state, v1::PreviewState::Open as i32);
        assert_eq!(changed, vec![f.clone()]);
        let (g, _) = p.open(u32::from(port), 999_999, "dev-1", 2_000).unwrap();
        assert_ne!(g.forward_id, f.forward_id);
        assert_eq!(g.expires_at_ms, 2_000 + 86_400_000, "capped at a day");
        assert_eq!(p.list(3_000).0.len(), 2);
    }

    /// ADR-0088 decision 3: a privileged port the owner names passes that rule (and then needs a listener, as any port), and a port
    /// the owner denies is refused whoever asks, alone or in a range; the node's own ports stay refused either way.
    #[test]
    fn the_owners_policy_allows_named_privileged_ports_and_denies_others() {
        let (_l, port) = listener();
        let p = Previews::new(Vec::new());
        let mut ports = PortPolicy::default();
        assert!(ports.take("preview.privileged_ports", "80"));
        p.set_port_policy(ports.clone());
        // Past the privileged rule: what decides now is whether something listens on 80 (on most machines nothing does).
        if let Err(e) = p.open(80, 0, "owner", 1) {
            assert_eq!(reason(&e), Some("not_loopback"));
        }
        assert_eq!(
            reason(&p.open(81, 0, "owner", 1).unwrap_err()),
            Some("privileged")
        );
        assert!(p.open(u32::from(port), 0, "owner", 1).is_ok());
        for denied in [
            format!("{port}"),
            format!("{}-{}", port - 1, port.saturating_add(1)),
            format!("\"{port}\""),
        ] {
            let mut ports = ports.clone();
            assert!(ports.take("preview.denied_ports", &denied));
            p.set_port_policy(ports);
            let e = p.open(u32::from(port), 0, "dev-1", 2).unwrap_err();
            assert_eq!(code(&e), "preview.port_refused");
            assert_eq!(reason(&e), Some("denied"), "{denied}");
        }
        // Denied before anything is asked of the port: a silent one says `denied`, not `not_loopback`; so does a privileged one
        // the owner both names and denies.
        let (l, silent) = listener();
        drop(l);
        let mut both = ports.clone();
        assert!(both.take("preview.denied_ports", &format!("{silent}, 80")));
        p.set_port_policy(both);
        assert_eq!(
            reason(&p.open(u32::from(silent), 0, "owner", 3).unwrap_err()),
            Some("denied")
        );
        assert_eq!(
            reason(&p.open(80, 0, "owner", 3).unwrap_err()),
            Some("denied")
        );
        // A deny entry the node cannot read denies every port.
        let mut typo = PortPolicy::default();
        assert!(!typo.take("preview.denied_ports", "8443 9443"));
        p.set_port_policy(typo);
        assert_eq!(
            reason(&p.open(u32::from(port), 0, "owner", 4).unwrap_err()),
            Some("denied")
        );
        // The node's own ports stay refused even when the owner names one as privileged.
        // Its own folder: the_nodes_own_ports_… runs beside it and removes its folder at the end.
        let dir = std::env::temp_dir().join(format!("agora-preview-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("panel-port"), "80").unwrap();
        let own = Previews::new(vec![PortSource::Port(dir.join("panel-port"))]);
        own.set_port_policy(ports);
        assert_eq!(
            reason(&own.open(80, 0, "owner", 5).unwrap_err()),
            Some("node_port")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ports_out_of_range_privileged_or_silent_are_refused() {
        let p = Previews::new(Vec::new());
        for (port, why) in [
            (0, "invalid"),
            (70_000, "invalid"),
            (22, "privileged"),
            (1023, "privileged"),
        ] {
            let e = p.open(port, 0, "owner", 1).unwrap_err();
            assert_eq!(code(&e), "preview.port_refused");
            assert_eq!(reason(&e), Some(why), "{port}");
        }
        // A port nobody listens on: a quiet one, never a freed `:0` one that another test can be given meanwhile (t-832 F2290).
        let silent = quiet_port();
        let e = p.open(u32::from(silent), 0, "owner", 1).unwrap_err();
        assert_eq!(reason(&e), Some("not_loopback"));
        assert!(p.list(1).0.is_empty());
    }

    #[test]
    fn the_nodes_own_ports_are_refused_whatever_listens_there() {
        let dir = std::env::temp_dir().join(format!("agora-preview-own-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("hub")).unwrap();
        std::fs::create_dir_all(dir.join("link")).unwrap();
        let (_hub, hub) = listener();
        let (_panel, panel) = listener();
        let (_link, link) = listener();
        let (_app, app) = listener();
        std::fs::write(dir.join("hub/listen"), format!("0.0.0.0:{hub}\n")).unwrap();
        std::fs::write(dir.join("link/panel-port"), format!("{panel}")).unwrap();
        std::fs::write(dir.join("link/url"), format!("wss://127.0.0.1:{link}")).unwrap();
        let p = Previews::new(default_sources(&dir));
        for port in [hub, panel, link] {
            let e = p.open(u32::from(port), 0, "owner", 1).unwrap_err();
            assert_eq!(reason(&e), Some("node_port"), "{port}");
        }
        assert!(
            p.open(u32::from(app), 0, "owner", 1).is_ok(),
            "any other listening port opens"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_hub_address_counts_unless_it_is_surely_another_machine() {
        assert_eq!(
            url_host_port("wss://hub.example:7443"),
            Some(("hub.example".into(), 7443))
        );
        assert_eq!(
            url_host_port("wss://[::1]:9000/x"),
            Some(("::1".into(), 9000))
        );
        assert_eq!(url_host_port("wss://box"), Some(("box".into(), 443)));
        assert_eq!(url_host_port("ftp://box:1"), None);
        assert!(!surely_elsewhere("localhost", 7443));
        assert!(!surely_elsewhere("127.0.0.1", 7443));
        assert!(!surely_elsewhere("::1", 7443));
        assert!(
            !surely_elsewhere("name.that-does-not-resolve.invalid", 7443),
            "unsure counts as own"
        );
        // TEST-NET-3, never an address of this machine.
        assert!(surely_elsewhere("203.0.113.9", 7443));
    }

    #[test]
    fn at_most_eight_are_open_and_closing_frees_a_place() {
        let (_l, port) = listener();
        let p = Previews::new(Vec::new());
        let ids: Vec<String> = (0..MAX_FORWARDS)
            .map(|_| p.open(u32::from(port), 0, "owner", 1).unwrap().0.forward_id)
            .collect();
        let e = p.open(u32::from(port), 0, "owner", 1).unwrap_err();
        assert_eq!(code(&e), "preview.limit");
        let changed = p.close(&ids[2], false, 2).unwrap();
        assert_eq!(changed.len(), 1);
        assert_eq!(
            changed[0].close_reason,
            v1::PreviewCloseReason::Closed as i32
        );
        let again = p.open(u32::from(port), 0, "owner", 3).unwrap().0.forward_id;
        assert!(!ids.contains(&again), "ids are not reused");
        let all = p.close("", true, 4).unwrap();
        assert_eq!(all.len(), MAX_FORWARDS);
        assert!(p.list(5).0.is_empty());
    }

    #[test]
    fn close_needs_exactly_one_of_an_id_and_all() {
        let p = Previews::new(Vec::new());
        assert_eq!(
            code(&p.close("", false, 1).unwrap_err()),
            "protocol.invalid_message"
        );
        assert_eq!(
            code(&p.close("fwd-1", true, 1).unwrap_err()),
            "protocol.invalid_message"
        );
        assert_eq!(
            code(&p.close("fwd-1", false, 1).unwrap_err()),
            "preview.unknown"
        );
        assert!(
            p.close("", true, 1).unwrap().is_empty(),
            "closing all of none is fine"
        );
    }

    #[test]
    fn a_forward_ends_at_its_expiry_and_a_late_connect_hears_so() {
        let (_l, port) = listener();
        let p = Previews::new(Vec::new());
        let (f, _) = p.open(u32::from(port), 60, "owner", 1_000).unwrap();
        assert_eq!(p.target(&f.forward_id, 60_999).0.unwrap(), port);
        let ended = p.sweep(61_000);
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].state, v1::PreviewState::Expired as i32);
        assert!(p.sweep(61_001).is_empty(), "announced once");
        assert_eq!(
            code(&p.target(&f.forward_id, 61_001).0.unwrap_err()),
            "preview.expired"
        );
        assert_eq!(
            code(&p.target("fwd-77", 61_001).0.unwrap_err()),
            "preview.unknown"
        );
        assert_eq!(
            code(&p.close(&f.forward_id, false, 61_001).unwrap_err()),
            "preview.unknown"
        );
    }

    #[test]
    fn a_stopping_node_ends_every_forward() {
        let (_l, port) = listener();
        let p = Previews::new(Vec::new());
        p.open(u32::from(port), 0, "owner", 1).unwrap();
        let ended = p.stop_all();
        assert_eq!(
            ended[0].close_reason,
            v1::PreviewCloseReason::NodeStopped as i32
        );
        assert!(p.list(2).0.is_empty());
    }

    /// A CA (PEM) and a TLS server on loopback showing a leaf it signed; the server answers handshakes until the test ends.
    fn tls_server(dir: &std::path::Path, name: &str) -> (std::path::PathBuf, u16) {
        use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
        let ca_key = KeyPair::generate().unwrap();
        let mut cp = CertificateParams::new(Vec::<String>::new()).unwrap();
        cp.distinguished_name = rcgen::DistinguishedName::new();
        cp.distinguished_name
            .push(rcgen::DnType::CommonName, "test hub CA");
        cp.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        let ca = cp.self_signed(&ca_key).unwrap();
        let issuer = Issuer::from_ca_cert_pem(&ca.pem(), &ca_key).unwrap();
        let leaf_key = KeyPair::generate().unwrap();
        let leaf = CertificateParams::new(vec!["localhost".to_string()])
            .unwrap()
            .signed_by(&leaf_key, &issuer)
            .unwrap();
        let ca_file = dir.join(format!("{name}.pem"));
        std::fs::write(&ca_file, ca.pem()).unwrap();
        let config = Arc::new(
            rustls::ServerConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![leaf.der().clone()],
                rustls::pki_types::PrivateKeyDer::Pkcs8(leaf_key.serialize_der().into()),
            )
            .unwrap(),
        );
        let (l, port) = listener();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { return };
                let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                let mut c = rustls::ServerConnection::new(Arc::clone(&config)).unwrap();
                while c.is_handshaking() {
                    if c.complete_io(&mut s).is_err() {
                        break;
                    }
                }
            }
        });
        (ca_file, port)
    }

    #[test]
    fn a_recorded_desktop_tunnel_port_is_the_nodes_own() {
        let dir =
            std::env::temp_dir().join(format!("agora-preview-tunnels-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("desktop/tunnels")).unwrap();
        let (_tunnel, tunnel) = listener();
        let (_app, app) = listener();
        std::fs::write(dir.join("desktop/tunnels").join(tunnel.to_string()), b"").unwrap();
        std::fs::write(dir.join("desktop/tunnels/not-a-port"), b"").unwrap();
        let p = Previews::new(default_sources(&dir));
        assert_eq!(
            reason(&p.open(u32::from(tunnel), 0, "owner", 1).unwrap_err()),
            Some("node_port")
        );
        assert!(p.open(u32::from(app), 0, "owner", 1).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_port_that_shows_a_known_hubs_certificate_is_the_nodes_own() {
        let dir = std::env::temp_dir().join(format!("agora-preview-tls-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (hub_ca, hub) = tls_server(&dir, "hub");
        let (_other_ca, other) = tls_server(&dir, "other");
        let (_plain, plain) = listener();
        let p = Previews::new(vec![PortSource::HubCa(hub_ca)]);
        let e = p.open(u32::from(hub), 0, "owner", 1).unwrap_err();
        assert_eq!(
            reason(&e),
            Some("node_port"),
            "a hub with no listen file this node can read"
        );
        assert!(
            p.open(u32::from(other), 0, "owner", 1).is_ok(),
            "a TLS server under another CA"
        );
        assert!(
            p.open(u32::from(plain), 0, "owner", 1).is_ok(),
            "a server that speaks no TLS"
        );
        // A hub whose CA this node cannot read, known by its CA's name.
        let named = Previews::new(vec![PortSource::HubIssuer("test hub CA".into())]);
        assert_eq!(
            reason(&named.open(u32::from(other), 0, "owner", 1).unwrap_err()),
            Some("node_port")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_two_loopback_literals_are_ever_tried() {
        let order = loopback_order(3000);
        assert!(order
            .iter()
            .all(|a| a.ip().is_loopback() && a.port() == 3000));
        assert_ne!(order[0].ip(), order[1].ip());
    }

    /// ADR-0088: an agent's suggestion is said once a minute per port, and at most ten different ones an hour.
    #[test]
    fn suggestions_are_said_once_and_bounded() {
        let said = std::sync::Arc::new(Mutex::new(Vec::new()));
        let log = std::sync::Arc::clone(&said);
        let s = Suggestions::new(Box::new(move |a, p, n| {
            log.lock().unwrap().push((a.to_string(), p, n.to_string()))
        }));
        let t0 = std::time::Instant::now();
        assert_eq!(s.suggest_at("agent-1", 5173, "vite", t0), Ok(()));
        assert_eq!(
            s.suggest_at("agent-1", 5173, "vite", t0 + Duration::from_secs(10)),
            Ok(()),
            "a repeat is taken quietly"
        );
        assert_eq!(said.lock().unwrap().len(), 1);
        assert_eq!(
            s.suggest_at("agent-1", 5173, "vite", t0 + Duration::from_secs(61)),
            Ok(())
        );
        assert_eq!(said.lock().unwrap().len(), 2);
        for p in 0..8 {
            assert_eq!(
                s.suggest_at("agent-1", 3000 + p, "", t0 + Duration::from_secs(70)),
                Ok(())
            );
        }
        assert_eq!(
            s.suggest_at("agent-1", 4000, "", t0 + Duration::from_secs(70)),
            Err(ErrorCode::MeshRateLimited)
        );
        assert_eq!(
            s.suggest_at("agent-2", 4000, "", t0 + Duration::from_secs(70)),
            Ok(()),
            "per agent"
        );
        assert_eq!(
            s.suggest_at("agent-1", 4000, "", t0 + Duration::from_secs(3700)),
            Ok(()),
            "an hour later"
        );
        let held = s.recent.lock().unwrap();
        assert_eq!(
            held.keys().map(String::as_str).collect::<Vec<_>>(),
            ["agent-1"],
            "an agent quiet for an hour is dropped"
        );
        drop(held);
        // ADR-0088 Amendment B: the node's notice (no note) and then the agent's own words for the port, within the minute: the words
        // are said once, and count as no new port.
        let said_before = said.lock().unwrap().len();
        let t1 = t0 + Duration::from_secs(7300);
        assert_eq!(s.suggest_at("agent-3", 5173, "", t1), Ok(()));
        assert_eq!(
            s.suggest_at("agent-3", 5173, "", t1 + Duration::from_secs(5)),
            Ok(())
        );
        assert_eq!(
            s.suggest_at("agent-3", 5173, "vite", t1 + Duration::from_secs(6)),
            Ok(())
        );
        assert_eq!(
            s.suggest_at("agent-3", 5173, "vite again", t1 + Duration::from_secs(7)),
            Ok(())
        );
        assert_eq!(
            s.suggest_at("agent-3", 5173, "", t1 + Duration::from_secs(8)),
            Ok(())
        );
        assert_eq!(
            said.lock().unwrap()[said_before..],
            [
                ("agent-3".to_string(), 5173, String::new()),
                ("agent-3".to_string(), 5173, "vite".to_string())
            ]
        );
        assert_eq!(s.recent.lock().unwrap()["agent-3"].len(), 1);
    }

    #[test]
    fn f457_url_host_port_rejects_plus_in_port() {
        assert_eq!(url_host_port("wss://localhost:+443/"), None);
        assert_eq!(url_host_port("wss://[::1]:+443/"), None);
        assert_eq!(
            url_host_port("wss://localhost:443/"),
            Some(("localhost".into(), 443))
        );
        let mut p = PortPolicy::default();
        assert!(!p.take("preview.privileged_ports", "+80"));
    }

    #[test]
    fn f516931_url_host_port_rejects_port_zero_and_malformed_authority() {
        for bad in [
            "wss://localhost:0/",
            "wss://[::1]:0/",
            "wss://foo:bar:443/",
            "wss://::1:443/",
            "wss://[not-ipv6]:443/",
            "wss://localhost]:443/",
            "wss://:443/",
        ] {
            assert_eq!(url_host_port(bad), None, "{bad}");
        }
    }
}
