//! Limits on opening WebSockets (ADR-0067 rung 5, t-6753): a bucket per address and one for the whole hub.
//!
//! Every window and every machine reaches the hub through a WebSocket upgrade, and an upgrade costs the hub a connection, a task and,
//! over TLS, a handshake before anything proves who is asking. Without a limit one address (or a botnet) could open them as fast as
//! the network allows. Each upgrade takes one token from its address's bucket and one from the hub's; a bucket that is empty answers
//! `429` with `Retry-After` and the stable code `ws.rate_limited` (see [`crate::web`]) before the hub does any more work for it.
//!
//! The rates are generous on purpose: a window opens one socket, a browser reconnects with a back-off, and many windows behind one
//! address (an office, a mobile carrier) may all reconnect at the same moment, after the hub restarts. The burst absorbs that; only a
//! sustained rate past the refill is refused. The hub's own machine (loopback, not forwarded) is never limited: it is the owner's.
//! An IPv6 address counts by its /64 ([`Client::bucket`]), as the sign-in limits do.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;

use crate::password::Client;

/// Upgrades one address may open at once, from a full bucket.
pub const ADDRESS_BURST: u32 = 30;
/// Upgrades per minute one address may keep up: the bucket's refill (one every two seconds).
pub const ADDRESS_PER_MINUTE: u32 = 30;
/// Upgrades the whole hub accepts at once from addresses that are not its own machine, from a full bucket.
pub const GLOBAL_BURST: u32 = 300;
/// Upgrades per minute the whole hub keeps up (ten a second).
pub const GLOBAL_PER_MINUTE: u32 = 600;
/// Addresses remembered at most. An address is only remembered after an upgrade went through, so this follows the hub-wide rate.
const MAX_TRACKED: usize = 4096;
/// A refusal is written to the log at most this often for each kind, with how many were refused since the last line.
const LOG_EVERY_MS: u64 = 10_000;
/// Tokens are counted in thousandths so a slow refill adds up between upgrades.
const TOKEN: u64 = 1_000;

/// Why an upgrade was refused, and how long until one may go through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused {
    /// Milliseconds until the bucket that refused holds a token.
    pub wait_ms: u64,
    /// The hub's bucket was empty (not this address's).
    pub global: bool,
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    /// Thousandths of a token held at `at_ms`.
    milli: u64,
    at_ms: u64,
}

impl Bucket {
    /// What the bucket holds at `now_ms`: it refills at `per_minute` tokens a minute up to `burst`.
    fn held(&self, now_ms: u64, burst: u32, per_minute: u32) -> u64 {
        let gained = now_ms.saturating_sub(self.at_ms) * u64::from(per_minute) / 60;
        (self.milli + gained).min(u64::from(burst) * TOKEN)
    }
}

/// Milliseconds until a bucket holding `held` thousandths has one token.
fn wait_for_token(held: u64, per_minute: u32) -> u64 {
    ((TOKEN - held) * 60)
        .div_ceil(u64::from(per_minute.max(1)))
        .max(1)
}

#[derive(Debug, Default)]
struct State {
    by_address: HashMap<IpAddr, Bucket>,
    global: Option<Bucket>,
    /// Time never moves backward here, so a clock that steps back cannot hand out tokens twice; it also runs on the monotonic clock, so one
    /// reading far ahead cannot stop the refill (M1.5 audit, T146).
    clock: crate::ratchet::Ratchet,
    /// Per kind (address, hub): when a line was last written, and refusals since.
    logged_ms: [u64; 2],
    refused_since: [u32; 2],
}

/// The limits on WebSocket upgrades, shared by every connection.
#[derive(Debug, Default)]
pub struct UpgradeLimit {
    state: Mutex<State>,
    mono: crate::ratchet::Mono,
}

impl UpgradeLimit {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    fn with_mono(mono: crate::ratchet::Mono) -> Self {
        Self {
            mono,
            ..Self::default()
        }
    }

