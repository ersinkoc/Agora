//! ADR-0086 Amendment E (t-6793, S8): what the vote on UDP 7446 needs of the operating system, checked on the machine that runs it, with
//! no Agora process: the port can be bound on every IPv4 address; a datagram sent to this machine's own LAN address (not loopback)
//! and a broadcast (limited or directed, from a socket bound to each address, as the vote sends it) reach that socket; and the IPv6
//! group `ff02::7446` can be joined on an interface.
//! These are the parts the process drills (`takeover_auto_drill.rs`) cannot show, because they run on loopback ports of one host: a
//! Windows firewall that blocks inbound UDP, macOS's Local Network permission, a Wi-Fi that drops broadcast, a host that has IPv6
//! switched off. A refused one says which, in words, and nothing else of the machine is touched.
//!
//! Every test is `#[ignore]`d: it binds a fixed port that a running hub's discovery, a standby's vote listener or a second copy of this
//! test would hold. Run it on the machine alone, by name, with no Agora hub or standby running there (the tests say so when the port is
//! held and skip):
//! `cargo test -p agora --test vote_port_os -- --ignored --test-threads=1 --nocapture`
//! WHITE and the Mac run it before the maintainer's takeover drill (docs/reviews/2026-12-10-takeover-drill-runbook.md); a failing line
//! there is a firewall or permission to fix first, not a bug of the vote.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::Duration;

/// The vote's port (ADR-0086 Amendment E): the discovery port, 7446. On a machine where something holds it (a hub's discovery, a
/// standby) `AGORA_VOTE_OS_PORT` names another port to run the same checks on, which proves the machine's network and nothing about
/// 7446 itself: the real run on WHITE and the Mac leaves it unset.
fn port() -> u16 {
    std::env::var("AGORA_VOTE_OS_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(agora_hub::discovery::DISCOVERY_PORT)
}

/// The socket on the vote's port, or `None` with the reason said (the port is held by something that runs here).
fn bind_vote_port() -> Option<UdpSocket> {
    let p = port();
    match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port())) {
        Ok(s) => {
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            Some(s)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            eprintln!(
                "skipped: UDP {p} is held on this machine (a hub, a standby or a second copy of this test): stop it and run again"
            );
            None
        }
        Err(e) => panic!(
            "UDP {p} cannot be bound on every IPv4 address: {e}. A firewall or a permission refuses it."
        ),
    }
}

/// This machine's own IPv4 addresses that are up, not loopback and not link-local: the ones a LAN peer would send to.
fn lan_addresses() -> Vec<Ipv4Addr> {
    agora_platform::interface_addresses()
        .unwrap_or_default()
        .into_iter()
        .filter(|a| a.up && !a.loopback)
        .filter_map(|a| match a.ip {
            IpAddr::V4(ip) if !ip.is_link_local() && !ip.is_unspecified() => Some(ip),
            _ => None,
        })
        .collect()
}

/// Sends `payload` from a socket of its own to `to` and reads it back on `listener`.
fn arrives(listener: &UdpSocket, to: SocketAddr, payload: &[u8]) -> Result<SocketAddr, String> {
    let sender = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| format!("bind: {e}"))?;
    sender
        .set_broadcast(true)
        .map_err(|e| format!("broadcast: {e}"))?;
    sender
        .send_to(payload, to)
        .map_err(|e| format!("send to {to}: {e}"))?;
    let mut buf = [0u8; 64];
    match listener.recv_from(&mut buf) {
        Ok((n, from)) if &buf[..n] == payload => Ok(from),
        Ok((n, from)) => Err(format!("{n} bytes from {from} that are not the ones sent")),
        Err(e) => Err(format!("nothing arrived within 3 s ({e})")),
    }
}

#[test]
#[ignore = "binds UDP 7446 on this machine; run alone, by name"]
fn the_vote_port_binds_on_every_address_and_takes_a_datagram_at_this_machines_own_address() {
    let p = port();
    let Some(listener) = bind_vote_port() else {
        return;
    };
    let lan = lan_addresses();
    if lan.is_empty() {
        eprintln!("skipped: this machine has no LAN address that is up (no network)");
        return;
    }
    for ip in lan {
        let got = arrives(
            &listener,
            SocketAddr::from((ip, port())),
            b"agora-vote-os-unicast",
        );
        assert!(
            got.is_ok(),
            "a datagram to this machine's own address {ip}:{p} did not arrive: {got:?}. A firewall rule for inbound UDP {p} \
             (Windows) or the Local Network permission (macOS) is the usual cause."
        );
        eprintln!("unicast to {ip}:{p} arrived from {}", got.unwrap());
    }
}

/// Reads and drops what is waiting on `listener`, without waiting for more.
fn drain(listener: &UdpSocket) {
    let _ = listener.set_nonblocking(true);
    let mut buf = [0u8; 64];
    while listener.recv_from(&mut buf).is_ok() {}
    let _ = listener.set_nonblocking(false);
}

