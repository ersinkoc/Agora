//! ADR-0196 (B): a program in an agent's process tree asks to open an address (`agora open-url`), and the node offers it in the
//! window instead of opening it here. This is the plain part:
//! - [`parse`] reads an address strictly;
//! - [`Offers`] keeps each offer's full address in memory only, for [`OFFER_LIFE`], within each agent's limits.
//!
//! The full address can carry a sign-in's state or a one-time code. It leaves this table only as the answer to the person's take,
//! and is never in an event, a log line or the audit trail.

use std::collections::{BTreeMap, VecDeque};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

/// How long the node keeps an offer: from when it was made or last renewed.
pub const OFFER_LIFE: Duration = Duration::from_secs(600);
/// Offers (renewals included) one agent may make in a minute.
pub const PER_MINUTE: usize = 3;
/// Offers one agent may have waiting; a new one past this drops the oldest.
pub const WAITING: usize = 5;
/// The longest address taken, in bytes.
pub const MAX_ADDRESS: usize = 2048;
/// The most of an address's path an offer shows.
pub const PATH_SHOWN: usize = 120;
/// The query parameters that name a sign-in's callback ([`Address::callback_port`]).
const CALLBACK_KEYS: [&str; 3] = ["redirect_uri", "redirect_url", "callback"];

/// Only change the child's environment. Respect a PATH supplied by the manifest or launch.
pub(crate) fn launch_env(
    browser: &agora_platform::BrowserLauncher,
    env: &mut Vec<(String, String)>,
) {
    env.retain(|(name, _)| !name.eq_ignore_ascii_case("BROWSER"));
    env.push(("BROWSER".into(), browser.browser.display().to_string()));
    let Some(dir) = &browser.shims else { return };
    let path = env
        .iter()
        .rev()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| std::ffi::OsString::from(v))
        .or_else(|| std::env::var_os("PATH"));
    let paths = std::iter::once(dir.clone()).chain(
        path.iter()
            .flat_map(std::env::split_paths)
            .filter(|p| p != dir),
    );
    if let Some(joined) = std::env::join_paths(paths)
        .ok()
        .and_then(|p| p.into_string().ok())
    {
        env.retain(|(name, _)| name != "PATH");
        env.push(("PATH".into(), joined));
    }
}

/// Whether the policy in `data` sends the agents' opens to the window (`links.open_in = window`, the default); never without a data
/// folder. Read again at each dial and each open, so a change of the policy is followed without a restart.
pub fn offered_for(data: Option<&std::path::Path>) -> bool {
    data.is_some_and(|d| {
        crate::daemon::read_policy(&d.join(crate::daemon::POLICY_FILE)).open_in_window
    })
}

/// An address as the node read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// The address as the program gave it, kept only in the table.
    pub url: String,
    /// `http` or `https`.
    pub scheme: &'static str,
    /// Lowercase; an IPv6 address without brackets.
    pub host: String,
    /// The address's own port, or the scheme's default.
    pub port: u16,
    /// Whether the address named its port.
    pub explicit_port: bool,
    /// The path, at most [`PATH_SHOWN`] bytes; `/` when there is none. Never the query or the fragment.
    pub path: String,
    /// The host is this machine's loopback.
    pub loopback: bool,
    /// The port of a loopback callback named in the query ([`CALLBACK_KEYS`]); 0 when none.
    pub callback_port: u16,
}

