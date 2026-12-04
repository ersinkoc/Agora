//! ADR-0086 step 3: a machine that lost its hub fetches the record of its Agora from a hub it found, over TLS it does not trust yet
//! (`GET /.well-known/agora/hub-record/<nonce>/<tag>`): the node's `hub_find::fetch_record` against the hub's own HTTP route and gate,
//! over a real TLS socket. With its group's key it gets the record; with another group's it gets nothing.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use agora_hub::hub::Hub;
use agora_hub::store::SqliteStore;
use agora_protocol::v1::HubRecord;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_machine_fetches_its_groups_record_from_an_untrusted_tls_hub() {
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let ca = agora_hub::ca::Ca::generate("mac").unwrap();
    let group = hub.group_id().unwrap();
    let record = HubRecord {
        group_id: group.clone(),
        epoch: 2,
        serial: 1,
        hub_name: "mac".into(),
        addresses: vec!["mac.local:7443".into()],
        ca_fingerprint: agora_hub::hub_record::ca_fingerprint(ca.cert_pem()).unwrap(),
        ca_cert_pem: ca.cert_pem().into(),
        signature: vec![1; 64],
        ..Default::default()
    };
    hub.publish_hub_record(record.clone(), 1).unwrap();
    let (cert, key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = agora_hub::tls::acceptor_with(&cert, &key, ca.cert_pem(), true).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let serving = Arc::clone(&hub);
    tokio::spawn(async move {
        let sessions = agora_hub::signin::HubSessions::new(serving);
        loop {
            let Ok((tcp, peer)) = listener.accept().await else {
                return;
            };
            let Ok(tls) = acceptor.accept(tcp).await else {
                continue;
            };
            let _ = agora_hub::web::route(tls, Some(peer.ip()), None, Some(&sessions)).await;
        }
    });
    let at = addr.to_string();
    let g = group.clone();
    let got = tokio::task::spawn_blocking(move || {
        agora_node::hub_find::fetch_record(&at, &g, Duration::from_secs(5))
    })
    .await
    .unwrap();
    assert_eq!(got, Some(record));
    // Another group's key: the same answer as a path that does not exist, so nothing.
    let at = addr.to_string();
    let other = tokio::task::spawn_blocking(move || {
        agora_node::hub_find::fetch_record(
            &at,
            "fedcba9876543210fedcba9876543210",
            Duration::from_secs(5),
        )
    })
    .await
    .unwrap();
    assert_eq!(other, None);
}

/// F2415 (the LAN carrier): a record fetched over the untrusted TLS of a hub found on the link comes back byte for byte as that hub
/// serves it, an extra certificate appended to its CA included, and goes to the node's offer: the node's check refuses it for its CA,
/// before it even looks at who signed it, so nothing of it is pinned.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_record_fetched_over_the_link_with_an_extra_certificate_is_refused() {
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
    let hub = Arc::new(Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
    let (old, ca, rogue) = (
        agora_hub::ca::Ca::generate("old hub").unwrap(),
        agora_hub::ca::Ca::generate("mac").unwrap(),
        agora_hub::ca::Ca::generate("someone else").unwrap(),
    );
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let owner =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
    let group = hub.group_id().unwrap();
    let sign = |mut r: HubRecord| {
        r.signer_device_id = "web-mine".into();
        r.signature = owner
            .sign(&rng, &agora_protocol::hub_record::signed_message(&r))
            .unwrap()
            .as_ref()
            .to_vec();
        r
    };
    let of = |c: &agora_hub::ca::Ca, epoch: u64| HubRecord {
        group_id: group.clone(),
        epoch,
        serial: 1,
        hub_name: "mac".into(),
        addresses: vec!["mac.local:7443".into()],
        ca_fingerprint: agora_hub::hub_record::ca_fingerprint(c.cert_pem()).unwrap(),
        ca_cert_pem: c.cert_pem().into(),
        issued_at_ms: 1,
        ..Default::default()
    };
    // The owner signed the takeover's record; the PEM is not signed as text, so a certificate appended after it keeps the signature.
    let mut record = sign(of(&ca, 2));
    record.ca_cert_pem = format!("{}{}", ca.cert_pem(), rogue.cert_pem());
    hub.publish_hub_record(record.clone(), 1).unwrap();
    let (cert, key) = ca.issue_server(&["localhost".to_string()]).unwrap();
    let acceptor = agora_hub::tls::acceptor_with(&cert, &key, ca.cert_pem(), true).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let serving = Arc::clone(&hub);
    tokio::spawn(async move {
        let sessions = agora_hub::signin::HubSessions::new(serving);
        loop {
            let Ok((tcp, peer)) = listener.accept().await else {
                return;
            };
            let Ok(tls) = acceptor.accept(tcp).await else {
                continue;
            };
            let _ = agora_hub::web::route(tls, Some(peer.ip()), None, Some(&sessions)).await;
        }
    });
    let at = addr.to_string();
    let g = group.clone();
    let got = tokio::task::spawn_blocking(move || {
        agora_node::hub_find::fetch_record(&at, &g, Duration::from_secs(5))
    })
    .await
    .unwrap()
    .expect("the found hub's record");
    assert_eq!(got, record, "fetched as served");
    // A node of this group that trusts the owner's device and kept the record of the hub before.
    let dir = std::env::temp_dir().join(format!("agora-f2415-lan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("trusted-devices");
    agora_node::device_trust::confirm(&file, "web-mine", owner.public_key().as_ref(), true)
        .unwrap();
    let devices = agora_node::device_trust::DeviceTrust::new("laptop", &file);
    let kept = sign(of(&old, 1));
    let now = agora_node::grants::now_ms();
    // Control: the record as the owner signed it is taken, with its new CA.
    let signed = sign(of(&ca, 2));
    assert!(
        agora_node::hub_record::check(&signed, Some(&kept), old.cert_pem(), &devices, now).is_ok()
    );
    let refused = agora_node::hub_record::check(&got, Some(&kept), old.cert_pem(), &devices, now)
        .unwrap_err();
    assert_eq!(refused.code, agora_protocol::ErrorCode::HubRecordInvalid);
    assert_eq!(
        refused.params.get("field"),
        Some(&agora_protocol::ParamValue::Str("ca_cert_pem".into()))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR-0086 step 3 (follow-up "`AGORA-FIND1` over IPv6"): a serving hub answers a machine's `AGORA-FIND1` over IPv6 multicast on a real
/// interface, and the machine offers the hub's address on that link (not the link-local one the answer came from), with its epoch.
/// Skipped on a machine with no interface that has a link-local address and a routable IPv6 prefix shorter than /128 and joins the
/// group, or that refuses multicast sends from this program.
#[test]
fn a_machine_finds_its_groups_hub_over_ipv6_on_this_link() {
    use agora_hub::discovery::{find_group6, Config, Iface6, Ipv6, Responder};
    use std::net::{IpAddr, Ipv6Addr, SocketAddr, SocketAddrV6};
    let group = "0123456789abcdef0123456789abcdef";
    let list = agora_platform::interface_addresses().unwrap_or_default();
    let routable = |ip: &Ipv6Addr| {
        (ip.segments()[0] & 0xffc0) != 0xfe80 && !ip.is_loopback() && !ip.is_multicast()
    };
    let link_local = |index: u32| {
        list.iter().find_map(|a| match a.ip {
            IpAddr::V6(ip) if a.index == index && (ip.segments()[0] & 0xffc0) == 0xfe80 => Some(ip),
            _ => None,
        })
    };
    let Some((index, addr, prefix, ll)) = list.iter().find_map(|a| match a.ip {
        IpAddr::V6(ip)
            if a.up
                && !a.loopback
                && a.index > 0
                && routable(&ip)
                && !a.transient
                && a.prefix_len < 128 =>
        {
            link_local(a.index).map(|ll| (a.index, ip, a.prefix_len, ll))
        }
        _ => None,
    }) else {
        println!("skipped: no interface with a link-local address and a routable IPv6 prefix shorter than /128");
        return;
    };
    let responder = Responder::new(Config {
        port: 0,
        bind: std::net::Ipv4Addr::LOCALHOST,
        name: Box::new(|| "hub6".into()),
        hub_port: 7443,
        ca_fingerprint: [9; 32],
        version: "0",
        addresses: Box::new(move || {
            vec![IpAddr::V6(addr), IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)]
        }),
        ipv6: Some(Ipv6 {
            bind: Box::new(|port| {
                agora_platform::bind_udp_v6only(SocketAddrV6::new(
                    Ipv6Addr::UNSPECIFIED,
                    port,
                    0,
                    0,
                ))
            }),
            interfaces: Box::new(move || vec![index]),
        }),
        find: Some(Box::new(|| Some((group.to_string(), 4)))),
    });
    // A hub that answers FIND keeps its sockets while it runs, the pairing switch closed.
    responder.sync(false).unwrap();
    if responder.listening6().is_empty() {
        println!(
            "skipped: interface {index} would not join the IPv6 group (or no IPv6 socket here)"
        );
        return;
    }
    let port = responder.bound().unwrap().port();
    let probe = std::net::UdpSocket::bind(SocketAddr::V6(SocketAddrV6::new(ll, 0, 0, index)))
        .and_then(|s| {
            s.send_to(
                b"probe",
                SocketAddrV6::new(agora_hub::discovery::GROUP6, port, 0, index),
            )
        });
    if let Err(e) = probe {
        if agora_platform::send_refused_by_privacy(&e) {
            println!("skipped: this machine refuses multicast sends from this program ({e}); allow it on the local network");
            return;
        }
    }
    let on_this_link = [Iface6 {
        index,
        link_local: Some(ll),
        prefixes: vec![(addr, prefix)],
    }];
    let found = find_group6(&on_this_link, port, Duration::from_secs(2), group, [3; 16]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        found[0].addr,
        IpAddr::V6(addr),
        "the hub's address on this link"
    );
    assert_eq!(
        (found[0].port, found[0].epoch, found[0].name.as_str()),
        (7443, 4, "hub6")
    );
    // Another group's machine gets nothing; a link that holds none of the hub's addresses offers nothing.
    let other = find_group6(
        &on_this_link,
        port,
        Duration::from_millis(600),
        "ffffffffffffffffffffffffffffffff",
        [4; 16],
    );
    assert!(other.is_empty(), "{other:?}");
    let elsewhere = [Iface6 {
        index,
        link_local: Some(ll),
        prefixes: vec![(Ipv6Addr::new(0x2001, 0xdb8, 0xdead, 0, 0, 0, 0, 1), 64)],
    }];
    let none = find_group6(&elsewhere, port, Duration::from_millis(600), group, [5; 16]);
    assert!(none.is_empty(), "{none:?}");
}
