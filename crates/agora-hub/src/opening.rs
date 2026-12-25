//! K16 (decided 2026-12-03): a per-address cap on connections still opening, so a flood from one place cannot hold the hub's port
//! (the t-832 HTTP audit: up to about 75 s per connection that proves nothing, F880). Plain data with the clock passed in, so it is
//! tested without sockets.
//!
//! - **Counted:** a connection from the moment it is accepted until it proves who it is (a node certificate the hub admits, or a
//!   window's token on its subscribe) or ends. HTTP answers, enrolment, pairing and a refused peer stay counted until they end.
//! - **Key:** an IPv4 address, or an IPv6 /64 (one host holds a whole /64, so a /128 key would be no cap); an IPv4-mapped IPv6
//!   address is its IPv4 address.
//! - **Exempt:** loopback (the owner's own machine, also as an IPv4-mapped IPv6 address), a proxy the owner trusts (it speaks for
//!   many visitors, so it must limit them itself), and an address that proved itself within [`SIGNED_IN_FOR_MS`] (any token the
//!   hub accepts, or an enrolled machine's certificate; each proof starts the time again): a flood from elsewhere never locks the
//!   owner out. Everyone behind the same NAT or /64 as a signed-in person is exempt too (docs/security/threat-model.md).
//! - **Across addresses (t-2879):** at most [`OPENING_TOTAL`] counted connections are still opening at once, all addresses together,
//!   so many addresses cannot hold every descriptor either; exempt peers are never counted, so they are never refused by it.
//! - **Refused:** the accept loop closes the socket at once, before TLS: answering would cost the handshake the cap saves.
//! - **Bounded:** at most [`MAX_KEYS`] addresses are kept; past that a new address is refused, not added.
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

/// The most connections one address may have still opening. A browser opens at most about six at once to one host over HTTP/1.1
/// (the hub answers each request with `Connection: close`), a node its link and a few one-shot questions.
pub const OPENING_PER_ADDRESS: u16 = 32;
/// t-2879: the most counted connections still opening at once, all addresses together. Room for every machine reconnecting after a
/// hub restart (the sign-ins are not kept, so each counts until it proves itself again), and well below the 1024 descriptors a hub
/// started by hand may have.
pub const OPENING_TOTAL: u32 = 512;
/// How long an address that proved itself stays exempt after its latest proof.
pub const SIGNED_IN_FOR_MS: u64 = 24 * 3_600_000;
/// The most addresses kept at once, opening or signed in.
pub const MAX_KEYS: usize = 65_536;
/// One log line per address (and one for a full table) at most this often.
pub const LOG_EVERY_MS: u64 = 60_000;
/// At most this many address lines in a [`LOG_EVERY_MS`] window, all addresses together; the next line after it says how many
/// were held back, so a flood spread over many addresses cannot flood the log from the accept loop.
pub const LOG_LINES_PER_WINDOW: u32 = 60;
/// While the table is full, expired sign-ins are swept at most this often (a sweep walks the whole table).
const SWEEP_EVERY_MS: u64 = 1_000;

/// Where a connection comes from, as counted: an IPv4 address or an IPv6 /64.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    V4(std::net::Ipv4Addr),
    V6Net(u64),
}

impl Key {
    pub fn of(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(v4) => Self::V4(v4),
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => Self::V4(v4),
                None => Self::V6Net((u128::from(v6) >> 64) as u64),
            },
        }
    }
}

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::V4(v4) => write!(f, "{v4}"),
            Self::V6Net(net) => {
                let ip = std::net::Ipv6Addr::from(u128::from(*net) << 64);
                write!(f, "{ip}/64")
            }
        }
    }
}

#[derive(Debug, Default)]
struct Entry {
    opening: u16,
    signed_in_until_ms: u64,
    refused: u32,
    logged_ms: Option<u64>,
}

impl Entry {
    fn signed_in(&self, now_ms: u64) -> bool {
        self.signed_in_until_ms > now_ms
    }
}

