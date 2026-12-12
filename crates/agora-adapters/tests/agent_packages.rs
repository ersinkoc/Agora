#![allow(clippy::unwrap_used)]
//! ADR-0087 rung 2 fixtures: a FAKE signed agent-package list (`tests/fixtures/agent-list/fake-list-v1.*`, signed by a key made from a
//! fixed public seed, so it proves nothing about any real key). Fixtures are only ever added, never edited: the next format change
//! adds `fake-list-v2.*`. With `AGORA_WRITE_FIXTURES=1` a missing signed file is written, as `agora-protocol`'s golden test does.
//! The ADR-0092 converter's output is checked here to fit the same installer shape (docs/specs/agent-packages.md, "The converter").

use std::fs;
use std::path::PathBuf;

use agora_adapters::agent_packages::{
    assemble_list, assemble_list_2, verify_first_party_list, verify_first_party_list_2,
    verify_list, Installer, ListError, Reason, VersionPolicy,
};
use agora_adapters::registry::RegistryError;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{json, Value};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agent-list")
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
/// A key from a public, fixed seed: fake by construction.
fn key(seed: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
}
fn pubhex(k: &Ed25519KeyPair) -> String {
    hex(k.public_key().as_ref())
}
fn sign(k: &Ed25519KeyPair, payload: &str) -> String {
    let mut s = serde_json::to_string_pretty(
        &json!({"payload": payload, "sig": hex(k.sign(payload.as_bytes()).as_ref())}),
    )
    .unwrap();
    s.push('\n');
    s
}
fn payload(version: u64, revoked_second: bool) -> String {
    let agents: Value =
        serde_json::from_str(&fs::read_to_string(dir().join("fake-list-v1.agents.json")).unwrap())
            .unwrap();
    serde_json::to_string(&json!({
        "version": version, "expires_ms": 2_000_000_000_000_u64,
        "publishers": [
            {"id": "fake-official", "key": pubhex(&key(11))},
            {"id": "fake-second", "key": pubhex(&key(12)), "revoked": revoked_second},
        ],
        "agents": agents,
    }))
    .unwrap()
}

fn signed_fixture() -> String {
    let path = dir().join("fake-list-v1.signed.json");
    let want = sign(&key(1), &payload(7, false));
    if !path.exists() && std::env::var_os("AGORA_WRITE_FIXTURES").is_some() {
        fs::write(&path, &want).unwrap();
    }
    let got = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    // Ed25519 is deterministic: the stored file is exactly what the fixed seed signs now, so it cannot be stale.
    assert_eq!(got, want, "fixture differs from what its source signs");
    got
}

#[test]
fn the_fake_list_opens_and_every_kind_is_read() {
    let l = verify_list(&signed_fixture(), &pubhex(&key(1)), 1, 7).unwrap();
    assert_eq!(l.version, 7);
    let kinds: Vec<_> = l
        .names()
        .iter()
        .map(|n| l.offer(n).unwrap()[0].installer.kind())
        .collect();
    assert_eq!(
        kinds,
        [
            "npm-global",
            "binary-download",
            "binary-download",
            "package-manager",
            "vendor-script"
        ]
    );
    let goose = &l.offer("fake-goose").unwrap()[0];
    assert!(matches!(goose.policy, VersionPolicy::Range { .. }));
    let Installer::BinaryDownload { platforms } = &goose.installer else {
        panic!("not a binary download")
    };
    assert_eq!(platforms.len(), 2);
    assert!(l
        .without_manifest(&["fake-claude", "fake-goose"])
        .contains(&"fake-node"));
}

