//! ADR-0086 step 3: `agora node follow FILE` as a person runs it on a machine that cannot find its hub after a takeover. The record
//! must be signed by one of the owner's own devices this machine trusts; the person then confirms the new hub and its certificate
//! fingerprint at the terminal (or names that fingerprint with `--yes`); only then is the record kept and its CA pinned (the one
//! before kept as `ca.pem.before-<epoch>`). Without a terminal and without `--fingerprint` nothing changes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use agora_protocol::v1::HubRecord;
use prost::Message;
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct Machine {
    root: PathBuf,
    home: PathBuf,
    old_ca: String,
    owner: EcdsaKeyPair,
}

fn key() -> EcdsaKeyPair {
    let rng = SystemRandom::new();
    let pk = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pk.as_ref(), &rng).unwrap()
}

/// A machine that joined a hub (its link folder pins `old_ca`) and trusts `web-owner` as the owner's own device; no record kept.
fn machine(name: &str) -> Machine {
    let root = std::env::temp_dir().join(format!("agora-follow-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = root.join("home");
    let link = home.join("link");
    std::fs::create_dir_all(&link).unwrap();
    std::fs::create_dir_all(home.join("data")).unwrap();
    let old_ca = agora_hub::ca::Ca::generate("old hub")
        .unwrap()
        .cert_pem()
        .to_string();
    std::fs::write(link.join("url"), "wss://old.local:7443").unwrap();
    std::fs::write(link.join("node-id"), "laptop").unwrap();
    std::fs::write(link.join("ca.pem"), &old_ca).unwrap();
    let owner = key();
    agora_node::device_trust::confirm(
        &home
            .join("data")
            .join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        "web-owner",
        owner.public_key().as_ref(),
        true,
    )
    .unwrap();
    Machine {
        root,
        home,
        old_ca,
        owner,
    }
}

/// The record a takeover on `mac` wrote: epoch 2, a new CA, signed by `signer` as `device`; and its file.
fn takeover(m: &Machine, signer: &EcdsaKeyPair, device: &str) -> (HubRecord, PathBuf) {
    let new_ca = agora_hub::ca::Ca::generate("mac")
        .unwrap()
        .cert_pem()
        .to_string();
    let mut r = HubRecord {
        group_id: "0123456789abcdef0123456789abcdef".into(),
        epoch: 2,
        serial: 1,
        hub_name: "mac".into(),
        addresses: vec!["mac.local:7443".into()],
        ca_fingerprint: agora_node::hub_record::fingerprints(&new_ca)[0].clone(),
        ca_cert_pem: new_ca,
        issued_at_ms: 1,
        signer_device_id: device.into(),
        ..Default::default()
    };
    r.signature = signer
        .sign(
            &SystemRandom::new(),
            &agora_protocol::hub_record::signed_message(&r),
        )
        .unwrap()
        .as_ref()
        .to_vec();
    let file = m.root.join(format!("record-{device}.bin"));
    std::fs::write(&file, r.encode_to_vec()).unwrap();
    (r, file)
}

fn follow(m: &Machine, args: &[&str]) -> (i32, String) {
    let out = Command::new(AGORA)
        .args(["node", "follow"])
        .args(args)
        .env("AGORA_HOME", &m.home)
        .env("AGORA_LANG", "en")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.code().unwrap_or(-1), text)
}

fn kept(m: &Machine) -> Option<Vec<u8>> {
    std::fs::read(m.home.join("data").join(agora_node::hub_record::FILE)).ok()
}

fn pinned(m: &Machine) -> String {
    std::fs::read_to_string(m.home.join("link").join("ca.pem")).unwrap()
}

/// Nothing changes: no record kept, the old CA pinned, no `ca.pem.before-*`.
fn unchanged(m: &Machine) {
    assert_eq!(kept(m), None);
    assert_eq!(pinned(m), m.old_ca);
    assert!(!m.home.join("link").join("ca.pem.before-2").exists());
}

#[test]
fn a_record_is_followed_only_with_its_fingerprint_confirmed() {
    let m = machine("flags");
    let (r, file) = takeover(&m, &m.owner, "web-owner");
    let f = file.to_str().unwrap();
    // No terminal and no --fingerprint: the command to run is shown, nothing changes.
    let (code, out) = follow(&m, &[f]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("not an interactive terminal"), "{out}");
    assert!(
        out.contains(&format!("--yes --fingerprint {}", r.ca_fingerprint)),
        "{out}"
    );
    // The fingerprint shown is the `agora hub fingerprint` form.
    assert!(out.contains(&r.ca_fingerprint[..2].to_uppercase()), "{out}");
    unchanged(&m);
    // --fingerprint only with --yes, and --yes only with one fingerprint.
    assert_eq!(follow(&m, &[f, "--yes"]).0, 2);
    assert_eq!(follow(&m, &[f, "--fingerprint", &r.ca_fingerprint]).0, 2);
    unchanged(&m);
    // A wrong fingerprint: refused.
    let wrong = format!("{}00", &r.ca_fingerprint[..62]);
    let (code, out) = follow(&m, &[f, "--yes", "--fingerprint", &wrong]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("is not this record's"), "{out}");
    unchanged(&m);
    // Signed by a device that is not the owner's: refused whatever the fingerprint.
    let (forged, forged_file) = takeover(&m, &key(), "web-stranger");
    let (code, out) = follow(
        &m,
        &[
            forged_file.to_str().unwrap(),
            "--yes",
            "--fingerprint",
            &forged.ca_fingerprint,
        ],
    );
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("hub.record_untrusted"), "{out}");
    unchanged(&m);
    // Not a record: refused.
    let junk = m.root.join("junk");
    std::fs::write(&junk, b"\xff\xff not a record").unwrap();
    assert_eq!(follow(&m, &[junk.to_str().unwrap()]).0, 1);
    unchanged(&m);
    // The right fingerprint, in the `agora hub fingerprint` form: kept, then pinned, the old CA kept aside.
    let typed = r
        .ca_fingerprint
        .as_bytes()
        .chunks(2)
        .map(|p| String::from_utf8_lossy(p).to_uppercase())
        .collect::<Vec<_>>()
        .join(":");
    let (code, out) = follow(&m, &[f, "--yes", "--fingerprint", &typed]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("now follows \"mac\" (epoch 2)"), "{out}");
    assert_eq!(kept(&m), Some(r.encode_to_vec()));
    assert_eq!(pinned(&m), r.ca_cert_pem);
    assert_eq!(
        std::fs::read_to_string(m.home.join("link").join("ca.pem.before-2")).unwrap(),
        m.old_ca
    );
    // The link folder's own address is the new hub's now (a renewal dials it); the old one kept beside the CA before.
    assert_eq!(
        std::fs::read_to_string(m.home.join("link").join("url")).unwrap(),
        "wss://mac.local:7443"
    );
    assert_eq!(
        std::fs::read_to_string(m.home.join("link").join("url.before-2")).unwrap(),
        "wss://old.local:7443"
    );
    // Again: already followed.
    let (code, out) = follow(&m, &[f, "--yes", "--fingerprint", &r.ca_fingerprint]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("already follows"), "{out}");
    let _ = std::fs::remove_dir_all(&m.root);
}

