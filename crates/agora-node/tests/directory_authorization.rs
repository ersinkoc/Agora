#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_node::{
    approvals::{NodeApprovals, P256Verifier},
    directory::signed_message,
    grants::{Grants, SignedCommands},
};
use agora_protocol::v1::{self, command_request::Command as Cmd};
use ring::{
    rand::SystemRandom,
    signature::{self, KeyPair},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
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
fn launch(key: &signature::EcdsaKeyPair, nonce: &str) -> v1::AgentLaunch {
    let expires = 101_000;
    let message = signed_message(
        "node-a",
        "launch",
        "/selected",
        "probe",
        "id:project",
        false,
        false,
        nonce,
        expires,
    );
    let signature = key
        .sign(&SystemRandom::new(), &message)
        .unwrap()
        .as_ref()
        .to_vec();
    v1::AgentLaunch {
        path: "/selected".into(),
        kind: "probe".into(),
        project_id: "id:project".into(),
        authorization: Some(v1::DirectoryAuthorization {
            device_id: "browser".into(),
            nonce: nonce.into(),
            expires_at_ms: expires,
            signature,
        }),
        ..Default::default()
    }
}
#[test]
fn signatures_bind_every_launch_field_and_refuse_replay_including_after_restart() {
    let key = key();
    let nonce = "00112233445566778899aabbccddeeff";
    let a = launch(&key, nonce);
    let file = std::env::temp_dir().join(format!("directory-nonce-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let g = grants(&key).with_directory_nonce_file(file.clone());
    for f in 0..6 {
        let mut b = a.clone();
        match f {
            0 => b.path = "/other".into(),
            1 => b.kind = "other".into(),
            2 => b.project_id = "other".into(),
            3 => b.separate_worktree = true,
            4 => b.accept_identity_change = true,
            _ => b.authorization.as_mut().unwrap().expires_at_ms += 1,
        };
        assert!(g.directory_action(&Cmd::AgentLaunch(b), 100_000).is_err());
    }
    assert!(g
        .directory_action(&Cmd::AgentLaunch(a.clone()), 100_000)
        .is_ok());
    assert!(g
        .directory_action(&Cmd::AgentLaunch(a.clone()), 100_000)
        .is_err());
    assert!(grants(&key)
        .with_directory_nonce_file(file.clone())
        .directory_action(&Cmd::AgentLaunch(a), 100_000)
        .is_err());
    let _ = std::fs::remove_file(file);
}
#[test]
fn unsigned_expired_cross_node_and_project_limited_requests_cannot_register_arbitrary_folders() {
    let key = key();
    let a = launch(&key, "00112233445566778899aabbccddeeff");
    let g = grants(&key);
    let mut missing = a.clone();
    missing.authorization = None;
    assert!(g
        .directory_action(&Cmd::AgentLaunch(missing), 100_000)
        .is_err());
    assert!(g
        .directory_action(&Cmd::AgentLaunch(a.clone()), 102_000)
        .is_err());
    let mut verifier = P256Verifier::new();
    verifier.trust("browser", key.public_key().as_ref());
    let other = Grants::new(
        "node-b",
        Arc::new(NodeApprovals::new("node-b", Box::new(verifier))),
        SignedCommands::default(),
    );
    assert!(other
        .directory_action(&Cmd::AgentLaunch(a.clone()), 100_000)
        .is_err());
    let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    assert!(limited
        .directory_action(&Cmd::AgentLaunch(a), 100_000)
        .is_err());
}
fn list(key: &signature::EcdsaKeyPair, op: &str, path: &str, nonce: &str) -> v1::DirectoryList {
    let expires = 101_000;
    let message = signed_message("node-a", op, path, "", "", false, false, nonce, expires);
    let signature = key
        .sign(&SystemRandom::new(), &message)
        .unwrap()
        .as_ref()
        .to_vec();
    v1::DirectoryList {
        path: path.into(),
        authorization: Some(v1::DirectoryAuthorization {
            device_id: "browser".into(),
            nonce: nonce.into(),
            expires_at_ms: expires,
            signature,
        }),
    }
}
#[test]
fn a_folder_listing_needs_the_owners_signature_for_that_folder() {
    let key = key();
    let g = grants(&key);
    let n = |i: u8| format!("{i:032x}");
    // Signed for listing this folder: allowed once.
    let ok = list(&key, "list", "/Users/me", &n(1));
    assert!(g
        .directory_action(&Cmd::DirectoryList(ok.clone()), 100_000)
        .is_ok());
    assert!(
        g.directory_action(&Cmd::DirectoryList(ok), 100_000)
            .is_err(),
        "replay"
    );
    // Unsigned, for another folder, or a signature made for inspecting: refused.
    let mut unsigned = list(&key, "list", "/Users/me", &n(2));
    unsigned.authorization = None;
    assert!(g
        .directory_action(&Cmd::DirectoryList(unsigned), 100_000)
        .is_err());
    let mut moved = list(&key, "list", "/Users/me", &n(3));
    moved.path = "/".into();
    assert!(g
        .directory_action(&Cmd::DirectoryList(moved), 100_000)
        .is_err());
    let inspect = list(&key, "inspect", "/Users/me", &n(4));
    assert!(g
        .directory_action(&Cmd::DirectoryList(inspect), 100_000)
        .is_err());
    // An empty path (the home folder) is signed like any other.
    assert!(g
        .directory_action(&Cmd::DirectoryList(list(&key, "list", "", &n(5))), 100_000)
        .is_ok());
    // A device limited to some projects never lists a machine's folders.
    let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    assert!(limited
        .directory_action(
            &Cmd::DirectoryList(list(&key, "list", "/Users/me", &n(6))),
            100_000
        )
        .is_err());
}

/// ADR-0060: `agent.resume` is signed like a launch, over the agent id and the Start again flag.
#[test]
fn a_resume_is_signed_for_that_agent_and_that_choice_only() {
    let key = key();
    let nonce = "ffeeddccbbaa99887766554433221100";
    let expires = 101_000;
    let message = signed_message(
        "node-a", "resume", "agent-3", "", "", false, false, nonce, expires,
    );
    let signature = key
        .sign(&SystemRandom::new(), &message)
        .unwrap()
        .as_ref()
        .to_vec();
    let a = v1::AgentResume {
        agent_id: "agent-3".into(),
        new_session: false,
        authorization: Some(v1::DirectoryAuthorization {
            device_id: "browser".into(),
            nonce: nonce.into(),
            expires_at_ms: expires,
            signature,
        }),
    };
    let g = grants(&key);
    let mut other = a.clone();
    other.agent_id = "agent-4".into();
    assert!(g
        .directory_action(&Cmd::AgentResume(other), 100_000)
        .is_err());
    let mut fresh = a.clone();
    fresh.new_session = true;
    assert!(g
        .directory_action(&Cmd::AgentResume(fresh), 100_000)
        .is_err());
    let mut unsigned = a.clone();
    unsigned.authorization = None;
    assert!(g
        .directory_action(&Cmd::AgentResume(unsigned), 100_000)
        .is_err());
    assert!(g
        .directory_action(&Cmd::AgentResume(a.clone()), 100_000)
        .is_ok());
    assert!(g.directory_action(&Cmd::AgentResume(a), 100_000).is_err());
}

/// ADR-0059: a launch that chose options is signed over them and over which of them the user confirmed (`directory-action-v3`,
/// two length-prefixed lists); a hub can neither add, remove or swap an option nor add or strip a confirmation.
#[test]
fn launch_options_are_signed_so_a_hub_can_neither_add_nor_remove_one() {
    let key = key();
    let strs = |v: &[&str]| v.iter().map(|o| (*o).to_string()).collect::<Vec<String>>();
    let sign = |options: &[&str], confirmed: &[&str], nonce: &str| {
        let (options, confirmed) = (strs(options), strs(confirmed));
        let message = agora_node::directory::launch_signed_message(
            "node-a",
            "/selected",
            "probe",
            "id:project",
            false,
            false,
            &options,
            &confirmed,
            nonce,
            101_000,
        );
        let mut a = launch(&key, nonce);
        a.launch_options = options;
        a.confirmed_launch_options = confirmed;
        a.authorization.as_mut().unwrap().signature = key
            .sign(&SystemRandom::new(), &message)
            .unwrap()
            .as_ref()
            .to_vec();
        a
    };
    let g = grants(&key);
    // Signed without options: the hub adds one, or a confirmation.
    let mut added = launch(&key, "00000000000000000000000000000001");
    added.launch_options = strs(&["skip-permissions"]);
    assert!(g
        .directory_action(&Cmd::AgentLaunch(added.clone()), 100_000)
        .is_err());
    added.confirmed_launch_options = strs(&["skip-permissions"]);
    assert!(g
        .directory_action(&Cmd::AgentLaunch(added), 100_000)
        .is_err());
    let signed = sign(
        &["skip-permissions"],
        &["skip-permissions"],
        "00000000000000000000000000000002",
    );
    for (options, confirmed) in [
        (vec![], vec![]),
        (strs(&["skip-permissions"]), vec![]),
        (strs(&["resume-last"]), strs(&["skip-permissions"])),
        (
            strs(&["skip-permissions", "resume-last"]),
            strs(&["skip-permissions"]),
        ),
        (strs(&["skip-permissions!"]), vec![]),
    ] {
        let mut b = signed.clone();
        b.launch_options = options;
        b.confirmed_launch_options = confirmed;
        assert!(g.directory_action(&Cmd::AgentLaunch(b), 100_000).is_err());
    }
    // A signature over the unconfirmed option does not confirm it: the hub cannot add the confirmation afterwards.
    let mut unconfirmed = sign(
        &["skip-permissions"],
        &[],
        "00000000000000000000000000000003",
    );
    unconfirmed.confirmed_launch_options = strs(&["skip-permissions"]);
    assert!(g
        .directory_action(&Cmd::AgentLaunch(unconfirmed), 100_000)
        .is_err());
    // One id `a,b` is not the two ids `a` and `b`.
    let mut comma = sign(&["a,b"], &[], "00000000000000000000000000000004");
    comma.launch_options = strs(&["a", "b"]);
    assert!(g
        .directory_action(&Cmd::AgentLaunch(comma), 100_000)
        .is_err());
    assert!(g
        .directory_action(&Cmd::AgentLaunch(signed), 100_000)
        .is_ok());
}

/// ADR-0066: a launch that chose settings (model, effort) is signed over them under `directory-action-v4`: a hub can neither add,
/// change, drop or reorder one, an older signature (no settings, or only options) does not carry over, and a signature from another
/// device or for another node is refused.
#[test]
fn launch_settings_are_signed_so_a_hub_can_neither_add_change_nor_reorder_one() {
    let key = key();
    let pairs = |v: &[(&str, &str)]| -> Vec<v1::LaunchSetting> {
        v.iter()
            .map(|(i, x)| v1::LaunchSetting {
                id: (*i).into(),
                value: (*x).into(),
            })
            .collect()
    };
    let sign_as =
        |signer: &signature::EcdsaKeyPair, node: &str, settings: &[(&str, &str)], nonce: &str| {
            let owned: Vec<(String, String)> = settings
                .iter()
                .map(|(i, x)| ((*i).to_string(), (*x).to_string()))
                .collect();
            let message = agora_node::directory::launch_signed_message_v4(
                node,
                "/selected",
                "probe",
                "id:project",
                false,
                false,
                &[],
                &[],
                &owned,
                nonce,
                101_000,
            );
            let mut a = launch(signer, nonce);
            a.settings = pairs(settings);
            a.authorization.as_mut().unwrap().signature = signer
                .sign(&SystemRandom::new(), &message)
                .unwrap()
                .as_ref()
                .to_vec();
            a
        };
    let sign = |settings: &[(&str, &str)], nonce: &str| sign_as(&key, "node-a", settings, nonce);
    let g = grants(&key);
    let n = |i: u8| format!("{i:032x}");
    // Signed without settings (v1): the hub adds one.
    let mut added = launch(&key, &n(1));
    added.settings = pairs(&[("model", "gpt-6.1-sol")]);
    assert!(g
        .directory_action(&Cmd::AgentLaunch(added), 100_000)
        .is_err());
    // Signed with options only (v3): the hub adds a setting.
    let mut v3 = launch(&key, &n(2));
    v3.launch_options = vec!["resume-last".into()];
    let message = agora_node::directory::launch_signed_message(
        "node-a",
        "/selected",
        "probe",
        "id:project",
        false,
        false,
        &v3.launch_options,
        &[],
        &n(2),
        101_000,
    );
    v3.authorization.as_mut().unwrap().signature = key
        .sign(&SystemRandom::new(), &message)
        .unwrap()
        .as_ref()
        .to_vec();
    v3.settings = pairs(&[("model", "gpt-6.1-sol")]);
    assert!(g.directory_action(&Cmd::AgentLaunch(v3), 100_000).is_err());
    // Signed with two settings: changed, extra, dropped, reordered, split into other pairs.
    let signed = sign(&[("model", "gpt-6.1-sol"), ("effort", "high")], &n(3));
    for variant in [
        vec![("model", "gpt-6.1-terra"), ("effort", "high")],
        vec![("model", "gpt-6.1-sol"), ("effort", "low")],
        vec![("model", "gpt-6.1-sol")],
        vec![("effort", "high"), ("model", "gpt-6.1-sol")],
        vec![
            ("model", "gpt-6.1-sol"),
            ("effort", "high"),
            ("mode", "plan"),
        ],
        vec![
            ("model", "gpt-6.1-sol"),
            ("effort", "high"),
            ("effort", "high"),
        ],
        vec![("modele", "ffort"), ("high", "")],
        vec![],
    ] {
        let mut b = signed.clone();
        b.settings = pairs(&variant);
        assert!(
            g.directory_action(&Cmd::AgentLaunch(b), 100_000).is_err(),
            "{variant:?}"
        );
    }
    // Options and confirmations are still covered next to settings.
    let mut options = signed.clone();
    options.launch_options = vec!["skip-permissions".into()];
    assert!(g
        .directory_action(&Cmd::AgentLaunch(options), 100_000)
        .is_err());
    // Another device (trusted by nobody here), and another node's signature.
    let stranger = self::key();
    let foreign = sign_as(&stranger, "node-a", &[("model", "x")], &n(4));
    assert!(g
        .directory_action(&Cmd::AgentLaunch(foreign), 100_000)
        .is_err());
    let other_node = sign_as(&key, "node-b", &[("model", "x")], &n(5));
    assert!(g
        .directory_action(&Cmd::AgentLaunch(other_node), 100_000)
        .is_err());
    // Too many pairs are refused before the signature is looked at.
    let many: Vec<(&str, &str)> = vec![("model", "x"); 9];
    let too_many = sign(&many, &n(6));
    assert!(g
        .directory_action(&Cmd::AgentLaunch(too_many), 100_000)
        .is_err());
    // The one that was signed passes, once.
    assert!(g
        .directory_action(&Cmd::AgentLaunch(signed.clone()), 100_000)
        .is_ok());
    assert!(g
        .directory_action(&Cmd::AgentLaunch(signed), 100_000)
        .is_err());
}

/// A device limited to some projects (ADR-0049) takes directory actions only inside its own projects, as the node itself knows
/// them (folders launches confirmed, registered checkouts, the ledger), and keeps exactly that after the node restarts.
mod limited_device {
    use super::*;
    use agora_node::directory::{known_project, Bindings};
    use agora_node::grants::Place;
    use agora_protocol::ErrorCode;
    use std::path::{Path, PathBuf};

    const NOW: u64 = 100_000;
    const EXPIRES: u64 = 101_000;

    struct Machine {
        dir: PathBuf,
        bindings: PathBuf,
        nonces: PathBuf,
        own: String,
        sub: String,
        other: String,
        outside: String,
    }

    fn canon(p: &Path) -> String {
        agora_platform::canonicalize_plain(p)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    fn machine(tag: &str) -> Machine {
        let dir = std::env::temp_dir().join(format!("agora-limited-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["own/src", "other", "outside"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let bindings = dir.join("bindings.json");
        // What earlier launches confirmed (the owner's, say): `own` is project `id:own`, `other` is `id:other`.
        let mut b = Bindings::load(bindings.clone());
        for (folder, project) in [("own", "id:own"), ("other", "id:other")] {
            b.confirm(&v1::DirectoryInfo {
                path: canon(&dir.join(folder)),
                project_id: project.into(),
                ..Default::default()
            })
            .unwrap();
        }
        Machine {
            own: canon(&dir.join("own")),
            sub: canon(&dir.join("own/src")),
            other: canon(&dir.join("other")),
            outside: canon(&dir.join("outside")),
            nonces: dir.join("nonces.json"),
            bindings,
            dir,
        }
    }

    /// The node as the daemon builds it: limits from the policy, places from its own files. Built again for a restart.
    fn node(key: &signature::EcdsaKeyPair, m: &Machine) -> Grants {
        let limits = Arc::new(agora_node::limits::DeviceLimits::new(BTreeMap::from([(
            "browser".into(),
            BTreeSet::from(["id:own".into()]),
        )])));
        let g = grants(key)
            .with_limits(limits)
            .with_directory_nonce_file(m.nonces.clone());
        let bindings = m.bindings.clone();
        g.set_place_resolver(Box::new(move |place| match place {
            Place::Folder(path) => known_project(&bindings, &[], path),
            Place::Opened(path) => agora_node::directory::known_project_at(&bindings, &[], path),
            Place::Agent("agent-1") => Some("id:own".into()),
            Place::Agent("agent-2") => Some("id:other".into()),
            Place::Agent(_) => None,
        }));
        g
    }

    fn signature(key: &signature::EcdsaKeyPair, message: &[u8]) -> Vec<u8> {
        key.sign(&SystemRandom::new(), message)
            .unwrap()
            .as_ref()
            .to_vec()
    }

    fn auth(
        key: &signature::EcdsaKeyPair,
        nonce: u32,
        message: &[u8],
    ) -> v1::DirectoryAuthorization {
        v1::DirectoryAuthorization {
            device_id: "browser".into(),
            nonce: format!("{nonce:032x}"),
            expires_at_ms: EXPIRES,
            signature: signature(key, message),
        }
    }

    fn launch_in(
        key: &signature::EcdsaKeyPair,
        nonce: u32,
        path: &str,
        project: &str,
        identity_change: bool,
    ) -> Cmd {
        let msg = signed_message(
            "node-a",
            "launch",
            path,
            "probe",
            project,
            false,
            identity_change,
            &format!("{nonce:032x}"),
            EXPIRES,
        );
        Cmd::AgentLaunch(v1::AgentLaunch {
            path: path.into(),
            kind: "probe".into(),
            project_id: project.into(),
            accept_identity_change: identity_change,
            authorization: Some(auth(key, nonce, &msg)),
            ..Default::default()
        })
    }

    fn inspect(key: &signature::EcdsaKeyPair, nonce: u32, path: &str, create: bool) -> Cmd {
        let msg = signed_message(
            "node-a",
            "inspect",
            path,
            "",
            "",
            create,
            false,
            &format!("{nonce:032x}"),
            EXPIRES,
        );
        Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: path.into(),
            create_project_id: create,
            authorization: Some(auth(key, nonce, &msg)),
        })
    }

    fn list(key: &signature::EcdsaKeyPair, nonce: u32, path: &str) -> Cmd {
        let msg = signed_message(
            "node-a",
            "list",
            path,
            "",
            "",
            false,
            false,
            &format!("{nonce:032x}"),
            EXPIRES,
        );
        Cmd::DirectoryList(v1::DirectoryList {
            path: path.into(),
            authorization: Some(auth(key, nonce, &msg)),
        })
    }

    fn resume(key: &signature::EcdsaKeyPair, nonce: u32, agent: &str) -> Cmd {
        let msg = signed_message(
            "node-a",
            "resume",
            agent,
            "",
            "",
            false,
            false,
            &format!("{nonce:032x}"),
            EXPIRES,
        );
        Cmd::AgentResume(v1::AgentResume {
            agent_id: agent.into(),
            new_session: false,
            authorization: Some(auth(key, nonce, &msg)),
        })
    }

    fn forbidden(r: Result<(), agora_protocol::Error>) -> bool {
        matches!(r, Err(e) if e.code == ErrorCode::AuthForbidden)
    }

    /// Every check, from nonce `base` on (nonces are single-use across restarts, so each run uses its own).
    fn the_rule_holds(g: &Grants, key: &signature::EcdsaKeyPair, m: &Machine, base: u32) {
        let n = |i: u32| base + i;
        // Inside its own project: the folder, a folder inside it, inspecting and listing them, resuming its agent.
        assert!(g
            .directory_action(&launch_in(key, n(1), &m.own, "id:own", false), NOW)
            .is_ok());
        assert!(g
            .directory_action(&launch_in(key, n(2), &m.sub, "id:own", false), NOW)
            .is_ok());
        assert!(g
            .directory_action(&inspect(key, n(3), &m.own, false), NOW)
            .is_ok());
        assert!(g.directory_action(&list(key, n(4), &m.own), NOW).is_ok());
        assert!(g.directory_action(&list(key, n(5), &m.sub), NOW).is_ok());
        assert!(g
            .directory_action(&resume(key, n(6), "agent-1"), NOW)
            .is_ok());
        // Another project's folder, whatever project the request names.
        for (i, project) in [(7, "id:other"), (8, "id:own")] {
            assert!(forbidden(g.directory_action(
                &launch_in(key, n(i), &m.other, project, false),
                NOW
            )));
        }
        assert!(forbidden(
            g.directory_action(&inspect(key, n(9), &m.other, false), NOW)
        ));
        assert!(forbidden(
            g.directory_action(&list(key, n(10), &m.other), NOW)
        ));
        assert!(forbidden(
            g.directory_action(&resume(key, n(11), "agent-2"), NOW)
        ));
        // Its own folder signed for another project: the launch would not land where the request says.
        assert!(forbidden(g.directory_action(
            &launch_in(key, n(12), &m.own, "id:other", false),
            NOW
        )));
        // What is the machine's and not a project's: a folder no project has, the home folder, the root, a parent of its
        // project, a new identity, a changed identity, an agent the node cannot place.
        assert!(forbidden(g.directory_action(
            &launch_in(key, n(13), &m.outside, "id:own", false),
            NOW
        )));
        assert!(forbidden(
            g.directory_action(&inspect(key, n(14), &m.outside, false), NOW)
        ));
        assert!(forbidden(g.directory_action(&list(key, n(15), ""), NOW)));
        assert!(forbidden(g.directory_action(&list(key, n(16), "/"), NOW)));
        assert!(forbidden(
            g.directory_action(&list(key, n(17), &canon(&m.dir)), NOW)
        ));
        assert!(forbidden(
            g.directory_action(&inspect(key, n(18), &m.own, true), NOW)
        ));
        assert!(forbidden(g.directory_action(
            &launch_in(key, n(19), &m.own, "id:own", true),
            NOW
        )));
        assert!(forbidden(
            g.directory_action(&resume(key, n(20), "agent-9"), NOW)
        ));
        // `..` cannot walk out of the project: the path is judged as the node resolves it.
        let escaped = format!("{}/../other", m.own);
        assert!(forbidden(g.directory_action(
            &launch_in(key, n(21), &escaped, "id:own", false),
            NOW
        )));
        // A forged signature is refused as before, before the node says anything about the folder.
        let mut forged = launch_in(key, n(22), &m.own, "id:own", false);
        if let Cmd::AgentLaunch(a) = &mut forged {
            a.authorization.as_mut().unwrap().signature[10] ^= 1;
        }
        assert!(matches!(
            g.directory_action(&forged, NOW),
            Err(e) if e.code == ErrorCode::ApprovalSignatureInvalid
        ));
    }

    #[test]
    fn a_limited_device_starts_in_its_project_only_before_and_after_a_restart() {
        let key = key();
        let m = machine("restart");
        the_rule_holds(&node(&key, &m), &key, &m, 0x100);
        // The node restarts: limits, bindings and used nonces are read again from disk, and the rule is the same.
        let again = node(&key, &m);
        the_rule_holds(&again, &key, &m, 0x200);
        // A nonce used before the restart stays used.
        assert!(again
            .directory_action(&launch_in(&key, 0x101, &m.own, "id:own", false), NOW)
            .is_err());
        let _ = std::fs::remove_dir_all(&m.dir);
    }

    #[test]
    fn a_limited_device_still_cannot_sign_for_the_whole_machine() {
        let key = key();
        let m = machine("node-scope");
        let g = node(&key, &m);
        let commands = vec!["agent.start".to_string()];
        let msg = agora_node::grants::signed_message("node-a", "g1", "node", &commands, NOW + 1000);
        let grant = v1::GrantCreate {
            grant_id: "g1".into(),
            scope: "node".into(),
            commands,
            expires_at_ms: NOW + 1000,
            signer_device_id: "browser".into(),
            signature: signature(&key, &msg),
        };
        assert!(matches!(g.create(&grant, NOW), Err(e) if e.code == ErrorCode::AuthForbidden));
        let _ = std::fs::remove_dir_all(&m.dir);
    }

    #[test]
    fn without_places_a_limited_device_takes_no_directory_action_and_others_are_unchanged() {
        let key = key();
        let m = machine("unset");
        let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
            BTreeMap::from([("browser".into(), BTreeSet::from(["id:own".into()]))]),
        )));
        assert!(forbidden(limited.directory_action(
            &launch_in(&key, 1, &m.own, "id:own", false),
            NOW
        )));
        // A device the policy does not limit keeps acting anywhere the owner signs for.
        let owner = grants(&key);
        assert!(owner
            .directory_action(&launch_in(&key, 2, &m.outside, "", false), NOW)
            .is_ok());
        let _ = std::fs::remove_dir_all(&m.dir);
    }

    /// Review of #478 (r5): a registered project's id wins over another project's name, and a name two projects share places
    /// nothing, as `directory.inspect` resolves them, so the check and the action never read different projects.
    #[test]
    fn a_project_id_wins_over_a_name_and_a_shared_name_places_nothing() {
        let m = machine("id-name");
        let projects = vec![
            (
                "id:own".to_string(),
                "shared".to_string(),
                PathBuf::from(&m.own),
            ),
            (
                "shared".to_string(),
                "b".to_string(),
                PathBuf::from(&m.other),
            ),
        ];
        assert_eq!(
            known_project(&m.bindings, &projects, "shared").as_deref(),
            Some("shared")
        );
        assert_eq!(
            known_project(&m.bindings, &projects, "b").as_deref(),
            Some("shared")
        );
        let twice = vec![
            (
                "id:own".to_string(),
                "same".to_string(),
                PathBuf::from(&m.own),
            ),
            (
                "id:other".to_string(),
                "same".to_string(),
                PathBuf::from(&m.other),
            ),
        ];
        assert_eq!(known_project(&m.bindings, &twice, "same"), None);
        let _ = std::fs::remove_dir_all(&m.dir);
    }

    /// Review of #478 (r6), accepted: a folder known for a project covers every folder below it, so a separate repository nested
    /// inside can be inspected and listed by the project's limited device, but a launch there is refused: the device can only sign
    /// it for its own project (the node refuses another), and the launch checks the folder's real identity against that.
    #[test]
    fn a_separate_repository_inside_a_project_folder_can_be_seen_but_not_launched_in() {
        let key = key();
        let m = machine("nested-repo");
        let repo = Path::new(&m.own).join("src");
        let git = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .status();
        if !git.is_ok_and(|s| s.success()) {
            return;
        }
        let g = node(&key, &m);
        let p = canon(&repo);
        assert!(g
            .directory_action(&inspect(&key, 1, &p, false), NOW)
            .is_ok());
        assert!(g.directory_action(&list(&key, 2, &p), NOW).is_ok());
        let (info, _) = agora_node::directory::inspect(&p, "node-a", false).unwrap();
        assert_ne!(info.project_id, "id:own");
        // Signed for its real identity: refused here. Signed for `id:own`: passes here, and the launch refuses the identity mismatch.
        assert!(forbidden(g.directory_action(
            &launch_in(&key, 3, &p, &info.project_id, false),
            NOW
        )));
        let _ = std::fs::remove_dir_all(&m.dir);
    }

    #[test]
    fn the_node_places_folders_by_its_own_records_only() {
        let m = machine("places");
        // A registered checkout by path, id or name; the nearest known folder wins; nothing for an unknown folder.
        let projects = [(
            "id:reg".to_string(),
            "reg".to_string(),
            PathBuf::from(&m.outside),
        )];
        assert_eq!(
            known_project(&m.bindings, &projects, &m.outside).as_deref(),
            Some("id:reg")
        );
        assert_eq!(
            known_project(&m.bindings, &projects, "reg").as_deref(),
            Some("id:reg")
        );
        assert_eq!(
            known_project(&m.bindings, &projects, "id:reg").as_deref(),
            Some("id:reg")
        );
        assert_eq!(
            known_project(&m.bindings, &[], &m.sub).as_deref(),
            Some("id:own")
        );
        assert_eq!(known_project(&m.bindings, &[], &m.outside), None);
        assert_eq!(known_project(&m.bindings, &[], ""), None);
        // The folder's own metadata claiming a project changes nothing.
        std::fs::write(
            Path::new(&m.outside).join(agora_node::directory::METADATA),
            br#"{"project_id":"id:own"}"#,
        )
        .unwrap();
        assert_eq!(known_project(&m.bindings, &[], &m.outside), None);
        // The same folder known as two projects is placed in neither.
        let both = [(
            "id:third".to_string(),
            "x".to_string(),
            PathBuf::from(&m.own),
        )];
        assert_eq!(known_project(&m.bindings, &both, &m.own), None);
        // A damaged bindings file places nothing.
        std::fs::write(&m.bindings, b"not json").unwrap();
        assert_eq!(known_project(&m.bindings, &[], &m.own), None);
        let _ = std::fs::remove_dir_all(&m.dir);
    }
}

/// ADR-0064 decision 3: the workspace clean-up commands are signed by the owner's device, the clean over its paths and flags, so a
/// hub can neither change what goes nor replay it; a device limited to some projects is refused, as the whole machine's.
#[test]
fn workspace_clean_ups_are_signed_for_their_paths_and_flags_only() {
    let key = key();
    let n = |i: u8| format!("{i:02x}112233445566778899aabbccddeeff");
    let sign = |m: &[u8]| key.sign(&SystemRandom::new(), m).unwrap().as_ref().to_vec();
    let auth = |nonce: &str, signature: Vec<u8>| v1::DirectoryAuthorization {
        device_id: "browser".into(),
        nonce: nonce.into(),
        expires_at_ms: 101_000,
        signature,
    };
    let list = |nonce: &str, op: &str| v1::WorkspacesList {
        authorization: Some(auth(
            nonce,
            sign(&signed_message(
                "node-a", op, "", "", "", false, false, nonce, 101_000,
            )),
        )),
    };
    let clean = |nonce: &str, paths: &[&str], build: bool, dry: bool| {
        let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
        let m = agora_node::directory::workspaces_clean_signed_message(
            "node-a", &paths, build, dry, nonce, 101_000,
        );
        v1::WorkspacesClean {
            paths,
            build_output_only: build,
            dry_run: dry,
            authorization: Some(auth(nonce, sign(&m))),
        }
    };
    let g = grants(&key);
    assert!(g
        .workspaces_action(&Cmd::WorkspacesList(list(&n(1), "workspaces")), 100_000)
        .is_ok());
    // The same nonce again, and a listing signed as another operation.
    assert!(g
        .workspaces_action(&Cmd::WorkspacesList(list(&n(1), "workspaces")), 100_000)
        .is_err());
    assert!(g
        .workspaces_action(&Cmd::WorkspacesList(list(&n(2), "list")), 100_000)
        .is_err());
    assert!(g
        .workspaces_action(&Cmd::WorkspacesList(v1::WorkspacesList::default()), 100_000)
        .is_err());
    let signed = clean(&n(3), &["/w/a", "/w/b"], false, true);
    // A hub that adds a path, drops one, reorders them, or turns a dry run into a removal or into build output only.
    let mut changed = Vec::new();
    for f in 0..5 {
        let mut c = signed.clone();
        match f {
            0 => c.paths.push("/w/c".into()),
            1 => {
                c.paths.pop();
            }
            2 => c.paths.reverse(),
            3 => c.dry_run = false,
            _ => c.build_output_only = true,
        }
        changed.push(c);
    }
    for c in changed {
        assert!(g
            .workspaces_action(&Cmd::WorkspacesClean(c), 100_000)
            .is_err());
    }
    assert!(g
        .workspaces_action(&Cmd::WorkspacesClean(signed), 100_000)
        .is_ok());
    // Expired, and too many paths.
    assert!(g
        .workspaces_action(
            &Cmd::WorkspacesClean(clean(&n(4), &[], true, false)),
            101_000
        )
        .is_err());
    let many: Vec<String> = (0..501).map(|i| format!("/w/{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(g
        .workspaces_action(
            &Cmd::WorkspacesClean(clean(&n(5), &many, false, false)),
            100_000
        )
        .is_err());
    // A device limited to some projects never lists or cleans a machine's workspaces.
    let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    let e = limited
        .workspaces_action(&Cmd::WorkspacesList(list(&n(6), "workspaces")), 100_000)
        .unwrap_err();
    assert_eq!(e.to_info().code, "auth.forbidden");
    assert!(limited
        .workspaces_action(
            &Cmd::WorkspacesClean(clean(&n(7), &["/w/a"], false, false)),
            100_000
        )
        .is_err());
}

/// ADR-0134 decision 4 (M3.10): a launch that chose an account (an id or `none`) is signed over it under `directory-action-v5`: a hub
/// can neither add, swap nor drop it, an older signature does not carry over, and a device limited to some projects may not choose one.
#[test]
fn a_launchs_account_is_signed_so_a_hub_can_neither_add_swap_nor_drop_it() {
    let key = key();
    let n = |i: u8| format!("{i:032x}");
    let sign_v5 = |account: &str, settings: &[(String, String)], nonce: &str| {
        let message = agora_node::directory::launch_signed_message_v5(
            "node-a",
            "/selected",
            "probe",
            "id:project",
            false,
            false,
            &[],
            &[],
            settings,
            account,
            nonce,
            101_000,
        );
        let mut a = launch(&key, nonce);
        a.account_id = account.into();
        a.settings = settings
            .iter()
            .map(|(id, value)| v1::LaunchSetting {
                id: id.clone(),
                value: value.clone(),
            })
            .collect();
        a.authorization.as_mut().unwrap().signature = key
            .sign(&SystemRandom::new(), &message)
            .unwrap()
            .as_ref()
            .to_vec();
        a
    };
    let trust = owners_file("launch-account", &[("browser", &key, true)]);
    let g = grants(&key).with_owner_file(trust.clone());
    let work = "acct-0123456789abcdef";
    // Signed without an account (v1): the hub adds one, or `none`.
    for added in [work, "none"] {
        let mut a = launch(&key, &n(1));
        a.account_id = added.into();
        assert!(g.directory_action(&Cmd::AgentLaunch(a), 100_000).is_err());
    }
    // Signed with an account: swapped for another, for `none`, or dropped.
    let signed = sign_v5(work, &[], &n(2));
    for other in ["acct-fedcba9876543210", "none", ""] {
        let mut b = signed.clone();
        b.account_id = other.into();
        assert!(
            g.directory_action(&Cmd::AgentLaunch(b), 100_000).is_err(),
            "{other:?}"
        );
    }
    assert!(g
        .directory_action(&Cmd::AgentLaunch(signed.clone()), 100_000)
        .is_ok());
    // Not twice.
    assert!(g
        .directory_action(&Cmd::AgentLaunch(signed), 100_000)
        .is_err());
    // `none`, and an account with settings (the v4 fields stay bound: a changed setting fails).
    assert!(g
        .directory_action(&Cmd::AgentLaunch(sign_v5("none", &[], &n(3))), 100_000)
        .is_ok());
    let settings = vec![("model".to_string(), "gpt-6.1-sol".to_string())];
    let with = sign_v5(work, &settings, &n(4));
    let mut changed = with.clone();
    changed.settings[0].value = "gpt-6.1-terra".into();
    assert!(g
        .directory_action(&Cmd::AgentLaunch(changed), 100_000)
        .is_err());
    assert!(g.directory_action(&Cmd::AgentLaunch(with), 100_000).is_ok());
    // An oversized account is refused before the signature is looked at.
    assert!(g
        .directory_action(
            &Cmd::AgentLaunch(sign_v5(&"a".repeat(65), &[], &n(5))),
            100_000
        )
        .is_err());
    // A device limited to some projects may not choose an account, nor `none`, even inside its project.
    let limited = grants(&key)
        .with_owner_file(trust.clone())
        .with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
            BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
        )));
    for (i, account) in [(6, work), (7, "none")] {
        let e = limited
            .directory_action(&Cmd::AgentLaunch(sign_v5(account, &[], &n(i))), 100_000)
            .unwrap_err();
        assert_eq!(e.code, agora_protocol::ErrorCode::AuthForbidden);
        assert_eq!(e.params.get("action"), Some(&"accounts".into()));
    }
    let _ = std::fs::remove_dir_all(trust.parent().unwrap());
}

