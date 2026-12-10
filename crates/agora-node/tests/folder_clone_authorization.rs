//! ADR-0171 (t-5890 step 2a): a routed `FolderCreate` or `RepoClone` runs only at a trusted device's signature over exactly it, for
//! this node, at most five minutes ahead, once; a device limited to some projects acts only inside a folder of one of them.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_node::{
    approvals::{NodeApprovals, P256Verifier},
    grants::{Grants, SignedCommands},
};
use agora_protocol::repo_clone::{folder_create_message, repo_clone_message, CloneRequest};
use agora_protocol::v1::{self, command_request::Command as Cmd};
use agora_protocol::ErrorCode;
use ring::{
    rand::SystemRandom,
    signature::{self, KeyPair},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const NONCE: &str = "00112233445566778899aabbccddeeff";
const EXPIRES: u64 = 101_000;
const NOW: u64 = 100_000;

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

fn grants(node: &str, key: &signature::EcdsaKeyPair) -> Grants {
    let mut v = P256Verifier::new();
    assert!(v.trust("browser", key.public_key().as_ref()));
    Grants::new(
        node,
        Arc::new(NodeApprovals::new(node, Box::new(v))),
        SignedCommands::default(),
    )
}

fn auth(
    key: &signature::EcdsaKeyPair,
    message: &[u8],
    nonce: &str,
) -> Option<v1::DirectoryAuthorization> {
    Some(v1::DirectoryAuthorization {
        device_id: "browser".into(),
        nonce: nonce.into(),
        expires_at_ms: EXPIRES,
        signature: key
            .sign(&SystemRandom::new(), message)
            .unwrap()
            .as_ref()
            .to_vec(),
    })
}

fn folder(key: &signature::EcdsaKeyPair, nonce: &str) -> v1::FolderCreate {
    let m = folder_create_message("node-a", "/work", "new", nonce, EXPIRES);
    v1::FolderCreate {
        parent: "/work".into(),
        name: "new".into(),
        authorization: auth(key, &m, nonce),
    }
}

fn clone(key: &signature::EcdsaKeyPair, nonce: &str) -> v1::RepoClone {
    let m = repo_clone_message(
        &CloneRequest {
            node_id: "node-a",
            address: "owner/repo",
            parent: "/work",
            name: "repo",
            branch: "main",
            submodules: false,
        },
        nonce,
        EXPIRES,
    );
    v1::RepoClone {
        address: "owner/repo".into(),
        parent: "/work".into(),
        name: "repo".into(),
        branch: "main".into(),
        submodules: false,
        authorization: auth(key, &m, nonce),
    }
}

#[test]
fn a_signature_binds_every_field_and_is_spent_once() {
    let key = key();
    let g = grants("node-a", &key);
    let f = folder(&key, NONCE);
    for i in 0..3 {
        let mut b = f.clone();
        match i {
            0 => b.parent = "/other".into(),
            1 => b.name = "other".into(),
            _ => b.authorization.as_mut().unwrap().expires_at_ms += 1,
        }
        assert!(g.folder_action(&Cmd::FolderCreate(b), NOW).is_err());
    }
    let c = clone(&key, "ffeeddccbbaa99887766554433221100");
    for i in 0..6 {
        let mut b = c.clone();
        match i {
            0 => b.address = "owner/other".into(),
            1 => b.parent = "/other".into(),
            2 => b.name = "other".into(),
            3 => b.branch = String::new(),
            4 => b.submodules = true,
            _ => b.authorization.as_mut().unwrap().nonce = NONCE.replace('0', "1"),
        }
        assert!(g.folder_action(&Cmd::RepoClone(b), NOW).is_err(), "{i}");
    }
    assert!(g.folder_action(&Cmd::FolderCreate(f.clone()), NOW).is_ok());
    assert!(
        g.folder_action(&Cmd::FolderCreate(f), NOW).is_err(),
        "a nonce is spent once"
    );
    assert!(g.folder_action(&Cmd::RepoClone(c.clone()), NOW).is_ok());
    assert!(g.folder_action(&Cmd::RepoClone(c), NOW).is_err());
}

#[test]
fn unsigned_expired_other_node_and_limited_devices_are_refused() {
    let key = key();
    let g = grants("node-a", &key);
    let mut unsigned = folder(&key, NONCE);
    unsigned.authorization = None;
    assert_eq!(
        g.folder_action(&Cmd::FolderCreate(unsigned), NOW)
            .unwrap_err()
            .code,
        ErrorCode::ApprovalSignatureInvalid
    );
    // Past its expiry, and signed by a trusted device: said as expired.
    assert_eq!(
        g.folder_action(&Cmd::RepoClone(clone(&key, NONCE)), EXPIRES + 1)
            .unwrap_err()
            .code,
        ErrorCode::ApprovalExpired
    );
    // Signed for another node.
    assert!(grants("node-b", &key)
        .folder_action(&Cmd::FolderCreate(folder(&key, NONCE)), NOW)
        .is_err());
    // A device limited to a project this node does not hold under /work.
    let limited =
        grants("node-a", &key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
            BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
        )));
    assert_eq!(
        limited
            .folder_action(&Cmd::RepoClone(clone(&key, NONCE)), NOW)
            .unwrap_err()
            .code,
        ErrorCode::AuthForbidden
    );
    // Any other command passes untouched.
    assert!(g
        .folder_action(&Cmd::RepoCloneCancel(v1::RepoCloneCancel::default()), NOW)
        .is_ok());
}