#[test]
fn the_fake_list_fails_under_the_wrong_root_an_old_version_and_a_revoked_publisher() {
    let s = signed_fixture();
    assert_eq!(
        verify_list(&s, &pubhex(&key(2)), 1, 0),
        Err(ListError::Signed(RegistryError::BadSignature))
    );
    assert_eq!(
        verify_list(&s, &pubhex(&key(1)), 1, 8),
        Err(ListError::Signed(RegistryError::Rollback {
            seen: 8,
            offered: 7
        }))
    );
    // A signed list where the second publisher is revoked: it opens, the revoked publisher's entry is not offered.
    let revoked = sign(&key(1), &payload(8, true));
    let l = verify_list(&revoked, &pubhex(&key(1)), 1, 7).unwrap();
    assert!(l.offer("fake-claude").is_ok());
    assert_eq!(
        l.offer("fake-script"),
        Err(ListError::Revoked("fake-second".into()))
    );
    // Bytes changed after signing.
    let tampered = s.replace("fake-claude", "fake-clauds");
    assert!(verify_list(&tampered, &pubhex(&key(1)), 1, 0).is_err());
}

/// The converter's draft for a binary distribution (ADR-0092) is the same `binary-download` installer: its platform names, URL, SHA-256
/// and `cmd` are accepted as they are, once the converter-only keys are dropped and the fields a review adds are filled in.
#[test]
fn converter_output_fits_the_entry_format_after_review() {
    let conv = dir().join("../registry/goose.package.json");
    let draft: Value = serde_json::from_str(&fs::read_to_string(conv).unwrap()).unwrap();
    let inst = draft["installers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "binary-download")
        .unwrap();
    let mut platforms = inst["platforms"].clone();
    for p in platforms.as_object_mut().unwrap().values_mut() {
        p.as_object_mut().unwrap().remove("env_names_not_copied");
    }
    let entry = json!({
        "name": "registry-goose", "display": draft["display"], "publisher": "fake-official",
        "changelog": "https://example.invalid/goose/changes",
        "homepage": draft["source"]["website"],
        "version_policy": "pin", "version": draft["source"]["version"],
        "provides": inst["provides"],
        "verify": {"args": ["--version"], "regex": "goose [0-9]+"},
        "installer": {"kind": "binary-download", "platforms": platforms},
    });
    let p = serde_json::to_string(&json!({
        "version": 1, "expires_ms": 2_000_000_000_000_u64,
        "publishers": [{"id": "fake-official", "key": pubhex(&key(11))}],
        "agents": [entry],
    }))
    .unwrap();
    let l = verify_list(&sign(&key(1), &p), &pubhex(&key(1)), 1, 0).unwrap();
    let Installer::BinaryDownload { platforms } = &l.offer("registry-goose").unwrap()[0].installer
    else {
        panic!("not a binary download")
    };
    assert_eq!(platforms.len(), 7);
    assert_eq!(platforms["linux-x86_64"].cmd.as_deref(), Some("./goose"));
}

// ---- M2.9 (ADR-0092 step 4): assembling the reviewed first-party list ----

fn fixture_entries() -> Vec<Value> {
    serde_json::from_str(&fs::read_to_string(dir().join("fake-list-v1.agents.json")).unwrap())
        .unwrap()
}

fn fixture_publishers() -> Vec<Value> {
    vec![
        json!({"id": "fake-second", "key": pubhex(&key(12)), "revoked": false}),
        json!({"id": "fake-official", "key": pubhex(&key(11))}),
    ]
}

/// The same reviewed entries give the same bytes on every run and in any order (no time read, everything sorted), and the payload,
/// once signed, is a list the node opens with every entry.
#[test]
fn the_assembled_list_is_the_same_bytes_every_time_and_a_node_opens_it() {
    let entries = fixture_entries();
    let first = assemble_list(7, 2_000_000_000_000, &fixture_publishers(), &entries).unwrap();
    let again = assemble_list(7, 2_000_000_000_000, &fixture_publishers(), &entries).unwrap();
    let mut reversed = entries.clone();
    reversed.reverse();
    let mut publishers = fixture_publishers();
    publishers.reverse();
    let shuffled = assemble_list(7, 2_000_000_000_000, &publishers, &reversed).unwrap();
    assert_eq!(first, again);
    assert_eq!(first, shuffled, "the order of the files changes nothing");
    assert!(first.ends_with("}\n"));
    let list = verify_list(&sign(&key(1), &first), &pubhex(&key(1)), 1_000, 0).unwrap();
    assert_eq!(list.names().len(), {
        let mut names: Vec<_> = entries
            .iter()
            .map(|e| e["name"].as_str().unwrap().to_string())
            .collect();
        names.sort();
        names.dedup();
        names.len()
    });
}

/// Nothing that is not installable as reviewed reaches the list: every converter draft committed under manifests/agents/registry/ is
/// refused as it is, and so is an entry with a platform that lost its `sha256`, npm without `integrity`, an unknown publisher, or the same
/// name and installer twice.
#[test]
fn an_entry_that_is_not_installable_as_reviewed_is_refused() {
    let registry =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents/registry");
    let mut drafts = 0;
    for f in fs::read_dir(&registry).unwrap().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".package.json") {
            continue;
        }
        drafts += 1;
        let draft: Value = serde_json::from_str(&fs::read_to_string(f.path()).unwrap()).unwrap();
        assert!(
            assemble_list(1, 2_000_000_000_000, &fixture_publishers(), &[draft]).is_err(),
            "the unreviewed draft {name} was accepted"
        );
    }
    assert!(drafts > 0, "no drafts found at {}", registry.display());
    let good = fixture_entries();
    let binary = good
        .iter()
        .find(|e| e["installer"]["kind"] == "binary-download")
        .unwrap()
        .clone();
    let npm = good
        .iter()
        .find(|e| e["installer"]["kind"] == "npm-global")
        .unwrap()
        .clone();
    let mut no_hash = binary.clone();
    let platform = no_hash["installer"]["platforms"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    no_hash["installer"]["platforms"][&platform]
        .as_object_mut()
        .unwrap()
        .remove("sha256");
    let mut no_integrity = npm.clone();
    no_integrity["installer"]
        .as_object_mut()
        .unwrap()
        .remove("integrity");
    let mut stranger = npm.clone();
    stranger["publisher"] = json!("nobody");
    for (what, entries) in [
        ("a platform without its sha256", vec![no_hash]),
        ("npm without integrity", vec![no_integrity]),
        ("an unknown publisher", vec![stranger]),
        ("the same name and installer twice", vec![npm.clone(), npm]),
    ] {
        assert!(
            assemble_list(1, 2_000_000_000_000, &fixture_publishers(), &entries).is_err(),
            "{what} was accepted"
        );
    }
}