/// ADR-0134 decision 4 (M3.10): the list of a node's accounts is signed by the owner's device for that kind (`directory-action-v1`,
/// operation `accounts`): another kind, another operation, a replay or a missing signature is refused, and so is a device limited to
/// some projects.
#[test]
fn the_account_list_is_signed_for_its_kind_and_refused_to_a_limited_device() {
    let key = key();
    let n = |i: u8| format!("{i:032x}");
    let ask = |kind: &str, signed_kind: &str, op: &str, nonce: &str| v1::AgentAccounts {
        kind: kind.into(),
        authorization: Some(v1::DirectoryAuthorization {
            device_id: "browser".into(),
            nonce: nonce.into(),
            expires_at_ms: 101_000,
            signature: key
                .sign(
                    &SystemRandom::new(),
                    &signed_message(
                        "node-a",
                        op,
                        "",
                        signed_kind,
                        "",
                        false,
                        false,
                        nonce,
                        101_000,
                    ),
                )
                .unwrap()
                .as_ref()
                .to_vec(),
        }),
    };
    // K17: only one of the owner's own devices reads the account list; a trusted device without the mark is refused.
    let unmarked = grants(&key)
        .accounts_action(&ask("codex", "codex", "accounts", &n(9)), 100_000)
        .unwrap_err();
    assert_eq!(unmarked.code, agora_protocol::ErrorCode::AuthForbidden);
    assert_eq!(unmarked.params.get("action"), Some(&"accounts".into()));
    let trust = owners_file("accounts", &[("browser", &key, true)]);
    let g = grants(&key).with_owner_file(trust.clone());
    assert!(g
        .accounts_action(&ask("codex", "codex", "accounts", &n(1)), 100_000)
        .is_ok());
    assert!(g
        .accounts_action(&ask("codex", "codex", "accounts", &n(1)), 100_000)
        .is_err());
    assert!(g
        .accounts_action(&ask("claude-code", "codex", "accounts", &n(2)), 100_000)
        .is_err());
    assert!(g
        .accounts_action(&ask("codex", "codex", "workspaces", &n(3)), 100_000)
        .is_err());
    assert!(g
        .accounts_action(&ask("", "", "accounts", &n(4)), 100_000)
        .is_err());
    assert!(g
        .accounts_action(
            &v1::AgentAccounts {
                kind: "codex".into(),
                authorization: None
            },
            100_000
        )
        .is_err());
    assert!(g
        .accounts_action(&ask("codex", "codex", "accounts", &n(5)), 101_000)
        .is_err());
    let limited = grants(&key).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    let e = limited
        .accounts_action(&ask("codex", "codex", "accounts", &n(6)), 100_000)
        .unwrap_err();
    assert_eq!(e.code, agora_protocol::ErrorCode::AuthForbidden);
    assert_eq!(e.params.get("action"), Some(&"accounts".into()));
    let _ = std::fs::remove_dir_all(trust.parent().unwrap());
}

