#![allow(clippy::unwrap_used, clippy::expect_used)]
//! ADR-0142 item 4: the node's check of an `AgentInstall` the hub routed here (`Grants::agent_install_action`): a trusted device's
//! signature over `agent-install-v1`, bound to this node, the name, the version, the plan's hash, the nonce and the expiry; at most 10
//! minutes ahead; a nonce used once, also after a restart; never a device limited to projects.
use agora_node::{
    approvals::{NodeApprovals, P256Verifier},
    grants::{Grants, SignedCommands},
};
use agora_protocol::{agent_install::signed_message, v1, ErrorCode};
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

/// An install of `fake-agent` 1.2.3 with plan hash `[7; 32]`, signed by `key` for `node`, expiring `ahead` ms after [`NOW`].
fn install(key: &signature::EcdsaKeyPair, node: &str, nonce: &str, ahead: u64) -> v1::AgentInstall {
    let hash = vec![7; 32];
    let expires = NOW + ahead;
    let message = signed_message(node, "fake-agent", "1.2.3", &hash, nonce, expires);
    let signature = key
        .sign(&SystemRandom::new(), &message)
        .unwrap()
        .as_ref()
        .to_vec();
    v1::AgentInstall {
        name: "fake-agent".into(),
        version: "1.2.3".into(),
        action_hash: hash,
        authorization: Some(v1::AgentInstallAuthorization {
            device_id: "browser".into(),
            nonce: nonce.into(),
            expires_at_ms: expires,
            signature,
        }),
    }
}

#[test]
fn a_signed_install_passes_once_and_its_nonce_holds_across_a_restart() {
    let key = key();
    let file = std::env::temp_dir().join(format!("install-nonce-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let g = grants(&key).with_directory_nonce_file(file.clone());
    let i = install(&key, "node-a", NONCE, 60_000);
    g.agent_install_action(&i, NOW).unwrap();
    let again = g.agent_install_action(&i, NOW).unwrap_err();
    assert_eq!(again.code, ErrorCode::AgentInstallNotApproved);
    // A restarted node reads the spent nonce back.
    let restarted = grants(&key).with_directory_nonce_file(file.clone());
    assert!(restarted.agent_install_action(&i, NOW).is_err());
    let _ = std::fs::remove_file(&file);
}

#[test]
fn every_signed_field_is_bound() {
    let key = key();
    let i = install(&key, "node-a", NONCE, 60_000);
    for f in 0..5 {
        let mut b = i.clone();
        match f {
            0 => b.name = "other-agent".into(),
            1 => b.version = "1.2.4".into(),
            2 => b.action_hash[0] ^= 1,
            3 => {
                b.authorization.as_mut().unwrap().nonce = "ffeeddccbbaa99887766554433221100".into()
            }
            _ => b.authorization.as_mut().unwrap().expires_at_ms += 1,
        }
        let e = grants(&key).agent_install_action(&b, NOW).unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentInstallNotApproved, "field {f}");
    }
    // Signed for another node.
    let other = install(&key, "node-b", NONCE, 60_000);
    assert!(grants(&key).agent_install_action(&other, NOW).is_err());
    // Another device's key, unsigned, and a malformed nonce.
    let stranger = install(&self::key(), "node-a", NONCE, 60_000);
    assert!(grants(&key).agent_install_action(&stranger, NOW).is_err());
    let mut unsigned = i.clone();
    unsigned.authorization = None;
    assert!(grants(&key).agent_install_action(&unsigned, NOW).is_err());
    let short = install(&key, "node-a", "0011", 60_000);
    assert!(grants(&key).agent_install_action(&short, NOW).is_err());
}

#[test]
fn an_expired_or_far_off_signature_is_refused() {
    let key = key();
    let late = install(&key, "node-a", NONCE, 60_000);
    assert!(grants(&key)
        .agent_install_action(&late, NOW + 60_000)
        .is_err());
    // At most 10 minutes ahead.
    let far = install(&key, "node-a", NONCE, 10 * 60_000 + 1);
    let e = grants(&key).agent_install_action(&far, NOW).unwrap_err();
    assert_eq!(e.code, ErrorCode::AgentInstallNotApproved);
    let edge = install(&key, "node-a", NONCE, 10 * 60_000);
    assert!(grants(&key).agent_install_action(&edge, NOW).is_ok());
}

#[test]
fn a_device_limited_to_projects_never_installs() {
    let key = key();
    let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    let e = limited
        .agent_install_action(&install(&key, "node-a", NONCE, 60_000), NOW)
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::AuthForbidden);
}