/// The reviewed entries committed under manifests/agents/list/ assemble as they are (what `scripts/build-agent-list.sh` reads), so a
/// reviewed entry that a node would refuse fails here first.
#[test]
fn the_committed_reviewed_entries_assemble() {
    let reviewed = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents/list");
    let publishers: Vec<Value> =
        serde_json::from_str(&fs::read_to_string(reviewed.join("publishers.json")).unwrap())
            .unwrap();
    let mut entries = Vec::new();
    for f in fs::read_dir(&reviewed).unwrap().flatten() {
        if f.file_name().to_string_lossy().ends_with(".entry.json") {
            entries.push(
                serde_json::from_str::<Value>(&fs::read_to_string(f.path()).unwrap()).unwrap(),
            );
        }
    }
    assemble_list(1, 2_000_000_000_000, &publishers, &entries).unwrap();
}

/// t-6182: the first-party list's one publisher is `agora`, whose key is the release key's (docs/security/release-key.pub), the key that
/// signs the whole list; every reviewed entry names a kind a committed manifest has, so nothing offered is an agent the node cannot run;
/// and each reviewed entry is offered on the platform keys Agora names (`agora_platform::platform_key`'s forms).
#[test]
fn the_reviewed_entries_are_the_release_keys_and_name_a_manifest_kind() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let reviewed = root.join("manifests/agents/list");
    let publishers: Vec<Value> =
        serde_json::from_str(&fs::read_to_string(reviewed.join("publishers.json")).unwrap())
            .unwrap();
    let release = agora_protocol::sshsig::PublicKey::parse(
        &fs::read_to_string(root.join("docs/security/release-key.pub")).unwrap(),
    )
    .unwrap();
    let blob = release.blob();
    let release_hex = hex(&blob[blob.len() - 32..]);
    assert_eq!(
        publishers,
        vec![json!({"id": "agora", "key": release_hex, "revoked": false})]
    );
    let mut entries = Vec::new();
    for f in fs::read_dir(&reviewed).unwrap().flatten() {
        if f.file_name().to_string_lossy().ends_with(".entry.json") {
            entries.push(
                serde_json::from_str::<Value>(&fs::read_to_string(f.path()).unwrap()).unwrap(),
            );
        }
    }
    let payload = assemble_list(1, 2_000_000_000_000, &publishers, &entries).unwrap();
    let list = verify_list(&sign(&key(1), &payload), &pubhex(&key(1)), 1, 0).unwrap();
    let mut kinds = Vec::new();
    for f in fs::read_dir(root.join("manifests/agents"))
        .unwrap()
        .flatten()
    {
        if f.file_name().to_string_lossy().ends_with(".toml") {
            let m: toml::Table = fs::read_to_string(f.path()).unwrap().parse().unwrap();
            kinds.push(m["kind"].as_str().unwrap().to_string());
        }
    }
    let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
    assert!(
        list.without_manifest(&kinds).is_empty(),
        "{:?}",
        list.without_manifest(&kinds)
    );
    let known = [
        "linux-x86_64",
        "linux-aarch64",
        "linux-x86_64-musl",
        "linux-aarch64-musl",
        "darwin-x86_64",
        "darwin-aarch64",
        "windows-x86_64",
        "windows-aarch64",
    ];
    for name in list.names() {
        for p in list.offer(name).unwrap() {
            if let Installer::BinaryDownload { platforms } = &p.installer {
                assert!(!platforms.is_empty(), "{name}");
                for key in platforms.keys() {
                    assert!(known.contains(&key.as_str()), "{name}: {key}");
                }
            }
        }
    }
}

