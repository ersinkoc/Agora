#![allow(clippy::unwrap_used)]
//! ADR-0117 Amendment A (step 6, S1): the signed detection-rule list. Lists here are signed at run time by keys made from fixed public
//! seeds (fake by construction, as `agent_packages.rs`'s first-party list), under the list's namespace or, to be refused, another.

use agora_adapters::manifest::{Manifest, ManifestError, ENGINE_VERSION};
use agora_adapters::rules_update::{
    apply, apply_for_replay, assemble_rules_list, verify_rules_list, AssembleError, EntryError,
    ListError, RulesEntry, MAX_AHEAD_MS, MAX_KINDS, MAX_RULES_LIST_BYTES,
};
use agora_protocol::release::RULES_LIST_NAMESPACE as NS;
use agora_protocol::sshsig::{self, PublicKey};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{json, Value};

/// A key from a public, fixed seed: fake by construction.
fn key(seed: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
}

/// The ssh-ed25519 public key of `k`, as a release key file holds it.
fn public_of(k: &Ed25519KeyPair) -> PublicKey {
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
    PublicKey::parse(&text).unwrap()
}

/// An armoured SSHSIG of `message` under `namespace` (sha512, as `ssh-keygen -Y sign` makes it).
fn sshsign(k: &Ed25519KeyPair, namespace: &str, message: &[u8]) -> String {
    let data = sshsig::signed_data(namespace, b"", b"sha512", &sshsig::sha512(message));
    sshsig::armour(&public_of(k).blob(), namespace, k.sign(&data).as_ref())
}

const NOW: u64 = 1_800_000_000_000;
const DAY: u64 = 24 * 60 * 60 * 1000;

fn shipped_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests/agents")
}

fn shipped(kind: &str) -> String {
    std::fs::read_to_string(shipped_dir().join(format!("{kind}.toml"))).unwrap()
}

/// Every built-in manifest's text (`manifests/agents/*.toml`, not the registry's).
fn every_shipped() -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = std::fs::read_dir(shipped_dir())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            )
        })
        .collect();
    all.sort();
    all
}

/// The shipped manifest's own rule sections, as an entry's `rules_toml` would carry them.
fn own_rules(base: &str) -> String {
    let table: toml::Table = base.parse().unwrap();
    let mut rules = toml::Table::new();
    for k in ["detection", "anchor", "rules"] {
        if let Some(v) = table.get(k) {
            rules.insert(k.into(), v.clone());
        }
    }
    toml::to_string(&rules).unwrap()
}

fn entry(kind: &str, version: &str, min_engine: u32, rules_toml: &str) -> Value {
    json!({ "kind": kind, "manifest_version": version, "min_engine": min_engine, "rules_toml": rules_toml })
}

fn payload(version: u64, kinds: Vec<Value>) -> String {
    serde_json::to_string_pretty(
        &json!({ "version": version, "expires_ms": NOW + 180 * DAY, "kinds": kinds }),
    )
    .unwrap()
}

fn signed(p: &str) -> String {
    sshsign(&key(31), NS, p.as_bytes())
}

fn release() -> PublicKey {
    public_of(&key(31))
}

fn err(r: Result<agora_adapters::rules_update::RulesList, ListError>) -> ListError {
    r.unwrap_err()
}