/// Reads `url` strictly. Anything a browser might read in more than one way is refused rather than guessed:
/// - bytes other than printable ASCII, and any `\`;
/// - a user name or password;
/// - a host that is not plain letters, digits, `-` and `.`, or a bracketed IPv6 address;
/// - a host that ends in a number but is not a dotted IPv4 address of four parts.
///
/// `Err` is the reason word: `address`.
pub fn parse(url: &str) -> Result<Address, &'static str> {
    let bad = "address";
    if url.is_empty()
        || url.len() > MAX_ADDRESS
        || !url
            .bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && b != b'\\')
    {
        return Err(bad);
    }
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    let (scheme, default_port, rest) = if lower.starts_with("https://") {
        ("https", 443, &url[8..])
    } else if lower.starts_with("http://") {
        ("http", 80, &url[7..])
    } else {
        return Err(bad);
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, after) = rest.split_at(end);
    if authority.is_empty() || authority.contains('@') {
        return Err(bad);
    }
    let (host, port) = host_and_port(authority).ok_or(bad)?;
    let (port, explicit_port) = match port {
        Some(p) => (p, true),
        None => (default_port, false),
    };
    let path_end = after.find(['?', '#']).unwrap_or(after.len());
    let mut path = after[..path_end].to_string();
    if path.is_empty() {
        path.push('/');
    }
    path.truncate(PATH_SHOWN);
    let query = after[path_end..]
        .strip_prefix('?')
        .map(|q| q.split('#').next().unwrap_or(""))
        .unwrap_or("");
    Ok(Address {
        url: url.to_string(),
        scheme,
        loopback: loopback(&host),
        host,
        port,
        explicit_port,
        path,
        callback_port: callback_port(query),
    })
}

/// The host (lowercase, an IPv6 address without brackets) and the port the authority names.
fn host_and_port(authority: &str) -> Option<(String, Option<u16>)> {
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (v6, rest) = inner.split_once(']')?;
        let ip: Ipv6Addr = v6.parse().ok()?;
        let port = match rest {
            "" => None,
            r => Some(r.strip_prefix(':')?),
        };
        (ip.to_string(), port)
    } else {
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        };
        let host = host.to_ascii_lowercase();
        let name = host.strip_suffix('.').unwrap_or(&host);
        if name.is_empty()
            || !name.split('.').all(|label| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return None;
        }
        // A host whose last label is a number is an IPv4 address to a browser, which also reads short and octal forms: only the
        // plain dotted form is taken.
        let last = name.rsplit('.').next().unwrap_or(name);
        let numeric = last.bytes().all(|b| b.is_ascii_digit())
            || (last.len() > 2 && last[..2].eq_ignore_ascii_case("0x"));
        if numeric && name.parse::<Ipv4Addr>().is_err() {
            return None;
        }
        (host, port)
    };
    let port = match port {
        None | Some("") => None,
        Some(p) if p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()) => {
            Some(p.parse::<u16>().ok().filter(|p| *p != 0)?)
        }
        Some(_) => return None,
    };
    Some((host, port))
}

/// Preview handles local names, loopback and unspecified addresses, including mapped IPv4.
fn loopback(host: &str) -> bool {
    let name = host.strip_suffix('.').unwrap_or(host);
    if name == "localhost" || name.ends_with(".localhost") {
        return true;
    }
    if let Ok(v4) = name.parse::<Ipv4Addr>() {
        return v4.is_loopback() || v4.is_unspecified();
    }
    name.parse::<Ipv6Addr>().is_ok_and(|v6| {
        v6.is_loopback()
            || v6.is_unspecified()
            || v6
                .to_ipv4_mapped()
                .is_some_and(|v4| v4.is_loopback() || v4.is_unspecified())
    })
}

/// The port of the first [`CALLBACK_KEYS`] parameter whose value, percent-decoded once, is an address on this machine's loopback
/// that names its port; 0 when there is none. A value that does not decode or parse counts as none.
fn callback_port(query: &str) -> u16 {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(k, _)| percent_decode(k).is_some_and(|k| CALLBACK_KEYS.contains(&k.as_str())))
        .filter_map(|(_, v)| percent_decode(v))
        .filter_map(|v| parse(&v).ok())
        .find(|a| a.loopback && a.explicit_port)
        .map_or(0, |a| a.port)
}

/// `s` with each `%XX` decoded once; `None` for a `%` not followed by two hex digits, or bytes that are not UTF-8.
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// One offer, as the window sees it (never the full address).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub agent: String,
    pub offer_id: String,
    pub scheme: &'static str,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub loopback: bool,
    pub callback_port: u16,
    /// Unix milliseconds on the node's clock.
    pub expires_at_ms: u64,
}