// ---- ADR-0142 Amendment B: the first-party list, signed by the release key under its own namespace ----

/// The ssh-ed25519 public key of `k`, as a release key file holds it.
fn public_of(k: &Ed25519KeyPair) -> agora_protocol::sshsig::PublicKey {
    use agora_protocol::sshsig;
    let mut blob = Vec::new();
    for part in [sshsig::KEY_TYPE.as_bytes(), k.public_key().as_ref()] {
        blob.extend_from_slice(&(part.len() as u32).to_be_bytes());
        blob.extend_from_slice(part);
    }
    let text = format!(
        "agora-release {} {}",
        sshsig::KEY_TYPE,
        sshsig::base64_encode(&blob)
    );
    sshsig::PublicKey::parse(&text).unwrap()
}

/// A release key from a public, fixed seed (fake by construction) and its public half.
fn release_key(seed: u8) -> (Ed25519KeyPair, agora_protocol::sshsig::PublicKey) {
    let k = key(seed);
    let public = public_of(&k);
    (k, public)
}

/// An armoured SSHSIG of `message` under `namespace` (sha512, as `ssh-keygen -Y sign` makes it).
fn sshsign(k: &Ed25519KeyPair, namespace: &str, message: &[u8]) -> String {
    use agora_protocol::sshsig;
    let data = sshsig::signed_data(namespace, b"", b"sha512", &sshsig::sha512(message));
    sshsig::armour(&public_of(k).blob(), namespace, k.sign(&data).as_ref())
}

const NS: &str = agora_protocol::release::AGENT_LIST_NAMESPACE;

/// The release step's two files for a FAKE first-party list (`fake-first-party-v1.json` and its `.sig`, made from fixed seeds):
/// the payload exactly as `assemble_list` writes it, and its SSHSIG. Ed25519 is deterministic, so they cannot go stale.
fn first_party_fixture() -> (String, String) {
    let payload = assemble_list(
        7,
        2_000_000_000_000,
        &fixture_publishers(),
        &fixture_entries(),
    )
    .unwrap();
    let sig = sshsign(&key(21), NS, payload.as_bytes());
    for (name, want) in [
        ("fake-first-party-v1.json", &payload),
        ("fake-first-party-v1.json.sig", &sig),
    ] {
        let path = dir().join(name);
        if !path.exists() && std::env::var_os("AGORA_WRITE_FIXTURES").is_some() {
            fs::write(&path, want).unwrap();
        }
        let got = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        assert_eq!(&got, want, "{name} differs from what its source makes");
    }
    (payload, sig)
}