    /// Takes one token for an upgrade from `client` at `now_ms`, or says how long to wait. The hub's own machine is never limited.
    /// A refusal takes nothing from either bucket, so a hub-wide refusal does not also spend the address's tokens.
    pub fn check(&self, client: &Client, now_ms: u64) -> Result<(), Refused> {
        if client.is_local() {
            return Ok(());
        }
        let key = client.bucket();
        let mut line = None;
        let result = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let now = s.clock.now(now_ms, self.mono.instant());
            let full = |burst: u32| Bucket {
                milli: u64::from(burst) * TOKEN,
                at_ms: now,
            };
            let mine = s
                .by_address
                .get(&key)
                .copied()
                .unwrap_or(full(ADDRESS_BURST));
            let hub = s.global.unwrap_or(full(GLOBAL_BURST));
            let mine_held = mine.held(now, ADDRESS_BURST, ADDRESS_PER_MINUTE);
            let hub_held = hub.held(now, GLOBAL_BURST, GLOBAL_PER_MINUTE);
            let refused = if mine_held < TOKEN {
                Some(Refused {
                    wait_ms: wait_for_token(mine_held, ADDRESS_PER_MINUTE),
                    global: false,
                })
            } else if hub_held < TOKEN {
                Some(Refused {
                    wait_ms: wait_for_token(hub_held, GLOBAL_PER_MINUTE),
                    global: true,
                })
            } else {
                None
            };
            match refused {
                Some(r) => {
                    let kind = usize::from(r.global);
                    s.refused_since[kind] = s.refused_since[kind].saturating_add(1);
                    if now.saturating_sub(s.logged_ms[kind]) >= LOG_EVERY_MS {
                        line = Some((r.global, key, std::mem::take(&mut s.refused_since[kind])));
                        s.logged_ms[kind] = now;
                    }
                    Err(r)
                }
                None => {
                    if !s.by_address.contains_key(&key) && s.by_address.len() >= MAX_TRACKED {
                        make_room(&mut s.by_address, now);
                    }
                    s.by_address.insert(
                        key,
                        Bucket {
                            milli: mine_held - TOKEN,
                            at_ms: now,
                        },
                    );
                    s.global = Some(Bucket {
                        milli: hub_held - TOKEN,
                        at_ms: now,
                    });
                    Ok(())
                }
            }
        };
        if let Some((global, key, count)) = line {
            if global {
                crate::log_line!("ws.upgrade_refused[kind=hub,refused={count}]");
            } else {
                crate::log_line!("ws.upgrade_refused[kind=address,address={key},refused={count}]");
            }
        }
        result
    }

    #[cfg(test)]
    fn tracked(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_address
            .len()
    }
}

