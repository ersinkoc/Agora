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

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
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

/// A record of `epoch` that names `ca`, signed by the owner's device.
fn of_epoch(m: &Machine, epoch: u64, ca: &str) -> HubRecord {
    let (mut r, _) = takeover(m, &m.owner, "web-owner");
    r.epoch = epoch;
    r.ca_cert_pem = ca.to_string();
    r.ca_fingerprint = agora_node::hub_record::fingerprints(ca)[0].clone();
    r.signature = m
        .owner
        .sign(
            &SystemRandom::new(),
            &agora_protocol::hub_record::signed_message(&r),
        )
        .unwrap()
        .as_ref()
        .to_vec();
    r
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

/// A fingerprint of the same form that is **not** `fp`: its last hex digit changed (`0` becomes `1`, anything else `0`). Never `fp` itself,
/// whatever `fp` is: the test's "wrong fingerprint" used to be the first 62 digits and `00`, which is the right one whenever the real
/// fingerprint ends in `00`, one run in 256 (CI run on 020c3b2e1, `node_follow.rs`: left 0, right 1).
fn other_than(fp: &str) -> String {
    let (head, last) = fp.split_at(fp.len() - 1);
    let other = if last == "0" { "1" } else { "0" };
    format!("{head}{other}")
}

/// The old way of making a wrong fingerprint is the right one for a fingerprint ending in `00`; `other_than` never is, for any last digit.
#[test]
fn a_wrong_fingerprint_is_never_the_right_one() {
    let ends_in_00 = format!("{}00", "ab".repeat(31));
    assert_eq!(ends_in_00.len(), 64);
    assert_eq!(
        format!("{}00", &ends_in_00[..62]),
        ends_in_00,
        "the old construction: the same fingerprint"
    );
    for last in "0123456789abcdef".chars() {
        for second in ["0", "7", "f"] {
            let fp = format!("{}{second}{last}", "cd".repeat(31));
            let wrong = other_than(&fp);
            assert_ne!(wrong, fp, "{fp}");
            assert_eq!(wrong.len(), fp.len());
            assert!(
                wrong
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                "{wrong}: the same form as a fingerprint"
            );
        }
    }
}

/// The flake itself, made certain: a record whose CA's fingerprint ends in `00` (about 1 CA in 256; they are made until one does). The
/// wrong fingerprint of [`other_than`] is refused by the real `agora node follow`, and nothing is kept; the old construction, the first 62
/// digits and `00`, is that very fingerprint and would be followed.
#[test]
fn a_fingerprint_ending_in_00_is_still_not_confirmed_by_a_wrong_one() {
    let m = machine("ends-in-00");
    let f = |p: &PathBuf| p.to_str().unwrap().to_string();
    let (record, file) = loop {
        let (r, file) = takeover(&m, &m.owner, "web-owner");
        if r.ca_fingerprint.ends_with("00") {
            break (r, file);
        }
    };
    let old_way = format!("{}00", &record.ca_fingerprint[..62]);
    assert_eq!(old_way, record.ca_fingerprint, "the old way was right here");
    let wrong = other_than(&record.ca_fingerprint);
    let (code, out) = follow(&m, &[&f(&file), "--yes", "--fingerprint", &wrong]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("is not this record's"), "{out}");
    unchanged(&m);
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
    let wrong = other_than(&r.ca_fingerprint);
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
}

/// While the person reads the question, this machine's node takes a newer record from the hub (epoch 3): the answer then keeps nothing.
/// A machine follows the highest epoch it has seen, never one below it.
#[test]
fn a_newer_record_taken_while_the_question_stands_is_not_replaced() {
    use agora_platform::{spawn, PtyConfig};
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let m = machine("newer-meanwhile");
    let data = m.home.join("data");
    // This machine follows epoch 1 already.
    let old = |epoch: u64| of_epoch(&m, epoch, &m.old_ca);
    agora_node::hub_record::keep(&data, &old(1), &m.old_ca).unwrap();
    let newer = old(3);
    let (_, file) = takeover(&m, &m.owner, "web-owner");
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
    // The node's own way of taking the hub's offer.
    let place = agora_node::hub_record::Place {
        dir: data.clone(),
        ca_pem: m.old_ca.clone(),
        pin: None,
    };
    let devices = agora_node::device_trust::DeviceTrust::new(
        "laptop",
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
    );
    agora_node::hub_record::offer(&place, &devices, &newer, agora_node::grants::now_ms()).unwrap();
    std::thread::sleep(Duration::from_millis(900));
    p.write_input(b"y\r").unwrap();
    let status = p.wait().unwrap();
    while let Ok(chunk) = p.output().recv_timeout(Duration::from_millis(300)) {
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert_eq!(agora_node::hub_record::epoch(&data), 3, "{seen}");
    assert_eq!(pinned(&m), m.old_ca, "{seen}");
    assert!(!status.success(), "{seen}");
    assert!(seen.contains("hub.record_stale"), "{seen}");
    // Handed over again, it is still said for what it is.
    let (code, out) = follow(&m, &[file.to_str().unwrap()]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("hub.record_stale"), "{out}");
}

/// t-15663: another process holds this machine's kept record when the follow wants to write. It waits; the newer record written meanwhile
/// is found and stays. Held for longer than the follow waits, it ends with its sentence and nothing is changed.
#[test]
fn a_follow_waits_for_the_kept_records_lock_and_never_writes_over_a_newer_one() {
    use agora_node::hub_record::{epoch, hold, keep, LOCK_WAIT};
    use std::io::Read;
    let m = machine("lock");
    let data = m.home.join("data");
    keep(&data, &of_epoch(&m, 1, &m.old_ca), &m.old_ca).unwrap();
    let (r, file) = takeover(&m, &m.owner, "web-owner");
    let args = [
        file.to_str().unwrap(),
        "--yes",
        "--fingerprint",
        &r.ca_fingerprint,
    ];
    let held = hold(&data, LOCK_WAIT).unwrap();
    let began = Instant::now();
    let (code, out) = follow(&m, &args);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("Nothing was changed; try again"), "{out}");
    assert!(began.elapsed() < Duration::from_secs(60), "{out}");
    assert_eq!(epoch(&data), 1);
    assert_eq!(pinned(&m), m.old_ca);
    assert!(!m.home.join("link").join("ca.pem.before-2").exists());

    let mut child = Command::new(AGORA)
        .args(["node", "follow"])
        .args(args)
        .env("AGORA_HOME", &m.home)
        .env("AGORA_LANG", "en")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // It has said the fingerprint, the last thing before it writes.
    let mut out = child.stdout.take().unwrap();
    let mut seen = Vec::new();
    let last = r.ca_fingerprint[62..].to_uppercase();
    while !String::from_utf8_lossy(&seen).contains(&format!(":{last}")) {
        let mut b = [0u8; 256];
        let n = out.read(&mut b).unwrap();
        assert!(n > 0, "{}", String::from_utf8_lossy(&seen));
        seen.extend_from_slice(&b[..n]);
    }
    std::thread::sleep(Duration::from_millis(500));
    assert!(child.try_wait().unwrap().is_none(), "it did not wait");
    keep(&data, &of_epoch(&m, 3, &m.old_ca), &m.old_ca).unwrap();
    drop(held);
    let done = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(!done.status.success(), "{said}");
    assert!(said.contains("hub.record_stale"), "{said}");
    assert_eq!(epoch(&data), 3);
    assert_eq!(pinned(&m), m.old_ca);
}

/// The link folder as the node pins in it: under the folder's guard.
struct Folder(PathBuf);

impl agora_node::uplink_client::CertSource for Folder {
    fn current(&self) -> Option<(String, String)> {
        None
    }
    fn welcomed(&self, _capabilities: &[String]) {}
    fn accepted(&self, _cert_pem: &str) {}
    fn pin_ca(&self, ca_pem: &str, _epoch: u64, _url: Option<&str>) -> std::io::Result<()> {
        let guard = agora_platform::open_lock_private(&self.0.join("lock"))?;
        let end = Instant::now() + Duration::from_secs(30);
        while guard.try_lock().is_err() {
            if Instant::now() >= end {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::write(self.0.join("ca.pem"), ca_pem)
    }
}

/// t-15663: while the person sits at the question, the node takes a newer takeover's record and pins its CA, waiting for nobody. The
/// person's yes then finds the newer record: the follow says that its own is older, and nothing of it is written.
#[test]
fn a_follow_at_its_question_keeps_no_newer_record_from_being_taken_and_pinned() {
    use agora_platform::{spawn, PtyConfig};
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let m = machine("crossing");
    let data = m.home.join("data");
    agora_node::hub_record::keep(&data, &of_epoch(&m, 1, &m.old_ca), &m.old_ca).unwrap();
    let (_, file) = takeover(&m, &m.owner, "web-owner");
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
    let third = agora_hub::ca::Ca::generate("third")
        .unwrap()
        .cert_pem()
        .to_string();
    let newer = of_epoch(&m, 3, &third);
    let place = agora_node::hub_record::Place {
        dir: data.clone(),
        ca_pem: m.old_ca.clone(),
        pin: Some(std::sync::Arc::new(Folder(m.home.join("link")))),
    };
    let devices = agora_node::device_trust::DeviceTrust::new(
        "laptop",
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
    );
    let node = std::thread::spawn(move || {
        agora_node::hub_record::offer(&place, &devices, &newer, agora_node::grants::now_ms())
    });
    let end = Instant::now() + Duration::from_secs(15);
    while !node.is_finished() {
        assert!(Instant::now() < end, "the node waits for the person");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(pinned(&m), third);
    std::thread::sleep(Duration::from_millis(900));
    p.write_input(b"y\r").unwrap();
    let status = p.wait().unwrap();
    while let Ok(chunk) = p.output().recv_timeout(Duration::from_millis(300)) {
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert!(!status.success(), "{seen}");
    assert!(seen.contains("hub.record_stale"), "{seen}");
    assert!(node.join().unwrap().is_ok(), "{seen}");
    assert_eq!(agora_node::hub_record::epoch(&data), 3);
    assert_eq!(pinned(&m), third);
    assert!(!m.home.join("link").join("ca.pem.before-2").exists());
}