struct Offer {
    id: String,
    address: Address,
    expires: Instant,
    expires_ms: u64,
}

#[derive(Default)]
struct AgentOffers {
    waiting: VecDeque<Offer>,
    made: VecDeque<Instant>,
}

/// Every agent's offers, in memory only.
#[derive(Default)]
pub struct Offers {
    agents: BTreeMap<String, AgentOffers>,
    next: u64,
}

impl Offers {
    /// `agent` offers `address` at `now` (`now_ms` the same moment on the node's clock). An address equal to one still waiting renews
    /// that offer (the same id, a later expiry). `Err("rate")` past [`PER_MINUTE`]; past [`WAITING`] the oldest offer is dropped.
    pub fn offer(
        &mut self,
        agent: &str,
        address: Address,
        now: Instant,
        now_ms: u64,
    ) -> Result<Offered, &'static str> {
        self.expire(now);
        let a = self.agents.entry(agent.to_string()).or_default();
        while a
            .made
            .front()
            .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(60))
        {
            a.made.pop_front();
        }
        if a.made.len() >= PER_MINUTE {
            return Err("rate");
        }
        a.made.push_back(now);
        let expires = now + OFFER_LIFE;
        let expires_ms = now_ms.saturating_add(OFFER_LIFE.as_millis() as u64);
        let renewed = a
            .waiting
            .iter()
            .position(|o| o.address.url == address.url)
            .and_then(|i| a.waiting.remove(i));
        let offer = match renewed {
            Some(mut o) => {
                o.expires = expires;
                o.expires_ms = expires_ms;
                o
            }
            None => {
                self.next += 1;
                Offer {
                    id: format!("o-{}", self.next),
                    address,
                    expires,
                    expires_ms,
                }
            }
        };
        let shown = Offered {
            agent: agent.to_string(),
            offer_id: offer.id.clone(),
            scheme: offer.address.scheme,
            host: offer.address.host.clone(),
            port: offer.address.port,
            path: offer.address.path.clone(),
            loopback: offer.address.loopback,
            callback_port: offer.address.callback_port,
            expires_at_ms: offer.expires_ms,
        };
        a.waiting.push_back(offer);
        while a.waiting.len() > WAITING {
            a.waiting.pop_front();
        }
        Ok(shown)
    }

    /// The full address of `agent`'s offer `offer_id`, for the person's take; it stays, so a sign-in can be tried again while it
    /// lives. `Err("expired")` for an offer that ended, is unknown, or is another agent's.
    pub fn take(
        &mut self,
        agent: &str,
        offer_id: &str,
        now: Instant,
    ) -> Result<String, &'static str> {
        self.expire(now);
        self.agents
            .get(agent)
            .and_then(|a| a.waiting.iter().find(|o| o.id == offer_id))
            .map(|o| o.address.url.clone())
            .ok_or("expired")
    }

    /// Forgets every offer of `agent` (it stopped).
    pub fn forget(&mut self, agent: &str) {
        self.agents.remove(agent);
    }

    fn expire(&mut self, now: Instant) {
        self.agents.retain(|_, a| {
            a.waiting.retain(|o| o.expires > now);
            !a.waiting.is_empty()
                || a.made
                    .back()
                    .is_some_and(|at| now.duration_since(*at) < Duration::from_secs(60))
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_read_into_the_parts_an_offer_shows() {
        let a = parse("HTTPS://Auth.Example.COM/oauth/authorize?client_id=x&state=s#frag").unwrap();
        assert_eq!(a.scheme, "https");
        assert_eq!(a.host, "auth.example.com");
        assert_eq!((a.port, a.explicit_port), (443, false));
        assert_eq!(a.path, "/oauth/authorize");
        assert!(!a.loopback);
        assert_eq!(a.callback_port, 0);
        let b = parse("http://localhost:5173").unwrap();
        assert_eq!(
            (b.host.as_str(), b.port, b.path.as_str(), b.loopback),
            ("localhost", 5173, "/", true)
        );
        let c = parse("http://[::1]:8080/x?y").unwrap();
        assert_eq!((c.host.as_str(), c.port, c.loopback), ("::1", 8080, true));
        let long = format!("http://example.com/{}", "a".repeat(300));
        assert_eq!(parse(&long).unwrap().path.len(), PATH_SHOWN);
    }

    #[test]
    fn loopback_includes_local_names_unspecified_and_mapped_local_addresses() {
        for url in [
            "http://localhost/",
            "http://app.localhost/",
            "http://LOCALHOST./",
            "http://127.0.0.1/",
            "http://127.9.8.7/",
            "http://0.0.0.0:3000/",
            "http://[::1]/",
            "http://[::]:3000/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:7f09:807]/",
            "http://[::ffff:0.0.0.0]/",
        ] {
            assert!(parse(url).unwrap().loopback, "{url}");
        }
        for url in [
            "http://localhost.example.com/",
            "http://10.0.0.1/",
            "http://[::2]/",
            "http://[::ffff:192.0.2.1]/",
            "http://[::7f00:1]/",
            "http://mylocalhost/",
        ] {
            assert!(!parse(url).unwrap().loopback, "{url}");
        }
    }

    #[test]
    fn what_a_browser_could_read_another_way_is_refused() {
        for url in [
            "",
            "ftp://example.com/",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "http://user:pass@example.com/",
            "http://example.com@evil.example/",
            "http://evil.example\\@good.example/",
            "http://example.com/a b",
            "http://example.com/\t",
            "http://exa\u{e9}mple.com/",
            "http://127.1/",
            "http://0x7f.0.0.1/",
            "http://2130706433/",
            "http://0127.0.0.1/",
            "http:///path",
            "http://example.com:99999/",
            "http://example.com:0/",
            "http://example.com:8a/",
            "http://exa_mple.com/",
            "http://[::1/",
            "http://[not-v6]/",
            "http://example..com/",
        ] {
            assert_eq!(parse(url), Err("address"), "{url:?}");
        }
        assert!(parse(&format!("http://example.com/{}", "a".repeat(MAX_ADDRESS))).is_err());
    }

    #[test]
    fn a_loopback_callback_with_its_port_is_read_once_decoded() {
        let a = parse("https://auth.example.com/authorize?client_id=c&redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback&state=s").unwrap();
        assert_eq!(a.callback_port, 1455);
        let b = parse("https://x.example/?callback=http://127.0.0.1:8085/cb").unwrap();
        assert_eq!(b.callback_port, 8085);
        // No explicit port, not loopback, malformed, decoded twice, or another key: no callback.
        for url in [
            "https://x.example/?redirect_uri=http%3A%2F%2Flocalhost%2Fcb",
            "https://x.example/?redirect_uri=https%3A%2F%2Fapp.example.com%3A443%2Fcb",
            "https://x.example/?redirect_uri=http%3A%2F%2Flocalhost%3A1455%ZZ",
            "https://x.example/?redirect_uri=http%253A%252F%252Flocalhost%253A1455",
            "https://x.example/?return_to=http%3A%2F%2Flocalhost%3A1455%2Fcb",
            "https://x.example/#redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fcb",
        ] {
            assert_eq!(parse(url).unwrap().callback_port, 0, "{url}");
        }
    }

    #[test]
    fn the_policy_offers_opens_by_default_and_a_typo_keeps_them_here() {
        use crate::daemon::{policy_of, Policy};
        assert!(Policy::default().open_in_window);
        let p = policy_of("links.open_in = here\n");
        assert!(!p.open_in_window && p.problems.is_empty());
        let p = policy_of("links.open_in = \"window\"\n");
        assert!(p.open_in_window && p.problems.is_empty());
        let auto = policy_of("links.open_in = auto\n");
        assert!(auto.problems.is_empty());
        assert_eq!(auto.open_in_window, !agora_platform::graphical_session());
        for typo in ["links.open_in = unknown\n", "links.open_in = windows\n"] {
            let p = policy_of(typo);
            assert!(!p.open_in_window && p.problems.len() == 1, "{typo}");
        }
        assert!(!offered_for(None));
        let dir =
            std::env::temp_dir().join(format!("agora-open-url-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(offered_for(Some(&dir)));
        std::fs::write(
            dir.join(crate::daemon::POLICY_FILE),
            "links.open_in = here\n",
        )
        .unwrap();
        assert!(!offered_for(Some(&dir)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn addr(url: &str) -> Address {
        parse(url).unwrap()
    }

    #[test]
    fn an_offer_lives_ten_minutes_and_is_taken_only_by_its_agent() {
        let mut o = Offers::default();
        let t0 = Instant::now();
        let a = o
            .offer(
                "agent-1",
                addr("https://auth.example.com/a?code=secret"),
                t0,
                1_000,
            )
            .unwrap();
        assert_eq!(a.offer_id, "o-1");
        assert_eq!(a.expires_at_ms, 1_000 + 600_000);
        assert_eq!(a.path, "/a");
        assert_eq!(
            o.take("agent-1", "o-1", t0).unwrap(),
            "https://auth.example.com/a?code=secret"
        );
        // Taken again while it lives; never by another agent.
        assert!(o
            .take("agent-1", "o-1", t0 + Duration::from_secs(1))
            .is_ok());
        assert_eq!(o.take("agent-2", "o-1", t0), Err("expired"));
        assert_eq!(o.take("agent-1", "o-9", t0), Err("expired"));
        assert_eq!(o.take("agent-1", "o-1", t0 + OFFER_LIFE), Err("expired"));
    }

    #[test]
    fn an_equal_address_renews_its_offer_and_counts_toward_the_rate() {
        let mut o = Offers::default();
        let t0 = Instant::now();
        let first = o
            .offer("agent-1", addr("http://localhost:3000/"), t0, 0)
            .unwrap();
        let again = o
            .offer(
                "agent-1",
                addr("http://localhost:3000/"),
                t0 + Duration::from_secs(5),
                5_000,
            )
            .unwrap();
        assert_eq!(again.offer_id, first.offer_id);
        assert_eq!(again.expires_at_ms, 5_000 + 600_000);
        o.offer(
            "agent-1",
            addr("http://localhost:3001/"),
            t0 + Duration::from_secs(6),
            6_000,
        )
        .unwrap();
        assert_eq!(
            o.offer(
                "agent-1",
                addr("http://localhost:3002/"),
                t0 + Duration::from_secs(7),
                7_000
            ),
            Err("rate")
        );
        // Another agent has its own count; a minute later this one may offer again.
        assert!(o
            .offer("agent-2", addr("http://localhost:3002/"), t0, 0)
            .is_ok());
        assert!(o
            .offer(
                "agent-1",
                addr("http://localhost:3002/"),
                t0 + Duration::from_secs(61),
                61_000
            )
            .is_ok());
    }

    #[test]
    fn past_five_waiting_the_oldest_offer_goes_and_a_stopped_agent_forgets_all() {
        let mut o = Offers::default();
        let t0 = Instant::now();
        for i in 0..6u64 {
            let at = t0 + Duration::from_secs(61 * i);
            o.offer(
                "agent-1",
                addr(&format!("http://localhost:{}/", 3000 + i)),
                at,
                0,
            )
            .unwrap();
        }
        let now = t0 + Duration::from_secs(61 * 5);
        assert_eq!(o.take("agent-1", "o-1", now), Err("expired"));
        for id in ["o-2", "o-3", "o-4", "o-5", "o-6"] {
            assert!(o.take("agent-1", id, now).is_ok(), "{id}");
        }
        o.forget("agent-1");
        assert_eq!(o.take("agent-1", "o-6", now), Err("expired"));
    }
}
