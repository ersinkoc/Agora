#![allow(clippy::unwrap_used, clippy::expect_used)]
//! ADR-0166 item 3: the node's check of an `AgentSelfUpdate` the hub routed here (`Grants::agent_self_update_action`): a trusted
//! device's signature over `agent-self-update-v1`, bound to this node, the kind, whether it only checks, the plan's hash, the nonce and
//! the expiry; at most 10 minutes ahead; a nonce used once, also after a restart; never a device limited to projects; never an
//! `agent-install-v1` signature.
use agora_node::{
    approvals::{NodeApprovals, P256Verifier},
    grants::{Grants, SignedCommands},
};
use agora_protocol::{agent_self_update::signed_message, v1, ErrorCode};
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

fn signed(key: &signature::EcdsaKeyPair, message: &[u8]) -> Vec<u8> {
    key.sign(&SystemRandom::new(), message)
        .unwrap()
        .as_ref()
        .to_vec()
}

/// An update of `claude-code` (`check` as given) with plan hash `[7; 32]`, signed by `key` for `node`, expiring `ahead` ms after
/// [`NOW`].
fn update(
    key: &signature::EcdsaKeyPair,
    node: &str,
    check: bool,
    nonce: &str,
    ahead: u64,
) -> v1::AgentSelfUpdate {
    let hash = vec![7; 32];
    let expires = NOW + ahead;
    let message = signed_message(node, "claude-code", check, &hash, nonce, expires);
    v1::AgentSelfUpdate {
        kind: "claude-code".into(),
        check,
        action_hash: hash,
        authorization: Some(v1::AgentInstallAuthorization {
            device_id: "browser".into(),
            nonce: nonce.into(),
            expires_at_ms: expires,
            signature: signed(key, &message),
        }),
    }
}

#[test]
fn a_signed_update_passes_once_and_its_nonce_holds_across_a_restart() {
    let key = key();
    let file = std::env::temp_dir().join(format!("self-update-nonce-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let g = grants(&key).with_directory_nonce_file(file.clone());
    let u = update(&key, "node-a", false, NONCE, 60_000);
    g.agent_self_update_action(&u, NOW).unwrap();
    let again = g.agent_self_update_action(&u, NOW).unwrap_err();
    assert_eq!(again.code, ErrorCode::AgentUpdateNotApproved);
    let restarted = grants(&key).with_directory_nonce_file(file.clone());
    assert!(restarted.agent_self_update_action(&u, NOW).is_err());
    let _ = std::fs::remove_file(&file);
}

#[test]
fn every_signed_field_is_bound() {
    let key = key();
    let u = update(&key, "node-a", true, NONCE, 60_000);
    for f in 0..5 {
        let mut b = u.clone();
        match f {
            0 => b.kind = "codex".into(),
            // A signed check is never a run of the updater.
            1 => b.check = false,
            2 => b.action_hash[0] ^= 1,
            3 => {
                b.authorization.as_mut().unwrap().nonce = "ffeeddccbbaa99887766554433221100".into()
            }
            _ => b.authorization.as_mut().unwrap().expires_at_ms += 1,
        }
        let e = grants(&key).agent_self_update_action(&b, NOW).unwrap_err();
        assert_eq!(e.code, ErrorCode::AgentUpdateNotApproved, "field {f}");
    }
    assert!(grants(&key)
        .agent_self_update_action(&update(&key, "node-b", true, NONCE, 60_000), NOW)
        .is_err());
    assert!(grants(&key)
        .agent_self_update_action(&update(&self::key(), "node-a", true, NONCE, 60_000), NOW)
        .is_err());
    let mut unsigned = u.clone();
    unsigned.authorization = None;
    assert!(grants(&key)
        .agent_self_update_action(&unsigned, NOW)
        .is_err());
    assert!(grants(&key)
        .agent_self_update_action(&update(&key, "node-a", true, "0011", 60_000), NOW)
        .is_err());
}

/// A device's word on an install (`agent-install-v1`) with the same fields never runs an updater, nor the other way round.
#[test]
fn an_install_signature_never_runs_an_updater() {
    let key = key();
    let hash = vec![7; 32];
    let expires = NOW + 60_000;
    let install_words = agora_protocol::agent_install::signed_message(
        "node-a",
        "claude-code",
        "",
        &hash,
        NONCE,
        expires,
    );
    let u = v1::AgentSelfUpdate {
        kind: "claude-code".into(),
        check: false,
        action_hash: hash.clone(),
        authorization: Some(v1::AgentInstallAuthorization {
            device_id: "browser".into(),
            nonce: NONCE.into(),
            expires_at_ms: expires,
            signature: signed(&key, &install_words),
        }),
    };
    let e = grants(&key).agent_self_update_action(&u, NOW).unwrap_err();
    assert_eq!(e.code, ErrorCode::AgentUpdateNotApproved);
    let update_words = signed_message("node-a", "claude-code", false, &hash, NONCE, expires);
    let i = v1::AgentInstall {
        name: "claude-code".into(),
        version: String::new(),
        action_hash: hash,
        authorization: Some(v1::AgentInstallAuthorization {
            device_id: "browser".into(),
            nonce: NONCE.into(),
            expires_at_ms: expires,
            signature: signed(&key, &update_words),
        }),
    };
    assert!(grants(&key).agent_install_action(&i, NOW).is_err());
}

#[test]
fn an_expired_or_far_off_signature_is_refused() {
    let key = key();
    let late = update(&key, "node-a", false, NONCE, 60_000);
    assert!(grants(&key)
        .agent_self_update_action(&late, NOW + 60_000)
        .is_err());
    let far = update(&key, "node-a", false, NONCE, 10 * 60_000 + 1);
    let e = grants(&key)
        .agent_self_update_action(&far, NOW)
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::AgentUpdateNotApproved);
    let edge = update(&key, "node-a", false, NONCE, 10 * 60_000);
    assert!(grants(&key).agent_self_update_action(&edge, NOW).is_ok());
}

#[test]
fn a_device_limited_to_projects_never_runs_an_updater() {
    let key = key();
    let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    let e = limited
        .agent_self_update_action(&update(&key, "node-a", false, NONCE, 60_000), NOW)
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::AuthForbidden);
}