#[derive(Debug, Default)]
struct Table {
    entries: HashMap<Key, Entry>,
    /// The latest time the gate was told (a slot given back has no clock of its own).
    now_ms: u64,
    swept_ms: u64,
    full_refused: u32,
    full_logged_ms: Option<u64>,
    /// t-2879: counted connections still opening, all addresses together, and the refusals at [`OPENING_TOTAL`] since its last line.
    opening_total: u32,
    busy_refused: u32,
    busy_logged_ms: Option<u64>,
    lines_since_ms: u64,
    lines: u32,
    held_back: u32,
}

impl Table {
    /// Whether an address line due now may be written, and how many were held back before it (said on the first line of a new
    /// window).
    fn line_budget(&mut self, now_ms: u64) -> (bool, u32) {
        if now_ms.saturating_sub(self.lines_since_ms) >= LOG_EVERY_MS {
            self.lines_since_ms = now_ms;
            self.lines = 0;
        }
        if self.lines >= LOG_LINES_PER_WINDOW {
            self.held_back = self.held_back.saturating_add(1);
            return (false, 0);
        }
        self.lines += 1;
        (true, std::mem::take(&mut self.held_back))
    }
}

/// Why a connection was not taken, with what to log, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The address has [`OPENING_PER_ADDRESS`] still opening; `log` is the count refused since its last line, when one is due.
    OverCap {
        key: Key,
        cap: u16,
        log: Option<u32>,
        /// Address lines held back by [`LOG_LINES_PER_WINDOW`] before this one.
        held_back: u32,
    },
    /// The table holds [`MAX_KEYS`] addresses and this one is new.
    Full { log: Option<u32> },
    /// t-2879: [`OPENING_TOTAL`] counted connections are still opening, all addresses together.
    Busy { cap: u32, log: Option<u32> },
}

impl Refused {
    /// The line for the hub's log, when one is due (operational text, not shown to anyone in the window).
    pub fn log_line(&self) -> Option<String> {
        match *self {
            Self::OverCap {
                key,
                cap,
                log: Some(n),
                held_back,
            } => {
                let mut line =
                    format!("hub: refused {n} connection(s) from {key}: {cap} still opening");
                if held_back > 0 {
                    line.push_str(&format!(
                        " (and {held_back} more address line(s) held back in the last minute)"
                    ));
                }
                Some(line)
            }
            Self::Full { log: Some(n) } => Some(format!(
                "hub: refused {n} connection(s) from new addresses: {MAX_KEYS} addresses already opening or signed in"
            )),
            Self::Busy { cap, log: Some(n) } => Some(format!(
                "hub: refused {n} connection(s): {cap} still opening from all addresses together"
            )),
            _ => None,
        }
    }
}

/// Whether a log line is due: the first refusal, then one a minute.
fn due(logged_ms: Option<u64>, now_ms: u64) -> bool {
    logged_ms.is_none_or(|at| now_ms.saturating_sub(at) >= LOG_EVERY_MS)
}

/// The count of connections still opening, per address.
#[derive(Debug)]
pub struct OpeningGate {
    table: Mutex<Table>,
    cap: u16,
    max_keys: usize,
    exempt_loopback: bool,
    total_cap: u32,
}

impl Default for OpeningGate {
    fn default() -> Self {
        Self::with(OPENING_PER_ADDRESS, MAX_KEYS, true)
    }
}

impl OpeningGate {
    /// A gate with its own limits; the hub's is [`OpeningGate::default`]. `exempt_loopback` is false only in tests, whose peers are
    /// all loopback.
    pub fn with(cap: u16, max_keys: usize, exempt_loopback: bool) -> Self {
        Self {
            table: Mutex::new(Table::default()),
            cap,
            max_keys,
            exempt_loopback,
            total_cap: OPENING_TOTAL,
        }
    }

    /// The same gate with another cap across addresses (tests; the hub's is [`OPENING_TOTAL`]).
    pub fn with_total_cap(mut self, total_cap: u32) -> Self {
        self.total_cap = total_cap;
        self
    }

