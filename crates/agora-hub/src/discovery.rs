//! Finding a hub on the local network (docs/specs/pairing.md section 3), both halves in one place so they cannot drift: the responder
//! the hub runs **only while it is open for pairing**, and the finder `agora join` runs without an address.
//!
//! `std::net::UdpSocket` only (and `agora_platform::bind_udp_v6only` for the responder's IPv6 socket). IPv4: a directed or limited
//! broadcast query to [`DISCOVERY_PORT`]. IPv6 (M7.5): a link-local multicast query to [`GROUP6`] on each interface, which the responder
//! joins per interface while it is open; an IPv6 reply comes from a link-local address no certificate can name, so it is an
//! `AGORA-DISCO2` exchange whose reply lists the hub's addresses ([`announcement2`]), and the finder offers only one on the link it
//! heard the reply on ([`on_link`]).
//!
//! What an answer is: **a candidate address, never trust.** The answer carries the hub's name, its port and the SHA-256 of its CA, all
//! public. Nothing is sent to the hub because it answered and nothing is believed: the machine still does the whole pairing exchange
//! (section 5), and a party that announces itself falsely gets a hub that cannot make the number on the owner's screen match.
//!
//! What the responder never does: answer while the switch is closed (the socket does not exist then), answer a datagram that is not a
//! full-size request (so a reply is never larger than what asked for it, and a spoofed source cannot be used to amplify), answer faster
//! than [`GLOBAL_PER_SECOND`] a second for the whole hub, answer more than [`PER_SOURCE`] searches in [`PER_SOURCE_WINDOW_MS`] from one
//! address (a copy of a search counted already is answered again at most once each [`COPY_INTERVAL_MS`]), or announce an
//! address that is not in the hub's certificate (a machine that dials it could not pass step 6b).

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agora_protocol::v1::HubAnnouncement;
use prost::Message;

/// The UDP port a hub that is open for pairing listens on.
pub const DISCOVERY_PORT: u16 = 7446;
/// The first bytes of a request.
pub const PREFIX: &[u8; 12] = b"AGORA-DISCO1";
/// A request is exactly this long at least: 12 bytes of prefix, 16 random bytes, padding. A reply is never longer than this.
pub const REQUEST_LEN: usize = 128;
/// The first bytes of a request that asks for the hub's addresses too (M7.5). Its reply may be as long as [`REQUEST2_LEN`].
pub const PREFIX2: &[u8; 12] = b"AGORA-DISCO2";
/// An `AGORA-DISCO2` request is at least this long (the same shape as [`REQUEST_LEN`]'s, padded further), and its reply never longer.
pub const REQUEST2_LEN: usize = 512;
/// The IPv6 group a finder asks on each interface: link-local scope (not an IANA-assigned address).
pub const GROUP6: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 0x7446);
/// At most this many addresses in an `AGORA-DISCO2` reply (fewer when they do not fit [`REQUEST2_LEN`]).
pub const MAX_ADDRESSES: usize = 8;
/// At most this many replies a second for the whole hub (the spec's figure).
pub const GLOBAL_PER_SECOND: usize = 10;
/// At most this many searches (requests with distinct random bytes) from one source address are answered in the window below.
pub const PER_SOURCE: usize = 3;
pub const PER_SOURCE_WINDOW_MS: u64 = 10_000;
/// A copy of a search counted already (the same random bytes from the same source: sent to both broadcast addresses, or repeated
/// because a datagram can be lost) is answered again at most this often, and is not counted again (audit F920).
pub const COPY_INTERVAL_MS: u64 = 1_000;
/// Sources remembered at once (the hub-wide rate lets at most 100 new ones into a window); a full table drops new sources instead of forgetting old ones (a flood from many spoofed addresses
/// cannot reset anyone's count, it can only make discovery miss until the window passes).
const MAX_SOURCES: usize = 32;
/// The finder keeps at most this many hubs; further answers are dropped.
pub const MAX_FOUND: usize = 8;
/// The finder reads at most this many datagrams from one socket in one pass, so a flood cannot hold it past its deadline.
const READS_PER_PASS: usize = 32;
const MAX_NAME_BYTES: usize = 48;
const MAX_VERSION_BYTES: usize = 16;

/// The request a finder sends: prefix, 16 random bytes, zero padding to [`REQUEST_LEN`].
pub fn request(random: [u8; 16]) -> [u8; REQUEST_LEN] {
    let mut r = [0u8; REQUEST_LEN];
    r[..12].copy_from_slice(PREFIX);
    r[12..28].copy_from_slice(&random);
    r
}

/// True for a datagram the responder may answer: the prefix and at least [`REQUEST_LEN`] bytes.
pub fn is_request(datagram: &[u8]) -> bool {
    datagram.len() >= REQUEST_LEN && datagram.starts_with(PREFIX)
}

/// The `AGORA-DISCO2` request a finder sends: prefix, 16 random bytes, zero padding to [`REQUEST2_LEN`].
pub fn request2(random: [u8; 16]) -> [u8; REQUEST2_LEN] {
    let mut r = [0u8; REQUEST2_LEN];
    r[..12].copy_from_slice(PREFIX2);
    r[12..28].copy_from_slice(&random);
    r
}

/// True for an `AGORA-DISCO2` request: its prefix and at least [`REQUEST2_LEN`] bytes.
pub fn is_request2(datagram: &[u8]) -> bool {
    datagram.len() >= REQUEST2_LEN && datagram.starts_with(PREFIX2)
}