/// ADR-0154: a launch that picked an earlier conversation, as a hub routes it, verifies only over `directory-action-v6` (with or
/// without an account): the same launch signed over v1 or v5 is refused, and so is a device limited to some projects or one not
/// marked as the owner's own (`auth.forbidden`, `action: sessions`). The list of a kind's conversations is signed for its folder and
/// kind (`directory-action-v1`, operation `sessions`) under the same owner rule.
#[test]
fn a_picked_conversation_and_its_list_are_signed_and_the_owners_alone() {
    let key = key();
    let n = |i: u8| format!("{i:032x}");
    let sid = "0f3c2a9e-1b2d-4c5e-8f00-123456789abc";
    let sign = |m: &[u8]| key.sign(&SystemRandom::new(), m).unwrap().as_ref().to_vec();
    // A launch picking `sid` with `account`, signed over `domain` (1, 5 or 6).
    let pick = |domain: u8, account: &str, nonce: &str| {
        let message = match domain {
            6 => agora_node::directory::launch_signed_message_v6(
                "node-a",
                "/selected",
                "probe",
                "id:project",
                false,
                false,
                &[],
                &[],
                &[],
                account,
                sid,
                nonce,
                101_000,
            ),
            5 => agora_node::directory::launch_signed_message_v5(
                "node-a",
                "/selected",
                "probe",
                "id:project",
                false,
                false,
                &[],
                &[],
                &[],
                account,
                nonce,
                101_000,
            ),
            _ => signed_message(
                "node-a",
                "launch",
                "/selected",
                "probe",
                "id:project",
                false,
                false,
                nonce,
                101_000,
            ),
        };
        let mut a = launch(&key, nonce);
        a.account_id = account.into();
        a.resume_session_id = sid.into();
        a.authorization.as_mut().unwrap().signature = sign(&message);
        Cmd::AgentLaunch(a)
    };
    let list = |op: &str, signed_path: &str, sent_path: &str, nonce: &str| v1::AgentSessions {
        kind: "probe".into(),
        path: sent_path.into(),
        account_id: String::new(),
        authorization: Some(v1::DirectoryAuthorization {
            device_id: "browser".into(),
            nonce: nonce.into(),
            expires_at_ms: 101_000,
            signature: sign(&signed_message(
                "node-a",
                op,
                signed_path,
                "probe",
                "",
                false,
                false,
                nonce,
                101_000,
            )),
        }),
    };
    let forbidden = |e: agora_protocol::Error| {
        assert_eq!(e.code, agora_protocol::ErrorCode::AuthForbidden);
        assert_eq!(e.params.get("action"), Some(&"sessions".into()));
    };
    // Without the trusted devices file no device is the owner's.
    forbidden(
        grants(&key)
            .directory_action(&pick(6, "", &n(1)), 100_000)
            .unwrap_err(),
    );
    forbidden(
        grants(&key)
            .sessions_action(&list("sessions", "/selected", "/selected", &n(2)), 100_000)
            .unwrap_err(),
    );
    let trust = owners_file("sessions", &[("browser", &key, true)]);
    let g = grants(&key).with_owner_file(trust.clone());
    let work = "acct-0123456789abcdef";
    // Signed over v1 (no session) or v5 (an account, no session): refused.
    assert!(g.directory_action(&pick(1, "", &n(3)), 100_000).is_err());
    assert!(g.directory_action(&pick(5, work, &n(4)), 100_000).is_err());
    // Over v6, with no account or with one: started, and once only.
    let plain = pick(6, "", &n(5));
    assert!(g.directory_action(&plain, 100_000).is_ok());
    assert!(g.directory_action(&plain, 100_000).is_err());
    assert!(g.directory_action(&pick(6, work, &n(6)), 100_000).is_ok());
    // The list: for that folder and that operation only.
    assert!(g
        .sessions_action(&list("sessions", "/selected", "/selected", &n(7)), 100_000)
        .is_ok());
    assert!(g
        .sessions_action(&list("sessions", "/selected", "/other", &n(8)), 100_000)
        .is_err());
    assert!(g
        .sessions_action(&list("accounts", "/selected", "/selected", &n(9)), 100_000)
        .is_err());
    assert!(g
        .sessions_action(&list("sessions", "", "", &n(10)), 100_000)
        .is_err());
    // A device limited to some projects: neither, even inside its project.
    let limited = grants(&key)
        .with_owner_file(trust.clone())
        .with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
            BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
        )));
    forbidden(
        limited
            .directory_action(&pick(6, "", &n(11)), 100_000)
            .unwrap_err(),
    );
    forbidden(
        limited
            .sessions_action(&list("sessions", "/selected", "/selected", &n(12)), 100_000)
            .unwrap_err(),
    );
    let _ = std::fs::remove_dir_all(trust.parent().unwrap());
}

