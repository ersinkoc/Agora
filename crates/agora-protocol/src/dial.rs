//! Opening a TCP connection to a `host:port`, shared by the clients of the hub (the node's uplink, the terminal console; the desktop
//! tunnel keeps a copy so the desktop shell does not link this crate) and the hub's own outgoing requests.
//!
//! A loopback name such as `localhost` resolves to both `::1` and `127.0.0.1`. Every listener of ours binds IPv4, and on Windows
//! a refused connection to `::1` is retried for about two seconds before the next address is tried, so dialing `localhost` in
//! resolver order wastes that time on every connection. When every resolved address is loopback, IPv4 is tried first; IPv6 stays
//! as the fallback, so a hub that listens only on `::1` is still reached. Any other name keeps the resolver's order.
//!
//! [`connect_bounded`] and [`connect_bounded_own`] go further for a name whose addresses are all on this machine (loopback, or the
//! machine's own interface addresses the caller lists): they try every address at once, each for at most [`LOOPBACK_ATTEMPT`], and
//! keep the first connection (t-3387), so neither a refused `::1` nor a host name with one address per interface costs a wait per
//! address. The synchronous [`connect_timeout`] keeps the one-by-one order.

use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

/// The order to try `addrs` in: unchanged, unless every address is loopback, then IPv4 before IPv6 (each family keeps its own
/// order). Used one by one by [`connect_timeout`] and [`connect`], and by [`connect_bounded_own`] for a name it does not bound; a
/// name it bounds is tried all at once, and this order only says which attempts start first when there are more than
/// [`TOGETHER_AT_MOST`].
pub fn order(mut addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    if !addrs.is_empty() && addrs.iter().all(|a| a.ip().is_loopback()) {
        // A stable sort: `false` (IPv4) before `true` (IPv6).
        addrs.sort_by_key(SocketAddr::is_ipv6);
    }
    addrs
}

/// How long one address of a loopback name is tried by [`connect_bounded`]. A listener on this machine answers a connection at
/// once, or refuses it at once, except on Windows, where a refused connection is retried for about two seconds before it fails:
/// a node waiting for a restarting hub on the same machine would spend most of each redial there. Generous for a loaded machine.
pub const LOOPBACK_ATTEMPT: Duration = Duration::from_millis(500);

/// The limit for each attempt on `addrs` in [`connect_bounded`]: [`LOOPBACK_ATTEMPT`] when every address is loopback (the same
/// rule as [`order`]), none otherwise (the operating system's own connect timeout, as before).
pub fn attempt_limit(addrs: &[SocketAddr]) -> Option<Duration> {
    attempt_limit_own(addrs, &[])
}

/// [`attempt_limit`], where an address in `own` (this machine's own interface addresses, which the caller lists: this crate has
/// no platform code) counts as loopback. t-3387: a hub's record names this machine's host name, which resolves to every interface
/// address; with a hub listening on loopback only, each of them is refused, and on Windows each refusal took about two seconds, so
/// a node on the same machine spent about 22 s per walk of them while the hub was already back.
pub fn attempt_limit_own(addrs: &[SocketAddr], own: &[IpAddr]) -> Option<Duration> {
    (!addrs.is_empty()
        && addrs
            .iter()
            .all(|a| a.ip().is_loopback() || own.contains(&a.ip())))
    .then_some(LOOPBACK_ATTEMPT)
}

fn no_address() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "no address")
}

