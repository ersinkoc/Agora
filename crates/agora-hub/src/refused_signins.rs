//! Sign-ins refused because an address (or the hub) is locked out, kept from filling the audit trail. The trail refuses deletes and is
//! never trimmed, and a refusal needs no credential, so with a row for each one somebody who is not signed in decided how fast the
//! hub's disk fills.
//!
//! The first refusal of an address is a row at once, as before: the owner sees when it began. The ones after it are counted and written
//! once a minute as one row whose outcome says how many (`signin.locked_out[count=N]`), as pairing does for its refusals. The rows and
//! the counts together are every refusal. A minute without one ends the count, so the next refusal is a row at once again.
//!
//! - **Key:** the step, who asked (for a step inside a session) and the address as the sign-in limits count it (an IPv6 address by its
//!   /64), without the browser summary: the sender chooses that.
//! - **Bounded:** [`MAX_OPEN`] keys; past that a refusal is counted in one shared row of its step, with no first row of its own, so the
//!   number of addresses does not decide the number of rows either. At most two rows a minute for each open key: the first and a count.
//! - **Lost by a crash:** the counts since the last minute's row, never the first row. A stop writes them (as K14's minutes).
//!
//! Plain data with the clock passed in, so it is tested without a hub.
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

/// The most addresses and steps counted apart at once.
pub(crate) const MAX_OPEN: usize = 64;
/// How often a count becomes a row.
pub(crate) const EVERY: Duration = Duration::from_secs(60);

/// The step that was refused: `action` and `how` are the audit row's own words (`sign_in`, `code`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Step {
    pub(crate) action: &'static str,
    /// Empty when the row names only the address.
    pub(crate) how: &'static str,
    pub(crate) who: String,
    pub(crate) session: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Key {
    pub(crate) step: Step,
    /// `None`: the addresses past [`MAX_OPEN`], together.
    pub(crate) from: Option<IpAddr>,
}

impl Key {
    /// Where the counted refusals came from, as the row names it: `code 203.0.113.9`, `code 2001:db8::/64`, `code *` for the shared row.
    pub(crate) fn place(&self) -> String {
        let from = match self.from {
            None => "*".to_string(),
            Some(ip @ IpAddr::V6(_)) => format!("{ip}/64"),
            Some(ip) => ip.to_string(),
        };
        match self.step.how {
            "" => from,
            how => format!("{how} {from}"),
        }
    }
}

#[derive(Debug)]
struct Open {
    count: u64,
    since: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct RefusedSignIns {
    open: BTreeMap<Key, Open>,
}

impl RefusedSignIns {
    /// One refusal. `true`: it is the first and gets its own row now; `false`: it is counted.
    pub(crate) fn refused(&mut self, step: Step, from: IpAddr, now: Instant) -> bool {
        let key = Key {
            step,
            from: Some(from),
        };
        if let Some(open) = self.open.get_mut(&key) {
            open.count = open.count.saturating_add(1);
            return false;
        }
        if self.addresses() >= MAX_OPEN {
            self.add(Key { from: None, ..key }, 1, now);
            return false;
        }
        self.open.insert(
            key,
            Open {
                count: 0,
                since: now,
            },
        );
        true
    }

    /// The addresses counted apart. The shared rows do not take their places: there is one for each step without a session, and one for
    /// each session that takes a step inside it.
    fn addresses(&self) -> usize {
        self.open.keys().filter(|k| k.from.is_some()).count()
    }

    /// Puts `count` refusals back that could not be written: they go into the next row.
    pub(crate) fn add(&mut self, key: Key, count: u64, now: Instant) {
        let open = self.open.entry(key).or_insert(Open {
            count: 0,
            since: now,
        });
        open.count = open.count.saturating_add(count);
    }

