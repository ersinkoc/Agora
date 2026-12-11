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
    path::Path,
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

/// ADR-0171 decision 5 (t-5890 step 3): a member's device and the node's own records. Its folders, the folder outside them, and a node
/// whose places come from the same files the daemon reads (`directory::known_project` and, for an open handle, `known_project_at`).
mod limited {
    use super::*;
    use agora_node::directory::{known_project, known_project_at};
    use agora_node::grants::Place;
    use std::path::PathBuf;

    pub(super) struct Machine {
        pub(super) root: PathBuf,
        pub(super) project: PathBuf,
        pub(super) outside: PathBuf,
    }

    impl Machine {
        pub(super) fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("fca-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("proj")).unwrap();
            std::fs::create_dir_all(root.join("outside")).unwrap();
            // Real paths, as the node compares them (a temp folder may itself be under a link, macOS's /var).
            let root = std::fs::canonicalize(&root).unwrap();
            Self {
                project: root.join("proj"),
                outside: root.join("outside"),
                root,
            }
        }
    }

    impl Drop for Machine {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// The node as the daemon builds it for a device limited to `id:project`, whose folder is `m.project`.
    pub(super) fn node(key: &signature::EcdsaKeyPair, m: &Machine) -> Grants {
        let g = grants("node-a", key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
            BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
        )));
        let bindings = m.root.join("bindings.json");
        let projects = vec![(
            "id:project".to_string(),
            "proj".to_string(),
            m.project.clone(),
        )];
        g.set_place_resolver(Box::new(move |place| match place {
            Place::Folder(path) => known_project(&bindings, &projects, path),
            Place::Opened(path) => known_project_at(&bindings, &projects, path),
            Place::Agent(_) => None,
        }));
        g
    }

    pub(super) fn make(
        key: &signature::EcdsaKeyPair,
        parent: &Path,
        nonce: &str,
    ) -> v1::FolderCreate {
        let parent = parent.to_string_lossy().into_owned();
        let m = folder_create_message("node-a", &parent, "new", nonce, EXPIRES);
        v1::FolderCreate {
            parent,
            name: "new".into(),
            authorization: auth(key, &m, nonce),
        }
    }

    pub(super) fn nonce(n: u8) -> String {
        format!("{n:02x}").repeat(16)
    }

    pub(super) fn forbidden(r: Result<(), agora_protocol::Error>) -> bool {
        r.is_err_and(|e| e.code == ErrorCode::AuthForbidden)
    }
}

/// A member's device makes a folder or clones only where the node's own records place the parent in one of its projects: its project's
/// folder passes; a way out of it by `..`, or by a link inside it that leads out, is refused, judged by the real folder.
#[test]
fn a_limited_device_acts_only_in_a_real_folder_of_its_projects() {
    use limited::*;
    let key = key();
    let m = Machine::new("real");
    let g = node(&key, &m);
    assert!(g
        .folder_action(&Cmd::FolderCreate(make(&key, &m.project, &nonce(1))), NOW)
        .is_ok());
    let up = m.project.join("..").join("outside");
    assert!(forbidden(g.folder_action(
        &Cmd::FolderCreate(make(&key, &up, &nonce(2))),
        NOW
    )));
    assert!(forbidden(g.folder_action(
        &Cmd::FolderCreate(make(&key, &m.outside, &nonce(3))),
        NOW
    )));
    #[cfg(unix)]
    {
        let link = m.project.join("out");
        std::os::unix::fs::symlink(&m.outside, &link).unwrap();
        assert!(forbidden(g.folder_action(
            &Cmd::FolderCreate(make(&key, &link, &nonce(4))),
            NOW
        )));
    }
    // The second look, at a folder the node has open: by its real path, and only for a device limited to some projects.
    let signed = make(&key, &m.project, &nonce(5)).authorization;
    assert!(g.opened_folder_allowed(signed.as_ref(), &m.project).is_ok());
    assert!(g
        .opened_folder_allowed(signed.as_ref(), &m.project.join("sub"))
        .is_ok());
    assert!(forbidden(
        g.opened_folder_allowed(signed.as_ref(), &m.outside)
    ));
    assert!(forbidden(g.opened_folder_allowed(signed.as_ref(), &m.root)));
    assert!(forbidden(
        g.opened_folder_allowed(signed.as_ref(), Path::new("proj"))
    ));
    assert!(
        g.opened_folder_allowed(None, &m.outside).is_ok(),
        "the local socket (the owner) passes"
    );
    assert!(
        grants("node-a", &key)
            .opened_folder_allowed(signed.as_ref(), &m.outside)
            .is_ok(),
        "a device limited to nothing passes"
    );
}