#[test]
fn default_login_signatures_bind_the_kind_node_and_operation_and_are_single_use() {
    let signer = key();
    let g = grants(&signer);
    let request = |node: &str, operation: &str, kind: &str| {
        let nonce = "00112233445566778899aabbccddeeff";
        let expires_at_ms = 101_000;
        let message = signed_message(
            node,
            operation,
            "",
            kind,
            "",
            false,
            false,
            nonce,
            expires_at_ms,
        );
        let signature = signer.sign(&SystemRandom::new(), &message).unwrap();
        v1::AgentDefaultLogin {
            kind: "claude-code".into(),
            authorization: Some(v1::DirectoryAuthorization {
                device_id: "browser".into(),
                nonce: nonce.into(),
                expires_at_ms,
                signature: signature.as_ref().to_vec(),
            }),
        }
    };
    for (node, operation, kind) in [
        ("other", "default_login", "claude-code"),
        ("node-a", "accounts", "claude-code"),
        ("node-a", "default_login", "other"),
    ] {
        assert!(g
            .default_login_action(&request(node, operation, kind), 100_000)
            .is_err());
    }
    let signed = request("node-a", "default_login", "claude-code");
    let limited = grants(&signer).with_limits(Arc::new(agora_node::limits::DeviceLimits::new(
        BTreeMap::from([("browser".into(), BTreeSet::from(["id:project".into()]))]),
    )));
    assert!(limited.default_login_action(&signed, 100_000).is_err());
    // ADR-0149 decision 3 (t-832 F1): `browser` must be one of the owner's own devices.
    let trust = owners_file("bind", &[("browser", &signer, true)]);
    let owned = grants(&signer).with_owner_file(trust.clone());
    assert!(owned.default_login_action(&signed, 100_000).is_ok());
    assert!(
        owned.default_login_action(&signed, 100_000).is_err(),
        "single use"
    );
    let _ = std::fs::remove_dir_all(trust.parent().unwrap());
}

