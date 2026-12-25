//! Successful trust writes reach the standby before its next scheduled table feed.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::replica::tests::{hub_with_standby, Scratch};
use crate::standby_client;
use crate::standby_copy::{Copy, COPY_FILE};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::task::JoinHandle;

struct TestCopy {
    hub: Arc<Hub>,
    copy: PathBuf,
    follower: JoinHandle<()>,
    serving: JoinHandle<()>,
    _scratch: Scratch,
}

impl Drop for TestCopy {
    fn drop(&mut self) {
        self.follower.abort();
    }
}

impl TestCopy {
    async fn start() -> Self {
        let scratch = Scratch::new("security-flush");
        let (hub, _) = hub_with_standby(&scratch.0);
        let hub = Arc::new(hub);
        let dir = scratch.0.join("copy");
        std::fs::create_dir(&dir).unwrap();
        let copy = Copy::open(&dir, Box::new(|from, to| std::fs::rename(from, to))).unwrap();
        let (client, server) = tokio::io::duplex(4 << 20);
        let serving = Arc::clone(&hub);
        let serving = tokio::spawn(async move {
            let (mut conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
            let first = conn.recv().await.unwrap().unwrap();
            let support = Support {
                generations: vec![1],
                capabilities: vec![agora_protocol::handshake::HUB_REPLICA_V1.into()],
                required: Vec::new(),
            };
            let timing = ReplicaTiming {
                feed: Duration::from_secs(30),
                ..Default::default()
            };
            let _ = serve_replica(
                conn, first, &serving, &support, "laptop", "s-1", None, timing,
            )
            .await;
        });
        let mut conn = agora_protocol::ws::connect(client, "ws://localhost/")
            .await
            .unwrap();
        let follower = tokio::spawn(async move {
            let mut copy = copy;
            standby_client::follow(&mut conn, &mut copy, Default::default(), &mut |_| {})
                .await
                .unwrap();
        });
        tokio::time::timeout(Duration::from_secs(10), async {
            while !hub.replication().attached() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        Self {
            hub,
            copy: dir.join(COPY_FILE),
            follower,
            serving,
            _scratch: scratch,
        }
    }

    async fn sees(&self, sql: &str, expected: i64) {
        // All operations happen before the 30-second periodic feed. Only an immediate flush can deliver their rows here.
        tokio::time::timeout(Duration::from_secs(4), async {
            loop {
                let db = crate::store::open_reader(&self.copy).unwrap();
                let value: i64 = db.query_row(sql, [], |row| row.get(0)).unwrap();
                if value == expected {
                    break;
                }
                drop(db);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    }

    async fn finish(mut self) {
        self.follower.abort();
        let _ = (&mut self.follower).await;
        tokio::time::timeout(Duration::from_secs(5), &mut self.serving)
            .await
            .unwrap()
            .unwrap();
    }
}

fn csr() -> String {
    crate::ca::new_device_request().unwrap().1
}

fn existing_certificate(hub: &Hub, ca: &Ca, at: u64) -> crate::tls::NodeIdentity {
    let mut enroll = Enrollment::new(hub.store());
    let code = enroll.create_code(at).unwrap();
    let issued = enroll.redeem(ca, &code, "fixture", &csr(), at).unwrap();
    crate::tls::NodeIdentity {
        node_id: "fixture".into(),
        serial_hex: issued.serial_hex,
        not_after_secs: crate::ca::cert_not_after_secs(&issued.cert_pem).unwrap(),
        key_hash: [0; 32],
        from_previous_ca: false,
    }
}

fn assert_ok(response: v1::CommandResponse) {
    assert!(
        matches!(response.result, Some(command_response::Result::Ok(_))),
        "{response:?}"
    );
}

#[tokio::test]
async fn enrollment_flushes_the_standby_feed() {
    let copy = TestCopy::start().await;
    let ca = Ca::generate("enrollment fixture").unwrap();
    let code = Enrollment::new(copy.hub.store())
        .create_code(now_ms())
        .unwrap();
    let first = frame(
        STREAM_COMMANDS,
        0,
        v1::CommandRequest {
            command: Some(command_request::Command::Enroll(v1::EnrollRequest {
                code,
                node_id: "fixture".into(),
                csr_pem: csr(),
            })),
            ..Default::default()
        }
        .encode_to_vec(),
    );
    let (client, server) = tokio::io::duplex(8192);
    let hub = Arc::clone(&copy.hub);
    let task = tokio::spawn(async move {
        let (conn, _) = agora_protocol::ws::accept_with_token(server).await.unwrap();
        serve_enroll(conn, &hub, &ca, &Arc::new(Lockout::new()), first)
            .await
            .unwrap();
    });
    let mut conn = agora_protocol::ws::connect(client, "ws://localhost/")
        .await
        .unwrap();
    let answer = conn.recv().await.unwrap().unwrap();
    assert_ok(v1::CommandResponse::decode(answer.payload.as_slice()).unwrap());
    task.await.unwrap();
    copy.sees(
        "SELECT count(*) FROM devices WHERE node_id = 'fixture' AND revoked_ms IS NULL",
        1,
    )
    .await;
    copy.finish().await;
}

#[tokio::test]
async fn paired_enrollment_flushes_the_standby_feed() {
    let copy = TestCopy::start().await;
    let ca = Ca::generate("pairing fixture").unwrap();
    existing_certificate(&copy.hub, &ca, now_ms() - 60_000);
    crate::pairing_net::issue_paired(&copy.hub, &ca, "fixture", &csr(), true, now_ms()).unwrap();
    copy.sees(
        "SELECT count(*) FROM devices WHERE node_id = 'fixture' AND revoked_ms IS NOT NULL",
        1,
    )
    .await;
    copy.sees(
        "SELECT count(*) FROM devices WHERE node_id = 'fixture' AND revoked_ms IS NULL",
        1,
    )
    .await;
    copy.finish().await;
}

#[tokio::test]
async fn certificate_renewal_flushes_the_standby_feed() {
    let copy = TestCopy::start().await;
    let ca = Ca::generate("renewal fixture").unwrap();
    let old = existing_certificate(&copy.hub, &ca, now_ms() - 7_200_000);
    let request = v1::RenewRequest { csr_pem: csr() };
    assert_ok(settings::renew_certificate(
        &copy.hub, &ca, &old, &request, "renew",
    ));
    copy.sees(
        "SELECT count(*) FROM devices WHERE node_id = 'fixture' AND revoked_ms IS NULL",
        2,
    )
    .await;
    copy.finish().await;
}

#[tokio::test]
async fn superseded_certificate_revocation_flushes_the_standby_feed() {
    let copy = TestCopy::start().await;
    let ca = Ca::generate("certificate maintenance fixture").unwrap();
    let now = now_ms();
    let old = existing_certificate(&copy.hub, &ca, now - 7_200_000);
    let enrollment = Enrollment::new(copy.hub.store());
    let from = crate::enroll::RenewFrom {
        serial_hex: &old.serial_hex,
        node_id: &old.node_id,
        not_after_secs: old.not_after_secs,
        from_previous_ca: false,
    };
    let new = enrollment.renew(&ca, &from, &csr(), now).unwrap();
    enrollment
        .note_connected("fixture", &new.serial_hex, None, now)
        .unwrap();
    assert_eq!(
        revoke_superseded(&copy.hub, now + 8 * 86_400_000).unwrap(),
        1
    );
    copy.sees(
        "SELECT count(*) FROM devices WHERE node_id = 'fixture' AND revoked_ms IS NOT NULL",
        1,
    )
    .await;
    copy.finish().await;
}

#[tokio::test]
async fn device_registration_flushes_the_standby_feed() {
    let copy = TestCopy::start().await;
    let key = crate::devices::tests::Key::new();
    let signin = crate::signin::SignIn::new(copy.hub.store(), Arc::new(Lockout::new()));
    let token = signin.start_session(now_ms()).unwrap();
    let who = signin.access(&token, now_ms()).unwrap();
    let request = v1::CommandRequest {
        command: Some(command_request::Command::DeviceRegister(key.register(
            "fixture-device",
            "fixture",
            now_ms(),
        ))),
        ..Default::default()
    };
    assert_ok(settings::device_command(&copy.hub, &who, &request).unwrap());
    copy.sees(
        "SELECT count(*) FROM user_devices WHERE device_id = 'fixture-device'",
        1,
    )
    .await;
    // ADR-0203: with the sign-in it was registered on, so a removal after a takeover ends the same sign-ins.
    let paired = "SELECT count(*) FROM session_devices d JOIN sessions s ON s.token_hash = d.token_hash WHERE d.device_id = 'fixture-device'";
    copy.sees(paired, 1).await;
    // Removed from another window: the copy loses the sign-in and its pair, and keeps the removal.
    let desk = crate::devices::tests::Key::new();
    let desk_token = signin.start_session(now_ms()).unwrap();
    let at_desk = signin.access(&desk_token, now_ms()).unwrap();
    let send = |command| {
        let request = v1::CommandRequest {
            command: Some(command),
            ..Default::default()
        };
        assert_ok(settings::device_command(&copy.hub, &at_desk, &request).unwrap());
    };
    send(command_request::Command::DeviceRegister(desk.register(
        "desk",
        "desk",
        now_ms(),
    )));
    send(command_request::Command::DeviceRevoke(v1::DeviceRevoke {
        revocation: Some(desk.revoke("desk", "fixture-device", now_ms())),
    }));
    // What the command's answer waits for on a live connection.
    copy.hub.replication().flush();
    copy.sees(
        "SELECT count(*) FROM user_devices WHERE device_id = 'fixture-device' AND revoked_ms > 0",
        1,
    )
    .await;
    copy.sees("SELECT count(*) FROM sessions", 1).await;
    copy.sees("SELECT count(*) FROM session_devices", 1).await;
    copy.finish().await;
}

#[tokio::test]
async fn passkey_registration_flushes_the_standby_feed() {
    use crate::web::SessionApi;
    use rcgen::PublicKeyData;
    let copy = TestCopy::start().await;
    let api = crate::signin::HubSessions::new(Arc::clone(&copy.hub));
    let signin = crate::signin::SignIn::new(copy.hub.store(), Arc::new(Lockout::new()));
    let token = signin.start_session(now_ms()).unwrap();
    let client = crate::password::Client::new(Some([127, 0, 0, 1].into()), "");
    let host = "hub.example";
    let (status, response) = api
        .passkey(
            "register-begin",
            Some(&token),
            host,
            &client,
            &serde_json::json!({}),
        )
        .await;
    assert_eq!(status, 200);
    let challenge =
        serde_json::from_str::<serde_json::Value>(&response).unwrap()["challenge"].clone();
    let client_data = serde_json::json!({
        "type": "webauthn.create", "challenge": challenge, "origin": "https://hub.example"
    })
    .to_string();
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let encode = crate::passkey::b64url_encode;
    let body = serde_json::json!({
        "id": "fixture-passkey",
        "publicKey": encode(&key.subject_public_key_info()),
        "clientDataJSON": encode(client_data.as_bytes())
    });
    let (status, _) = api
        .passkey("register-finish", Some(&token), host, &client, &body)
        .await;
    assert_eq!(status, 200);
    copy.sees(
        "SELECT count(*) FROM passkeys WHERE id = 'fixture-passkey'",
        1,
    )
    .await;
    copy.finish().await;
}