/// A routed parent is judged by the folder the node really opens. It must be spelled as its real path (no link on the way, as a
/// start's folder must), for every device, one the node does not limit included, since the hub judged only the spelling; and for a
/// device limited to some projects the opened folder itself must be in one of them. Nothing is made or cloned outside.
#[cfg(unix)]
#[test]
fn a_routed_parent_is_judged_by_the_folder_the_node_has_open() {
    use agora_node::clones::{Clones, Protected};
    use limited::*;
    let key = key();
    let m = Machine::new("open");
    let clones_for = |g: Grants| {
        let g = Arc::new(g);
        Clones::new(
            "node-a".into(),
            m.root.join("data"),
            Protected {
                home: None,
                node_home: m.root.join("node"),
                worktree_root: m.root.join("node").join("worktrees"),
            },
            None,
        )
        .with_opened_check(Arc::new(move |a, real| g.opened_folder_allowed(a, real)))
    };
    let invalid = |r: &Result<v1::FolderCreateResult, agora_protocol::Error>| {
        r.as_ref()
            .is_err_and(|e| e.code == ErrorCode::ProtocolInvalidMessage)
    };
    // A folder of the project that is a link to the folder outside (made, or swapped in, by an agent of the project).
    let work = m.project.join("work");
    std::os::unix::fs::symlink(&m.outside, &work).unwrap();
    let up = m.project.join("..").join("outside");
    for clones in [
        clones_for(node(&key, &m)),
        clones_for(grants("node-a", &key)),
    ] {
        for parent in [&work, &up] {
            let r = clones.folder_create(&make(&key, parent, &nonce(1)));
            assert!(invalid(&r), "{parent:?}: {r:?}");
            let mut c = clone(&key, &nonce(2));
            c.parent = parent.to_string_lossy().into_owned();
            let r = clones.start(&c);
            assert!(
                r.as_ref()
                    .is_err_and(|e| e.code == ErrorCode::ProtocolInvalidMessage),
                "{parent:?}: {r:?}"
            );
        }
    }
    // Spelled as its real path but outside the limited device's projects: the folder the node has open decides.
    let limited = clones_for(node(&key, &m));
    let r = limited.folder_create(&make(&key, &m.outside, &nonce(3)));
    assert!(
        r.as_ref()
            .is_err_and(|e| e.code == ErrorCode::AuthForbidden),
        "{r:?}"
    );
    let mut c = clone(&key, &nonce(4));
    c.parent = m.outside.to_string_lossy().into_owned();
    let r = limited.start(&c);
    assert!(
        r.as_ref()
            .is_err_and(|e| e.code == ErrorCode::AuthForbidden),
        "{r:?}"
    );
    assert_eq!(
        std::fs::read_dir(&m.outside).unwrap().count(),
        0,
        "nothing was made outside"
    );
    // The project's own folder takes a new folder; the local socket (no signer, the owner) still follows a link, as before.
    let made = limited
        .folder_create(&make(&key, &m.project, &nonce(5)))
        .unwrap();
    assert_eq!(Path::new(&made.path), m.project.join("new"));
    let mut owner = make(&key, &work, &nonce(6));
    owner.authorization = None;
    let made = limited.folder_create(&owner).unwrap();
    assert_eq!(Path::new(&made.path), m.outside.join("new"));
}