#[test]
fn the_first_party_list_opens_only_under_the_release_key_and_its_namespace() {
    let (payload, sig) = first_party_fixture();
    let (_, release) = release_key(21);
    let list = verify_first_party_list(&payload, &sig, &release, 1_000, 0).unwrap();
    assert_eq!(list.version, 7);
    assert_eq!(list.names().len(), fixture_entries().len());
    let bad = |r: Result<_, ListError>| match r {
        Err(ListError::Signed(e)) => e,
        other => panic!("expected a refused signature, got {other:?}"),
    };
    // Another key, another namespace (a manifest's, a file's), other bytes: never a list signature.
    let (_, other) = release_key(22);
    assert_eq!(
        bad(verify_first_party_list(&payload, &sig, &other, 1_000, 0)),
        RegistryError::BadSignature
    );
    for ns in ["agora-release-manifest", "file", "agora-plugin-catalog"] {
        let s = sshsign(&key(21), ns, payload.as_bytes());
        assert_eq!(
            bad(verify_first_party_list(&payload, &s, &release, 1_000, 0)),
            RegistryError::BadSignature,
            "{ns}"
        );
    }
    let changed = payload.replacen("\"version\": 7", "\"version\": 8", 1);
    assert_ne!(changed, payload);
    assert_eq!(
        bad(verify_first_party_list(&changed, &sig, &release, 1_000, 0)),
        RegistryError::BadSignature
    );
    assert_eq!(
        bad(verify_first_party_list(&payload, "", &release, 1_000, 0)),
        RegistryError::BadSignature
    );
    // The owner list's envelope is not a first-party payload, even signed under the right namespace.
    let envelope = sign(&key(1), &payload);
    let s = sshsign(&key(21), NS, envelope.as_bytes());
    assert_eq!(
        bad(verify_first_party_list(&envelope, &s, &release, 1_000, 0)),
        RegistryError::Malformed
    );
    // Expired at its expiry, and below the version this machine took: refused.
    assert_eq!(
        bad(verify_first_party_list(
            &payload,
            &sig,
            &release,
            2_000_000_000_000,
            0
        )),
        RegistryError::Expired
    );
    assert_eq!(
        bad(verify_first_party_list(&payload, &sig, &release, 1_000, 8)),
        RegistryError::Rollback {
            seen: 8,
            offered: 7
        }
    );
    assert!(
        verify_first_party_list(&payload, &sig, &release, 1_000, 7).is_ok(),
        "the same version again"
    );
    // Larger than a list may be: refused before the signature is looked at.
    let huge = " ".repeat(agora_adapters::agent_packages::MAX_LIST_BYTES + 1);
    assert!(matches!(
        verify_first_party_list(&huge, &sig, &release, 1_000, 0),
        Err(ListError::TooLarge)
    ));
}

/// A well-signed first-party list with a bad entry is refused whole, as the owner's own list is.
#[test]
fn a_signed_first_party_list_with_a_bad_entry_is_refused() {
    let mut entries = fixture_entries();
    entries[0]["version"] = json!("latest");
    let payload = serde_json::to_string(&json!({
        "version": 7, "expires_ms": 2_000_000_000_000_u64,
        "publishers": fixture_publishers(), "agents": entries,
    }))
    .unwrap();
    let (_, release) = release_key(21);
    let sig = sshsign(&key(21), NS, payload.as_bytes());
    assert!(matches!(
        verify_first_party_list(&payload, &sig, &release, 1_000, 0),
        Err(ListError::Entry { .. })
    ));
}