    // A poisoned lock still holds a consistent table: every change under it is a single field write or map call.
    fn table(&self) -> std::sync::MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes a slot for a connection from `peer` at `now_ms`, or says why not. `trusted_proxy` says the peer is a proxy the owner
    /// trusts ([`crate::proxy::ProxyTrust::trusts_peer`]). A peer whose address is unknown, an exempt one and a trusted proxy get a
    /// slot that counts nothing. Never waits: the lock is held for a map lookup only.
    pub fn try_open(
        self: &Arc<Self>,
        peer: Option<IpAddr>,
        now_ms: u64,
        trusted_proxy: bool,
    ) -> Result<Slot, Refused> {
        // No address: `peer_addr()` failed, so the socket is already dead and the connection ends at its first read; leaving it
        // uncounted costs nothing.
        let Some(ip) = peer else {
            return Ok(Slot::untracked());
        };
        // An IPv4 address mapped into IPv6 (a dual-stack listener: the owner's own window as `::ffff:127.0.0.1`) is that address.
        let ip = ip.to_canonical();
        if (self.exempt_loopback && ip.is_loopback()) || trusted_proxy {
            return Ok(Slot::untracked());
        }
        let key = Key::of(ip);
        let mut t = self.table();
        t.now_ms = t.now_ms.max(now_ms);
        if !t.entries.contains_key(&key) && t.entries.len() >= self.max_keys {
            // Expired sign-ins go first, at most once a second (the walk is the whole table).
            if now_ms.saturating_sub(t.swept_ms) >= SWEEP_EVERY_MS {
                t.swept_ms = now_ms;
                t.entries
                    .retain(|_, e| e.opening > 0 || e.signed_in(now_ms));
            }
            if t.entries.len() >= self.max_keys {
                t.full_refused = t.full_refused.saturating_add(1);
                let log = due(t.full_logged_ms, now_ms).then(|| {
                    t.full_logged_ms = Some(now_ms);
                    std::mem::take(&mut t.full_refused)
                });
                return Err(Refused::Full { log });
            }
        }
        let cap = self.cap;
        let e = t.entries.entry(key).or_default();
        if e.signed_in(now_ms) {
            return Ok(Slot {
                gate: Some(Arc::clone(self)),
                key: Some(key),
                counted: false,
                ip: Some(ip),
            });
        }
        if e.opening >= cap {
            e.refused = e.refused.saturating_add(1);
            let mut log = due(e.logged_ms, now_ms).then(|| {
                e.logged_ms = Some(now_ms);
                std::mem::take(&mut e.refused)
            });
            let mut held_back = 0;
            if log.is_some() {
                let (write, before) = t.line_budget(now_ms);
                if write {
                    held_back = before;
                } else {
                    log = None;
                }
            }
            return Err(Refused::OverCap {
                key,
                cap,
                log,
                held_back,
            });
        }
        // t-2879: past the cap across addresses, refused too; an entry made only for this connection does not stay behind.
        if t.opening_total >= self.total_cap {
            if t.entries
                .get(&key)
                .is_some_and(|e| e.opening == 0 && !e.signed_in(now_ms))
            {
                t.entries.remove(&key);
            }
            t.busy_refused = t.busy_refused.saturating_add(1);
            let log = due(t.busy_logged_ms, now_ms).then(|| {
                t.busy_logged_ms = Some(now_ms);
                std::mem::take(&mut t.busy_refused)
            });
            return Err(Refused::Busy {
                cap: self.total_cap,
                log,
            });
        }
        t.entries.entry(key).or_default().opening += 1;
        t.opening_total += 1;
        Ok(Slot {
            gate: Some(Arc::clone(self)),
            key: Some(key),
            counted: true,
            ip: Some(ip),
        })
    }

    /// How many connections from `ip`'s address are still opening (tests and the bench).
    pub fn opening(&self, ip: IpAddr) -> u16 {
        self.table()
            .entries
            .get(&Key::of(ip.to_canonical()))
            .map_or(0, |e| e.opening)
    }

    /// How many counted connections are still opening, all addresses together (tests).
    pub fn opening_total(&self) -> u32 {
        self.table().opening_total
    }

    /// How many addresses the table keeps.
    pub fn keys(&self) -> usize {
        self.table().entries.len()
    }

    /// Marks `ip`'s address signed in from `now_ms`, as a proof on a connection does (tests: an owner already signed in).
    pub fn note_signed_in(&self, ip: IpAddr, now_ms: u64) {
        self.mark(Key::of(ip.to_canonical()), now_ms);
    }

