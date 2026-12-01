#![allow(clippy::unwrap_used, clippy::expect_used)]
//! ADR-0019 Amendment A decision 4 (t-601): the node's check of a `NodeUpdate` the hub routed here (`Grants::node_update_action`): a
//! trusted device's signature over `agora-node-update-v1`, bound to this node, the version, its channel, the target, the manifest's and
//! the binary's SHA-256, the expiry and the nonce; at most 15 minutes ahead; a nonce used once, also after a restart; never a device
//! limited to projects.
use agora_node::{
    approvals::{NodeApprovals, P256Verifier},
    grants::{Grants, SignedCommands},
};
use agora_protocol::{node_update::signed_message, v1, ErrorCode};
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
const TARGET: &str = "x86_64-unknown-linux-gnu";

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

/// An update to `version` signed by `key` for `node`, expiring `ahead` ms after [`NOW`].
fn update(
    key: &signature::EcdsaKeyPair,
    node: &str,
    version: &str,
    nonce: &str,
    ahead: u64,
) -> v1::NodeUpdate {
    let channel = agora_protocol::release::channel_of(version);
    let (manifest, binary) = ("a".repeat(64), "b".repeat(64));
    let expires = NOW + ahead;
    let message = signed_message(
        node, version, channel, TARGET, &manifest, &binary, expires, nonce,
    );
    let signature = key
        .sign(&SystemRandom::new(), &message)
        .unwrap()
        .as_ref()
        .to_vec();
    v1::NodeUpdate {
        version: version.into(),
        channel: channel.into(),
        target: TARGET.into(),
        manifest_sha256: manifest,
        binary_sha256: binary,
        expires_at_ms: expires,
        nonce: nonce.into(),
        signer_device_id: "browser".into(),
        signature,
    }
}

#[test]
fn a_signed_update_passes_once_and_its_nonce_holds_across_a_restart() {
    let key = key();
    let file = std::env::temp_dir().join(format!("update-nonce-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let g = grants(&key).with_directory_nonce_file(file.clone());
    let u = update(&key, "node-a", "0.3.50", NONCE, 60_000);
    g.node_update_action(&u, NOW).unwrap();
    let again = g.node_update_action(&u, NOW).unwrap_err();
    assert_eq!(again.code, ErrorCode::UpdateSignature);
    // A restarted node reads the spent nonce back.
    let restarted = grants(&key).with_directory_nonce_file(file.clone());
    assert!(restarted.node_update_action(&u, NOW).is_err());
    let _ = std::fs::remove_file(&file);
}

#[test]
fn every_signed_field_is_bound() {
    let key = key();
    let u = update(&key, "node-a", "0.3.50", NONCE, 60_000);
    for f in 0..8 {
        let mut b = u.clone();
        match f {
            0 => b.version = "0.3.51".into(),
            1 => b.target = "aarch64-apple-darwin".into(),
            2 => b.manifest_sha256 = "c".repeat(64),
            3 => b.binary_sha256 = "c".repeat(64),
            4 => b.nonce = "ffeeddccbbaa99887766554433221100".into(),
            5 => b.expires_at_ms += 1,
            6 => b.signature[0] ^= 1,
            _ => b.signer_device_id = "another".into(),
        }
        let e = grants(&key).node_update_action(&b, NOW).unwrap_err();
        assert_eq!(e.code, ErrorCode::UpdateSignature, "field {f}");
        assert!(
            matches!(e.params.get("what"), Some(agora_protocol::ParamValue::Str(w)) if w == "decision"),
            "field {f}"
        );
    }
    // Signed for another node, by another device's key.
    assert!(grants(&key)
        .node_update_action(&update(&key, "node-b", "0.3.50", NONCE, 60_000), NOW)
        .is_err());
    assert!(grants(&key)
        .node_update_action(
            &update(&self::key(), "node-a", "0.3.50", NONCE, 60_000),
            NOW
        )
        .is_err());
}

#[test]
fn a_malformed_update_is_refused_before_its_signature() {
    let key = key();
    let u = update(&key, "node-a", "0.3.51-preview.2", NONCE, 60_000);
    assert!(grants(&key).node_update_action(&u, NOW).is_ok());
    for f in 0..6 {
        let mut b = update(&key, "node-a", "0.3.51-preview.2", NONCE, 60_000);
        match f {
            // A channel other than the version's own, a version that is no release tag, a target that is no plain word.
            0 => b.channel = "stable".into(),
            1 => b.version = "../0.3.50".into(),
            2 => b.target = "x86_64/../../etc".into(),
            // Hashes that are not 64 lowercase hex, a nonce that is not 32 hex.
            3 => b.manifest_sha256 = "A".repeat(64),
            4 => b.binary_sha256 = "b".repeat(63),
            _ => b.nonce = "0011".into(),
        }
        assert_eq!(
            grants(&key).node_update_action(&b, NOW).unwrap_err().code,
            ErrorCode::UpdateSignature,
            "case {f}"
        );
    }
}

#[test]
fn an_expired_or_far_off_decision_is_refused() {
    let key = key();
    let late = update(&key, "node-a", "0.3.50", NONCE, 60_000);
    assert!(grants(&key)
        .node_update_action(&late, NOW + 60_000)
        .is_err());
    // At most 15 minutes ahead.
    let far = update(&key, "node-a", "0.3.50", NONCE, 15 * 60_000 + 1);
    assert!(grants(&key).node_update_action(&far, NOW).is_err());
    let edge = update(&key, "node-a", "0.3.50", NONCE, 15 * 60_000);
    assert!(grants(&key).node_update_action(&edge, NOW).is_ok());
}

#[test]
fn a_device_limited_to_projects_never_updates_the_node() {
    let key = key();
    let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    let e = limited
        .node_update_action(&update(&key, "node-a", "0.3.50", NONCE, 60_000), NOW)
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::AuthForbidden);
}