/// Sends `payload` from a socket bound to `from` (as the vote's round does, `vote_ask::sockets`) to `to`, and reads it back on `listener`.
fn arrives_from(
    listener: &UdpSocket,
    from: Ipv4Addr,
    to: SocketAddr,
    payload: &[u8],
) -> Result<SocketAddr, String> {
    // A late or duplicate datagram of an earlier send (a broadcast heard on two interfaces) must not be read as this one's.
    drain(listener);
    let sender = UdpSocket::bind((from, 0)).map_err(|e| format!("bind {from}: {e}"))?;
    sender
        .set_broadcast(true)
        .map_err(|e| format!("broadcast: {e}"))?;
    sender
        .send_to(payload, to)
        .map_err(|e| format!("send from {from} to {to}: {e}"))?;
    let mut buf = [0u8; 64];
    match listener.recv_from(&mut buf) {
        Ok((n, got)) if &buf[..n] == payload => Ok(got),
        Ok((n, got)) => Err(format!("{n} bytes from {got} that are not the ones sent")),
        Err(e) => Err(format!("nothing arrived within 3 s ({e})")),
    }
}

/// The candidate's request goes out from a socket bound to each of this machine's LAN addresses, to the limited broadcast address and to
/// that network's directed broadcast (`joincmd::queries`), and a refused send is skipped (`vote_ask::ask`). So this checks the same
/// paths and passes when at least one reaches this machine's own socket. A process the system gives no Local Network permission (a
/// launchd job on macOS: `No route to host`, os error 65) is refused the limited broadcast and nothing else: that is said, not failed,
/// because the directed broadcast still carries the request (t-10660). Tailscale's `utun` address (a /32) has no directed broadcast and
/// cannot send the limited one either, so one address failing says nothing; no path at all does.
#[test]
#[ignore = "binds UDP 7446 on this machine; run alone, by name"]
fn a_broadcast_reaches_the_vote_port_of_this_machine() {
    let p = port();
    let Some(listener) = bind_vote_port() else {
        return;
    };
    let addresses: Vec<(Ipv4Addr, u8)> = agora_platform::interface_addresses()
        .unwrap_or_default()
        .into_iter()
        .filter(|a| a.up && !a.loopback)
        .filter_map(|a| match a.ip {
            IpAddr::V4(ip) if !ip.is_link_local() && !ip.is_unspecified() => {
                Some((ip, a.prefix_len))
            }
            _ => None,
        })
        .collect();
    if addresses.is_empty() {
        eprintln!("skipped: this machine has no LAN address that is up (no network)");
        return;
    }
    let (mut limited_ok, mut directed_ok) = (false, false);
    let mut refused = Vec::new();
    for (ip, prefix) in addresses {
        let limited = arrives_from(
            &listener,
            ip,
            SocketAddr::from((Ipv4Addr::BROADCAST, port())),
            format!("agora-vote-os-limited-{ip}").as_bytes(),
        );
        match limited {
            Ok(from) => {
                limited_ok = true;
                eprintln!("limited broadcast from {ip} arrived from {from}");
            }
            Err(e) => refused.push(format!("limited broadcast from {ip}: {e}")),
        }
        if let Some(b) = agora_hub::discovery::directed_broadcast(ip, prefix) {
            match arrives_from(
                &listener,
                ip,
                SocketAddr::from((b, port())),
                format!("agora-vote-os-directed-{ip}").as_bytes(),
            ) {
                Ok(from) => {
                    directed_ok = true;
                    eprintln!("directed broadcast {b} from {ip} arrived from {from}");
                }
                Err(e) => refused.push(format!("directed broadcast {b} from {ip}: {e}")),
            }
        }
    }
    for line in &refused {
        eprintln!("not arrived: {line}");
    }
    assert!(
        limited_ok || directed_ok,
        "no broadcast reached this machine's own socket on {p}: {refused:?}. The candidate's request goes out that way, so this machine's \
         own vote would not hear it either; on Windows a firewall rule, on macOS the Local Network permission, on some Wi-Fi a router \
         that drops broadcast."
    );
    if !limited_ok {
        eprintln!(
            "note: only the directed broadcast arrived; the vote still reaches this network (on macOS a process without the Local \
             Network permission, such as a launchd job, is refused 255.255.255.255)"
        );
    }
}

#[test]
#[ignore = "binds UDP 7446 on this machine; run alone, by name"]
fn the_vote_group_can_be_joined_on_an_ipv6_interface() {
    let p = port();
    let interfaces: Vec<u32> = agora_platform::interface_addresses()
        .unwrap_or_default()
        .into_iter()
        .filter(|a| a.up && !a.loopback && matches!(a.ip, IpAddr::V6(_)))
        .map(|a| a.index)
        .filter(|i| *i != 0)
        .collect::<std::collections::BTreeSet<u32>>()
        .into_iter()
        .collect();
    if interfaces.is_empty() {
        eprintln!("skipped: no IPv6 interface is up here (IPv6 off or no network)");
        return;
    }
    let socket = match UdpSocket::bind((Ipv6Addr::UNSPECIFIED, port())) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            eprintln!("skipped: UDP {p} is held on this machine; stop what holds it and run again");
            return;
        }
        Err(e) => panic!("UDP {p} cannot be bound on every IPv6 address: {e}"),
    };
    let mut joined = 0;
    for index in interfaces {
        match socket.join_multicast_v6(&agora_hub::discovery::GROUP6, index) {
            Ok(()) => joined += 1,
            Err(e) => eprintln!(
                "interface {index}: the group {} was not joined: {e}",
                agora_hub::discovery::GROUP6
            ),
        }
    }
    assert!(
        joined > 0,
        "the vote's IPv6 group ff02::7446 was joined on no interface: IPv4 votes still work, so this only costs the IPv6 path"
    );
    eprintln!("joined the group on {joined} interface(s)");
}
