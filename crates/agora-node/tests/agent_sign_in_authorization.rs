#![allow(clippy::unwrap_used, clippy::expect_used)]
//! t-606: the node's check of an `AgentSignIn` the hub routed here (`Grants::agent_sign_in`): a trusted device's signature over
//! `agora-agent-sign-in-v1`, bound to this node, the pending sign-in's id, the method, its hash, the nonce and the expiry; at most 10
//! minutes ahead; a nonce used once, also after a restart; never a device limited to projects.
use agora_node::{
    approvals::{NodeApprovals, P256Verifier},
    grants::{Grants, SignedCommands},
};
use agora_protocol::{sign_in::signed_message, v1, ErrorCode};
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

/// A sign-in of pending `agent-7` with method `browser-login` (hash `[7; 32]`), signed by `key` for `node`, expiring `ahead` ms after
/// [`NOW`].
fn sign_in(key: &signature::EcdsaKeyPair, node: &str, nonce: &str, ahead: u64) -> v1::AgentSignIn {
    let hash = vec![7; 32];
    let expires = NOW + ahead;
    let message = signed_message(node, "agent-7", "browser-login", &hash, nonce, expires);
    let signature = key
        .sign(&SystemRandom::new(), &message)
        .unwrap()
        .as_ref()
        .to_vec();
    v1::AgentSignIn {
        agent_id: "agent-7".into(),
        method_id: "browser-login".into(),
        method_hash: hash,
        authorization: Some(v1::AgentSignInAuthorization {
            device_id: "browser".into(),
            nonce: nonce.into(),
            expires_at_ms: expires,
            signature,
        }),
    }
}

#[test]
fn a_signed_sign_in_passes_once_and_its_nonce_holds_across_a_restart() {
    let key = key();
    let file = std::env::temp_dir().join(format!("sign-in-nonce-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let g = grants(&key).with_directory_nonce_file(file.clone());
    let s = sign_in(&key, "node-a", NONCE, 60_000);
    g.agent_sign_in(&s, NOW).unwrap();
    let again = g.agent_sign_in(&s, NOW).unwrap_err();
    assert_eq!(again.code, ErrorCode::ApprovalSignatureInvalid);
    let restarted = grants(&key).with_directory_nonce_file(file.clone());
    assert!(restarted.agent_sign_in(&s, NOW).is_err());
    let _ = std::fs::remove_file(&file);
}

#[test]
fn every_signed_field_is_bound() {
    let key = key();
    let s = sign_in(&key, "node-a", NONCE, 60_000);
    for f in 0..5 {
        let mut b = s.clone();
        match f {
            0 => b.agent_id = "agent-8".into(),
            1 => b.method_id = "api-key".into(),
            2 => b.method_hash[0] ^= 1,
            3 => {
                b.authorization.as_mut().unwrap().nonce = "ffeeddccbbaa99887766554433221100".into()
            }
            _ => b.authorization.as_mut().unwrap().expires_at_ms += 1,
        }
        let e = grants(&key).agent_sign_in(&b, NOW).unwrap_err();
        assert_eq!(e.code, ErrorCode::ApprovalSignatureInvalid, "field {f}");
    }
    assert!(grants(&key)
        .agent_sign_in(&sign_in(&key, "node-b", NONCE, 60_000), NOW)
        .is_err());
    assert!(grants(&key)
        .agent_sign_in(&sign_in(&self::key(), "node-a", NONCE, 60_000), NOW)
        .is_err());
    let mut unsigned = s.clone();
    unsigned.authorization = None;
    assert!(grants(&key).agent_sign_in(&unsigned, NOW).is_err());
    assert!(grants(&key)
        .agent_sign_in(&sign_in(&key, "node-a", "0011", 60_000), NOW)
        .is_err());
}

#[test]
fn an_expired_or_far_off_signature_is_refused() {
    let key = key();
    assert!(grants(&key)
        .agent_sign_in(&sign_in(&key, "node-a", NONCE, 60_000), NOW + 60_000)
        .is_err());
    assert!(grants(&key)
        .agent_sign_in(&sign_in(&key, "node-a", NONCE, 10 * 60_000 + 1), NOW)
        .is_err());
    assert!(grants(&key)
        .agent_sign_in(&sign_in(&key, "node-a", NONCE, 10 * 60_000), NOW)
        .is_ok());
}

#[test]
fn a_device_limited_to_projects_never_signs_an_agent_in() {
    let key = key();
    let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    let e = limited
        .agent_sign_in(&sign_in(&key, "node-a", NONCE, 60_000), NOW)
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::AuthForbidden);
}