/// An address worth announcing: one a machine on the network could dial (never loopback, unspecified, multicast or link-local).
fn announceable(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            !(a.is_loopback()
                || a.is_unspecified()
                || a.is_multicast()
                || a.is_broadcast()
                || a.is_link_local())
        }
        IpAddr::V6(a) => {
            !(a.is_loopback()
                || a.is_unspecified()
                || a.is_multicast()
                || (a.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

fn cut(s: &str, max: usize) -> &str {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// The reply, always at most [`REQUEST_LEN`] bytes: the name and version are cut to fit.
pub fn announcement(name: &str, port: u16, ca_fingerprint: [u8; 32], version: &str) -> Vec<u8> {
    HubAnnouncement {
        name: cut(name, MAX_NAME_BYTES).to_string(),
        port: u32::from(port),
        ca_fingerprint: ca_fingerprint.to_vec(),
        accepts_pairing: true,
        version: cut(version, MAX_VERSION_BYTES).to_string(),
        addresses: Vec::new(),
        // Set only in answer to `AGORA-FIND1` (ADR-0086 step 3).
        epoch: 0,
    }
    .encode_to_vec()
}

/// The reply to an `AGORA-DISCO2` request: [`announcement`]'s fields and the addresses worth announcing among `addresses` (at most
/// [`MAX_ADDRESSES`], in their order, as many as fit [`REQUEST2_LEN`] bytes).
pub fn announcement2(
    name: &str,
    port: u16,
    ca_fingerprint: [u8; 32],
    version: &str,
    addresses: &[IpAddr],
) -> Vec<u8> {
    let mut a = HubAnnouncement {
        name: cut(name, MAX_NAME_BYTES).to_string(),
        port: u32::from(port),
        ca_fingerprint: ca_fingerprint.to_vec(),
        accepts_pairing: true,
        version: cut(version, MAX_VERSION_BYTES).to_string(),
        addresses: Vec::new(),
        epoch: 0,
    };
    for ip in addresses
        .iter()
        .filter(|ip| announceable(ip))
        .take(MAX_ADDRESSES)
    {
        a.addresses.push(ip.to_string());
        if a.encoded_len() > REQUEST2_LEN {
            a.addresses.pop();
            break;
        }
    }
    a.encode_to_vec()
}

/// A hub that answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    /// The address the answer came from and the hub's port: what `agora join` would be given.
    pub addr: SocketAddr,
    pub ca_fingerprint: [u8; 32],
    pub version: String,
}

/// Text from the network is untrusted: no control character or character in the shared hidden-character policy may make one name
/// look like another.
fn plain(s: &str) -> bool {
    !s.is_empty()
        && !s
            .chars()
            .any(|c| c.is_control() || agora_core::text::is_hidden(c))
}

/// Reads an answer, or `None` for anything that is not one (too long, not a message, not accepting, no name, an unusable port or
/// fingerprint, text that is not plain).
pub fn parse_announcement(datagram: &[u8], from: IpAddr) -> Option<Found> {
    if datagram.len() > REQUEST_LEN {
        return None;
    }
    parse_within(datagram, from).map(|(f, _)| f)
}

/// Reads an answer to an `AGORA-DISCO2` request ([`parse_announcement`]'s checks, at most [`REQUEST2_LEN`] bytes) and the addresses it
/// lists that are worth dialling (at most [`MAX_ADDRESSES`]; hints only, see [`on_link`]).
pub fn parse_announcement2(datagram: &[u8], from: IpAddr) -> Option<(Found, Vec<IpAddr>)> {
    if datagram.len() > REQUEST2_LEN {
        return None;
    }
    parse_within(datagram, from)
}

fn parse_within(datagram: &[u8], from: IpAddr) -> Option<(Found, Vec<IpAddr>)> {
    let a = HubAnnouncement::decode(datagram).ok()?;
    let port = u16::try_from(a.port).ok().filter(|p| *p != 0)?;
    let fp: [u8; 32] = a.ca_fingerprint.as_slice().try_into().ok()?;
    if !a.accepts_pairing || !plain(&a.name) || a.name.len() > MAX_NAME_BYTES {
        return None;
    }
    if a.version.len() > MAX_VERSION_BYTES || (!a.version.is_empty() && !plain(&a.version)) {
        return None;
    }
    let addresses = a
        .addresses
        .iter()
        .filter_map(|t| t.parse::<IpAddr>().ok())
        .filter(announceable)
        .take(MAX_ADDRESSES)
        .collect();
    Some((
        Found {
            name: a.name,
            addr: SocketAddr::new(from, port),
            ca_fingerprint: fp,
            version: a.version,
        },
        addresses,
    ))
}

/// The address to dial among those a hub listed, for a reply heard on an interface whose own addresses are `prefixes` (address and
/// prefix length): the first IPv6 one in the prefix of one of them, never one off that link. `None` when there is none (the hub is
/// then not offered from that reply).
pub fn on_link(addresses: &[IpAddr], prefixes: &[(Ipv6Addr, u8)]) -> Option<Ipv6Addr> {
    let same = |a: &Ipv6Addr, b: &Ipv6Addr, len: u8| {
        if len == 0 || len > 128 {
            return false;
        }
        let mask = u128::MAX << (128 - u32::from(len));
        (u128::from(*a) & mask) == (u128::from(*b) & mask)
    };
    addresses.iter().find_map(|ip| match ip {
        IpAddr::V6(a) if announceable(ip) && prefixes.iter().any(|(p, len)| same(a, p, *len)) => {
            Some(*a)
        }
        _ => None,
    })
}

/// The fingerprint as `agora hub fingerprint` prints it: upper-case hex pairs separated by colons.
pub fn fingerprint_text(fp: &[u8; 32]) -> String {
    fp.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// The short form a person compares: the first 12 bytes (96 bits) of the CA's SHA-256 as 24 hex digits in 6 groups of 4
/// (`566A D067 41A8 B995 CD07 C464`).
/// `agora pair open` and `agora pair status` print the same on the hub's screen, and `agora join` shows it for each hub it found. It is
/// for human comparison; the machine itself compares all 32 bytes.
pub fn short_fingerprint(fp: &[u8; 32]) -> String {
    fp[..12]
        .chunks(2)
        .map(|c| format!("{:02X}{:02X}", c[0], c[1]))
        .collect::<Vec<_>>()
        .join(" ")
}

// ---- rate limits (pure: the caller gives the time) ----

/// One search counted for a source: when it was counted, its random bytes (none for a caller that gives none), and when a reply to
/// a copy of it was last let through or a reply to it last sent ([`ReplyLimits::answered`]); none until the first copy.
struct Counted {
    at: u64,
    nonce: Option<[u8; 16]>,
    last: Option<u64>,
}

/// Per source: the searches counted in the window.
type Sent = VecDeque<Counted>;

#[derive(Default)]
pub struct ReplyLimits {
    global: VecDeque<u64>,
    sources: HashMap<(IpAddr, u32), Sent>,
}

impl ReplyLimits {
    pub fn new() -> Self {
        Self::default()
    }

    /// True when a reply to `source` may be sent at `now_ms`; counts it when so.
    pub fn allow(&mut self, source: IpAddr, now_ms: u64) -> bool {
        self.allow_request(source, None, now_ms)
    }

    /// [`Self::allow`] for a request carrying the random bytes `nonce`. The source's budget counts searches, not datagrams: a copy of
    /// a search counted already in the window (the query sent to the limited and the directed broadcast address, or sent again because
    /// a datagram can be lost) is not counted again, and is answered again at most once each [`COPY_INTERVAL_MS`]. So one search
    /// spends one of the source's [`PER_SOURCE`], a reply that was lost is made good by a later copy, and a search made again at once
    /// is still answered (audit F920). The hub-wide [`GLOBAL_PER_SECOND`] counts every reply, copies too.
    pub fn allow_request(&mut self, source: IpAddr, nonce: Option<[u8; 16]>, now_ms: u64) -> bool {
        self.allow_scoped(source, 0, nonce, now_ms)
    }

    /// [`Self::allow_request`] for a source with its IPv6 scope (the interface a link-local address belongs to; 0 for any other): the
    /// same link-local address on two interfaces is two sources.
    pub fn allow_scoped(
        &mut self,
        source: IpAddr,
        scope: u32,
        nonce: Option<[u8; 16]>,
        now_ms: u64,
    ) -> bool {
        let source = (source, scope);
        while self
            .global
            .front()
            .is_some_and(|t| now_ms.saturating_sub(*t) >= 1_000)
        {
            self.global.pop_front();
        }
        if self.global.len() >= GLOBAL_PER_SECOND {
            return false;
        }
        if !self.sources.contains_key(&source) && self.sources.len() >= MAX_SOURCES {
            self.sources.retain(|_, q| {
                q.back()
                    .is_some_and(|c| now_ms.saturating_sub(c.at) < PER_SOURCE_WINDOW_MS)
            });
            if self.sources.len() >= MAX_SOURCES {
                return false;
            }
        }
        let q = self.sources.entry(source).or_default();
        while q
            .front()
            .is_some_and(|c| now_ms.saturating_sub(c.at) >= PER_SOURCE_WINDOW_MS)
        {
            q.pop_front();
        }
        if let Some(c) = q.iter_mut().find(|c| nonce.is_some() && c.nonce == nonce) {
            if c.last
                .is_some_and(|t| now_ms.saturating_sub(t) < COPY_INTERVAL_MS)
            {
                return false;
            }
            // Marked now, whatever comes of it: a copy that gets silence too (an address the certificate does not name, a query
            // from off the link) waits its second like an answered one, so one source cannot spend the hub-wide budget (F2210).
            c.last = Some(now_ms);
            self.global.push_back(now_ms);
            return true;
        }
        if q.len() >= PER_SOURCE {
            return false;
        }
        q.push_back(Counted {
            at: now_ms,
            nonce,
            last: None,
        });
        self.global.push_back(now_ms);
        true
    }

    /// A reply to the search with the random bytes `nonce` from `source` was sent at `now_ms`: its copies wait
    /// [`COPY_INTERVAL_MS`] from now.
    pub fn answered(&mut self, source: IpAddr, nonce: [u8; 16], now_ms: u64) {
        self.answered_scoped(source, 0, nonce, now_ms);
    }

    /// [`Self::answered`] for a scoped source ([`Self::allow_scoped`]).
    pub fn answered_scoped(&mut self, source: IpAddr, scope: u32, nonce: [u8; 16], now_ms: u64) {
        if let Some(c) = self
            .sources
            .get_mut(&(source, scope))
            .and_then(|q| q.iter_mut().find(|c| c.nonce == Some(nonce)))
        {
            c.last = Some(now_ms);
        }
    }
}

// ---- the responder ----

/// What the responder needs to know, all of it public.
pub struct Config {
    /// The UDP port to listen on ([`DISCOVERY_PORT`]; a test uses another).
    pub port: u16,
    /// The local address to bind (`0.0.0.0` for the network; a test binds loopback).
    pub bind: Ipv4Addr,
    /// The hub's name as shown to a person (its host name).
    pub name: Box<dyn Fn() -> String + Send + Sync>,
    /// The port of the hub's `wss://` listener.
    pub hub_port: u16,
    /// SHA-256 of the CA certificate's DER.
    pub ca_fingerprint: [u8; 32],
    pub version: &'static str,
    /// The addresses in the hub's certificate. The responder answers an IPv4 query only from an address in this list, and an
    /// `AGORA-DISCO2` reply lists them.
    pub addresses: Box<dyn Fn() -> Vec<IpAddr> + Send + Sync>,
    /// M7.5: also answer IPv6 queries, with what the hub's command gives (this crate has no platform code): a second socket on the
    /// same port that carries IPv6 only joins [`GROUP6`] on each interface listed. An interface the system will not join is skipped
    /// quietly, and with none (or no IPv6 socket) only IPv4 answers. `None`: IPv4 only.
    pub ipv6: Option<Ipv6>,
    /// ADR-0086 step 3: what an `AGORA-FIND1` request is answered for while the hub serves: its group id and its epoch (`None` when it
    /// has no record or stepped down: silence). With it the socket stays bound while the hub runs, and DISCO is answered only while the
    /// pairing switch is open; without it (`None`) the socket is bound only while the switch is open, as before.
    pub find: Option<FindFacts>,
}

/// ADR-0086 step 3: a serving hub's group id and epoch, read at each `AGORA-FIND1` request.
pub type FindFacts = Box<dyn Fn() -> Option<(String, u64)> + Send + Sync>;

/// The `AGORA-FIND1` nonces a hub answered, the last [`FIND_NONCES`]: a request captured and sent again from another address gets
/// nothing.
#[derive(Default)]
struct FindNonces {
    order: VecDeque<[u8; 16]>,
    seen: std::collections::HashSet<[u8; 16]>,
}

const FIND_NONCES: usize = 4096;

impl FindNonces {
    fn first_use(&mut self, nonce: [u8; 16]) -> bool {
        if !self.seen.insert(nonce) {
            return false;
        }
        self.order.push_back(nonce);
        if self.order.len() > FIND_NONCES {
            if let Some(old) = self.order.pop_front() {
                self.seen.remove(&old);
            }
        }
        true
    }
}

/// ADR-0086 step 3: the reply to an `AGORA-FIND1` request: the hub's name, port, version, the addresses worth announcing and its epoch;
/// no fingerprint and no pairing flag. At most `most` bytes (addresses dropped from the end until it fits).
pub fn find_answer(
    name: &str,
    port: u16,
    version: &str,
    addresses: &[IpAddr],
    epoch: u64,
    most: usize,
) -> Vec<u8> {
    let mut a = HubAnnouncement {
        name: cut(name, MAX_NAME_BYTES).to_string(),
        port: u32::from(port),
        version: cut(version, MAX_VERSION_BYTES).to_string(),
        epoch,
        ..Default::default()
    };
    for ip in addresses
        .iter()
        .filter(|ip| announceable(ip))
        .take(MAX_ADDRESSES)
    {
        a.addresses.push(ip.to_string());
        if a.encoded_len() > most {
            a.addresses.pop();
            break;
        }
    }
    a.encode_to_vec()
}

/// How the responder gets its IPv6 socket and the interfaces to listen on (given by the hub's command).
pub struct Ipv6 {
    /// A UDP socket bound to `[::]:port` that carries IPv6 only (`agora_platform::bind_udp_v6only`).
    pub bind: Box<dyn Fn(u16) -> io::Result<UdpSocket> + Send + Sync>,
    /// The indexes of the interfaces that are up, not loopback, with an IPv6 address.
    pub interfaces: Box<dyn Fn() -> Vec<u32> + Send + Sync>,
}

/// How long an answerer on the discovery port waits for one datagram. Its end comes by [`wake`]; this is the net below that, should the
/// datagram not arrive. A wait of 100 ms, only to see its stop, woke an idle hub 20 times a second (t-19500).
pub(crate) const ANSWER_WAIT: Duration = Duration::from_secs(5);

/// Ends the wait of the answerer whose socket is bound at `local`: an empty datagram to that very address, or to this machine's own
/// where it is bound to all. Sent after the stop is set, so the answerer sees the stop whether it waits already or not.
fn wake(local: SocketAddr) {
    let (to, any): (IpAddr, IpAddr) = match local.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => {
            (Ipv4Addr::LOCALHOST.into(), Ipv4Addr::UNSPECIFIED.into())
        }
        IpAddr::V6(ip) if ip.is_unspecified() => (
            std::net::Ipv6Addr::LOCALHOST.into(),
            std::net::Ipv6Addr::UNSPECIFIED.into(),
        ),
        ip @ IpAddr::V4(_) => (ip, Ipv4Addr::UNSPECIFIED.into()),
        ip @ IpAddr::V6(_) => (ip, std::net::Ipv6Addr::UNSPECIFIED.into()),
    };
    // From a socket of its own: a datagram that bounces shows up as an error at the sender's next read on Windows.
    if let Ok(s) = UdpSocket::bind((any, 0)) {
        let _ = s.send_to(&[], (to, local.port()));
    }
}

/// Ends the answerers of the sockets bound at `locals` and waits for them, but for the one that calls this (it holds the last of a
/// [`Responder`] and ends by itself). `stop` ends them, never a datagram: that only ends their wait, and is sent again until they are
/// gone, as one may be lost.
pub(crate) fn end_answerers(
    stop: &AtomicBool,
    locals: &[SocketAddr],
    mut threads: Vec<JoinHandle<()>>,
) {
    stop.store(true, Ordering::SeqCst);
    let cur = std::thread::current().id();
    threads.retain(|t| t.thread().id() != cur);
    let mut round = 0u32;
    while threads.iter().any(|t| !t.is_finished()) {
        if round.is_multiple_of(25) {
            locals.iter().copied().for_each(wake);
        }
        round += 1;
        std::thread::sleep(Duration::from_millis(2));
    }
    for t in threads {
        let _ = t.join();
    }
}

/// Room for any datagram: on Windows one larger than the buffer is an error, not a cut one, and an answerer rests after an error.
pub(crate) const ANY_DATAGRAM: usize = 65_536;

struct Running {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    local: SocketAddr,
    /// Where each of the threads' sockets is bound.
    sockets: Vec<SocketAddr>,
    /// The interfaces whose IPv6 group membership the responder holds while open (their indexes).
    joined6: Vec<u32>,
}

pub struct Responder {
    cfg: Config,
    /// Whether the pairing switch is open (DISCO is answered only then when [`Config::find`] keeps the socket bound).
    pairing_open: AtomicBool,
    find_nonces: Mutex<FindNonces>,
    limits: Mutex<ReplyLimits>,
    started: Instant,
    running: Mutex<Option<Running>>,
    /// The interfaces whose IPv6 group the responder joined, as `answer` reads them (a lock of its own: `sync` holds `running` while
    /// it waits for the threads that call `answer`).
    scopes6: Mutex<Vec<u32>>,
}

/// The local address the system would send from to reach `peer`: a UDP socket "connected" to it sends nothing and only picks a route.
fn local_toward(peer: SocketAddr) -> Option<IpAddr> {
    let any = match peer {
        SocketAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        SocketAddr::V6(_) => SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, 0)),
    };
    let s = UdpSocket::bind(any).ok()?;
    s.connect(peer).ok()?;
    s.local_addr().ok().map(|a| a.ip())
}

impl Responder {
    pub fn new(cfg: Config) -> Arc<Self> {
        Arc::new(Self {
            cfg,
            pairing_open: AtomicBool::new(false),
            find_nonces: Mutex::new(FindNonces::default()),
            limits: Mutex::new(ReplyLimits::new()),
            started: Instant::now(),
            running: Mutex::new(None),
            scopes6: Mutex::new(Vec::new()),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The socket exists exactly while `open` is true: it is bound when the switch opens and closed (and the thread ended) before this
    /// returns when it closes. A hub that cannot bind the port (another hub on this machine has it) simply stays silent; the error is
    /// returned for the caller to say once.
    pub fn sync(self: &Arc<Self>, open: bool) -> io::Result<()> {
        self.pairing_open.store(open, Ordering::SeqCst);
        // ADR-0086 step 3: a hub that answers `AGORA-FIND1` keeps the socket while it runs.
        let open = open || self.cfg.find.is_some();
        let mut running = self.lock();
        if !open {
            if let Some(r) = running.take() {
                end_answerers(&r.stop, &r.sockets, r.threads);
            }
            self.set_scopes6(Vec::new());
            return Ok(());
        }
        if running.is_some() {
            return Ok(());
        }
        let socket = UdpSocket::bind(SocketAddr::from((self.cfg.bind, self.cfg.port)))?;
        socket.set_read_timeout(Some(ANSWER_WAIT))?;
        let local = socket.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        let me = Arc::downgrade(self);
        let flag = Arc::clone(&stop);
        threads.push(std::thread::spawn(move || {
            Self::serve_weak(me, &socket, &flag)
        }));
        // IPv6: the same port, its own socket, the group joined on each interface that will have it; none joined, no socket.
        let mut joined6 = Vec::new();
        let mut sockets = vec![local];
        if let Some(v6) = &self.cfg.ipv6 {
            if let Ok(socket6) = (v6.bind)(local.port()) {
                for i in (v6.interfaces)() {
                    if socket6.join_multicast_v6(&GROUP6, i).is_ok() {
                        joined6.push(i);
                    }
                }
                if !joined6.is_empty() && socket6.set_read_timeout(Some(ANSWER_WAIT)).is_ok() {
                    sockets.extend(socket6.local_addr());
                    // Before the thread that answers starts: it answers only on these interfaces.
                    self.set_scopes6(joined6.clone());
                    let me = Arc::downgrade(self);
                    let flag = Arc::clone(&stop);
                    threads.push(std::thread::spawn(move || {
                        Self::serve_weak(me, &socket6, &flag)
                    }));
                } else {
                    joined6.clear();
                }
            }
        }
        *running = Some(Running {
            stop,
            threads,
            local,
            sockets,
            joined6,
        });
        Ok(())
    }

    /// Where the socket is bound while the switch is open, else `None`.
    pub fn bound(&self) -> Option<SocketAddr> {
        self.lock().as_ref().map(|r| r.local)
    }

    fn set_scopes6(&self, scopes: Vec<u32>) {
        *self.scopes6.lock().unwrap_or_else(PoisonError::into_inner) = scopes;
    }

    /// Lets a test say which interfaces the responder joined, without a real membership.
    #[cfg(test)]
    fn joined_for_test(&self, scopes: Vec<u32>) {
        self.set_scopes6(scopes);
    }

    /// The interfaces on which IPv6 discovery listens while the switch is open (none when it is closed, when IPv6 is not asked for,
    /// or when no interface would join the group): what `agora doctor` or a status line may say.
    pub fn listening6(&self) -> Vec<u32> {
        self.lock()
            .as_ref()
            .map(|r| r.joined6.clone())
            .unwrap_or_default()
    }

    fn serve_weak(me: std::sync::Weak<Self>, socket: &UdpSocket, stop: &AtomicBool) {
        let mut buf = vec![0u8; ANY_DATAGRAM];
        while !stop.load(Ordering::SeqCst) && me.strong_count() > 0 {
            match socket.recv_from(&mut buf) {
                Ok((n, src)) => {
                    if stop.load(Ordering::SeqCst) {
                        break; // Most likely the empty one that ends the wait.
                    }
                    let Some(this) = me.upgrade() else {
                        break;
                    };
                    if let Some(reply) = this.answer(&buf[..n], src) {
                        let _ = socket.send_to(&reply, src);
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) => {}
                // A reply that bounced (ICMP "unreachable" shows up as an error on some systems): not a reason to stop.
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    /// The reply to one datagram, or `None` (silence). Pure but for the clock and the route lookup.
    pub fn answer(&self, datagram: &[u8], src: SocketAddr) -> Option<Vec<u8>> {
        if let Some((nonce, tag)) = agora_protocol::hub_record::parse_find_request(datagram) {
            return self.answer_find(datagram.len(), nonce, tag, src);
        }
        // DISCO only while the pairing switch is open (the socket may be bound for FIND alone).
        if self.cfg.find.is_some() && !self.pairing_open.load(Ordering::SeqCst) {
            return None;
        }
        let v2 = is_request2(datagram);
        if !v2 && !is_request(datagram) {
            return None;
        }
        // Rate limits before any work that costs something, per source with its scope (a link-local address is one per interface).
        let now = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let nonce: Option<[u8; 16]> = datagram[12..28].try_into().ok();
        let scope = match src {
            SocketAddr::V6(a) => a.scope_id(),
            SocketAddr::V4(_) => 0,
        };
        if !self
            .limits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .allow_scoped(src.ip(), scope, nonce, now)
        {
            return None;
        }
        let addresses = (self.cfg.addresses)();
        let reply = match src {
            SocketAddr::V4(_) => {
                // Only an address the certificate names may be announced: the finder dials the address the reply comes from, which is
                // the one the system sends from toward it.
                let from = local_toward(src)?;
                if !addresses.contains(&from) {
                    return None;
                }
                if v2 {
                    announcement2(
                        &(self.cfg.name)(),
                        self.cfg.hub_port,
                        self.cfg.ca_fingerprint,
                        self.cfg.version,
                        &addresses,
                    )
                } else {
                    announcement(
                        &(self.cfg.name)(),
                        self.cfg.hub_port,
                        self.cfg.ca_fingerprint,
                        self.cfg.version,
                    )
                }
            }
            // An IPv6 query is answered only as a finder on a joined link asks it: from a link-local address (a query to `ff02::`
            // leaves from one) with the scope of an interface the responder joined. The socket also receives datagrams sent to the
            // hub's routable addresses, from anywhere on the internet when no firewall stands in front of it: those get silence.
            // Then only an `AGORA-DISCO2` one, and only when the reply can list an address a machine could dial (the finder picks the
            // one on its link).
            SocketAddr::V6(a) => {
                let link_local = (a.ip().segments()[0] & 0xffc0) == 0xfe80;
                let joined = a.scope_id() != 0
                    && self
                        .scopes6
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .contains(&a.scope_id());
                if !link_local || !joined || !v2 || !addresses.iter().any(announceable) {
                    return None;
                }
                announcement2(
                    &(self.cfg.name)(),
                    self.cfg.hub_port,
                    self.cfg.ca_fingerprint,
                    self.cfg.version,
                    &addresses,
                )
            }
        };
        // The reply is never larger than the request (which is at least its kind's length): never an amplifier.
        let most = if v2 { REQUEST2_LEN } else { REQUEST_LEN };
        if reply.len() > most || reply.len() > datagram.len() {
            return None;
        }
        if let Some(n) = nonce {
            self.limits
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .answered_scoped(src.ip(), scope, n, now);
        }
        Some(reply)
    }
}

impl Responder {
    /// ADR-0086 step 3: the reply to an `AGORA-FIND1` request of `len` bytes: only from a serving hub, within the rate limits (checked
    /// first, with DISCO's), when the tag is this hub's group's over the nonce (constant time), for a nonce not answered before, from a
    /// source DISCO would answer (IPv4: toward an address the certificate names; IPv6: a link-local source on a joined interface), and
    /// never larger than the request.
    fn answer_find(
        &self,
        len: usize,
        nonce: [u8; 16],
        tag: [u8; 32],
        src: SocketAddr,
    ) -> Option<Vec<u8>> {
        let now = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let scope = match src {
            SocketAddr::V6(a) => a.scope_id(),
            SocketAddr::V4(_) => 0,
        };
        if !self
            .limits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .allow_scoped(src.ip(), scope, Some(nonce), now)
        {
            return None;
        }
        let (group, epoch) = (self.cfg.find.as_ref()?)()?;
        let key = ring::hmac::Key::new(
            ring::hmac::HMAC_SHA256,
            &agora_protocol::hub_record::group_key(&group)?,
        );
        ring::hmac::verify(
            &key,
            &agora_protocol::hub_record::find_tag_message(&nonce),
            &tag,
        )
        .ok()?;
        let addresses = (self.cfg.addresses)();
        match src {
            SocketAddr::V4(_) => {
                if !addresses.contains(&local_toward(src)?) {
                    return None;
                }
            }
            SocketAddr::V6(a) => {
                let link_local = (a.ip().segments()[0] & 0xffc0) == 0xfe80;
                let joined = a.scope_id() != 0
                    && self
                        .scopes6
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .contains(&a.scope_id());
                if !link_local || !joined || !addresses.iter().any(announceable) {
                    return None;
                }
            }
        }
        if !self
            .find_nonces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .first_use(nonce)
        {
            return None;
        }
        let reply = find_answer(
            &(self.cfg.name)(),
            self.cfg.hub_port,
            self.cfg.version,
            &addresses,
            epoch,
            len,
        );
        if reply.len() > len {
            return None;
        }
        self.limits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .answered_scoped(src.ip(), scope, nonce, now);
        Some(reply)
    }
}

/// ADR-0086 step 3: a hub of this machine's group that answered `AGORA-FIND1`: where its answer came from, the port of its `wss://`
/// listener, its name, the addresses it announced and its epoch. Only a hint: the machine then fetches the record and trusts what the
/// owner's signature says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundGroup {
    pub addr: IpAddr,
    pub port: u16,
    pub name: String,
    pub addresses: Vec<IpAddr>,
    pub epoch: u64,
}

/// ADR-0086 step 3: asks the LAN (IPv4 broadcast, as [`find`] does, every half second until `wait` ends) where the hub of `group_id`
/// serves now, with an `AGORA-FIND1` request tagged with the group key over `nonce`. Each hub is listed once (at most [`MAX_FOUND`]).
pub fn find_group(
    queries: &[(Ipv4Addr, Vec<SocketAddr>)],
    wait: Duration,
    group_id: &str,
    nonce: [u8; 16],
) -> Vec<FoundGroup> {
    let Some(q) = find_query(group_id, nonce) else {
        return Vec::new();
    };
    let sockets: Vec<(UdpSocket, &[SocketAddr])> = queries
        .iter()
        .filter_map(|(ip, targets)| {
            let s = UdpSocket::bind(SocketAddr::from((*ip, 0))).ok()?;
            s.set_broadcast(true).ok()?;
            s.set_nonblocking(true).ok()?;
            Some((s, targets.as_slice()))
        })
        .collect();
    let start = Instant::now();
    let mut last_send: Option<Instant> = None;
    let mut found: Vec<FoundGroup> = Vec::new();
    let mut buf = [0u8; 2048];
    'listen: while start.elapsed() < wait {
        if last_send.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            for (s, targets) in &sockets {
                for t in *targets {
                    let _ = s.send_to(&q, t);
                }
            }
            last_send = Some(Instant::now());
        }
        for (s, _) in &sockets {
            for _ in 0..READS_PER_PASS {
                if start.elapsed() >= wait {
                    break 'listen;
                }
                let Ok((n, src)) = s.recv_from(&mut buf) else {
                    break;
                };
                let Some(f) = parse_find_answer(&buf[..n], src.ip()) else {
                    continue;
                };
                if found.len() < MAX_FOUND
                    && !found.iter().any(|g| g.addr == f.addr && g.port == f.port)
                {
                    found.push(f);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    found
}

/// The `AGORA-FIND1` request for `group_id` over `nonce`, tagged with the group key; `None` for a group id that is not one.
fn find_query(group_id: &str, nonce: [u8; 16]) -> Option<Vec<u8>> {
    let key = agora_protocol::hub_record::group_key(group_id)?;
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &key);
    let tag = <[u8; 32]>::try_from(
        ring::hmac::sign(&key, &agora_protocol::hub_record::find_tag_message(&nonce)).as_ref(),
    )
    .ok()?;
    Some(agora_protocol::hub_record::find_request(&nonce, &tag))
}

/// The nonce a search over IPv6 asks with on the interface `index`: SHA-256 of `nonce` and the index, cut to 16 bytes. A hub answers
/// a nonce once, so the interfaces (and the IPv4 search, which has a nonce of its own) must not share one, or a hub on two links
/// would answer on one only; derived from one random `nonce`, each is as unpredictable as it is.
fn nonce_on(nonce: [u8; 16], index: u32) -> [u8; 16] {
    let d = ring::digest::digest(
        &ring::digest::SHA256,
        &[nonce.as_slice(), &index.to_be_bytes()].concat(),
    );
    let mut out = [0u8; 16];
    out.copy_from_slice(&d.as_ref()[..16]);
    out
}

/// An answer to `AGORA-FIND1` heard over IPv6 from `src` ([`find_group6`]): only on an interface in `ifaces` (by the scope it came
/// in on), and offered at the address it announced on that link ([`on_link`]), never at its link-local source; `None` when it has no
/// address there or is not an answer.
fn found_group6(datagram: &[u8], src: SocketAddrV6, ifaces: &[Iface6]) -> Option<FoundGroup> {
    let iface = ifaces.iter().find(|i| i.index == src.scope_id())?;
    let mut f = parse_find_answer(datagram, IpAddr::V6(*src.ip()))?;
    f.addr = IpAddr::V6(on_link(&f.addresses, &iface.prefixes)?);
    Some(f)
}

/// ADR-0086 step 3 (follow-up "`AGORA-FIND1` over IPv6"): [`find_group`] over IPv6. Asks [`GROUP6`] on each interface in `ifaces`
/// that has a link-local address, from a socket bound to it (as [`find6`] does, so a hub sees a link-local source with a scope it
/// joined, which is all it answers over IPv6), every half second until `wait` ends, each interface with its own nonce
/// ([`nonce_on`]). A hub is offered at an address it announced on the link its answer came in on, never its link-local source (the
/// record fetch then dials it like any address); an answer with none is not offered. Each hub once (at most [`MAX_FOUND`]).
pub fn find_group6(
    ifaces: &[Iface6],
    port: u16,
    wait: Duration,
    group_id: &str,
    nonce: [u8; 16],
) -> Vec<FoundGroup> {
    let sockets: Vec<(UdpSocket, u32, Vec<u8>)> = askable(ifaces)
        .into_iter()
        .filter_map(|(index, ll)| {
            let q = find_query(group_id, nonce_on(nonce, index))?;
            let s = UdpSocket::bind(SocketAddr::V6(SocketAddrV6::new(ll, 0, 0, index))).ok()?;
            s.set_nonblocking(true).ok()?;
            Some((s, index, q))
        })
        .collect();
    let start = Instant::now();
    let mut last_send: Option<Instant> = None;
    let mut found: Vec<FoundGroup> = Vec::new();
    let mut buf = [0u8; 2048];
    'listen: while !sockets.is_empty() && start.elapsed() < wait {
        if last_send.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            for (s, index, q) in &sockets {
                let _ = s.send_to(q, SocketAddrV6::new(GROUP6, port, 0, *index));
            }
            last_send = Some(Instant::now());
        }
        for (s, _, _) in &sockets {
            for _ in 0..READS_PER_PASS {
                if start.elapsed() >= wait {
                    break 'listen;
                }
                let Ok((n, SocketAddr::V6(src))) = s.recv_from(&mut buf) else {
                    break;
                };
                let Some(f) = found_group6(&buf[..n], src, ifaces) else {
                    continue;
                };
                if found.len() < MAX_FOUND
                    && !found.iter().any(|g| g.addr == f.addr && g.port == f.port)
                {
                    found.push(f);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    found
}

/// Reads an answer to `AGORA-FIND1`: at most [`agora_protocol::hub_record::FIND_REQUEST_LEN`] bytes, a port, an epoch, a name of plain
/// text; announced addresses that do not parse are left out.
pub fn parse_find_answer(datagram: &[u8], from: IpAddr) -> Option<FoundGroup> {
    if datagram.len() > agora_protocol::hub_record::FIND_REQUEST_LEN {
        return None;
    }
    let a = HubAnnouncement::decode(datagram).ok()?;
    let port = u16::try_from(a.port).ok().filter(|p| *p != 0)?;
    if a.epoch == 0 || !plain(&a.name) {
        return None;
    }
    Some(FoundGroup {
        addr: from,
        port,
        name: a.name,
        addresses: a.addresses.iter().filter_map(|s| s.parse().ok()).collect(),
        epoch: a.epoch,
    })
}

impl Drop for Responder {
    fn drop(&mut self) {
        if let Some(r) = self
            .running
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            end_answerers(&r.stop, &r.sockets, r.threads);
        }
    }
}

// ---- the finder ----

/// What a search found, and whether the system refused every query it tried to send (macOS's Local Network privacy, a firewall):
/// then finding nothing says nothing about the network, and the person is told what to allow.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    pub found: Vec<Found>,
    /// The system refused this search's queries (and it found nothing): every one of them, or, where sending to the local network needs
    /// a permission ([`find`]'s `per_kind`), every limited broadcast and multicast one even if a directed broadcast went out.
    pub refused: bool,
    /// It had a query to send at all (an interface to ask).
    pub asked: bool,
}

/// Counts the sends of a search and the ones `privacy` says the system refused, overall and for the kinds a permission governs: the
/// limited broadcast (`255.255.255.255`) and IPv6 multicast. A directed broadcast (`192.168.1.255`) can go out where those are refused
/// (macOS's Local Network privacy without the permission; review of b3580ada9), so it does not show the search was allowed.
#[derive(Default)]
struct Sends {
    tried: usize,
    refused: usize,
    governed_tried: usize,
    governed_refused: usize,
}

impl Sends {
    /// `governed`: a limited broadcast or multicast send.
    fn note(&mut self, r: io::Result<usize>, privacy: &dyn Fn(&io::Error) -> bool, governed: bool) {
        let refused = matches!(&r, Err(e) if privacy(e));
        self.tried += 1;
        self.refused += usize::from(refused);
        if governed {
            self.governed_tried += 1;
            self.governed_refused += usize::from(refused);
        }
    }

    /// Every send refused; with `per_kind` (sending to the local network needs a permission), every limited broadcast and multicast
    /// send refused, whatever became of the directed ones.
    fn all_refused(&self, per_kind: bool) -> bool {
        if per_kind && self.governed_tried > 0 {
            return self.governed_refused == self.governed_tried;
        }
        self.tried > 0 && self.refused == self.tried
    }
}

/// Asks from every local address (with the targets it should ask: its own network's broadcast address and the limited broadcast
/// address) and collects answers for `wait`. A socket is bound to each local address (the port is chosen by the system) so that a
/// query leaves from the interface it is meant for, and is allowed to broadcast. The same query (one search, one set of random bytes)
/// is sent again every half second until `wait` ends (a datagram can be lost, and another hub may answer later): a hub counts a search
/// once and answers its copies at most once a second, so the repeats do not spend its per-source budget (audit F920). A hub that
/// answered more than once, from one address or several, is listed once. Nothing is sent to a hub except the query. `per_kind`
/// (`agora_platform::NETWORK_SEND_NEEDS_PERMISSION`): the search counts as refused when every limited broadcast was, even if a directed
/// broadcast went out ([`Sends::all_refused`]).
pub fn find(
    queries: &[(Ipv4Addr, Vec<SocketAddr>)],
    wait: Duration,
    random: [u8; 16],
    privacy: &dyn Fn(&io::Error) -> bool,
    per_kind: bool,
) -> Search {
    let mut sends = Sends::default();
    let sockets: Vec<(UdpSocket, &[SocketAddr])> = queries
        .iter()
        .filter_map(|(ip, targets)| {
            let s = UdpSocket::bind(SocketAddr::from((*ip, 0))).ok()?;
            s.set_broadcast(true).ok()?;
            s.set_nonblocking(true).ok()?;
            Some((s, targets.as_slice()))
        })
        .collect();
    let q = request(random);
    let start = Instant::now();
    let mut last_send: Option<Instant> = None;
    let mut found: Vec<Found> = Vec::new();
    let mut buf = [0u8; 2048];
    'listen: while start.elapsed() < wait {
        if last_send.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            for (s, targets) in &sockets {
                for t in *targets {
                    let limited = t.ip() == IpAddr::V4(Ipv4Addr::BROADCAST);
                    sends.note(s.send_to(&q, t), privacy, limited);
                }
            }
            last_send = Some(Instant::now());
        }
        for (s, _) in &sockets {
            // A bounded number of reads per socket per pass, and the deadline is looked at inside the loop: a flood of answers can
            // neither keep this from finishing on time nor grow the list past MAX_FOUND.
            for _ in 0..READS_PER_PASS {
                if start.elapsed() >= wait {
                    break 'listen;
                }
                let Ok((n, src)) = s.recv_from(&mut buf) else {
                    break;
                };
                let Some(f) = parse_announcement(&buf[..n], src.ip()) else {
                    continue;
                };
                // The same hub answers from each of its addresses (a LAN card and a VPN, say): it is one hub, listed once, at the
                // first address that answered.
                if found.len() < MAX_FOUND && !found.iter().any(|g| same_hub(g, &f)) {
                    found.push(f);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Search {
        refused: found.is_empty() && sends.all_refused(per_kind),
        asked: sends.tried > 0,
        found,
    }
}

/// Two answers from one hub: the same CA, name and port.
fn same_hub(a: &Found, b: &Found) -> bool {
    (&a.ca_fingerprint, &a.name, a.addr.port()) == (&b.ca_fingerprint, &b.name, b.addr.port())
}

/// One interface to ask over IPv6: its index (the scope of the query and of the replies heard on it), its link-local address (the
/// query leaves from it, so a hub sees the link-local source with this scope it answers, whatever address the system would prefer for a
/// multicast destination: on Windows a routable one; review of a7b5a1521 on WHITE), and its own addresses with their prefix lengths
/// (link-local ones left out), against which an announced address must be on this link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Iface6 {
    pub index: u32,
    pub link_local: Option<Ipv6Addr>,
    pub prefixes: Vec<(Ipv6Addr, u8)>,
}

/// The interfaces [`find6`] asks: those with a link-local address to ask from (one without is skipped: its query would leave from
/// another address, which a hub does not answer).
pub fn askable(ifaces: &[Iface6]) -> Vec<(u32, Ipv6Addr)> {
    ifaces
        .iter()
        .filter_map(|i| i.link_local.map(|ll| (i.index, ll)))
        .collect()
}

/// M7.5: asks [`GROUP6`] on each interface in `ifaces` that has a link-local address, from a socket bound to it (an `AGORA-DISCO2`
/// request to `port`, the same one every half second for `wait`), and collects the hubs that answer with an address on the link the
/// reply came in on ([`on_link`]); a reply with none is not offered. Only the query is sent, as [`find`] does.
pub fn find6(
    ifaces: &[Iface6],
    port: u16,
    wait: Duration,
    random: [u8; 16],
    privacy: &dyn Fn(&io::Error) -> bool,
) -> Search {
    let mut sends = Sends::default();
    let sockets: Vec<(UdpSocket, u32)> = askable(ifaces)
        .into_iter()
        .filter_map(|(index, ll)| {
            let s = UdpSocket::bind(SocketAddr::V6(SocketAddrV6::new(ll, 0, 0, index))).ok()?;
            s.set_nonblocking(true).ok()?;
            Some((s, index))
        })
        .collect();
    if sockets.is_empty() {
        return Search::default();
    }
    let q = request2(random);
    let start = Instant::now();
    let mut last_send: Option<Instant> = None;
    let mut found: Vec<Found> = Vec::new();
    let mut buf = [0u8; 2048];
    'listen: while start.elapsed() < wait {
        if last_send.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            for (s, index) in &sockets {
                sends.note(
                    s.send_to(&q, SocketAddrV6::new(GROUP6, port, 0, *index)),
                    privacy,
                    true,
                );
            }
            last_send = Some(Instant::now());
        }
        for (s, _) in &sockets {
            for _ in 0..READS_PER_PASS {
                if start.elapsed() >= wait {
                    break 'listen;
                }
                let Ok((n, src)) = s.recv_from(&mut buf) else {
                    break;
                };
                let SocketAddr::V6(src6) = src else { continue };
                let Some(iface) = ifaces.iter().find(|i| i.index == src6.scope_id()) else {
                    continue;
                };
                let Some((mut f, addresses)) = parse_announcement2(&buf[..n], src.ip()) else {
                    continue;
                };
                let Some(at) = on_link(&addresses, &iface.prefixes) else {
                    continue;
                };
                f.addr = SocketAddr::new(IpAddr::V6(at), f.addr.port());
                if found.len() < MAX_FOUND && !found.iter().any(|g| same_hub(g, &f)) {
                    found.push(f);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Search {
        refused: found.is_empty() && sends.all_refused(true),
        asked: sends.tried > 0,
        found,
    }
}

/// The hubs of two searches, each hub once (the first one seen keeps its address), at most [`MAX_FOUND`]; refused only when both
/// searches were (one that could send says what the network holds).
pub fn merge(a: Search, b: Search) -> Search {
    // Refused when every search that asked was refused (one with nothing to ask, no IPv6 interface say, says nothing either way).
    let refused = (a.asked || b.asked) && (a.refused || !a.asked) && (b.refused || !b.asked);
    let asked = a.asked || b.asked;
    let mut found = a.found;
    for f in b.found {
        if found.len() < MAX_FOUND && !found.iter().any(|g| same_hub(g, &f)) {
            found.push(f);
        }
    }
    Search {
        refused: refused && found.is_empty(),
        asked,
        found,
    }
}

/// The directed broadcast address of `ip/prefix_len` (`192.168.1.255` for `192.168.1.20/24`), or `None` for a prefix with no room for
/// hosts (/31 and /32) or none given.
pub fn directed_broadcast(ip: Ipv4Addr, prefix_len: u8) -> Option<Ipv4Addr> {
    if prefix_len == 0 || prefix_len > 30 {
        return None;
    }
    let mask = u32::MAX << (32 - u32::from(prefix_len));
    Some(Ipv4Addr::from(u32::from(ip) | !mask))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const FP: [u8; 32] = [7; 32];

    /// t-832 pairing audit (F2210): copies of a search that got silence (an address the certificate does not name, an IPv6 query
    /// from off the link, a DISCO1 over IPv6) were let through without any limit, each counted against the hub-wide budget, so one
    /// source could use that budget up for every other finder. A copy is now let through at most once a second whatever came of
    /// the last one, and the copies of an answered search still wait a second from the reply.
    #[test]
    fn a_copy_of_a_search_that_got_silence_is_let_through_at_most_once_a_second() {
        let a: IpAddr = "2001:db8::1".parse().unwrap();
        let b: IpAddr = "192.168.1.9".parse().unwrap();
        let mut l = ReplyLimits::new();
        let allowed = (0..20)
            .filter(|i| l.allow_request(a, Some([2; 16]), i * 10))
            .count();
        assert_eq!(allowed, 2, "the search and one copy, then a second's wait");
        assert!(
            l.allow_request(b, Some([3; 16]), 300),
            "another source still gets its share"
        );
        assert!(
            !l.allow_request(a, Some([2; 16]), 900),
            "still within the second"
        );
        assert!(
            l.allow_request(a, Some([2; 16]), 1_100),
            "a second later, once more"
        );
        // An answered search's copies wait a second from the reply, as before.
        l.answered(b, [3; 16], 300);
        assert!(!l.allow_request(b, Some([3; 16]), 1_200));
        assert!(l.allow_request(b, Some([3; 16]), 1_300));
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn the_longest_possible_reply_fits_in_a_request() {
        let long = "n".repeat(500);
        for port in [1u16, 7443, 65535] {
            let r = announcement(&long, port, [255; 32], &"v".repeat(100));
            assert!(r.len() <= REQUEST_LEN, "{}", r.len());
        }
        // Multi-byte names are cut on a character boundary.
        let r = announcement(&"é".repeat(100), 7443, FP, "0.3.16");
        let f = parse_announcement(&r, ip("10.0.0.1")).unwrap();
        assert!(f.name.chars().all(|c| c == 'é') && f.name.len() <= MAX_NAME_BYTES);
    }

    #[test]
    fn an_announcement_round_trips_and_carries_nothing_secret() {
        let r = announcement("box", 7443, FP, "0.3.16");
        let f = parse_announcement(&r, ip("192.168.1.20")).unwrap();
        assert_eq!(
            f,
            Found {
                name: "box".into(),
                addr: "192.168.1.20:7443".parse().unwrap(),
                ca_fingerprint: FP,
                version: "0.3.16".into()
            }
        );
        assert_eq!(fingerprint_text(&FP), vec!["07"; 32].join(":"));
    }

    #[test]
    fn what_is_not_an_announcement_is_ignored() {
        let ok = |a: HubAnnouncement| parse_announcement(&a.encode_to_vec(), ip("10.0.0.1"));
        let base = HubAnnouncement {
            name: "box".into(),
            port: 7443,
            ca_fingerprint: FP.to_vec(),
            accepts_pairing: true,
            version: "1".into(),
            addresses: Vec::new(),
            epoch: 0,
        };
        assert!(ok(base.clone()).is_some());
        assert!(ok(HubAnnouncement {
            accepts_pairing: false,
            ..base.clone()
        })
        .is_none());
        assert!(ok(HubAnnouncement {
            port: 0,
            ..base.clone()
        })
        .is_none());
        assert!(ok(HubAnnouncement {
            port: 70_000,
            ..base.clone()
        })
        .is_none());
        assert!(ok(HubAnnouncement {
            ca_fingerprint: vec![1; 31],
            ..base.clone()
        })
        .is_none());
        assert!(ok(HubAnnouncement {
            name: String::new(),
            ..base.clone()
        })
        .is_none());
        assert!(ok(HubAnnouncement {
            name: "a\nb".into(),
            ..base.clone()
        })
        .is_none());
        assert!(ok(HubAnnouncement {
            name: "a\u{202E}b".into(),
            ..base.clone()
        })
        .is_none());
        assert!(ok(HubAnnouncement {
            name: "x".repeat(49),
            ..base
        })
        .is_none());
        assert!(parse_announcement(&[0xff; 20], ip("10.0.0.1")).is_none());
        assert!(parse_announcement(&[0u8; 129], ip("10.0.0.1")).is_none());
    }

    #[test]
    fn only_a_full_size_request_with_the_prefix_is_a_request() {
        let q = request([1; 16]);
        assert!(is_request(&q));
        assert!(is_request(&[&q[..], &[0u8; 100]].concat()));
        assert!(!is_request(&q[..127]));
        assert!(!is_request(&q[..1]));
        assert!(!is_request(&[]));
        let mut other = q;
        other[0] = b'X';
        assert!(!is_request(&other));
        assert!(!is_request(&[0u8; 128]));
    }

    #[test]
    fn the_whole_hub_answers_ten_a_second() {
        let mut l = ReplyLimits::new();
        let sent = (0..100)
            .filter(|i| {
                l.allow(
                    IpAddr::from([10, 0, (*i / 250) as u8, (*i % 250) as u8]),
                    5_000 + *i as u64,
                )
            })
            .count();
        assert_eq!(sent, GLOBAL_PER_SECOND);
        // A second later there is room again.
        assert!(l.allow(ip("10.9.9.9"), 6_200));
    }

    #[test]
    fn one_address_gets_three_replies_in_ten_seconds() {
        let mut l = ReplyLimits::new();
        let a = ip("10.0.0.5");
        assert!(l.allow(a, 0));
        assert!(l.allow(a, 1_100));
        assert!(l.allow(a, 2_200));
        assert!(!l.allow(a, 3_300));
        assert!(!l.allow(a, 9_999));
        // Another address is unaffected, and the first one is served again when its window has passed.
        assert!(l.allow(ip("10.0.0.6"), 3_400));
        assert!(l.allow(a, 10_000));
    }

    #[test]
    fn a_full_table_drops_new_sources_and_never_resets_old_ones() {
        let mut l = ReplyLimits::new();
        let mut t = 0;
        // Fill the table without ever hitting the hub-wide rate (a few a second).
        for i in 0..MAX_SOURCES {
            t += 150;
            assert!(
                l.allow(IpAddr::from([10, 1, (i / 250) as u8, (i % 250) as u8]), t),
                "{i}"
            );
        }
        t += 150;
        assert!(
            !l.allow(ip("10.2.0.1"), t),
            "a new source finds the table full"
        );
        // The oldest source still has its count (one used): it is not evicted to make room, and its limit still holds.
        let first = IpAddr::from([10, 1, 0, 0]);
        assert!(l.allow(first, t + 150));
        assert!(l.allow(first, t + 300));
        assert!(!l.allow(first, t + 450));
        // When the window passes the table empties and new sources are served.
        assert!(l.allow(ip("10.2.0.1"), t + PER_SOURCE_WINDOW_MS + 500));
    }

    #[test]
    fn invisible_and_look_alike_characters_are_not_plain_text() {
        for c in [
            '\u{2060}',
            '\u{2061}',
            '\u{2064}',
            '\u{00AD}',
            '\u{061C}',
            '\u{034F}',
            '\u{2800}',
            '\u{3164}',
            '\u{FE0F}',
            '\u{FFA0}',
            '\u{E0000}',
            '\u{E0041}',
            '\u{E007F}',
            '\u{200B}',
            '\u{202E}',
            '\u{FEFF}',
            '\u{7}',
        ] {
            assert!(!plain(&format!("a{c}b")), "{c:?}");
        }
        assert!(plain("Büro-Rechner 2"));
        assert!(plain("masaüstü"));
    }

    #[test]
    fn the_short_fingerprint_is_six_groups_of_four() {
        let mut fp = [0u8; 32];
        fp[..12].copy_from_slice(&[
            0x56, 0x6A, 0xD0, 0x67, 0x41, 0xA8, 0xB9, 0x95, 0xCD, 0x07, 0xC4, 0x64,
        ]);
        fp[12] = 0xFF;
        assert_eq!(short_fingerprint(&fp), "566A D067 41A8 B995 CD07 C464");
    }

    #[test]
    fn a_flood_of_answers_is_bounded_in_count_and_time() {
        // A fake hub that, once asked, answers with thousands of different well-formed hubs as fast as it can for longer than the
        // finder listens.
        let hub = UdpSocket::bind("127.0.0.1:0").unwrap();
        hub.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let at = hub.local_addr().unwrap();
        let flooder = std::thread::spawn(move || {
            let mut b = [0u8; 256];
            let Ok((_, asker)) = hub.recv_from(&mut b) else {
                return;
            };
            let end = Instant::now() + Duration::from_millis(1_500);
            let mut i = 0u32;
            while Instant::now() < end {
                i += 1;
                let a = announcement(&format!("rogue{i}"), 7443, [(i % 251) as u8; 32], "1");
                let _ = hub.send_to(&a, asker);
            }
        });
        let started = Instant::now();
        let found = find(
            &[(Ipv4Addr::LOCALHOST, vec![at])],
            Duration::from_millis(1_000),
            [9; 16],
            &|_| false,
            false,
        )
        .found;
        let took = started.elapsed();
        flooder.join().unwrap();
        assert!(found.len() <= MAX_FOUND, "{}", found.len());
        assert_eq!(
            found.len(),
            MAX_FOUND,
            "the flood filled the list to its cap"
        );
        assert!(
            took < Duration::from_millis(1_400),
            "finished late: {took:?}"
        );
    }

    #[test]
    fn broadcast_addresses() {
        let b = |s: &str, p| directed_broadcast(s.parse().unwrap(), p);
        assert_eq!(
            b("192.168.1.20", 24),
            Some("192.168.1.255".parse().unwrap())
        );
        assert_eq!(b("10.1.2.3", 8), Some("10.255.255.255".parse().unwrap()));
        assert_eq!(b("10.1.2.3", 30), Some("10.1.2.3".parse().unwrap()));
        assert_eq!(b("10.1.2.3", 31), None);
        assert_eq!(b("10.1.2.3", 32), None);
        assert_eq!(b("10.1.2.3", 0), None);
    }

    fn responder(port: u16, addresses: Vec<IpAddr>) -> Arc<Responder> {
        Responder::new(Config {
            port,
            bind: Ipv4Addr::LOCALHOST,
            name: Box::new(|| "testhub".into()),
            hub_port: 7443,
            ca_fingerprint: FP,
            version: "9.9.9",
            addresses: Box::new(move || addresses.clone()),
            ipv6: None,
            find: None,
        })
    }

    const GROUP: &str = "0123456789abcdef0123456789abcdef";

    fn find_responder(port: u16, facts: Arc<Mutex<Option<(String, u64)>>>) -> Arc<Responder> {
        Responder::new(Config {
            port,
            bind: Ipv4Addr::LOCALHOST,
            name: Box::new(|| "mac".into()),
            hub_port: 7443,
            ca_fingerprint: FP,
            version: "9.9.9",
            addresses: Box::new(|| vec![ip("127.0.0.1"), ip("192.168.1.30")]),
            ipv6: None,
            find: Some(Box::new(move || facts.lock().unwrap().clone())),
        })
    }

    fn find_req(group: &str, nonce: [u8; 16]) -> Vec<u8> {
        let key = ring::hmac::Key::new(
            ring::hmac::HMAC_SHA256,
            &agora_protocol::hub_record::group_key(group).unwrap(),
        );
        let tag: [u8; 32] =
            ring::hmac::sign(&key, &agora_protocol::hub_record::find_tag_message(&nonce))
                .as_ref()
                .try_into()
                .unwrap();
        agora_protocol::hub_record::find_request(&nonce, &tag)
    }

    /// ADR-0086 step 3: a serving hub answers `AGORA-FIND1` only for its own group's tag, once per nonce, with its epoch and dialable
    /// addresses, never larger than the request; a hub that stepped down (no facts) is silent; and with FIND on, DISCO is answered only
    /// while the pairing switch is open.
    #[test]
    fn find_is_answered_only_for_the_groups_tag_once_and_disco_only_while_pairing() {
        let facts = Arc::new(Mutex::new(Some((GROUP.to_string(), 3))));
        let r = find_responder(0, Arc::clone(&facts));
        let from: SocketAddr = "127.0.0.1:5555".parse().unwrap();
        let req = find_req(GROUP, [1; 16]);
        let reply = r.answer(&req, from).unwrap();
        assert!(reply.len() <= req.len());
        let a = HubAnnouncement::decode(reply.as_slice()).unwrap();
        assert_eq!((a.epoch, a.port, a.name.as_str()), (3, 7443, "mac"));
        assert!(a.ca_fingerprint.is_empty() && !a.accepts_pairing);
        assert_eq!(a.addresses, ["192.168.1.30"]);
        // The same nonce again (from anywhere): nothing.
        assert!(r.answer(&req, "127.0.0.1:6666".parse().unwrap()).is_none());
        // Another group's tag: nothing.
        assert!(r
            .answer(&find_req("fedcba9876543210fedcba9876543210", [2; 16]), from)
            .is_none());
        // Short, or another prefix: not a FIND (and DISCO is closed).
        let mut short = find_req(GROUP, [3; 16]);
        short.truncate(511);
        assert!(r.answer(&short, from).is_none());
        // A hub that stepped down: silent.
        *facts.lock().unwrap() = None;
        assert!(r.answer(&find_req(GROUP, [4; 16]), from).is_none());
        // DISCO: only while the switch is open (a fresh responder: the tries above spent this source's budget, which FIND and DISCO
        // share).
        let r = find_responder(0, Arc::new(Mutex::new(Some((GROUP.to_string(), 3)))));
        r.sync(false).unwrap();
        assert!(
            r.bound().is_some(),
            "FIND keeps the socket while the hub runs"
        );
        assert!(r.answer(&request([5; 16]), from).is_none());
        r.sync(true).unwrap();
        assert!(r.answer(&request([6; 16]), from).is_some());
        r.sync(false).unwrap();
    }

    /// The finder, over a real socket: it hears the hub of its group, and nothing with another group's key.
    #[test]
    fn a_machine_finds_its_groups_hub_and_only_it() {
        let facts = Arc::new(Mutex::new(Some((GROUP.to_string(), 2))));
        let r = find_responder(0, facts);
        r.sync(false).unwrap();
        let at = r.bound().unwrap();
        let queries = vec![(Ipv4Addr::LOCALHOST, vec![at])];
        let found = find_group(&queries, Duration::from_millis(1500), GROUP, [7; 16]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].epoch, found[0].port), (2, 7443));
        assert_eq!(found[0].addr, ip("127.0.0.1"));
        let none = find_group(
            &queries,
            Duration::from_millis(800),
            "fedcba9876543210fedcba9876543210",
            [8; 16],
        );
        assert!(none.is_empty());
        r.sync(false).unwrap();
    }

    #[test]
    fn a_query_from_an_address_not_in_the_certificate_gets_silence() {
        let r = responder(0, vec![ip("192.168.9.9")]);
        assert!(r
            .answer(&request([1; 16]), "127.0.0.1:5555".parse().unwrap())
            .is_none());
        let r = responder(0, vec![ip("127.0.0.1")]);
        assert!(r
            .answer(&request([1; 16]), "127.0.0.1:5555".parse().unwrap())
            .is_some());
    }

    #[test]
    fn no_reply_is_larger_than_its_request_whatever_the_request() {
        let r = responder(0, vec![ip("127.0.0.1")]);
        for len in [0usize, 1, 11, 12, 27, 100, 127] {
            let mut d = request([2; 16]).to_vec();
            d.truncate(len);
            assert!(
                r.answer(&d, "127.0.0.1:5555".parse().unwrap()).is_none(),
                "{len}"
            );
        }
        for len in [128usize, 129, 600] {
            let mut d = request([len as u8; 16]).to_vec();
            d.resize(len, 0);
            let reply = r
                .answer(&d, SocketAddr::from(([127, 0, 0, 1], 6000 + len as u16)))
                .unwrap();
            assert!(
                reply.len() <= d.len() && reply.len() <= REQUEST_LEN,
                "{len}"
            );
        }
    }

    // ---- real sockets, on loopback ----

    #[test]
    fn the_socket_exists_only_while_the_switch_is_open() {
        let r = responder(0, vec![ip("127.0.0.1")]);
        assert!(r.bound().is_none());
        r.sync(true).unwrap();
        let at = r.bound().unwrap();
        let found = find(
            &[(Ipv4Addr::LOCALHOST, vec![at])],
            Duration::from_millis(900),
            [3; 16],
            &|_| false,
            false,
        )
        .found;
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].name, "testhub");
        assert_eq!(found[0].addr, SocketAddr::from(([127, 0, 0, 1], 7443)));
        assert_eq!(found[0].ca_fingerprint, FP);
        // Closed: nothing is listening, so nothing answers, and the port is free again.
        r.sync(false).unwrap();
        assert!(r.bound().is_none());
        let found = find(
            &[(Ipv4Addr::LOCALHOST, vec![at])],
            Duration::from_millis(700),
            [4; 16],
            &|_| false,
            false,
        )
        .found;
        assert!(found.is_empty(), "{found:?}");
        UdpSocket::bind(at).unwrap();
        // And it opens again.
        r.sync(true).unwrap();
        assert!(r.bound().is_some());
        r.sync(true).unwrap();
        r.sync(false).unwrap();
    }

    /// t-19500: the answerers wait long for a datagram, and closing (or dropping) the responder ends them at once all the same, whether its
    /// socket is bound to one address or to all, and the IPv6 one where this machine lets it join.
    #[test]
    fn closing_ends_the_answerers_long_before_their_wait() {
        for bind in [Ipv4Addr::LOCALHOST, Ipv4Addr::UNSPECIFIED] {
            let r = Responder::new(Config {
                port: 0,
                bind,
                name: Box::new(|| "testhub".into()),
                hub_port: 7443,
                ca_fingerprint: FP,
                version: "9.9.9",
                addresses: Box::new(Vec::new),
                ipv6: Some(Ipv6 {
                    bind: Box::new(|port| {
                        agora_platform::bind_udp_v6only(std::net::SocketAddrV6::new(
                            std::net::Ipv6Addr::UNSPECIFIED,
                            port,
                            0,
                            0,
                        ))
                    }),
                    interfaces: Box::new(|| {
                        agora_platform::interface_addresses()
                            .unwrap_or_default()
                            .iter()
                            .map(|i| i.index)
                            .collect()
                    }),
                }),
                find: None,
            });
            r.sync(true).unwrap();
            let at = r.bound().unwrap();
            println!("{at}, IPv6 on {} interfaces", r.listening6().len());
            // Both are in their wait by then.
            std::thread::sleep(Duration::from_millis(300));
            let from = Instant::now();
            r.sync(false).unwrap();
            assert!(from.elapsed() < ANSWER_WAIT / 5, "{:?}", from.elapsed());
            UdpSocket::bind(at).unwrap();
            r.sync(true).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            let from = Instant::now();
            drop(r);
            assert!(from.elapsed() < ANSWER_WAIT / 5, "{:?}", from.elapsed());
        }
    }

    /// t-19500 (agent-305): datagrams far larger than any request do not hold up the next true one (on Windows a larger one than the buffer is
    /// an error, and after an error the answerer rests).
    #[test]
    fn large_datagrams_do_not_hold_up_the_next_request() {
        let r = responder(0, vec![ip("127.0.0.1")]);
        r.sync(true).unwrap();
        let at = r.bound().unwrap();
        let c = UdpSocket::bind("127.0.0.1:0").unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        for _ in 0..20 {
            c.send_to(&[7u8; 4000], at).unwrap();
        }
        let from = Instant::now();
        c.send_to(&request([8; 16]), at).unwrap();
        let mut b = [0u8; 2048];
        c.recv_from(&mut b).unwrap();
        assert!(
            from.elapsed() < Duration::from_millis(500),
            "{:?}",
            from.elapsed()
        );
        r.sync(false).unwrap();
    }

    /// t-19500: only the stop closes a listener; an empty datagram from elsewhere does nothing, and the next request is answered.
    #[test]
    fn an_empty_datagram_from_elsewhere_closes_nothing() {
        let r = responder(0, vec![ip("127.0.0.1")]);
        r.sync(true).unwrap();
        let at = r.bound().unwrap();
        let c = UdpSocket::bind("127.0.0.1:0").unwrap();
        c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        for _ in 0..3 {
            c.send_to(&[], at).unwrap();
        }
        c.send_to(&request([9; 16]), at).unwrap();
        let mut b = [0u8; 2048];
        assert!(c.recv_from(&mut b).is_ok());
        r.sync(false).unwrap();
    }

    #[test]
    fn a_one_byte_query_and_a_wrong_prefix_get_no_answer_on_the_wire() {
        let r = responder(0, vec![ip("127.0.0.1")]);
        r.sync(true).unwrap();
        let at = r.bound().unwrap();
        let c = UdpSocket::bind("127.0.0.1:0").unwrap();
        c.set_read_timeout(Some(Duration::from_millis(400)))
            .unwrap();
        let mut wrong = request([5; 16]);
        wrong[3] = b'X';
        for d in [&[1u8][..], &request([5; 16])[..127], &wrong[..]] {
            c.send_to(d, at).unwrap();
            let mut b = [0u8; 2048];
            assert!(c.recv_from(&mut b).is_err(), "answered {} bytes", d.len());
        }
        // A real request still works afterwards, and its reply is no larger than it.
        c.send_to(&request([5; 16]), at).unwrap();
        let mut b = [0u8; 2048];
        let (n, _) = c.recv_from(&mut b).unwrap();
        assert!(n <= REQUEST_LEN);
        r.sync(false).unwrap();
    }

    #[test]
    fn a_flood_from_one_address_is_answered_three_times() {
        let r = responder(0, vec![ip("127.0.0.1")]);
        r.sync(true).unwrap();
        let at = r.bound().unwrap();
        let c = UdpSocket::bind("127.0.0.1:0").unwrap();
        c.set_read_timeout(Some(Duration::from_millis(500)))
            .unwrap();
        for i in 0..50u8 {
            c.send_to(&request([i; 16]), at).unwrap();
        }
        let mut b = [0u8; 2048];
        let mut got = 0;
        while c.recv_from(&mut b).is_ok() {
            got += 1;
        }
        assert_eq!(got, PER_SOURCE);
        r.sync(false).unwrap();
    }

    /// Audit F920 (and its Codex review): the per-source budget counts searches, not datagrams. A search's copies (the other broadcast
    /// address, the half-second repeats) are not counted and are answered again at most once a second, so a lost reply is made good;
    /// the budget still holds for distinct searches, and the hub-wide limit counts the copies too.
    #[test]
    fn a_search_is_counted_once_and_its_copies_are_answered_at_most_once_a_second() {
        let s = |b: u8| Some([b; 16]);
        // As the responder does: a reply that is allowed is sent, and recorded as sent.
        let ask = |l: &mut ReplyLimits, src: IpAddr, b: u8, t: u64| {
            let ok = l.allow_request(src, s(b), t);
            if ok {
                l.answered(src, [b; 16], t);
            }
            ok
        };
        let mut l = ReplyLimits::new();
        let a = ip("10.0.0.5");
        assert!(ask(&mut l, a, 1, 0));
        assert!(
            !ask(&mut l, a, 1, 10),
            "the copy to the other broadcast address"
        );
        assert!(!ask(&mut l, a, 1, 500), "a repeat within the second");
        assert!(
            ask(&mut l, a, 1, 1_000),
            "a repeat a second later (the reply may have been lost)"
        );
        assert!(ask(&mut l, a, 2, 1_100));
        assert!(ask(&mut l, a, 3, 1_200));
        assert!(!ask(&mut l, a, 4, 1_300), "a fourth search in the window");
        assert!(ask(&mut l, a, 1, 2_000), "copies are never counted");
        assert!(
            ask(&mut l, ip("10.0.0.6"), 1, 2_000),
            "another source is its own"
        );
        assert!(ask(&mut l, a, 4, 10_000), "the window passed");
        // A search that got silence (nothing sent, its address not in the certificate yet) may be tried again at once.
        assert!(l.allow_request(ip("10.0.0.7"), s(9), 3_000));
        assert!(l.allow_request(ip("10.0.0.7"), s(9), 3_010));
        // Copies count toward the hub-wide limit: ten sources' copies fill a second, and a new search waits.
        let mut l = ReplyLimits::new();
        let src = |i: u8| IpAddr::from([10, 1, 0, i]);
        for i in 0..GLOBAL_PER_SECOND as u8 {
            assert!(ask(&mut l, src(i), 1, 0));
        }
        for i in 0..GLOBAL_PER_SECOND as u8 {
            assert!(ask(&mut l, src(i), 1, 1_000));
        }
        assert!(!ask(&mut l, src(200), 2, 1_000));
    }

    /// Audit F920 on the wire: as `agora join` asks (one query, sent to two targets that both reach the hub, repeated), three searches
    /// in a row each find the hub; and the finder keeps asking after one hub answered, so a second hub whose first reply was lost
    /// (a fake that drops the first query and answers the next) is listed too (Codex review).
    #[test]
    fn a_search_made_again_at_once_finds_the_hub_and_a_late_second_hub_is_listed() {
        let r = responder(0, vec![ip("127.0.0.1")]);
        r.sync(true).unwrap();
        let at = r.bound().unwrap();
        for seed in 1..=3u8 {
            let found = find(
                &[(Ipv4Addr::LOCALHOST, vec![at, at])],
                Duration::from_millis(700),
                [seed; 16],
                &|_| false,
                false,
            )
            .found;
            assert_eq!(found.len(), 1, "search {seed}: {found:?}");
        }
        // A fourth search inside the window is the budget at work; the second part asks a hub of its own.
        r.sync(false).unwrap();
        let r = responder(0, vec![ip("127.0.0.1")]);
        r.sync(true).unwrap();
        let at = r.bound().unwrap();
        let late = UdpSocket::bind("127.0.0.1:0").unwrap();
        let late_at = late.local_addr().unwrap();
        // Bounded: a finder that stops asking fails this test instead of hanging it.
        late.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let fake = std::thread::spawn(move || {
            let mut b = [0u8; 2048];
            if late.recv_from(&mut b).is_err() {
                return;
            }
            if let Ok((_, asker)) = late.recv_from(&mut b) {
                let _ = late.send_to(&announcement("late", 7443, [9; 32], "1"), asker);
            }
        });
        let found = find(
            &[(Ipv4Addr::LOCALHOST, vec![at, late_at])],
            Duration::from_millis(1_500),
            [42; 16],
            &|_| false,
            false,
        )
        .found;
        fake.join().unwrap();
        let names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(found.len(), 2, "{names:?}");
        assert!(names.contains(&"late"), "{names:?}");
        r.sync(false).unwrap();
    }

    // ---- M7.5: AGORA-DISCO2 and IPv6 ----

    fn v6(s: &str) -> Ipv6Addr {
        s.parse().unwrap()
    }

    fn scoped(s: &str, scope: u32) -> SocketAddr {
        SocketAddr::V6(SocketAddrV6::new(v6(s), 5555, 0, scope))
    }

    #[test]
    fn a_disco2_reply_lists_the_addresses_worth_dialling_and_never_outgrows_its_request() {
        let all = vec![
            ip("127.0.0.1"),
            ip("fe80::1"),
            ip("192.168.1.20"),
            ip("2001:db8:1::20"),
            ip("::1"),
            ip("169.254.1.1"),
        ];
        let r = announcement2("box", 7443, FP, "0.3.51", &all);
        assert!(r.len() <= REQUEST2_LEN);
        let (f, listed) = parse_announcement2(&r, ip("192.168.1.20")).unwrap();
        assert_eq!(f.name, "box");
        assert_eq!(listed, vec![ip("192.168.1.20"), ip("2001:db8:1::20")]);
        // The longest name, version and eight long addresses still fit 512 bytes; more than eight are not sent.
        let many: Vec<IpAddr> = (0..20u16)
            .map(|i| {
                IpAddr::V6(Ipv6Addr::new(
                    0x2001, 0xdb8, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, i,
                ))
            })
            .collect();
        let r = announcement2(&"n".repeat(500), 65535, [255; 32], &"v".repeat(100), &many);
        assert!(r.len() <= REQUEST2_LEN, "{}", r.len());
        assert_eq!(
            parse_announcement2(&r, ip("10.0.0.1")).unwrap().1.len(),
            MAX_ADDRESSES
        );
        // A reply longer than a DISCO1 request is not read as one, and one past 512 bytes is not read at all.
        assert!(parse_announcement(&r, ip("10.0.0.1")).is_none());
        let mut huge = r.clone();
        huge.extend(std::iter::repeat_n(0u8, REQUEST2_LEN));
        assert!(parse_announcement2(&huge, ip("10.0.0.1")).is_none());
    }

    #[test]
    fn a_disco2_request_must_be_whole_and_a_disco1_reply_carries_no_addresses() {
        let r = responder(0, vec![ip("127.0.0.1"), ip("2001:db8:1::20")]);
        let from = "127.0.0.1:5555".parse().unwrap();
        // The DISCO2 prefix on a 128-byte datagram is neither request: silence (a reply could outgrow it).
        let mut short = request([3; 16]);
        short[..12].copy_from_slice(PREFIX2);
        assert!(!is_request(&short) && !is_request2(&short));
        assert!(r.answer(&short, from).is_none());
        // DISCO1 as before: no addresses, at most 128 bytes.
        let one = r.answer(&request([4; 16]), from).unwrap();
        assert!(one.len() <= REQUEST_LEN);
        assert!(HubAnnouncement::decode(one.as_slice())
            .unwrap()
            .addresses
            .is_empty());
        // DISCO2 over IPv4: the addresses too, within the request's size.
        let two = r.answer(&request2([5; 16]), from).unwrap();
        assert!(two.len() <= REQUEST2_LEN);
        assert_eq!(
            HubAnnouncement::decode(two.as_slice()).unwrap().addresses,
            vec!["2001:db8:1::20".to_string()]
        );
    }

    #[test]
    fn an_ipv6_query_is_answered_only_as_disco2_and_only_with_an_address_to_dial() {
        let r = responder(0, vec![ip("2001:db8:1::20"), ip("192.168.1.20")]);
        r.joined_for_test(vec![2]);
        let from = scoped("fe80::99", 2);
        assert!(
            r.answer(&request([6; 16]), from).is_none(),
            "a DISCO1 reply would name nothing a machine could dial"
        );
        let reply = r.answer(&request2([7; 16]), from).unwrap();
        let (_, listed) = parse_announcement2(&reply, from.ip()).unwrap();
        assert_eq!(listed, vec![ip("2001:db8:1::20"), ip("192.168.1.20")]);
        // A hub whose certificate names nothing dialable says nothing over IPv6.
        let silent = responder(0, vec![ip("127.0.0.1"), ip("::1")]);
        silent.joined_for_test(vec![2]);
        assert!(silent.answer(&request2([8; 16]), from).is_none());
    }

    /// ADR-0086 step 3 (follow-up "`AGORA-FIND1` over IPv6"): a machine asks for its group's hub over IPv6 from a link-local address,
    /// one nonce per interface. The hub answers it (from a joined link) with its epoch and addresses; the machine offers the address the
    /// hub announced on the link the answer came in on, never the link-local source; an answer heard on an interface it did not ask
    /// from, or with no address on that link, is not offered. The nonces of two interfaces differ, so a hub on both answers on both.
    #[test]
    fn a_machine_finds_its_groups_hub_over_ipv6_at_the_address_on_its_link() {
        let group = "0123456789abcdef0123456789abcdef";
        let facts = Arc::new(Mutex::new(Some((group.to_string(), 3))));
        let r = Responder::new(Config {
            port: 0,
            bind: Ipv4Addr::LOCALHOST,
            name: Box::new(|| "mac".into()),
            hub_port: 7443,
            ca_fingerprint: FP,
            version: "9.9.9",
            addresses: Box::new(|| vec![ip("2001:db8:1::20"), ip("192.168.1.30")]),
            ipv6: None,
            find: Some(Box::new(move || facts.lock().unwrap().clone())),
        });
        r.joined_for_test(vec![2]);
        let ifaces = [
            Iface6 {
                index: 2,
                link_local: Some(v6("fe80::10")),
                prefixes: vec![(v6("2001:db8:1::10"), 64)],
            },
            Iface6 {
                index: 3,
                link_local: Some(v6("fe80::11")),
                prefixes: vec![(v6("2001:db8:7::10"), 64)],
            },
        ];
        let (n2, n3) = (nonce_on([5; 16], 2), nonce_on([5; 16], 3));
        assert_ne!(n2, n3, "one nonce per interface");
        assert_ne!(n2, [5; 16]);
        let from = |scope: u32| match scoped("fe80::99", scope) {
            SocketAddr::V6(a) => a,
            SocketAddr::V4(_) => unreachable!(),
        };
        let reply = r
            .answer(&find_query(group, n2).unwrap(), SocketAddr::V6(from(2)))
            .unwrap();
        let f = found_group6(&reply, from(2), &ifaces).unwrap();
        assert_eq!(
            f.addr,
            ip("2001:db8:1::20"),
            "the hub's address on this link"
        );
        assert_eq!((f.port, f.epoch, f.name.as_str()), (7443, 3, "mac"));
        // Heard on interface 3, whose link holds none of the hub's addresses: not offered; on an interface not asked: not offered.
        assert_eq!(found_group6(&reply, from(3), &ifaces), None);
        assert_eq!(found_group6(&reply, from(9), &ifaces), None);
        // Another group's tag gets nothing, and the same nonce is not answered twice.
        assert!(r
            .answer(
                &find_query("ffffffffffffffffffffffffffffffff", n3).unwrap(),
                SocketAddr::V6(from(2))
            )
            .is_none());
        assert!(r
            .answer(&find_query(group, n2).unwrap(), SocketAddr::V6(from(2)))
            .is_none());
        assert!(r
            .answer(&find_query(group, n3).unwrap(), SocketAddr::V6(from(2)))
            .is_some());
    }

    /// agora-ac's review of c9c7d620f: the IPv6 socket also receives datagrams sent to the hub's routable addresses, from anywhere when
    /// no firewall stands in front of it. Only a link-local source on an interface the responder joined is answered.
    #[test]
    fn an_ipv6_query_from_off_the_joined_links_gets_silence() {
        let r = responder(0, vec![ip("2001:db8:1::20")]);
        r.joined_for_test(vec![2]);
        let ask = |from: SocketAddr, n: u8| r.answer(&request2([n; 16]), from);
        // From the internet (a global address) or a ULA: silence, whatever scope it claims.
        assert!(ask(scoped("2001:db8:ffff::1", 0), 1).is_none());
        assert!(ask(scoped("2001:db8:ffff::1", 2), 2).is_none());
        assert!(ask(scoped("fd00:9::1", 2), 3).is_none());
        // Link-local without a scope, or on an interface not joined: silence.
        assert!(ask(scoped("fe80::99", 0), 4).is_none());
        assert!(ask(scoped("fe80::99", 7), 5).is_none());
        // On the joined interface: answered.
        assert!(ask(scoped("fe80::99", 2), 6).is_some());
        // Nothing joined (the switch closed, or no membership): silence.
        r.joined_for_test(Vec::new());
        assert!(ask(scoped("fe80::98", 2), 7).is_none());
    }

    #[test]
    fn the_finder_offers_only_an_address_on_the_link_the_reply_came_in_on() {
        let here = [(v6("2001:db8:1::5"), 64), (v6("fd00:1::5"), 48)];
        let pick = |list: &[&str]| on_link(&list.iter().map(|s| ip(s)).collect::<Vec<_>>(), &here);
        assert_eq!(
            pick(&["2001:db8:9::20", "2001:db8:1::20"]),
            Some(v6("2001:db8:1::20"))
        );
        assert_eq!(pick(&["fd00:1:0:abcd::7"]), Some(v6("fd00:1:0:abcd::7")));
        assert_eq!(pick(&["fd00:1:abcd::7"]), None, "outside the /48");
        // Off this link, link-local, multicast, IPv4: none.
        assert_eq!(
            pick(&["2001:db8:9::20", "fe80::1", "ff02::1", "192.168.1.20"]),
            None
        );
        assert_eq!(on_link(&[ip("2001:db8:1::20")], &[]), None);
        assert_eq!(
            on_link(&[ip("2001:db8:1::20")], &[(v6("2001:db8:1::5"), 0)]),
            None
        );
    }

    #[test]
    fn a_link_local_source_is_counted_per_interface() {
        let mut l = ReplyLimits::new();
        let a = ip("fe80::99");
        for (i, n) in [(0u64, 1u8), (10, 2), (20, 3)] {
            assert!(l.allow_scoped(a, 1, Some([n; 16]), i));
        }
        assert!(
            !l.allow_scoped(a, 1, Some([9; 16]), 30),
            "a fourth search on that interface"
        );
        // The same address on another interface is another source.
        assert!(l.allow_scoped(a, 2, Some([9; 16]), 40));
    }

    /// Review of a7b5a1521 on WHITE: an interface without a link-local address is not asked (its query would leave from another
    /// address, which a hub does not answer); one with is asked from it.
    #[test]
    fn only_an_interface_with_a_link_local_address_is_asked_and_from_it() {
        let with = Iface6 {
            index: 3,
            link_local: Some(v6("fe80::5")),
            prefixes: vec![(v6("2001:db8:1::5"), 64)],
        };
        let without = Iface6 {
            index: 11,
            link_local: None,
            prefixes: vec![(v6("fd7a:115c::5"), 128)],
        };
        assert_eq!(
            askable(&[with.clone(), without.clone()]),
            vec![(3, v6("fe80::5"))]
        );
        assert!(askable(std::slice::from_ref(&without)).is_empty());
        assert!(
            find6(&[without], 0, Duration::from_millis(50), [1; 16], &|_| {
                false
            })
            .found
            .is_empty()
        );
    }

    /// mac/agent-40 on 9586a7ba6: a search whose every send the system refused says so; one with any send that went, or one that
    /// found a hub, does not.
    #[test]
    fn a_search_whose_every_send_was_refused_says_so() {
        let refused = |e: &io::Error| e.kind() == io::ErrorKind::PermissionDenied;
        let no = || Err::<usize, _>(io::Error::from(io::ErrorKind::PermissionDenied));
        let other = || Err::<usize, _>(io::Error::from(io::ErrorKind::NetworkUnreachable));
        let mut s = Sends::default();
        assert!(!s.all_refused(false), "nothing sent");
        s.note(no(), &refused, true);
        s.note(no(), &refused, false);
        assert!(s.all_refused(false));
        s.note(Ok(512), &refused, true);
        assert!(!s.all_refused(false));
        let mut t = Sends::default();
        t.note(other(), &refused, true);
        assert!(!t.all_refused(false), "a down network is not a refusal");
        let refused_search = || Search {
            found: Vec::new(),
            refused: true,
            asked: true,
        };
        let went = Search {
            found: Vec::new(),
            refused: false,
            asked: true,
        };
        assert!(merge(refused_search(), refused_search()).refused);
        // A search with nothing to ask hides nothing; one whose sends went says the network was asked.
        assert!(merge(refused_search(), Search::default()).refused);
        assert!(!merge(refused_search(), went).refused);
        assert!(!merge(Search::default(), Search::default()).refused);
    }

    /// Review of b3580ada9: where sending to the local network needs a permission (macOS), the limited broadcast and multicast can be
    /// refused while a directed broadcast goes out; the search still counts as refused. Elsewhere, any send that went says the network
    /// was asked.
    #[test]
    fn with_a_permission_the_limited_broadcast_and_multicast_decide_whether_a_search_was_refused() {
        let refused = |e: &io::Error| e.kind() == io::ErrorKind::PermissionDenied;
        let no = || Err::<usize, _>(io::Error::from(io::ErrorKind::PermissionDenied));
        let other = || Err::<usize, _>(io::Error::from(io::ErrorKind::NetworkUnreachable));
        // IPv4 from one interface: the limited broadcast refused, the directed one sent, every half second.
        let mut four = Sends::default();
        for _ in 0..3 {
            four.note(no(), &refused, true);
            four.note(Ok(128), &refused, false);
        }
        assert!(four.all_refused(true));
        assert!(
            !four.all_refused(false),
            "elsewhere a send that went counts"
        );
        // One limited broadcast that went (another interface, say): the system let the search out.
        four.note(Ok(128), &refused, true);
        assert!(!four.all_refused(true));
        // A limited broadcast that failed for another reason is not a refusal either.
        let mut down = Sends::default();
        down.note(other(), &refused, true);
        down.note(Ok(128), &refused, false);
        assert!(!down.all_refused(true));
        // Only directed sends (no limited broadcast tried): judged on every send, as elsewhere.
        let mut directed = Sends::default();
        directed.note(Ok(128), &refused, false);
        assert!(!directed.all_refused(true));
        directed = Sends::default();
        directed.note(no(), &refused, false);
        assert!(directed.all_refused(true));
        // IPv6: every send is multicast, so both rules agree.
        let mut six = Sends::default();
        six.note(no(), &refused, true);
        six.note(no(), &refused, true);
        assert!(six.all_refused(true) && six.all_refused(false));
        six.note(Ok(512), &refused, true);
        assert!(!six.all_refused(true) && !six.all_refused(false));
        // Both searches together: refused when each one was.
        let as_search = |s: &Sends, per_kind: bool| Search {
            found: Vec::new(),
            refused: s.all_refused(per_kind),
            asked: s.tried > 0,
        };
        let mut six_refused = Sends::default();
        six_refused.note(no(), &refused, true);
        let mut four_refused = Sends::default();
        four_refused.note(no(), &refused, true);
        four_refused.note(Ok(128), &refused, false);
        assert!(
            merge(
                as_search(&four_refused, true),
                as_search(&six_refused, true)
            )
            .refused
        );
        assert!(
            !merge(
                as_search(&four_refused, false),
                as_search(&six_refused, true)
            )
            .refused
        );
    }

    #[test]
    fn f2798_dropping_responder_stops_serve_thread_without_arc_cycle() {
        let r = Responder::new(Config {
            bind: Ipv4Addr::LOCALHOST,
            port: 0,
            hub_port: 8443,
            name: Box::new(|| "test".into()),
            ca_fingerprint: [0u8; 32],
            version: "0.1.0",
            addresses: Box::new(Vec::new),
            ipv6: None,
            find: None,
        });
        r.sync(true).unwrap();
        let weak = Arc::downgrade(&r);
        drop(r);
        assert!(weak.upgrade().is_none());
    }
}