/// ADR-0142 Amendment C: a tree entry for Codex, as a reviewed entry would be written (FAKE hashes and URLs).
fn codex_tree() -> Value {
    json!({
        "name": "codex", "display": "Codex",
        "changelog": "https://example.invalid/codex/changes", "homepage": "https://example.invalid/codex",
        "publisher": "fake-official", "version_policy": "pin", "version": "0.175.0",
        "provides": ["codex"], "verify": {"args": ["--version"], "regex": "^codex-cli [0-9]+"},
        "installer": {"kind": "archive-tree", "platforms": {
            "linux-x86_64-musl": {
                "url": "https://example.invalid/codex-0.175.0-linux-x64.tar.gz", "sha256": "b".repeat(64),
                "root": "package/vendor/x86_64-unknown-linux-musl", "entrypoint": "bin/codex",
                "files": [{"path": "bin/codex", "exec": true}, {"path": "codex-path/rg", "exec": true},
                          {"path": "codex-package.json"}]},
            "windows-x86_64": {
                "url": "https://example.invalid/codex-0.175.0-win-x64.tar.gz", "sha256": "c".repeat(64),
                "root": "package/vendor/x86_64-pc-windows-msvc", "entrypoint": "bin/codex.exe",
                "files": [{"path": "bin/codex.exe", "exec": true}]}}}
    })
}

const NS2: &str = agora_protocol::release::AGENT_LIST_2_NAMESPACE;

/// ADR-0142 Amendment C: the second list is the first's entries plus the trees, `"format": 2`, under its own namespace. Neither list's
/// signature, nor its payload, passes for the other's.
#[test]
fn the_second_list_holds_trees_and_never_passes_for_the_first() {
    let mut entries = fixture_entries();
    entries.push(codex_tree());
    let two = assemble_list_2(7, 2_000_000_000_000, &fixture_publishers(), &entries).unwrap();
    assert!(two.contains("\"format\": 2"));
    let (_, release) = release_key(21);
    let sig2 = sshsign(&key(21), NS2, two.as_bytes());
    let list = verify_first_party_list_2(&two, &sig2, &release, 1_000, 0).unwrap();
    let codex = &list.offer("codex").unwrap()[0];
    let Installer::ArchiveTree { platforms } = &codex.installer else {
        panic!("not a tree");
    };
    let linux = &platforms["linux-x86_64-musl"];
    assert_eq!(
        (
            linux.root.as_str(),
            linux.entrypoint.as_str(),
            linux.files.len()
        ),
        ("package/vendor/x86_64-unknown-linux-musl", "bin/codex", 3)
    );
    assert_eq!(list.names().len(), fixture_entries().len() + 1);
    let malformed = |r: Result<_, ListError>| {
        matches!(
            r,
            Err(ListError::Signed(
                RegistryError::Malformed | RegistryError::BadSignature
            ))
        )
    };
    // The second list's payload signed under the first's namespace, and the first's read as the second: refused.
    let sig_as_one = sshsign(&key(21), NS, two.as_bytes());
    assert!(malformed(verify_first_party_list(
        &two,
        &sig_as_one,
        &release,
        1_000,
        0
    )));
    assert!(malformed(verify_first_party_list(
        &two, &sig2, &release, 1_000, 0
    )));
    let (one, sig1) = first_party_fixture();
    let one_as_two = sshsign(&key(21), NS2, one.as_bytes());
    assert!(malformed(verify_first_party_list_2(
        &one,
        &one_as_two,
        &release,
        1_000,
        0
    )));
    assert!(malformed(verify_first_party_list_2(
        &one, &sig1, &release, 1_000, 0
    )));
    // A tree in the first format is a kind that format does not have.
    assert!(assemble_list(7, 2_000_000_000_000, &fixture_publishers(), &[codex_tree()]).is_err());
}