    fn mark(&self, key: Key, now_ms: u64) {
        let mut t = self.table();
        t.now_ms = t.now_ms.max(now_ms);
        let full = t.entries.len() >= self.max_keys;
        // A new address in a full table proved itself on this connection, which goes on; it is not remembered.
        if full && !t.entries.contains_key(&key) {
            return;
        }
        let e = t.entries.entry(key).or_default();
        e.signed_in_until_ms = now_ms.saturating_add(SIGNED_IN_FOR_MS);
    }

    fn release(&self, key: Key, counted: bool) {
        let mut t = self.table();
        let now_ms = t.now_ms;
        if counted {
            t.opening_total = t.opening_total.saturating_sub(1);
        }
        let gone = match t.entries.get_mut(&key) {
            Some(e) => {
                if counted {
                    e.opening = e.opening.saturating_sub(1);
                }
                // An address with nothing opening and no sign-in in force goes; a signed-in one stays until its end (then the next
                // slot given back, or a sweep of a full table, removes it).
                e.opening == 0 && !e.signed_in(now_ms)
            }
            None => false,
        };
        if gone {
            t.entries.remove(&key);
        }
    }
}

/// One connection's place in the count: given back when the connection proves itself ([`Slot::proved`]) or is dropped.
#[derive(Debug)]
pub struct Slot {
    gate: Option<Arc<OpeningGate>>,
    key: Option<Key>,
    counted: bool,
    ip: Option<IpAddr>,
}

impl Slot {
    /// A slot that counts nothing (an exempt peer, or a caller outside the accept loop).
    pub fn untracked() -> Self {
        Self {
            gate: None,
            key: None,
            counted: false,
            ip: None,
        }
    }

    /// Where the connection comes from; `None` for one that is not counted (this machine's own, or one through the owner's proxy, whose
    /// address says nothing of the machine).
    pub fn ip(&self) -> Option<IpAddr> {
        self.ip
    }

    /// The connection proved who it is at `now_ms`: its address is signed in from now and the slot is given back.
    pub fn proved(mut self, now_ms: u64) {
        if let (Some(gate), Some(key)) = (&self.gate, self.key) {
            gate.mark(key, now_ms);
        }
        self.give_back();
    }