#[test]
fn a_list_opens_only_under_the_release_key_and_its_own_namespace() {
    let p = payload(NOW, vec![entry("claude-code", "9999.1.1", 9, "")]);
    let sig = signed(&p);
    let list = verify_rules_list(&p, &sig, &release(), NOW, 0).unwrap();
    assert_eq!(list.version, NOW);
    assert_eq!(list.entries.len(), 1);
    assert_eq!(
        list.entry("claude-code").unwrap().manifest_version,
        "9999.1.1"
    );
    assert!(list.entry("codex").is_none());
    // Another key, another use's namespace, other bytes, no signature: never a rule list's signature.
    assert_eq!(
        err(verify_rules_list(&p, &sig, &public_of(&key(32)), NOW, 0)),
        ListError::BadSignature
    );
    for ns in [
        agora_protocol::release::AGENT_LIST_NAMESPACE,
        "agora-release-manifest",
        "file",
        "agora-plugin-catalog",
    ] {
        let s = sshsign(&key(31), ns, p.as_bytes());
        assert_eq!(
            err(verify_rules_list(&p, &s, &release(), NOW, 0)),
            ListError::BadSignature,
            "{ns}"
        );
    }
    let changed = p.replacen("9999.1.1", "9999.1.2", 1);
    assert_eq!(
        err(verify_rules_list(&changed, &sig, &release(), NOW, 0)),
        ListError::BadSignature
    );
    assert_eq!(
        err(verify_rules_list(&p, "", &release(), NOW, 0)),
        ListError::BadSignature
    );
    // Too large: refused before the signature is looked at.
    let huge = " ".repeat(MAX_RULES_LIST_BYTES + 1);
    assert_eq!(
        err(verify_rules_list(&huge, &sig, &release(), NOW, 0)),
        ListError::TooLarge
    );
}

#[test]
fn a_list_is_refused_when_expired_older_than_the_record_or_dated_ahead() {
    let p = payload(NOW, vec![]);
    let sig = signed(&p);
    assert_eq!(
        err(verify_rules_list(&p, &sig, &release(), NOW + 180 * DAY, 0)),
        ListError::Expired
    );
    assert_eq!(
        err(verify_rules_list(&p, &sig, &release(), NOW, NOW + 1)),
        ListError::Rollback {
            seen: NOW + 1,
            offered: NOW
        }
    );
    assert!(
        verify_rules_list(&p, &sig, &release(), NOW, NOW).is_ok(),
        "the same version again"
    );
    // Dated more than a day ahead of this machine's clock: it could move the record past every later list.
    let ahead = NOW - MAX_AHEAD_MS - 1;
    assert_eq!(
        err(verify_rules_list(&p, &sig, &release(), ahead, 0)),
        ListError::Future { version: NOW }
    );
    assert!(verify_rules_list(&p, &sig, &release(), NOW - MAX_AHEAD_MS, 0).is_ok());
}

#[test]
fn a_list_of_another_shape_is_refused_whole() {
    let open = |p: &str| verify_rules_list(p, &signed(p), &release(), NOW, 0);
    let ok = entry("claude-code", "9999.1.1", 9, "");
    // An unknown field, at the top or in an entry.
    let mut top = json!({ "version": NOW, "expires_ms": NOW + DAY, "kinds": [ok.clone()] });
    top["extra"] = json!(1);
    assert_eq!(err(open(&top.to_string())), ListError::Malformed);
    let mut e = ok.clone();
    e["process"] = json!("sh");
    assert_eq!(err(open(&payload(NOW, vec![e]))), ListError::Malformed);
    // A field given twice: two readers must never see two different lists.
    let twice = format!(
        r#"{{"version": {NOW}, "version": {}, "expires_ms": {}, "kinds": []}}"#,
        NOW + 1,
        NOW + DAY
    );
    assert_eq!(err(open(&twice)), ListError::Malformed);
    let twice_in_entry = format!(
        r#"{{"version": {NOW}, "expires_ms": {}, "kinds": [{{"kind": "codex", "kind": "claude-code", "manifest_version": "1", "min_engine": 1, "rules_toml": ""}}]}}"#,
        NOW + DAY
    );
    assert_eq!(err(open(&twice_in_entry)), ListError::Malformed);
    // A kind named twice, a kind that is not a name, a version that is not dotted numbers.
    assert_eq!(
        err(open(&payload(NOW, vec![ok.clone(), ok.clone()]))),
        ListError::Malformed
    );
    for (kind, version) in [
        ("Claude", "1.0"),
        ("../x", "1.0"),
        ("claude-code", "1.0-beta"),
        ("claude-code", ""),
        ("claude-code", "1..0"),
        ("claude-code", "1.2.3.4.5.6.7.8.9"),
    ] {
        assert_eq!(
            err(open(&payload(NOW, vec![entry(kind, version, 9, "")]))),
            ListError::Malformed,
            "{kind} {version}"
        );
    }
    // More kinds than a list may hold.
    let many = (0..=MAX_KINDS)
        .map(|i| entry(&format!("kind-{i}"), "1.0", 9, ""))
        .collect();
    assert_eq!(err(open(&payload(NOW, many))), ListError::TooLarge);
}