/// A trusted-devices file with `devices` (id, key, owner's own) as `agora node trust --from-hub` writes it: the owner's devices marked,
/// another person's (`--include-others`) not.
fn owners_file(
    tag: &str,
    devices: &[(&str, &signature::EcdsaKeyPair, bool)],
) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("agora-owners-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("trusted-devices");
    for (id, key, owner) in devices {
        agora_node::device_trust::confirm(&file, id, key.public_key().as_ref(), *owner).unwrap();
    }
    file
}

/// t-832 F1 (ADR-0149 decision 3, "the hub cannot widen node policy"): the node answers the default login only to one of the owner's
/// own devices. Another person's device it trusts with no project limit (`--include-others`, as a compromised hub could relay its
/// signature) is refused (`auth.forbidden`, `action: default_login`), for the login and for the list of kinds; without the trusted
/// devices file no device is the owner's. Red before the fix: the other person's device was answered.
#[test]
fn only_the_owners_own_device_reads_the_default_login() {
    let (owner, member) = (key(), key());
    let file = owners_file(
        "f1",
        &[
            ("owner-browser", &owner, true),
            ("member-browser", &member, false),
        ],
    );
    let built = || {
        Grants::new(
            "node-a",
            Arc::new(NodeApprovals::new(
                "node-a",
                Box::new(P256Verifier::load(&file).0),
            )),
            SignedCommands::default(),
        )
    };
    let g = built().with_owner_file(file.clone());
    let now = agora_node::grants::now_ms();
    let query = |device: &str, signer: &signature::EcdsaKeyPair, nonce: &str, kind: &str| {
        let operation = if kind.is_empty() {
            "default_login_kinds"
        } else {
            "default_login"
        };
        let expires = now + 60_000;
        let message = signed_message(
            "node-a", operation, "", kind, "", false, false, nonce, expires,
        );
        v1::AgentDefaultLogin {
            kind: kind.into(),
            authorization: Some(v1::DirectoryAuthorization {
                device_id: device.into(),
                nonce: nonce.into(),
                expires_at_ms: expires,
                signature: signer
                    .sign(&SystemRandom::new(), &message)
                    .unwrap()
                    .as_ref()
                    .to_vec(),
            }),
        }
    };
    let forbidden = |r: Result<(), agora_protocol::Error>| {
        let e = r.unwrap_err();
        assert_eq!(e.code, agora_protocol::ErrorCode::AuthForbidden, "{e:?}");
        assert_eq!(e.params.get("action"), Some(&"default_login".into()));
    };
    assert!(g
        .default_login_action(
            &query(
                "owner-browser",
                &owner,
                "00112233445566778899aabbccddee00",
                "claude-code"
            ),
            now
        )
        .is_ok());
    assert!(g
        .default_login_action(
            &query(
                "owner-browser",
                &owner,
                "00112233445566778899aabbccddee01",
                ""
            ),
            now
        )
        .is_ok());
    forbidden(g.default_login_action(
        &query(
            "member-browser",
            &member,
            "ffeeddccbbaa99887766554433221100",
            "claude-code",
        ),
        now,
    ));
    forbidden(g.default_login_action(
        &query(
            "member-browser",
            &member,
            "ffeeddccbbaa99887766554433221101",
            "",
        ),
        now,
    ));
    // No trusted-devices file to read the marks from: nobody.
    forbidden(built().default_login_action(
        &query(
            "owner-browser",
            &owner,
            "00112233445566778899aabbccddee02",
            "claude-code",
        ),
        now,
    ));
    // The account list (ADR-0134) is not the default login: labels and statuses, still any unlimited trusted device.
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// t-2937, review F1: a folder signature outside its time window answers `approval.expired` to a device the node trusts, judged with
/// the check that is not a use: an endorsed device's trust is not renewed by it (a hub replaying an old request must not keep a lost
/// device trusted), while a request inside the window still renews it (ADR-0061).
#[test]
fn an_expired_folder_signature_never_renews_an_endorsed_devices_trust() {
    use agora_node::device_trust::{self, endorse_message, DeviceTrust};
    const DAY: u64 = 24 * 3600 * 1000;
    let d = std::env::temp_dir().join(format!("directory-renew-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join(agora_node::approvals::TRUSTED_DEVICES_FILE);
    let (owner, phone) = (key(), key());
    device_trust::confirm(&file, "owner", owner.public_key().as_ref(), true).unwrap();
    let now = agora_node::grants::now_ms();
    let mut e = v1::DeviceEndorsement {
        device_id: "phone".into(),
        public_key: phone.public_key().as_ref().to_vec(),
        name: "phone".into(),
        nodes: vec![],
        issued_at_ms: now,
        expires_at_ms: now + 10 * DAY,
        endorser_device_id: "owner".into(),
        signature: vec![],
    };
    e.signature = owner
        .sign(&SystemRandom::new(), &endorse_message(&e))
        .unwrap()
        .as_ref()
        .to_vec();
    let trust = Arc::new(DeviceTrust::new("node-a", &file));
    trust.endorse(&e, now).unwrap();
    let (verifier, _) = P256Verifier::load(&file);
    let approvals = Arc::new(NodeApprovals::new("node-a", Box::new(verifier)));
    approvals.set_device_trust(Arc::clone(&trust));
    approvals.follow_trust_file(&file);
    let g = Grants::new("node-a", approvals, SignedCommands::default());
    let end = || {
        device_trust::read_entries(&file)
            .0
            .into_iter()
            .find(|x| x.id == "phone")
            .and_then(|x| x.expires_ms)
    };
    let before = end();
    assert_eq!(before, Some(now + 10 * DAY));
    let inspect = |nonce: &str, expires: u64| {
        let message = signed_message(
            "node-a", "inspect", "/p", "", "", false, false, nonce, expires,
        );
        Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: "/p".into(),
            authorization: Some(v1::DirectoryAuthorization {
                device_id: "phone".into(),
                nonce: nonce.into(),
                expires_at_ms: expires,
                signature: phone
                    .sign(&SystemRandom::new(), &message)
                    .unwrap()
                    .as_ref()
                    .to_vec(),
            }),
            ..Default::default()
        })
    };
    let n = |i: u8| format!("{i:032x}");
    // Long expired, and far ahead: refused as expired, the device's end unchanged.
    for expires in [now - 30 * DAY, now + DAY] {
        let r = g.directory_action(&inspect(&n(1), expires), now);
        assert_eq!(r.unwrap_err().code.as_str(), "approval.expired");
        assert_eq!(end(), before, "an expired request renewed the device");
    }
    // Inside the window: allowed, and the use renews the device to 90 days from now.
    g.directory_action(&inspect(&n(2), now + 60_000), now)
        .unwrap();
    assert!(end().unwrap() > now + 80 * DAY, "{:?}", end());
    let _ = std::fs::remove_dir_all(&d);
}
