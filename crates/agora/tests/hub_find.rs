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