#[test]
fn an_entry_replaces_only_the_rule_sections_of_an_older_built_in_manifest() {
    for kind in ["claude-code", "codex"] {
        let text = shipped(kind);
        let base = Manifest::parse(&text).unwrap();
        // One more rule, a lower-priority blocked one, beside the shipped ones.
        let rules = format!(
            "{}\n[[rules]]\nid = \"update_probe\"\nstate = \"blocked\"\npriority = 1\nregion = \"bottom_non_empty_lines(3)\"\nall = [{{ contains = \"probe from the update\" }}]\n",
            own_rules(&text)
        );
        let e = RulesEntry {
            kind: kind.into(),
            manifest_version: "9999.1.1".into(),
            min_engine: 1,
            rules_toml: rules,
        };
        let m = apply(&text, &e).unwrap();
        assert_eq!(m.version, "9999.1.1");
        assert_eq!(m.min_engine, base.min_engine, "the larger of the two");
        assert_eq!(m.rules.len(), base.rules.len() + 1);
        assert_eq!(m.rules.last().unwrap().id, "update_probe");
        assert_eq!(m.detection, base.detection);
        assert_eq!(m.anchor, base.anchor);
        // Everything else is the built-in manifest's.
        let mut expected = base.clone();
        expected.version = m.version.clone();
        expected.rules = m.rules.clone();
        assert_eq!(m, expected, "{kind}");
    }
}