    fn give_back(&mut self) {
        if let (Some(gate), Some(key)) = (self.gate.take(), self.key.take()) {
            gate.release(key, self.counted);
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.give_back();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn v4(last: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(203, 0, 113, last))
    }

    fn gate(cap: u16) -> Arc<OpeningGate> {
        Arc::new(OpeningGate::with(cap, MAX_KEYS, true))
    }

    #[test]
    fn an_address_is_refused_past_its_cap_and_let_in_again_when_one_ends() {
        let g = gate(3);
        let mut held: Vec<_> = (0..3)
            .map(|_| g.try_open(Some(v4(1)), 0, false).unwrap())
            .collect();
        assert_eq!(g.opening(v4(1)), 3);
        assert!(matches!(
            g.try_open(Some(v4(1)), 0, false),
            Err(Refused::OverCap { log: Some(1), .. })
        ));
        // Another address is not held by it.
        let other = g.try_open(Some(v4(2)), 0, false).unwrap();
        drop(held.pop());
        assert_eq!(g.opening(v4(1)), 2);
        assert!(g.try_open(Some(v4(1)), 0, false).is_ok());
        drop(other);
    }

    #[test]
    fn the_last_slot_given_back_forgets_the_address() {
        let g = gate(2);
        let a = g.try_open(Some(v4(1)), 0, false).unwrap();
        let b = g.try_open(Some(v4(1)), 0, false).unwrap();
        assert_eq!(g.keys(), 1);
        drop(a);
        drop(b);
        assert_eq!(g.keys(), 0);
    }

    #[test]
    fn a_proof_gives_the_slot_back_and_exempts_the_address_for_a_day() {
        let g = gate(1);
        let a = g.try_open(Some(v4(1)), 1_000, false).unwrap();
        assert!(g.try_open(Some(v4(1)), 1_000, false).is_err());
        a.proved(1_000);
        assert_eq!(g.opening(v4(1)), 0);
        // Signed in: nothing counted, however many open.
        let many: Vec<_> = (0..10)
            .map(|_| g.try_open(Some(v4(1)), 2_000, false).unwrap())
            .collect();
        assert_eq!(g.opening(v4(1)), 0);
        drop(many);
        // The entry stays while signed in, and the cap is back once the day is over.
        assert_eq!(g.keys(), 1);
        let end = 1_000 + SIGNED_IN_FOR_MS;
        let c = g.try_open(Some(v4(1)), end, false).unwrap();
        assert!(g.try_open(Some(v4(1)), end, false).is_err());
        // Its last slot given back after the end forgets the address.
        drop(c);
        assert_eq!(g.keys(), 0);
    }

    #[test]
    fn loopback_is_never_counted_unless_the_gate_says_so() {
        let g = gate(1);
        let lo4 = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let lo6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
        let _a: Vec<_> = (0..5)
            .map(|_| g.try_open(Some(lo4), 0, false).unwrap())
            .collect();
        let _b: Vec<_> = (0..5)
            .map(|_| g.try_open(Some(lo6), 0, false).unwrap())
            .collect();
        assert_eq!(g.keys(), 0);
        let strict = Arc::new(OpeningGate::with(1, MAX_KEYS, false));
        let _c = strict.try_open(Some(lo4), 0, false).unwrap();
        assert!(strict.try_open(Some(lo4), 0, false).is_err());
    }

    #[test]
    fn ipv6_counts_by_its_64_and_a_mapped_ipv4_address_as_ipv4() {
        let g = gate(2);
        let a: Ipv6Addr = "2001:db8:1:2::1".parse().unwrap();
        let b: Ipv6Addr = "2001:db8:1:2:ffff:ffff:ffff:fffe".parse().unwrap();
        let c: Ipv6Addr = "2001:db8:1:3::1".parse().unwrap();
        let _x = g.try_open(Some(IpAddr::V6(a)), 0, false).unwrap();
        let _y = g.try_open(Some(IpAddr::V6(b)), 0, false).unwrap();
        assert!(
            g.try_open(Some(IpAddr::V6(a)), 0, false).is_err(),
            "same /64"
        );
        let _z = g.try_open(Some(IpAddr::V6(c)), 0, false).unwrap();
        assert_eq!(Key::of(IpAddr::V6(a)).to_string(), "2001:db8:1:2::/64");
        let mapped = IpAddr::V6(Ipv4Addr::new(203, 0, 113, 9).to_ipv6_mapped());
        let _m = g.try_open(Some(mapped), 0, false).unwrap();
        let _n = g.try_open(Some(v4(9)), 0, false).unwrap();
        assert!(
            g.try_open(Some(v4(9)), 0, false).is_err(),
            "mapped and plain are one address"
        );
    }

    #[test]
    fn refusals_are_logged_once_a_minute_with_their_count() {
        let g = gate(1);
        let _a = g.try_open(Some(v4(1)), 0, false).unwrap();
        let logs: Vec<_> = (0..5)
            .map(|i| match g.try_open(Some(v4(1)), i * 10_000, false) {
                Err(Refused::OverCap { log, .. }) => log,
                other => panic!("{other:?}"),
            })
            .collect();
        // The first is logged at 0 (nothing logged before), the rest wait for the minute.
        assert_eq!(logs, [Some(1), None, None, None, None]);
        match g.try_open(Some(v4(1)), LOG_EVERY_MS, false) {
            Err(r @ Refused::OverCap { log: Some(5), .. }) => {
                assert_eq!(
                    r.log_line().unwrap(),
                    "hub: refused 5 connection(s) from 203.0.113.1: 1 still opening"
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_full_table_refuses_new_addresses_and_makes_room_from_expired_sign_ins() {
        let g = Arc::new(OpeningGate::with(4, 2, true));
        let _a = g.try_open(Some(v4(1)), 0, false).unwrap();
        g.note_signed_in(v4(2), 0);
        assert_eq!(g.keys(), 2);
        assert!(matches!(
            g.try_open(Some(v4(3)), 0, false),
            Err(Refused::Full { log: Some(1) })
        ));
        // Known addresses still get in; a new one's proof is not remembered.
        let _b = g.try_open(Some(v4(1)), 0, false).unwrap();
        let _c = g.try_open(Some(v4(2)), 0, false).unwrap();
        g.note_signed_in(v4(4), 0);
        assert_eq!(g.keys(), 2);
        // After v4(2)'s day a sweep makes room.
        let later = SIGNED_IN_FOR_MS + 1;
        drop(_c);
        let _d = g.try_open(Some(v4(3)), later, false).unwrap();
        assert_eq!(g.keys(), 2);
    }

    /// The accept path's cost (K16): one `try_open` and the slot's drop, on one thread and on eight at once against one gate,
    /// for one address and for many. `cargo test --release -p agora-hub --lib opening::tests::cost -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn cost() {
        const N: u32 = 1_000_000;
        let run = |threads: u32, spread: bool| {
            let g = Arc::new(OpeningGate::with(u16::MAX, MAX_KEYS, true));
            let start = std::time::Instant::now();
            std::thread::scope(|s| {
                for t in 0..threads {
                    let g = Arc::clone(&g);
                    s.spawn(move || {
                        for i in 0..N / threads {
                            let ip = if spread {
                                IpAddr::V4(Ipv4Addr::from(0x0A00_0000 + (t << 16) + (i & 0xFFF)))
                            } else {
                                v4(1)
                            };
                            drop(std::hint::black_box(g.try_open(Some(ip), 0, false)));
                        }
                    });
                }
            });
            start.elapsed().as_nanos() as f64 / f64::from(N)
        };
        let lo = Arc::new(OpeningGate::default());
        let start = std::time::Instant::now();
        for _ in 0..N {
            drop(std::hint::black_box(lo.try_open(
                Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                0,
                false,
            )));
        }
        let loopback = start.elapsed().as_nanos() as f64 / f64::from(N);
        println!("loopback (exempt): {loopback:.1} ns/op");
        for (threads, spread) in [(1, false), (1, true), (8, false), (8, true)] {
            let what = if spread {
                "4096 addresses per thread"
            } else {
                "one address"
            };
            println!(
                "{threads} thread(s), {what}: {:.1} ns/op",
                run(threads, spread)
            );
        }
    }

    #[test]
    fn mapped_loopback_is_loopback_and_a_mapped_address_is_one_key() {
        let g = gate(1);
        let mapped_lo = IpAddr::V6(Ipv4Addr::LOCALHOST.to_ipv6_mapped());
        let _a: Vec<_> = (0..5)
            .map(|_| g.try_open(Some(mapped_lo), 0, false).unwrap())
            .collect();
        assert_eq!(
            g.keys(),
            0,
            "the owner's window on a dual-stack listener is never counted"
        );
        let mapped = IpAddr::V6(Ipv4Addr::new(203, 0, 113, 7).to_ipv6_mapped());
        g.note_signed_in(mapped, 0);
        let _b: Vec<_> = (0..5)
            .map(|_| g.try_open(Some(v4(7)), 0, false).unwrap())
            .collect();
        assert_eq!(g.opening(mapped), 0, "signed in through either spelling");
    }

    #[test]
    fn a_trusted_proxy_is_never_counted() {
        let g = gate(1);
        let _a: Vec<_> = (0..5)
            .map(|_| g.try_open(Some(v4(5)), 0, true).unwrap())
            .collect();
        assert_eq!(g.keys(), 0);
        // The same address untrusted is counted.
        let _b = g.try_open(Some(v4(5)), 0, false).unwrap();
        assert!(g.try_open(Some(v4(5)), 0, false).is_err());
    }

    /// t-2879: many addresses together are refused past the cap across addresses, each within its own cap; one given back lets the
    /// next in; exempt peers (loopback, a trusted proxy, a signed-in address) are never counted or refused by it; a refused new
    /// address leaves nothing behind; the refusals are logged once a minute with their count.
    #[test]
    fn many_addresses_together_are_refused_past_the_cap_across_addresses() {
        let g = Arc::new(OpeningGate::with(2, MAX_KEYS, true).with_total_cap(4));
        let owner = v4(100);
        g.note_signed_in(owner, 0);
        let mut held: Vec<_> = (1..=4)
            .map(|i| g.try_open(Some(v4(i)), 0, false).unwrap())
            .collect();
        assert_eq!(g.opening_total(), 4);
        let keys = g.keys();
        assert!(matches!(
            g.try_open(Some(v4(50)), 0, false),
            Err(Refused::Busy {
                cap: 4,
                log: Some(1)
            })
        ));
        assert_eq!(g.keys(), keys, "a refused new address leaves no entry");
        // An address already counted is refused too, without its own cap being reached.
        assert!(matches!(
            g.try_open(Some(v4(1)), 10, false),
            Err(Refused::Busy { log: None, .. })
        ));
        assert_eq!(g.opening(v4(1)), 1);
        // Exempt peers go on.
        let _lo = g
            .try_open(Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), 10, false)
            .unwrap();
        let _proxy = g.try_open(Some(v4(60)), 10, true).unwrap();
        let _owner: Vec<_> = (0..5)
            .map(|_| g.try_open(Some(owner), 10, false).unwrap())
            .collect();
        assert_eq!(g.opening_total(), 4);
        // One given back lets the next in.
        drop(held.pop());
        assert_eq!(g.opening_total(), 3);
        held.push(g.try_open(Some(v4(50)), 20, false).unwrap());
        // A minute later, the next refusal says how many came since the last line.
        assert!(g.try_open(Some(v4(51)), 30, false).is_err());
        match g.try_open(Some(v4(52)), 30 + LOG_EVERY_MS, false) {
            Err(r @ Refused::Busy { log: Some(3), .. }) => {
                assert_eq!(
                    r.log_line().unwrap(),
                    "hub: refused 3 connection(s): 4 still opening from all addresses together"
                )
            }
            other => panic!("{other:?}"),
        }
        drop(held);
        assert_eq!(g.opening_total(), 0);
    }

    #[test]
    fn under_a_flood_from_one_address_a_signed_in_owner_still_opens() {
        let g = gate(4);
        let owner = v4(100);
        g.note_signed_in(owner, 0);
        let _flood: Vec<_> = (0..4)
            .map(|_| g.try_open(Some(v4(1)), 10, false).unwrap())
            .collect();
        for _ in 0..100 {
            assert!(g.try_open(Some(v4(1)), 10, false).is_err());
        }
        let owners: Vec<_> = (0..50)
            .map(|_| g.try_open(Some(owner), 10, false).unwrap())
            .collect();
        assert_eq!(g.opening(owner), 0);
        drop(owners);
        // A newcomer from a third address is not held by the flood either.
        assert!(g.try_open(Some(v4(200)), 10, false).is_ok());
    }

    #[test]
    fn address_lines_are_capped_across_addresses_and_the_next_says_how_many_were_held_back() {
        let g = gate(1);
        let n = LOG_LINES_PER_WINDOW + 5;
        let _held: Vec<_> = (0..n)
            .map(|i| {
                g.try_open(Some(IpAddr::V4(Ipv4Addr::from(0x0A00_0000 + i))), 0, false)
                    .unwrap()
            })
            .collect();
        let logged = (0..n)
            .filter(|&i| {
                matches!(
                    g.try_open(Some(IpAddr::V4(Ipv4Addr::from(0x0A00_0000 + i))), 0, false),
                    Err(Refused::OverCap { log: Some(_), .. })
                )
            })
            .count();
        assert_eq!(logged, LOG_LINES_PER_WINDOW as usize);
        // A minute on, the first line says how many were held back.
        match g.try_open(
            Some(IpAddr::V4(Ipv4Addr::from(0x0A00_0000))),
            LOG_EVERY_MS,
            false,
        ) {
            Err(
                r @ Refused::OverCap {
                    log: Some(_),
                    held_back: 5,
                    ..
                },
            ) => {
                assert!(r
                    .log_line()
                    .unwrap()
                    .ends_with("(and 5 more address line(s) held back in the last minute)"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_unknown_peer_and_an_untracked_slot_count_nothing() {
        let g = gate(1);
        let _a = g.try_open(None, 0, false).unwrap();
        let _b = g.try_open(None, 0, false).unwrap();
        Slot::untracked().proved(0);
        assert_eq!(g.keys(), 0);
    }
}