/// Connect to `to` (a `host:port` or a `(host, port)`), trying each resolved address in [`order`], each for at most `timeout`.
/// The error is the last address's.
pub fn connect_timeout(to: impl ToSocketAddrs, timeout: Duration) -> io::Result<TcpStream> {
    let addrs = order(to.to_socket_addrs()?.collect());
    let mut last = no_address();
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Connect to `host_port`, trying each resolved address in [`order`]. The error is the last address's.
#[cfg(feature = "dial")]
pub async fn connect(host_port: &str) -> io::Result<tokio::net::TcpStream> {
    let addrs = order(tokio::net::lookup_host(host_port).await?.collect());
    let mut last = no_address();
    for addr in addrs {
        match tokio::net::TcpStream::connect(addr).await {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// [`connect`], but the addresses of a loopback name are tried at once, each given up after [`LOOPBACK_ATTEMPT`] (see
/// [`attempt_limit`]) and counted as refused; other names are not bounded here. For a client that dials again on its own schedule
/// (the node's uplink).
#[cfg(feature = "dial")]
pub async fn connect_bounded(host_port: &str) -> io::Result<tokio::net::TcpStream> {
    connect_bounded_own(host_port, &[]).await
}

/// [`connect_bounded`], where a name whose every address is loopback or in `own` (this machine's own interface addresses) is
/// bounded the same way ([`attempt_limit_own`]) and its addresses tried at once.
#[cfg(feature = "dial")]
pub async fn connect_bounded_own(
    host_port: &str,
    own: &[IpAddr],
) -> io::Result<tokio::net::TcpStream> {
    let addrs = order(tokio::net::lookup_host(host_port).await?.collect());
    // Only a name whose every address is on this machine is tried at once: never another machine's.
    if let Some(limit) = attempt_limit_own(&addrs, own) {
        return connect_together(addrs, limit).await;
    }
    let mut last = no_address();
    for addr in addrs {
        match tokio::net::TcpStream::connect(addr).await {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The most attempts [`connect_together`] runs at once. A name it is used for resolves to this machine's own addresses, one per
/// interface (11 on WHITE, more than a hub record's [`crate::hub_record::MAX_ADDRESSES`]); t-4638: at 8, such a name took two rounds
/// of [`LOOPBACK_ATTEMPT`] while its hub was down. Only this machine's addresses are dialled together, so a hub that is down or far away
/// gets no more connections from it.
pub const TOGETHER_AT_MOST: usize = 16;

/// t-3387: the addresses of a name on this machine tried at once ([`TOGETHER_AT_MOST`] at a time, the next starting as one fails),
/// each for at most `limit`; the first connection is kept. One after the other, a refused address cost `limit` each on Windows: 1 s
/// for `localhost` (`::1` and `127.0.0.1`), and about 6 s for a host name with an address per interface (11 on WHITE) while the hub
/// listened on loopback only. The error is the last attempt's to end.
#[cfg(feature = "dial")]
async fn connect_together(
    addrs: Vec<SocketAddr>,
    limit: Duration,
) -> io::Result<tokio::net::TcpStream> {
    let attempt = |addr| async move {
        tokio::time::timeout(limit, tokio::net::TcpStream::connect(addr))
            .await
            .unwrap_or_else(|_| Err(io::Error::from(io::ErrorKind::TimedOut)))
    };
    let mut waiting = addrs.into_iter();
    let mut attempts = tokio::task::JoinSet::new();
    for addr in waiting.by_ref().take(TOGETHER_AT_MOST) {
        attempts.spawn(attempt(addr));
    }
    let mut last = no_address();
    while let Some(r) = attempts.join_next().await {
        match r {
            // Returning drops `attempts`: every other attempt is cancelled, and a connection one of them already opened (finished but
            // not yet joined) is dropped with it, so exactly one connection is kept. TLS and the pinned CA run on that one only.
            Ok(Ok(s)) => return Ok(s),
            Ok(Err(e)) => last = e,
            Err(e) => last = io::Error::other(e),
        }
        if let Some(addr) = waiting.next() {
            attempts.spawn(attempt(addr));
        }
    }
    Err(last)
}

/// t-966, RFC 6874: the URL form of a `host:port` as the system writes it (a `SocketAddr`'s text, or an address of a hub record): a
/// scoped IPv6 address `[v6%zone]` writes its zone delimiter `%25`. Anything without a zone comes back unchanged. The inverse for
/// dialling is [`url_ipv6_host`]. Give it the raw form only: text already in URL form would be encoded twice.
pub fn url_authority(authority: &str) -> String {
    match authority
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .and_then(|(inside, after)| inside.split_once('%').map(|z| (z, after)))
    {
        Some(((address, zone), after)) => format!("[{address}%25{zone}]{after}"),
        None => authority.to_string(),
    }
}

/// t-966, RFC 6874: what is inside the brackets of a URL's IPv6 host, as the address and its zone: `fe80::1%25eth0` is
/// (`fe80::1`, `Some("eth0")`), `fd00::5` is (`fd00::5`, `None`). `None` for anything else: no IPv6 address, a raw `%`, an empty
/// zone, or a zone with a character that is not unreserved (letters, digits, `-`, `.`, `_`, `~`; a percent-encoded zone is not
/// taken either). The address is the name a certificate gives, the zone is what the system dials with (`[fe80::1%2]:443`):
/// never dial the URL's own text, since `[fe80::1%252]` reads as zone 252. This is RFC 6874's general rule; a caller that dials
/// narrows it to the zones the system resolves (the node's link takes a numeric zone only).
pub fn url_ipv6_host(inside: &str) -> Option<(&str, Option<&str>)> {
    let (address, zone) = match inside.split_once('%') {
        None => (inside, None),
        Some((address, rest)) => {
            let zone = rest.strip_prefix("25")?;
            let unreserved =
                |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~');
            if zone.is_empty() || !zone.chars().all(unreserved) {
                return None;
            }
            (address, Some(zone))
        }
    };
    address.parse::<std::net::Ipv6Addr>().ok()?;
    Some((address, zone))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn a(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn a_scoped_ipv6_address_writes_its_zone_delimiter_encoded_in_a_url() {
        assert_eq!(url_authority("[fe80::1%2]:7443"), "[fe80::1%252]:7443");
        assert_eq!(url_authority("[fe80::1%eth0]"), "[fe80::1%25eth0]");
        for same in [
            "hub.local:7443",
            "192.168.1.20:7443",
            "[fd00::5]:7443",
            "[::1]",
            "hub",
            "",
        ] {
            assert_eq!(url_authority(same), same);
        }
        assert_eq!(url_ipv6_host("fe80::1%252"), Some(("fe80::1", Some("2"))));
        assert_eq!(
            url_ipv6_host("fe80::1%25e-t.h_0~"),
            Some(("fe80::1", Some("e-t.h_0~")))
        );
        assert_eq!(url_ipv6_host("fd00::5"), Some(("fd00::5", None)));
        for bad in [
            "fe80::1%2",
            "fe80::1%25",
            "fe80::1%25e/0",
            "fe80::1%25e%300",
            "fe80::1%25e:0",
            "fe80::1%25e 0",
            "127.0.0.1",
            "hub",
            "",
            "%252",
        ] {
            assert_eq!(url_ipv6_host(bad), None, "{bad}");
        }
        // The round trip: a scoped socket address, its URL form, and back to the address the system dials.
        let listener: SocketAddr =
            std::net::SocketAddrV6::new("fe80::1".parse().unwrap(), 7443, 0, 2).into();
        let url = url_authority(&listener.to_string());
        let inside = url
            .strip_prefix('[')
            .and_then(|r| r.split_once(']'))
            .unwrap()
            .0;
        let (address, zone) = url_ipv6_host(inside).unwrap();
        assert_eq!(a(&format!("[{address}%{}]:7443", zone.unwrap())), listener);
    }

    #[test]
    fn loopback_tries_ipv4_first_and_keeps_ipv6_as_fallback() {
        let got = order(vec![a("[::1]:7000"), a("127.0.0.1:7000")]);
        assert_eq!(got, vec![a("127.0.0.1:7000"), a("[::1]:7000")]);
    }

    #[test]
    fn loopback_keeps_order_within_each_family() {
        let got = order(vec![
            a("[::1]:1"),
            a("127.0.0.2:1"),
            a("[::1]:2"),
            a("127.0.0.1:1"),
        ]);
        assert_eq!(
            got,
            vec![
                a("127.0.0.2:1"),
                a("127.0.0.1:1"),
                a("[::1]:1"),
                a("[::1]:2")
            ]
        );
    }

    #[test]
    fn other_names_keep_the_resolver_order() {
        let mixed = vec![a("[2001:db8::1]:443"), a("192.0.2.1:443")];
        assert_eq!(order(mixed.clone()), mixed);
        // Loopback mixed with a routable address is not a loopback name: the resolver's order stands.
        let half = vec![a("[::1]:443"), a("192.0.2.1:443")];
        assert_eq!(order(half.clone()), half);
    }

    #[test]
    fn ipv6_only_loopback_is_kept() {
        assert_eq!(order(vec![a("[::1]:9")]), vec![a("[::1]:9")]);
        assert!(order(Vec::new()).is_empty());
    }

    #[test]
    fn localhost_resolution_puts_ipv4_first() {
        // Whatever this machine's resolver returns for `localhost`, an IPv4 address (if any) comes before every IPv6 one.
        let Ok(found) = "localhost:80".to_socket_addrs() else {
            return;
        };
        let got = order(found.collect());
        if let Some(first_v6) = got.iter().position(SocketAddr::is_ipv6) {
            assert!(got[first_v6..].iter().all(SocketAddr::is_ipv6));
        }
    }

    #[test]
    fn connect_timeout_reaches_an_ipv4_listener_by_name() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let s = connect_timeout(("localhost", port), Duration::from_secs(5)).unwrap();
        assert!(s.peer_addr().unwrap().is_ipv4());
    }

    #[test]
    fn only_loopback_names_get_the_short_attempt_limit() {
        assert_eq!(
            attempt_limit(&[a("[::1]:7000"), a("127.0.0.1:7000")]),
            Some(LOOPBACK_ATTEMPT)
        );
        assert_eq!(attempt_limit(&[a("127.0.0.2:1")]), Some(LOOPBACK_ATTEMPT));
        assert_eq!(attempt_limit(&[a("192.0.2.1:443")]), None);
        assert_eq!(attempt_limit(&[a("[2001:db8::1]:443")]), None);
        // Loopback mixed with a routable address is not a loopback name.
        assert_eq!(attempt_limit(&[a("[::1]:443"), a("192.0.2.1:443")]), None);
        assert_eq!(attempt_limit(&[]), None);
        assert!(LOOPBACK_ATTEMPT <= Duration::from_millis(500));
    }

    #[test]
    fn this_machines_own_addresses_get_the_short_attempt_limit_too() {
        let own: Vec<IpAddr> = vec!["192.168.1.20".parse().unwrap(), "fd00::5".parse().unwrap()];
        // t-3387: the host name resolving to every interface address of this machine.
        assert_eq!(
            attempt_limit_own(&[a("192.168.1.20:7443"), a("[fd00::5]:7443")], &own),
            Some(LOOPBACK_ATTEMPT)
        );
        assert_eq!(
            attempt_limit_own(&[a("127.0.0.1:7443"), a("192.168.1.20:7443")], &own),
            Some(LOOPBACK_ATTEMPT)
        );
        // Another machine's address keeps the system's timeout, alone or beside an own one.
        assert_eq!(attempt_limit_own(&[a("192.168.1.21:7443")], &own), None);
        assert_eq!(
            attempt_limit_own(&[a("192.168.1.20:7443"), a("192.168.1.21:7443")], &own),
            None
        );
        assert_eq!(attempt_limit_own(&[], &own), None);
        // Without an own list it is `attempt_limit`.
        assert_eq!(attempt_limit_own(&[a("192.168.1.20:7443")], &[]), None);
    }

    #[cfg(feature = "dial")]
    #[tokio::test]
    async fn addresses_tried_together_reach_the_one_that_listens_and_fail_fast_without_one() {
        // t-3387: the listener is last, behind an address where nobody listens; the attempts run at once, so it is reached at once.
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let nobody = free.local_addr().unwrap();
        drop(free);
        let started = std::time::Instant::now();
        let s = connect_together(
            vec![nobody, a(&format!("127.0.0.1:{port}"))],
            LOOPBACK_ATTEMPT,
        )
        .await
        .unwrap();
        assert_eq!(s.peer_addr().unwrap().port(), port);
        assert!(
            started.elapsed() < LOOPBACK_ATTEMPT,
            "{:?}",
            started.elapsed()
        );
        drop((s, l));
        let started = std::time::Instant::now();
        let gone = a(&format!("127.0.0.1:{port}"));
        assert!(connect_together(vec![nobody, gone], LOOPBACK_ATTEMPT)
            .await
            .is_err());
        assert!(
            started.elapsed() < LOOPBACK_ATTEMPT * 3,
            "{:?}",
            started.elapsed()
        );
        assert!(connect_together(Vec::new(), LOOPBACK_ATTEMPT)
            .await
            .is_err());
    }

    #[cfg(feature = "dial")]
    #[tokio::test]
    async fn more_addresses_than_run_at_once_still_reach_the_last() {
        // `TOGETHER_AT_MOST` attempts at a time, the next starting as one fails: the listener after them is still reached, within
        // about two attempts' time, not one per address.
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut addrs: Vec<SocketAddr> = (0..TOGETHER_AT_MOST + 2)
            .map(|_| {
                let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
                free.local_addr().unwrap()
            })
            .collect();
        addrs.push(l.local_addr().unwrap());
        let started = std::time::Instant::now();
        let s = connect_together(addrs, LOOPBACK_ATTEMPT).await.unwrap();
        assert_eq!(s.peer_addr().unwrap(), l.local_addr().unwrap());
        assert!(
            started.elapsed() < LOOPBACK_ATTEMPT * 3,
            "{:?}",
            started.elapsed()
        );
    }

    #[cfg(feature = "dial")]
    #[tokio::test]
    async fn two_listeners_tried_together_keep_exactly_one_connection() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let one = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let two = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (a1, a2) = (one.local_addr().unwrap(), two.local_addr().unwrap());
        let mut s = connect_together(vec![a1, a2], LOOPBACK_ATTEMPT)
            .await
            .unwrap();
        let (kept, other) = if s.peer_addr().unwrap() == a1 {
            (one, two)
        } else {
            (two, one)
        };
        // The kept connection works.
        s.write_all(b"x").await.unwrap();
        let (mut c, _) = kept.accept().await.unwrap();
        let mut b = [0u8; 1];
        c.read_exact(&mut b).await.unwrap();
        assert_eq!(&b, b"x");
        // The other attempt's connection, if the system had opened it, was dropped: it reads its end (or a reset), never stays open.
        if let Ok(Ok((mut o, _))) =
            tokio::time::timeout(Duration::from_millis(500), other.accept()).await
        {
            let r = tokio::time::timeout(Duration::from_secs(5), o.read(&mut b))
                .await
                .expect("the dropped connection is closed");
            assert!(matches!(r, Ok(0) | Err(_)), "{r:?}");
        }
        // The kept one is still open.
        s.write_all(b"y").await.unwrap();
        c.read_exact(&mut b).await.unwrap();
        assert_eq!(&b, b"y");
    }

    #[cfg(feature = "dial")]
    #[tokio::test]
    async fn connect_bounded_reaches_a_listener_and_fails_fast_without_one() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let s = connect_bounded(&format!("localhost:{port}")).await.unwrap();
        assert!(s.peer_addr().unwrap().is_ipv4());
        drop((s, l));
        // Nobody listens now: refused (or, on Windows, given up) within the limit for each address.
        let started = std::time::Instant::now();
        assert!(connect_bounded(&format!("localhost:{port}")).await.is_err());
        assert!(
            started.elapsed() < LOOPBACK_ATTEMPT * 3,
            "{:?}",
            started.elapsed()
        );
    }

    #[cfg(feature = "dial")]
    #[tokio::test]
    async fn connect_reaches_an_ipv4_listener_by_name() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let s = connect(&format!("localhost:{port}")).await.unwrap();
        assert!(s.peer_addr().unwrap().is_ipv4());
    }
}