/// A format-2 reader skips an entry of a kind it does not know (listed as not offered here) and still refuses a malformed entry of a
/// kind it knows, so a later kind needs no third file.
#[test]
fn a_format_2_reader_skips_an_unknown_kind_and_refuses_a_bad_known_one() {
    let mut later = codex_tree();
    later["name"] = json!("later-agent");
    later["installer"] = json!({"kind": "flatpak", "ref": "org.example.Later"});
    let mut entries = fixture_entries();
    entries.push(codex_tree());
    let raw = |agents: Vec<Value>| {
        let mut p: Value = serde_json::from_str(
            &assemble_list_2(7, 2_000_000_000_000, &fixture_publishers(), &entries).unwrap(),
        )
        .unwrap();
        p["agents"] = Value::Array(agents);
        p.to_string()
    };
    let (_, release) = release_key(21);
    let mut with_later = entries.clone();
    with_later.push(later);
    let text = raw(with_later);
    let list = verify_first_party_list_2(
        &text,
        &sshsign(&key(21), NS2, text.as_bytes()),
        &release,
        1_000,
        0,
    )
    .unwrap();
    assert_eq!(
        list.skipped(),
        [("later-agent".to_string(), "flatpak".to_string())]
    );
    assert_eq!(
        list.offer("later-agent"),
        Err(ListError::NotOffered("later-agent".into()))
    );
    let mut bad = codex_tree();
    bad["installer"]["platforms"]["linux-x86_64-musl"]["root"] = json!("../escape");
    let mut with_bad = fixture_entries();
    with_bad.push(bad);
    let text = raw(with_bad);
    assert!(matches!(
        verify_first_party_list_2(
            &text,
            &sshsign(&key(21), NS2, text.as_bytes()),
            &release,
            1_000,
            0
        ),
        Err(ListError::Entry {
            reason: Reason::BadCommand,
            ..
        })
    ));
}

/// ADR-0142 Amendment C decision 1: each rule of a tree, refused alone.
#[test]
fn a_trees_rules_each_refuse_the_entry() {
    let refused = |f: &dyn Fn(&mut Value)| -> Option<Reason> {
        let mut e = codex_tree();
        f(&mut e["installer"]["platforms"]["linux-x86_64-musl"]);
        let mut entries = fixture_entries();
        entries.push(e);
        match assemble_list_2(7, 2_000_000_000_000, &fixture_publishers(), &entries) {
            Err(ListError::Entry { reason, .. }) => Some(reason),
            Ok(_) => None,
            Err(other) => panic!("{other:?}"),
        }
    };
    let files = |v: Value| move |p: &mut Value| p["files"] = v.clone();
    assert_eq!(refused(&|_| {}), None, "the good tree");
    assert_eq!(
        refused(&files(json!([]))),
        Some(Reason::MissingField),
        "no file"
    );
    let many: Vec<Value> = (0..257).map(|i| json!({"path": format!("f{i}")})).collect();
    assert!(refused(&files(Value::Array(many))).is_some(), "257 files");
    for bad in ["../x", "/abs/x", "c:x", "a\\b", "-x", "a b"] {
        let f = files(json!([{"path": "bin/codex", "exec": true}, {"path": bad}]));
        assert_eq!(refused(&f), Some(Reason::BadCommand), "{bad}");
    }
    let deep = format!("{}codex", "d/".repeat(17));
    assert_eq!(
        refused(&|p| {
            p["files"] = json!([{"path": "bin/codex", "exec": true}, {"path": deep.clone()}]);
        }),
        Some(Reason::BadCommand),
        "17 folders deep"
    );
    // Unique even with case folded, and never a file where another's folder is.
    for clash in [["bin/codex", "BIN/Codex"], ["bin/codex", "bin/codex/x"]] {
        let f = files(json!([{"path": clash[0], "exec": true}, {"path": clash[1]}]));
        assert_eq!(refused(&f), Some(Reason::BadCommand), "{clash:?}");
    }
    // The entrypoint: listed, exec, and named as the entry's one `provides`.
    assert_eq!(
        refused(&|p| p["entrypoint"] = json!("bin/other")),
        Some(Reason::BadCommand)
    );
    assert_eq!(
        refused(&files(json!([{"path": "bin/codex"}]))),
        Some(Reason::BadCommand),
        "not exec"
    );
    assert_eq!(
        refused(&|p| {
            p["files"] = json!([{"path": "bin/rg", "exec": true}]);
            p["entrypoint"] = json!("bin/rg");
        }),
        Some(Reason::BadCommand),
        "not the provides name"
    );
    assert_eq!(
        refused(&|p| p["url"] = json!("https://example.invalid/codex.zip")),
        Some(Reason::BadUrl),
        ".tar.gz only"
    );
    assert_eq!(
        refused(&|p| p["sha256"] = json!("nope")),
        Some(Reason::BadHash)
    );
    assert_eq!(
        refused(&|p| p["extra"] = json!(1)),
        Some(Reason::UnknownField)
    );
}