/// Every built-in manifest, laid over with its own rule sections, is itself again but for its version: the TOML round trip drops
/// or changes nothing any shipped manifest uses.
#[test]
fn every_built_in_manifest_with_its_own_rules_is_unchanged_but_its_version() {
    let all = every_shipped();
    assert!(
        all.len() >= 6,
        "{:?}",
        all.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    for (name, text) in all {
        let base = Manifest::parse(&text).unwrap();
        let e = RulesEntry {
            kind: base.kind.clone(),
            manifest_version: "9999.1.1".into(),
            min_engine: 1,
            rules_toml: own_rules(&text),
        };
        let m = apply(&text, &e).unwrap_or_else(|err| panic!("{name}: {err:?}"));
        let mut expected = base.clone();
        expected.version = "9999.1.1".into();
        assert_eq!(m, expected, "{name}");
    }
}

#[test]
fn an_entry_that_is_not_newer_or_not_for_this_engine_or_kind_is_not_applied() {
    let text = shipped("claude-code");
    let base = Manifest::parse(&text).unwrap();
    let rules = own_rules(&text);
    let e = |version: &str, min_engine: u32| RulesEntry {
        kind: "claude-code".into(),
        manifest_version: version.into(),
        min_engine,
        rules_toml: rules.clone(),
    };
    assert_eq!(
        apply(&text, &e(&base.version, 1)),
        Err(EntryError::NotNewer)
    );
    assert_eq!(apply(&text, &e("2000.1.1", 1)), Err(EntryError::NotNewer));
    assert_eq!(
        apply(&text, &e("9999.1.1", ENGINE_VERSION + 1)),
        Err(EntryError::EngineTooOld {
            required: ENGINE_VERSION + 1
        })
    );
    let mut other = e("9999.1.1", 1);
    other.kind = "codex".into();
    assert_eq!(apply(&text, &other), Err(EntryError::OtherKind));
    // A higher entry engine is kept.
    let m = apply(&text, &e("9999.1.1", ENGINE_VERSION)).unwrap();
    assert_eq!(m.min_engine, ENGINE_VERSION);
}

#[test]
fn an_entry_never_touches_what_starts_a_program_writes_a_file_or_types() {
    let text = shipped("claude-code");
    let rules = own_rules(&text);
    let e = |extra: &str| RulesEntry {
        kind: "claude-code".into(),
        manifest_version: "9999.1.1".into(),
        min_engine: 1,
        rules_toml: format!("{extra}\n{rules}"),
    };
    for (extra, section) in [
        ("input_box = \"x\"", "input_box"),
        ("[process]\ncommand = \"sh\"", "process"),
        ("[[ready]]\nid = \"r\"", "ready"),
        ("[[typed]]\nid = \"t\"", "typed"),
        ("[hooks]", "hooks"),
        ("[mcp]", "mcp"),
        ("[sandbox]", "sandbox"),
        ("[accounts]", "accounts"),
        ("[usage]", "usage"),
        ("version = \"9999.9.9\"", "version"),
        ("min_engine = 1", "min_engine"),
        ("kind = \"shell\"", "kind"),
    ] {
        assert_eq!(
            apply(&text, &e(extra)),
            Err(EntryError::NotRuleSection(section.into())),
            "{section}"
        );
    }
    assert_eq!(apply(&text, &e("[[rules")), Err(EntryError::Toml));
    // Rules that are not a valid manifest's: refused as the manifest would be.
    let bad = RulesEntry {
        kind: "claude-code".into(),
        manifest_version: "9999.1.1".into(),
        min_engine: 1,
        rules_toml: "[[rules]]\nid = \"x\"\nstate = \"blocked\"\npriority = 1\nregion = \"bottom_non_empty_lines(3)\"\nall = [{ regex = \"(\" }]\n".into(),
    };
    assert!(
        matches!(apply(&text, &bad), Err(EntryError::Invalid(_))),
        "{:?}",
        apply(&text, &bad)
    );
    let unknown = RulesEntry {
        rules_toml: "[[rules]]\nid = \"x\"\nstate = \"blocked\"\npriority = 1\nnot_a_field = 2\n"
            .into(),
        ..bad
    };
    assert!(matches!(
        apply(&text, &unknown),
        Err(EntryError::Invalid(ManifestError::Parse(_)))
    ));
}

// ---- S2: the node keeps a list it was handed (`agent_install::keep_rules_list`) ------------------------------------------

/// A fresh `<AGORA_HOME>` for one test, removed when dropped.
struct Home(std::path::PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let p = std::env::temp_dir().join(format!("agora-rules-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Home(p)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_kept_list_opens_again_and_only_a_newer_one_replaces_it() {
    use agora_adapters::agent_install::{keep_rules_list, kept_rules_list};
    let home = Home::new("keep");
    let none = kept_rules_list(&home.0, &release(), NOW).unwrap_err();
    assert_eq!(none.detail, "no_list");

    let p10 = payload(NOW - 10 * DAY, vec![]);
    let p20 = payload(NOW - 5 * DAY, vec![]);
    assert_eq!(
        keep_rules_list(&home.0, &p20, &signed(&p20), &release(), NOW)
            .unwrap()
            .version,
        NOW - 5 * DAY
    );
    assert_eq!(
        kept_rules_list(&home.0, &release(), NOW).unwrap().version,
        NOW - 5 * DAY
    );
    // An older list is refused against the record and the kept one stays.
    let older = keep_rules_list(&home.0, &p10, &signed(&p10), &release(), NOW).unwrap_err();
    assert_eq!(older.detail, "rollback");
    assert_eq!(
        kept_rules_list(&home.0, &release(), NOW).unwrap().version,
        NOW - 5 * DAY
    );
    // The same list again is kept (it is the record's version).
    keep_rules_list(&home.0, &p20, &signed(&p20), &release(), NOW).unwrap();

    // The file is private on Unix, and an expired kept list no longer opens.
    #[cfg(unix)]
    {
        use agora_adapters::agent_install::rules_list_path;
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(rules_list_path(&home.0))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "the kept list is the owner's only");
    }
    let expired = kept_rules_list(&home.0, &release(), NOW + 200 * DAY).unwrap_err();
    assert_eq!(expired.detail, "expired");
}

#[test]
fn a_list_that_does_not_open_is_never_kept_and_leaves_the_kept_one() {
    use agora_adapters::agent_install::{keep_rules_list, kept_rules_list, rules_list_path};
    use agora_protocol::release::AGENT_LIST_NAMESPACE;
    let home = Home::new("refuse");
    let p = payload(NOW - DAY, vec![]);
    // Another key, another namespace, a changed payload: nothing is written.
    for (payload, sig, code) in [
        (p.clone(), sshsign(&key(32), NS, p.as_bytes()), "signature"),
        (
            p.clone(),
            sshsign(&key(31), AGENT_LIST_NAMESPACE, p.as_bytes()),
            "signature",
        ),
        (format!("{p} "), signed(&p), "signature"),
    ] {
        let e = keep_rules_list(&home.0, &payload, &sig, &release(), NOW).unwrap_err();
        assert_eq!(e.detail, code);
        assert!(std::fs::symlink_metadata(rules_list_path(&home.0)).is_err());
    }
    keep_rules_list(&home.0, &p, &signed(&p), &release(), NOW).unwrap();
    let ahead = payload(NOW + 2 * DAY, vec![]);
    let e = keep_rules_list(&home.0, &ahead, &signed(&ahead), &release(), NOW).unwrap_err();
    assert_eq!(e.detail, "future");
    assert_eq!(
        kept_rules_list(&home.0, &release(), NOW).unwrap().version,
        NOW - DAY
    );
}

#[test]
fn a_kept_list_is_checked_again_and_its_record_refuses_one_put_back() {
    use agora_adapters::agent_install::{
        keep_rules_list, kept_rules_list, rules_list_path, rules_list_state_path,
    };
    let home = Home::new("record");
    let old = payload(NOW - 10 * DAY, vec![]);
    let new = payload(NOW - DAY, vec![]);
    keep_rules_list(&home.0, &old, &signed(&old), &release(), NOW).unwrap();
    let kept_old = std::fs::read(rules_list_path(&home.0)).unwrap();
    keep_rules_list(&home.0, &new, &signed(&new), &release(), NOW).unwrap();
    // The older file put back in place does not open: the record moved past it.
    std::fs::write(rules_list_path(&home.0), &kept_old).unwrap();
    let e = kept_rules_list(&home.0, &release(), NOW).unwrap_err();
    assert_eq!(e.detail, "rollback");
    // A record that cannot be read refuses every list (#923), never reads as 0.
    std::fs::write(rules_list_state_path(&home.0), b"not a record").unwrap();
    let e = kept_rules_list(&home.0, &release(), NOW).unwrap_err();
    assert_eq!(e.detail, "list_state_unreadable");
    let e = keep_rules_list(&home.0, &new, &signed(&new), &release(), NOW).unwrap_err();
    assert_eq!(e.detail, "list_state_unreadable");
    // The first-party agent list's record is its own: the rule list's never holds it back.
    assert!(
        std::fs::symlink_metadata(agora_adapters::agent_install::first_party_state_path(
            &home.0
        ))
        .is_err()
    );
}

// ---- S3: the release side.

/// The texts of every built-in manifest, in file order.
fn shipped_texts(all: &[(String, String)]) -> Vec<&str> {
    all.iter().map(|(_, t)| t.as_str()).collect()
}

#[test]
fn the_assembled_list_opens_on_a_node_and_holds_each_shipped_kinds_own_rules() {
    let all = every_shipped();
    let payload = assemble_rules_list(NOW, NOW + 180 * DAY, &shipped_texts(&all)).unwrap();
    // The same manifests, the same bytes: a second person can make it again and compare before signing.
    assert_eq!(
        payload,
        assemble_rules_list(NOW, NOW + 180 * DAY, &shipped_texts(&all)).unwrap()
    );
    let k = key(1);
    let list = verify_rules_list(
        &payload,
        &sshsign(&k, NS, payload.as_bytes()),
        &public_of(&k),
        NOW,
        0,
    )
    .unwrap();
    assert_eq!((list.version, list.expires_ms), (NOW, NOW + 180 * DAY));
    let kinds: Vec<&str> = list.entries.iter().map(|e| e.kind.as_str()).collect();
    let mut sorted = kinds.clone();
    sorted.sort_unstable();
    assert_eq!(kinds, sorted, "kinds sorted");
    let mut with_rules = 0;
    for (_, text) in &all {
        let manifest = Manifest::parse(text).unwrap();
        let Some(entry) = list.entry(&manifest.kind) else {
            assert!(
                manifest.rules.is_empty()
                    && manifest.detection.is_none()
                    && manifest.anchor.is_empty()
            );
            continue;
        };
        with_rules += 1;
        assert_eq!(entry.manifest_version, manifest.version);
        assert_eq!(entry.min_engine, manifest.min_engine);
        assert_eq!(
            entry.rules_toml.parse::<toml::Table>().unwrap(),
            own_rules(text).parse::<toml::Table>().unwrap()
        );
        // On a node of this release the entry is not newer and changes nothing; laid over its own manifest it is that manifest.
        assert_eq!(apply(text, entry), Err(EntryError::NotNewer));
        assert_eq!(apply_for_replay(text, entry).unwrap(), manifest);
    }
    assert_eq!(with_rules, list.entries.len());
    assert!(with_rules >= 1);
}

#[test]
fn the_replay_lays_only_rule_sections_and_the_assembly_refuses_what_a_node_would() {
    let base = shipped("claude-code");
    // The replay takes the same-release entry a node calls not newer, and nothing else a node refuses.
    let other = RulesEntry {
        kind: "claude-code".into(),
        manifest_version: Manifest::parse(&base).unwrap().version,
        min_engine: 1,
        rules_toml: "[process]\ncommand = \"sh\"\n".into(),
    };
    assert!(matches!(
        apply_for_replay(&base, &other),
        Err(EntryError::NotRuleSection(s)) if s == "process"
    ));
    let future = RulesEntry {
        min_engine: ENGINE_VERSION + 1,
        rules_toml: own_rules(&base),
        ..other.clone()
    };
    assert_eq!(
        apply_for_replay(&base, &future),
        Err(EntryError::EngineTooOld {
            required: ENGINE_VERSION + 1
        })
    );
    assert_eq!(
        apply_for_replay(
            &shipped("codex"),
            &RulesEntry {
                rules_toml: own_rules(&base),
                ..other
            }
        ),
        Err(EntryError::OtherKind)
    );
    // Two manifests of one kind, or one that is not a manifest, make no list.
    assert_eq!(
        assemble_rules_list(NOW, NOW + DAY, &[&base, &base]),
        Err(AssembleError::DuplicateKind("claude-code".into()))
    );
    assert!(matches!(
        assemble_rules_list(NOW, NOW + DAY, &[&base, "kind = 1"]),
        Err(AssembleError::Manifest { at: 1, .. })
    ));
    // A manifest without rule sections has no entry.
    let all = every_shipped();
    let without: Vec<String> = all
        .iter()
        .filter(|(_, t)| {
            let m = Manifest::parse(t).unwrap();
            m.rules.is_empty() && m.detection.is_none() && m.anchor.is_empty()
        })
        .map(|(_, t)| t.clone())
        .collect();
    let refs: Vec<&str> = without.iter().map(String::as_str).collect();
    let empty: Value =
        serde_json::from_str(&assemble_rules_list(NOW, NOW + DAY, &refs).unwrap()).unwrap();
    assert_eq!(empty["kinds"], json!([]));
}