/// Frees a place for a new address: the buckets that have refilled (they hold what a new address would) go first, and if none has,
/// the one used longest ago.
fn make_room(by_address: &mut HashMap<IpAddr, Bucket>, now_ms: u64) {
    by_address.retain(|_, b| {
        b.held(now_ms, ADDRESS_BURST, ADDRESS_PER_MINUTE) < u64::from(ADDRESS_BURST) * TOKEN
    });
    if by_address.len() >= MAX_TRACKED {
        let oldest = by_address
            .iter()
            .min_by_key(|(_, b)| b.at_ms)
            .map(|(k, _)| *k);
        if let Some(k) = oldest {
            by_address.remove(&k);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn remote(a: u8, b: u8) -> Client {
        Client::new(Some(IpAddr::from([203, 0, a, b])), "")
    }

    /// A limiter whose monotonic clock stands still: time is only what a test passes in, also on a machine that takes milliseconds between
    /// two calls.
    fn still() -> UpgradeLimit {
        let at = std::time::Instant::now();
        UpgradeLimit::with_mono(crate::ratchet::Mono::fake(move || at))
    }

    /// One address opening sockets as fast as it can: the burst goes through, then it is refused, with the time until the next one,
    /// and an address that opened none is not affected.
    #[test]
    fn one_address_flooding_is_refused_after_its_burst_and_others_are_not() {
        let l = still();
        let flood = remote(113, 1);
        for i in 0..ADDRESS_BURST {
            assert_eq!(l.check(&flood, 1_000), Ok(()), "upgrade {i}");
        }
        let refused = l.check(&flood, 1_000).unwrap_err();
        assert!(!refused.global);
        // 30 a minute is one every two seconds.
        assert_eq!(refused.wait_ms, 2_000);
        assert_eq!(
            l.check(&flood, 1_000),
            Err(refused),
            "still refused, nothing moved"
        );
        // Half the wait is not enough; the whole of it is, for one.
        assert!(l.check(&flood, 2_000).is_err());
        assert_eq!(l.check(&flood, 3_000), Ok(()));
        assert!(l.check(&flood, 3_000).is_err());
        // Another address, and the same /24 neighbour, are unaffected.
        assert_eq!(l.check(&remote(113, 2), 1_000), Ok(()));
        // An address that stops comes back to its whole burst.
        for _ in 0..ADDRESS_BURST {
            assert_eq!(l.check(&flood, 3_000 + 61_000), Ok(()));
        }
        assert!(l.check(&flood, 3_000 + 61_000).is_err());
    }

    /// Many addresses together: each is far from its own limit, and the hub's bucket is what runs out, for an address that opened none.
    /// A hub-wide refusal does not spend the address's own tokens.
    #[test]
    fn many_addresses_empty_the_hubs_bucket_and_a_refusal_there_costs_the_address_nothing() {
        let l = still();
        for i in 0..GLOBAL_BURST {
            let c = Client::new(
                Some(IpAddr::from([198, 51, (i / 250) as u8, (i % 250) as u8])),
                "",
            );
            assert_eq!(l.check(&c, 5_000), Ok(()), "address {i}");
        }
        let late = remote(7, 7);
        let refused = l.check(&late, 5_000).unwrap_err();
        assert!(refused.global);
        // 600 a minute is ten a second: a token every 100 ms.
        assert_eq!(refused.wait_ms, 100);
        for _ in 0..10 {
            assert!(l.check(&late, 5_000).is_err());
        }
        // It lost nothing by being refused: after the wait it still has its whole burst less the one upgrade it was given.
        assert_eq!(l.check(&late, 5_100), Ok(()));
        let held = l.state.lock().unwrap().by_address[&late.bucket()].milli;
        assert_eq!(held, u64::from(ADDRESS_BURST - 1) * TOKEN);
    }

    /// M1.5 audit, T146: after the wall clock was once read far ahead and came back, the buckets used to stop refilling (the limiter's time
    /// stood still at the far reading), so an address that had used its burst was refused for good. Now the refill runs on real time.
    #[test]
    fn the_buckets_refill_after_the_clock_was_once_read_far_ahead() {
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};
        const T0: u64 = 1_700_000_000_000;
        for far in [false, true] {
            let (base, offset) = (Instant::now(), Arc::new(Mutex::new(Duration::ZERO)));
            let seen = Arc::clone(&offset);
            let l = UpgradeLimit::with_mono(crate::ratchet::Mono::fake(move || {
                base + *seen.lock().unwrap()
            }));
            let flood = remote(113, 9);
            if far {
                assert_eq!(
                    l.check(&remote(1, 1), T0 + 365 * 24 * 60 * 60 * 1000),
                    Ok(())
                );
            }
            *offset.lock().unwrap() = Duration::from_secs(10);
            for _ in 0..ADDRESS_BURST {
                assert_eq!(l.check(&flood, T0 + 10_000), Ok(()), "far reading: {far}");
            }
            assert!(l.check(&flood, T0 + 10_000).is_err());
            *offset.lock().unwrap() = Duration::from_secs(10 + 61);
            assert_eq!(
                l.check(&flood, T0 + 10_000 + 61_000),
                Ok(()),
                "a minute of real time later the bucket has refilled (far reading: {far})"
            );
        }
    }

    /// The hub's own machine is never limited, and a hub-wide empty bucket does not stop it.
    #[test]
    fn the_hubs_own_machine_is_never_limited() {
        let l = still();
        for ip in [
            IpAddr::from([127, 0, 0, 1]),
            "::1".parse().unwrap(),
            "::ffff:127.0.0.1".parse().unwrap(),
        ] {
            let c = Client::new(Some(ip), "");
            for _ in 0..(ADDRESS_BURST * 10) {
                assert_eq!(l.check(&c, 1), Ok(()), "{ip}");
            }
        }
        assert_eq!(l.tracked(), 0, "nothing is remembered for it");
        // An unknown address (a forwarded request with no client address) is an address like another: it has a bucket.
        let unknown = Client::new(None, "");
        for _ in 0..ADDRESS_BURST {
            assert_eq!(l.check(&unknown, 1), Ok(()));
        }
        assert!(l.check(&unknown, 1).is_err());
    }

    /// An IPv6 address counts by its /64, as the sign-in limits do, and an IPv4-mapped one as the IPv4 address it is.
    #[test]
    fn an_ipv6_address_counts_by_its_64() {
        let l = still();
        let v6 =
            |last: u16| Client::new(Some(IpAddr::from([0x2001, 0xdb8, 1, 2, 0, 0, 0, last])), "");
        for i in 0..ADDRESS_BURST {
            assert_eq!(l.check(&v6(i as u16 + 1), 9), Ok(()));
        }
        assert!(l.check(&v6(900), 9).is_err(), "the same /64");
        assert_eq!(
            l.check(
                &Client::new(Some(IpAddr::from([0x2001, 0xdb8, 1, 3, 0, 0, 0, 1])), ""),
                9
            ),
            Ok(()),
            "the next /64"
        );
        let mapped = Client::new(Some("::ffff:203.0.113.50".parse().unwrap()), "");
        for _ in 0..ADDRESS_BURST {
            assert_eq!(l.check(&mapped, 9), Ok(()));
        }
        assert!(
            l.check(&remote(113, 50), 9).is_err(),
            "the same IPv4 address"
        );
    }

    /// A clock that steps back hands out nothing twice.
    #[test]
    fn a_clock_that_steps_back_gives_no_extra_tokens() {
        let l = still();
        let c = remote(113, 9);
        for _ in 0..ADDRESS_BURST {
            assert_eq!(l.check(&c, 100_000), Ok(()));
        }
        assert!(l.check(&c, 100_000).is_err());
        assert!(
            l.check(&c, 10).is_err(),
            "an earlier time is the latest one seen"
        );
        assert!(l.check(&c, 101_999).is_err());
        assert_eq!(l.check(&c, 102_000), Ok(()));
    }

    /// The addresses remembered are bounded: at the limit, the buckets that have refilled go first, and if none has, the oldest.
    #[test]
    fn the_addresses_remembered_are_bounded() {
        let l = still();
        let mut t = 1_000u64;
        for i in 0..(MAX_TRACKED + 500) {
            let c = Client::new(
                Some(IpAddr::from([10, (i >> 16) as u8, (i >> 8) as u8, i as u8])),
                "",
            );
            assert_eq!(l.check(&c, t), Ok(()), "address {i}");
            t += 100;
            assert!(l.tracked() <= MAX_TRACKED, "{}", l.tracked());
        }
        // The addresses that stopped have refilled and were forgotten (a forgotten address holds what a new one does); the newest
        // keep what they spent.
        assert!(l.tracked() < MAX_TRACKED);
        let newest = Client::new(Some(IpAddr::from([10, 0, 17, 243])), "");
        let held = l.state.lock().unwrap().by_address[&newest.bucket()].milli;
        assert_eq!(held, u64::from(ADDRESS_BURST - 1) * TOKEN);

        // The rate cannot fill the map with buckets that have not refilled, but if it were full of them the oldest goes.
        let mut full: HashMap<IpAddr, Bucket> = (0..MAX_TRACKED)
            .map(|i| {
                (
                    IpAddr::from([172, 16, (i >> 8) as u8, i as u8]),
                    Bucket {
                        milli: 0,
                        at_ms: 10 + i as u64,
                    },
                )
            })
            .collect();
        make_room(&mut full, 10);
        assert_eq!(full.len(), MAX_TRACKED - 1);
        assert!(
            !full.contains_key(&IpAddr::from([172, 16, 0, 0])),
            "the oldest is the one forgotten"
        );
    }
}