    /// The counts whose minute is over (`all`: every one, at a stop), to be written now. A key without a refusal for a whole minute is
    /// forgotten.
    pub(crate) fn take(&mut self, now: Instant, all: bool) -> Vec<(Key, u64)> {
        let mut due = Vec::new();
        self.open.retain(|key, open| {
            if !all && now.saturating_duration_since(open.since) < EVERY {
                return true;
            }
            let count = std::mem::take(&mut open.count);
            open.since = now;
            if count > 0 {
                due.push((key.clone(), count));
            }
            count > 0
        });
        due
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.open.is_empty()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn step(how: &'static str) -> Step {
        Step {
            action: "sign_in",
            how,
            who: "-".into(),
            session: String::new(),
        }
    }

    fn v4(n: u32) -> IpAddr {
        IpAddr::from(n.to_be_bytes())
    }

    #[test]
    fn the_first_is_a_row_and_the_rest_are_a_count_a_minute() {
        let t0 = Instant::now();
        let mut r = RefusedSignIns::default();
        assert!(r.refused(step("code"), v4(9), t0));
        for _ in 0..999 {
            assert!(!r.refused(step("code"), v4(9), t0));
        }
        assert!(r.take(t0 + Duration::from_secs(59), false).is_empty());
        let due = r.take(t0 + EVERY, false);
        assert_eq!(due.iter().map(|d| d.1).collect::<Vec<_>>(), [999]);
        assert_eq!(due[0].0.place(), "code 0.0.0.9");
        // Still going on: counted, no second first row.
        assert!(!r.refused(step("code"), v4(9), t0 + EVERY));
        assert_eq!(r.take(t0 + EVERY * 2, false)[0].1, 1);
        // A quiet minute ends it; the next refusal is a row again.
        assert!(r.take(t0 + EVERY * 3, false).is_empty());
        assert!(r.is_empty());
        assert!(r.refused(step("code"), v4(9), t0 + EVERY * 3));
    }

    #[test]
    fn addresses_and_steps_are_counted_apart() {
        let t0 = Instant::now();
        let mut r = RefusedSignIns::default();
        for (how, from, more) in [("code", 1, 2), ("code", 2, 3), ("passkey", 1, 4)] {
            assert!(r.refused(step(how), v4(from), t0));
            for _ in 0..more {
                assert!(!r.refused(step(how), v4(from), t0));
            }
        }
        let due: Vec<_> = r
            .take(t0 + EVERY, false)
            .into_iter()
            .map(|(k, n)| (k.place(), n))
            .collect();
        assert_eq!(
            due,
            [
                ("code 0.0.0.1".into(), 2),
                ("code 0.0.0.2".into(), 3),
                ("passkey 0.0.0.1".into(), 4)
            ]
        );
    }

    #[test]
    fn many_addresses_share_one_row_past_the_bound_and_none_goes_missing() {
        let t0 = Instant::now();
        let mut r = RefusedSignIns::default();
        let firsts = (0..5_000)
            .filter(|n| r.refused(step("code"), v4(*n), t0))
            .count();
        assert_eq!(firsts, MAX_OPEN);
        let due = r.take(t0 + EVERY, false);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].0.place(), "code *");
        assert_eq!(due[0].1, 5_000 - MAX_OPEN as u64);
        // The quiet ones made room.
        assert!(r.refused(step("code"), v4(9_000), t0 + EVERY));
    }

    #[test]
    fn a_stop_takes_what_is_open_and_a_failed_write_is_put_back() {
        let t0 = Instant::now();
        let mut r = RefusedSignIns::default();
        r.refused(step("code"), v4(1), t0);
        r.refused(step("code"), v4(1), t0);
        let (key, count) = r.take(t0, true).pop().unwrap();
        assert_eq!(count, 1);
        r.add(key, count, t0);
        assert!(!r.refused(step("code"), v4(1), t0));
        assert_eq!(r.take(t0 + EVERY, false)[0].1, 2);
    }

    #[test]
    fn an_ipv6_network_is_named_as_one() {
        let key = Key {
            step: step("code"),
            from: Some("2001:db8::".parse().unwrap()),
        };
        assert_eq!(key.place(), "code 2001:db8::/64");
        let key = Key {
            step: step(""),
            from: Some(v4(1)),
        };
        assert_eq!(key.place(), "0.0.0.1");
    }
}
