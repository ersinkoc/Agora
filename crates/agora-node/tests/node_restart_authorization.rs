#![allow(clippy::unwrap_used, clippy::expect_used)]
//! ADR-0019 Amendment D (t-6297): the node's check of a `NodeRestart` (`Grants::node_restart_action`): a trusted device's signature over
//! `agora-node-restart-v1`, bound to this node, the expiry and the nonce; at most 5 minutes ahead; a nonce used once, also after the
//! restart it causes; never a device limited to projects.
use agora_node::{
    approvals::{NodeApprovals, P256Verifier},
    grants::{Grants, SignedCommands},
};
use agora_protocol::{node_restart::signed_message, v1, ErrorCode};
use ring::{
    rand::SystemRandom,
    signature::{self, KeyPair},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const NOW: u64 = 1_000_000;
const NONCE: &str = "00112233445566778899aabbccddeeff";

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

/// A restart of `node` signed by `key`, expiring `ahead` ms after [`NOW`].
fn restart(key: &signature::EcdsaKeyPair, node: &str, nonce: &str, ahead: u64) -> v1::NodeRestart {
    let expires = NOW + ahead;
    let signature = key
        .sign(&SystemRandom::new(), &signed_message(node, expires, nonce))
        .unwrap()
        .as_ref()
        .to_vec();
    v1::NodeRestart {
        expires_at_ms: expires,
        nonce: nonce.into(),
        signer_device_id: "browser".into(),
        signature,
    }
}

fn what(e: &agora_protocol::Error) -> bool {
    e.code == ErrorCode::UpdateSignature
        && matches!(e.params.get("what"), Some(agora_protocol::ParamValue::Str(w)) if w == "decision")
}

#[test]
fn a_signed_restart_passes_once_and_its_nonce_holds_across_the_restart() {
    let key = key();
    let file = std::env::temp_dir().join(format!("restart-nonce-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let g = grants(&key).with_directory_nonce_file(file.clone());
    let r = restart(&key, "node-a", NONCE, 60_000);
    g.node_restart_action(&r, NOW).unwrap();
    assert!(what(&g.node_restart_action(&r, NOW).unwrap_err()));
    // The restarted node reads the spent nonce back: a replayed decision cannot hold the machine in a restart loop.
    let restarted = grants(&key).with_directory_nonce_file(file.clone());
    assert!(what(&restarted.node_restart_action(&r, NOW).unwrap_err()));
    let _ = std::fs::remove_file(&file);
}

#[test]
fn every_signed_field_is_bound() {
    let key = key();
    let r = restart(&key, "node-a", NONCE, 60_000);
    for f in 0..4 {
        let mut b = r.clone();
        match f {
            0 => b.nonce = "ffeeddccbbaa99887766554433221100".into(),
            1 => b.expires_at_ms += 1,
            2 => b.signature[0] ^= 1,
            _ => b.signer_device_id = "another".into(),
        }
        assert!(
            what(&grants(&key).node_restart_action(&b, NOW).unwrap_err()),
            "field {f}"
        );
    }
    // Signed for another node, or by a key the node does not trust.
    assert!(what(
        &grants(&key)
            .node_restart_action(&restart(&key, "node-b", NONCE, 60_000), NOW)
            .unwrap_err()
    ));
    assert!(what(
        &grants(&key)
            .node_restart_action(&restart(&self::key(), "node-a", NONCE, 60_000), NOW)
            .unwrap_err()
    ));
}

#[test]
fn a_malformed_restart_is_refused_before_its_signature() {
    let key = key();
    for f in 0..4 {
        let mut b = restart(&key, "node-a", NONCE, 60_000);
        match f {
            0 => b.nonce = "0011".into(),
            1 => b.nonce = "zz112233445566778899aabbccddeeff".into(),
            2 => b.signer_device_id = String::new(),
            _ => b.signer_device_id = "a\0b".into(),
        }
        assert!(
            what(&grants(&key).node_restart_action(&b, NOW).unwrap_err()),
            "case {f}"
        );
    }
}

#[test]
fn an_expired_or_far_off_decision_is_refused() {
    let key = key();
    let late = restart(&key, "node-a", NONCE, 60_000);
    assert!(what(
        &grants(&key)
            .node_restart_action(&late, NOW + 60_000)
            .unwrap_err()
    ));
    // At most 5 minutes ahead (an update's 15 do not apply).
    let far = restart(&key, "node-a", NONCE, 5 * 60_000 + 1);
    assert!(what(
        &grants(&key).node_restart_action(&far, NOW).unwrap_err()
    ));
    let edge = restart(&key, "node-a", NONCE, 5 * 60_000);
    assert!(grants(&key).node_restart_action(&edge, NOW).is_ok());
}

#[test]
fn a_device_limited_to_projects_never_restarts_the_node() {
    let key = key();
    let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    let e = limited
        .node_restart_action(&restart(&key, "node-a", NONCE, 60_000), NOW)
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::AuthForbidden);
    assert!(
        matches!(e.params.get("action"), Some(agora_protocol::ParamValue::Str(w)) if w == "node_restart")
    );
}
