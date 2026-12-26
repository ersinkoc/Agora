#![allow(clippy::unwrap_used, clippy::expect_used)]
//! ADR-0067 Amendment B (t-15510): the node's check of a `RemoteProxy` (`Grants::remote_proxy_action`) and its answer
//! (`remote_proxy::Service::answer`): a trusted device's signature over `agora-remote-proxy-v1`, bound to this node, the device, the
//! operation, the header, the host, the expiry and the nonce; never A3's signature in its place, nor the reverse; at most 5 minutes ahead;
//! a nonce used once, also across a restart; never a device limited to projects; the node's policy `remote.from_window` can forbid it;
//! its line in the machine's record comes before the runner, and a `proxy-on` whose line cannot be written changes nothing.
use agora_node::{
    approvals::{NodeApprovals, P256Verifier},
    grants::{Grants, SignedCommands},
    remote_proxy::{self, Ask, Runner, Service},
};
use agora_protocol::{remote_proxy::signed_message, remote_proxy::ProxyRequest, v1, ErrorCode};
use ring::{
    rand::SystemRandom,
    signature::{self, KeyPair},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

const NOW: u64 = 1_000_000;
const NONCE: [u8; 16] = [0x11; 16];
const HEADER: &str = "cf-connecting-ip";
const HOST: &str = "hub.example.com";

fn key() -> signature::EcdsaKeyPair {
    let rng = SystemRandom::new();
    let pk =
        signature::EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
            .unwrap();
    signature::EcdsaKeyPair::from_pkcs8(
        &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
        pk.as_ref(),
        &rng,
    )
    .unwrap()
}

fn grants(key: &signature::EcdsaKeyPair) -> Grants {
    let mut v = P256Verifier::new();
    assert!(v.trust("browser", key.public_key().as_ref()));
    Grants::new(
        "node-a",
        Arc::new(NodeApprovals::new("node-a", Box::new(v))),
        SignedCommands::default(),
    )
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn sign(key: &signature::EcdsaKeyPair, msg: &[u8]) -> Vec<u8> {
    key.sign(&SystemRandom::new(), msg)
        .unwrap()
        .as_ref()
        .to_vec()
}

/// A request for `node` signed by `key`, expiring `ahead` ms after [`NOW`].
fn ask(
    key: &signature::EcdsaKeyPair,
    node: &str,
    op: v1::RemoteProxyOp,
    (header, host): (&str, &str),
    nonce: [u8; 16],
    ahead: u64,
) -> v1::RemoteProxy {
    let expires = NOW + ahead;
    let word = agora_protocol::remote_proxy::operation_word(op as i32).unwrap();
    let signature = sign(
        key,
        &signed_message(&ProxyRequest {
            node_id: node,
            signer_device_id: "browser",
            operation: word,
            header,
            host,
            expires_at_ms: expires,
            nonce: &hex(&nonce),
        }),
    );
    v1::RemoteProxy {
        operation: op as i32,
        header: header.into(),
        host: host.into(),
        expires_at_ms: expires,
        nonce: nonce.to_vec(),
        signer_device_id: "browser".into(),
        signature,
    }
}

fn on(key: &signature::EcdsaKeyPair) -> v1::RemoteProxy {
    ask(
        key,
        "node-a",
        v1::RemoteProxyOp::On,
        (HEADER, HOST),
        NONCE,
        60_000,
    )
}

fn refused(e: &agora_protocol::Error) -> bool {
    e.code == ErrorCode::DeviceSignatureInvalid
}

#[test]
fn a_signed_request_passes_once_and_its_nonce_holds_across_a_restart() {
    let key = key();
    let file = std::env::temp_dir().join(format!("remote-proxy-nonce-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let g = grants(&key).with_directory_nonce_file(file.clone());
    let r = on(&key);
    let a = g.remote_proxy_action(&r, NOW).unwrap();
    assert_eq!(
        a,
        Ask {
            operation: v1::RemoteProxyOp::On,
            header: HEADER.into(),
            host: HOST.into()
        }
    );
    assert!(refused(&g.remote_proxy_action(&r, NOW).unwrap_err()));
    let restarted = grants(&key).with_directory_nonce_file(file.clone());
    assert!(refused(
        &restarted.remote_proxy_action(&r, NOW).unwrap_err()
    ));
    let _ = std::fs::remove_file(&file);
}

#[test]
fn every_signed_field_is_bound() {
    let key = key();
    let r = on(&key);
    for f in 0..7 {
        let mut b = r.clone();
        match f {
            0 => b.nonce = vec![0x22; 16],
            1 => b.expires_at_ms += 1,
            2 => b.signature[0] ^= 1,
            3 => b.signer_device_id = "another".into(),
            4 => b.header = "x-forwarded-for".into(),
            5 => b.host = "evil.example.com".into(),
            _ => b.operation = v1::RemoteProxyOp::Off as i32,
        }
        let e = grants(&key).remote_proxy_action(&b, NOW).unwrap_err();
        assert!(refused(&e), "field {f}: {e:?}");
    }
    // Signed for another node, or by a key the node does not trust.
    let other_node = ask(
        &key,
        "node-b",
        v1::RemoteProxyOp::On,
        (HEADER, HOST),
        NONCE,
        60_000,
    );
    assert!(refused(
        &grants(&key)
            .remote_proxy_action(&other_node, NOW)
            .unwrap_err()
    ));
    let stranger = on(&self::key());
    assert!(refused(
        &grants(&key)
            .remote_proxy_action(&stranger, NOW)
            .unwrap_err()
    ));
}

#[test]
fn a_signature_of_a3s_request_never_stands_for_this_one_nor_the_reverse() {
    let key = key();
    let expires = NOW + 60_000;
    let nonce = hex(&NONCE);
    // A3's bytes for the same node, expiry and nonce, under this request's fields.
    let a3 = sign(
        &key,
        &agora_protocol::remote_access::signed_message("node-a", "off", 0, expires, &nonce),
    );
    let mut proxy = on(&key);
    proxy.signature = a3;
    assert!(refused(
        &grants(&key).remote_proxy_action(&proxy, NOW).unwrap_err()
    ));
    // This request's signature under A3's request.
    let access = v1::RemoteAccess {
        operation: v1::RemoteAccessOp::Off as i32,
        port: 0,
        expires_at_ms: expires,
        nonce: NONCE.to_vec(),
        signer_device_id: "browser".into(),
        signature: on(&key).signature,
    };
    assert!(refused(
        &grants(&key).remote_access_action(&access, NOW).unwrap_err()
    ));
}

#[test]
fn a_malformed_or_noncanonical_request_is_refused_before_its_signature() {
    let key = key();
    for f in 0..9 {
        let mut b = on(&key);
        match f {
            0 => b.nonce = vec![1; 15],
            1 => b.signer_device_id = String::new(),
            2 => b.signer_device_id = "a\0b".into(),
            3 => b.operation = v1::RemoteProxyOp::Unspecified as i32,
            4 => b.operation = 77,
            5 => b.host = "Hub.Example.com".into(),
            6 => b.header = "CF-Connecting-IP".into(),
            7 => b.host = "a".repeat(254),
            _ => b.header = String::new(),
        }
        let e = grants(&key).remote_proxy_action(&b, NOW).unwrap_err();
        assert!(
            refused(&e) || e.code == ErrorCode::ProtocolInvalidMessage,
            "case {f}: {e:?}"
        );
    }
    // Signed as sent, upper case and all: still refused for its shape, never passed to the runner.
    let upper = ask(
        &key,
        "node-a",
        v1::RemoteProxyOp::On,
        (HEADER, "Hub.Example.com"),
        NONCE,
        60_000,
    );
    let e = grants(&key).remote_proxy_action(&upper, NOW).unwrap_err();
    assert_eq!(e.code, ErrorCode::ProtocolInvalidMessage);
}

#[test]
fn an_expired_or_far_off_request_is_refused() {
    let key = key();
    assert!(refused(
        &grants(&key)
            .remote_proxy_action(&on(&key), NOW + 60_000)
            .unwrap_err()
    ));
    let far = ask(
        &key,
        "node-a",
        v1::RemoteProxyOp::On,
        (HEADER, HOST),
        NONCE,
        5 * 60_000 + 1,
    );
    assert!(refused(
        &grants(&key).remote_proxy_action(&far, NOW).unwrap_err()
    ));
    let edge = ask(
        &key,
        "node-a",
        v1::RemoteProxyOp::On,
        (HEADER, HOST),
        NONCE,
        5 * 60_000,
    );
    assert!(grants(&key).remote_proxy_action(&edge, NOW).is_ok());
}

#[test]
fn a_device_limited_to_projects_never_changes_the_proxy() {
    let key = key();
    let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    let e = limited.remote_proxy_action(&on(&key), NOW).unwrap_err();
    assert_eq!(e.code, ErrorCode::AuthForbidden);
    assert!(
        matches!(e.params.get("action"), Some(agora_protocol::ParamValue::Str(w)) if w == "remote_proxy")
    );
}

/// What the service does with the runner: nothing before the checks pass and the line is written, and the policy first.
struct Spy(Mutex<Vec<Ask>>);

impl Runner for Spy {
    fn run(&self, ask: &Ask) -> v1::RemoteProxyResult {
        self.0.lock().unwrap().push(ask.clone());
        v1::RemoteProxyResult::default()
    }
}

#[test]
fn the_runner_runs_only_after_the_checks_and_its_line_and_never_when_the_policy_forbids_it() {
    // One test owns the process-wide runner slot.
    let key = key();
    let dir = std::env::temp_dir().join(format!("remote-proxy-svc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let spy = Arc::new(Spy(Mutex::new(Vec::new())));
    remote_proxy::install(spy.clone());
    assert!(remote_proxy::offered_for(Some(&dir)));
    assert!(!remote_proxy::offered_for(None));
    let service = Service::new(Arc::new(grants(&key)), dir.clone(), "node-a".into());
    let ran = || spy.0.lock().unwrap().len();

    // A forged request reaches nothing.
    let mut forged = on(&key);
    forged.signature[0] ^= 1;
    assert!(refused(&service.answer(&forged, NOW).unwrap_err()));
    assert_eq!(ran(), 0);

    // A verified one runs once, after its line; a repeat of it does not run again.
    let r = on(&key);
    let done = service.answer(&r, NOW).unwrap();
    assert_eq!(done.operation, v1::RemoteProxyOp::On as i32);
    assert!(done.refusal.is_empty(), "{done:?}");
    assert_eq!(ran(), 1);
    assert!(refused(&service.answer(&r, NOW).unwrap_err()));
    assert_eq!(ran(), 1);
    let log = std::fs::read_to_string(dir.join(remote_proxy::LOG_FILE)).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 4, "{log}");
    assert!(lines[0].contains("device.signature_invalid"), "{log}");
    assert!(
        lines[1].ends_with("remote.proxy browser by=proxy-on accepted"),
        "{log}"
    );
    assert!(
        lines[2].ends_with("remote.proxy browser by=proxy-on done"),
        "{log}"
    );

    // The record cannot be written (its name is a folder): `proxy-on` changes nothing and says so; `proxy-off` still runs, so nobody is
    // kept in an open state.
    std::fs::remove_file(dir.join(remote_proxy::LOG_FILE)).unwrap();
    std::fs::create_dir(dir.join(remote_proxy::LOG_FILE)).unwrap();
    let on2 = ask(
        &key,
        "node-a",
        v1::RemoteProxyOp::On,
        (HEADER, HOST),
        [0x55; 16],
        60_000,
    );
    let unsaved = service.answer(&on2, NOW).unwrap();
    assert_eq!(unsaved.refusal, remote_proxy::LOG_UNSAVED);
    assert_eq!(unsaved.operation, v1::RemoteProxyOp::On as i32);
    assert_eq!(ran(), 1);
    let off = ask(
        &key,
        "node-a",
        v1::RemoteProxyOp::Off,
        (HEADER, HOST),
        [0x66; 16],
        60_000,
    );
    let closed = service.answer(&off, NOW).unwrap();
    assert!(closed.refusal.is_empty(), "{closed:?}");
    assert_eq!(ran(), 2);
    assert_eq!(spy.0.lock().unwrap()[1].operation, v1::RemoteProxyOp::Off);
    std::fs::remove_dir(dir.join(remote_proxy::LOG_FILE)).unwrap();

    // The policy forbids it: the node does not offer it, and a request that arrives anyway is refused before its signature.
    std::fs::write(dir.join("policy"), "remote.from_window = off\n").unwrap();
    assert!(!remote_proxy::offered_for(Some(&dir)));
    let again = ask(
        &key,
        "node-a",
        v1::RemoteProxyOp::Off,
        (HEADER, HOST),
        [0x44; 16],
        60_000,
    );
    assert_eq!(
        service.answer(&again, NOW).unwrap_err().code,
        ErrorCode::NodePolicyDenied
    );
    assert_eq!(ran(), 2);

    // No runner installed: no capability and nothing runs.
    remote_proxy::uninstall();
    std::fs::remove_file(dir.join("policy")).unwrap();
    assert!(!remote_proxy::offered_for(Some(&dir)));
    assert_eq!(
        service.answer(&again, NOW).unwrap_err().code,
        ErrorCode::ProtocolCapabilityMissing
    );
    let _ = std::fs::remove_dir_all(&dir);
}