/// The person at the terminal sees the old hub, the new one and its fingerprint, and answers: no changes nothing, yes follows.
#[test]
fn a_person_at_the_terminal_confirms_the_new_hub() {
    use agora_platform::{spawn, PtyConfig};
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let m = machine("terminal");
    let (r, file) = takeover(&m, &m.owner, "web-owner");
    let answer = |typed: &[u8]| -> (bool, String) {
        let mut cfg = PtyConfig::new(vec![
            AGORA.into(),
            "node".into(),
            "follow".into(),
            file.display().to_string(),
        ]);
        cfg.env
            .push(("AGORA_HOME".into(), m.home.display().to_string()));
        cfg.env.push(("AGORA_LANG".into(), "en".into()));
        let mut p = spawn(&cfg).expect("spawn follow");
        let mut seen = String::new();
        let end = Instant::now() + Duration::from_secs(15);
        while !seen.contains("[y/N]") {
            assert!(Instant::now() < end, "never asked; got: {seen:?}");
            if let Ok(chunk) = p.output().recv_timeout(Duration::from_millis(100)) {
                seen.push_str(&String::from_utf8_lossy(&chunk));
            }
        }
        // An answer that comes sooner than a person could read is ignored (the prompt's own rule).
        std::thread::sleep(Duration::from_millis(900));
        p.write_input(typed).unwrap();
        let status = p.wait().unwrap();
        while let Ok(chunk) = p.output().recv_timeout(Duration::from_millis(300)) {
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
        (status.success(), seen)
    };
    let (ok, seen) = answer(b"n\r");
    assert!(ok, "{seen}");
    assert!(
        seen.contains("instead of \"old.local:7443\"") || seen.contains("wss://old.local:7443"),
        "{seen}"
    );
    assert!(seen.contains("mac.local:7443"), "{seen}");
    unchanged(&m);
    let (ok, seen) = answer(b"y\r");
    assert!(ok, "{seen}");
    assert!(seen.contains("now follows"), "{seen}");
    assert_eq!(kept(&m), Some(r.encode_to_vec()));
    assert_eq!(pinned(&m), r.ca_cert_pem);
    let _ = std::fs::remove_dir_all(&m.root);
}
