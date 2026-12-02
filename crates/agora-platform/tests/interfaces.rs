//! `interface_addresses`: the system lists this machine's addresses (Linux, macOS and Windows alike).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
fn the_machines_addresses_are_listed_or_the_refusal_says_why() {
    match agora_platform::interface_addresses() {
        Ok(list) => {
            println!("{} interface addresses", list.len());
            for a in &list {
                println!(
                    "  {} {} /{} up={} loopback={} index={}",
                    a.name, a.ip, a.prefix_len, a.up, a.loopback, a.index
                );
                let max = if a.ip.is_ipv4() { 32 } else { 128 };
                assert!(a.prefix_len <= max, "{a:?}");
            }
            // M7.5: each address names its interface's index (an IPv6 multicast or link-local address needs it), the same for every
            // address of one interface. On Windows an adapter that is down may not have one yet, so only the addresses of adapters
            // that are up are held to it there.
            for a in list.iter().filter(|a| cfg!(unix) || a.up) {
                assert!(a.index > 0, "no index: {a:?}");
                assert!(
                    list.iter()
                        .filter(|b| b.name == a.name)
                        .all(|b| b.index == a.index),
                    "{list:?}"
                );
            }
            // A machine with a loopback interface (every Unix; Windows lists its loopback adapter as well) shows it.
            if cfg!(unix) {
                assert!(
                    list.iter().any(|a| a.loopback && a.ip.is_loopback()),
                    "no loopback address in {list:?}"
                );
            }
            if list.is_empty() {
                println!(
                    "empty: the system listed no unicast addresses (no adapter is configured)"
                );
            }
        }
        Err(e) => panic!("the system refused to list its interfaces: {e}"),
    }
}

/// M7.5: an IPv6-only UDP socket binds a port an IPv4 socket of this process already holds (Unix and Windows).
#[test]
fn an_ipv6_only_socket_shares_a_port_with_an_ipv4_one() {
    let v4 = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    let port = v4.local_addr().unwrap().port();
    match agora_platform::bind_udp_v6only(std::net::SocketAddrV6::new(
        std::net::Ipv6Addr::UNSPECIFIED,
        port,
        0,
        0,
    )) {
        Ok(v6) => {
            assert_eq!(v6.local_addr().unwrap().port(), port);
            assert!(v6.local_addr().unwrap().is_ipv6());
        }
        Err(e) if e.kind() == std::io::ErrorKind::Unsupported && !cfg!(any(unix, windows)) => {}
        // A machine without IPv6 at all cannot make the socket (EAFNOSUPPORT 97 on Linux, WSAEAFNOSUPPORT 10047 on Windows): said,
        // not failed.
        Err(e)
            if matches!(e.raw_os_error(), Some(97 | 10047))
                || e.kind() == std::io::ErrorKind::AddrNotAvailable =>
        {
            println!("no IPv6 here: {e}")
        }
        Err(e) => panic!("{e}"),
    }
}
