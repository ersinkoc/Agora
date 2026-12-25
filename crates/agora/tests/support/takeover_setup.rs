//! A machine that can take over from an export (`hub_takeover.rs`, `hub_takeover_keep.rs`), and a takeover typed at a terminal.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_hub::hub::Hub;
use agora_hub::store::SqliteStore;
use agora_protocol::v1::HubRecord;

use super::login_services::no_login_service;

/// What the takeover's two questions say.
pub const OLD_NAME: &str = "type the previous machine\u{2019}s name";
pub const FROM_NOW_ON: &str = "Should this machine run your Agora from now on?";

pub struct Setup {
    pub root: PathBuf,
    pub home: PathBuf,
    pub export: PathBuf,
    pub old_ca: String,
    pub device_id: String,
}

/// The old hub (its CA, its record of epoch 1 signed by the terminal key, the owner's device, an enrolled machine without a recorded
/// key) exported; and this machine: its terminal key, its node joined to the old hub (the CA pinned) and trusting that key as the
/// owner's (`owner_marked`). `with_record`: whether the old hub had confirmed a record.
pub fn setup(name: &str, owner_marked: bool, with_record: bool) -> Setup {
    let root = std::env::temp_dir().join(format!("agora-takeover-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = root.join("home");
    std::fs::create_dir_all(home.join("link")).unwrap();
    std::fs::create_dir_all(home.join("data")).unwrap();
    let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(home.join("tui-device.p8"), &pkcs8).unwrap();
    let old_ca = agora_hub::ca::Ca::generate("blackview")
        .unwrap()
        .cert_pem()
        .to_string();
    // The old hub.
    let old = root.join("old.db");
    let hub = Hub::open(SqliteStore::open(&old).unwrap()).unwrap();
    agora_hub::devices::Devices::new(hub.store())
        .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
        .unwrap();
    if with_record {
        let mut r = HubRecord {
            group_id: hub.group_id().unwrap(),
            epoch: 1,
            serial: 1,
            hub_name: "blackview".into(),
            addresses: vec!["blackview.local:7443".into()],
            ca_fingerprint: agora_hub::hub_record::ca_fingerprint(&old_ca).unwrap(),
            ca_cert_pem: old_ca.clone(),
            issued_at_ms: 1,
            signer_device_id: device.id.clone(),
            ..Default::default()
        };
        r.signature = device
            .sign(&agora_protocol::hub_record::signed_message(&r))
            .unwrap();
        hub.publish_hub_record(r, 1).unwrap();
    }
    drop(hub);
    // A machine enrolled before keys were recorded.
    rusqlite::Connection::open(&old)
        .unwrap()
        .execute(
            "INSERT INTO devices (serial, node_id, enrolled_ms) VALUES ('ab', 'old-laptop', 1)",
            [],
        )
        .unwrap();
    let export = root.join("blackview.export");
    SqliteStore::open(&old).unwrap().export_to(&export).unwrap();
    // This machine's node.
    std::fs::write(home.join("link").join("ca.pem"), &old_ca).unwrap();
    std::fs::write(home.join("link").join("node-id"), "mac").unwrap();
    std::fs::write(home.join("link").join("url"), "wss://blackview.local:7443").unwrap();
    agora_node::device_trust::confirm(
        &home
            .join("data")
            .join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key(),
        owner_marked,
    )
    .unwrap();
    Setup {
        root,
        home,
        export,
        old_ca,
        device_id: device.id.clone(),
    }
}

/// `agora ARGS` at a terminal, with no login service in reach: each of `steps` waits for its question, then types its answer. `before`
/// runs once a question stands, before its answer. Success, the output, and how many questions came.
pub fn at_a_terminal(
    home: &Path,
    args: &[&str],
    steps: &[(&str, &[u8])],
    mut before: impl FnMut(usize),
) -> (bool, String, usize) {
    use agora_platform::{spawn, PtyConfig};
    let mut argv = vec![env!("CARGO_BIN_EXE_agora").to_string()];
    argv.extend(args.iter().map(|a| a.to_string()));
    let mut cfg = PtyConfig::new(argv);
    // Wide, so no sentence a test looks for is wrapped.
    cfg.cols = 400;
    let mut with = Command::new("agora");
    with.env("AGORA_HOME", home).env("AGORA_LANG", "en");
    no_login_service(&mut with, home);
    let root = home.parent().unwrap();
    with.env("HOME", root.join("fake-home"))
        .env("XDG_CONFIG_HOME", root.join("fake-config"));
    for (k, v) in with.get_envs() {
        if let Some(v) = v {
            cfg.env.push((
                k.to_string_lossy().into_owned(),
                v.to_string_lossy().into_owned(),
            ));
        }
    }
    let mut p = spawn(&cfg).expect("spawn agora");
    let (mut seen, mut from, mut came) = (String::new(), 0, 0);
    let end = Instant::now() + Duration::from_secs(60);
    for (i, (question, answer)) in steps.iter().enumerate() {
        loop {
            if let Some(at) = seen[from..].find(question) {
                from += at + question.len();
                break;
            }
            assert!(Instant::now() < end, "never asked {question:?}: {seen}");
            match p.output().recv_timeout(Duration::from_millis(100)) {
                Ok(chunk) => seen.push_str(&String::from_utf8_lossy(&chunk)),
                // It ended without this question.
                Err(_) if matches!(p.try_wait(), Ok(Some(_))) => {
                    while let Ok(chunk) = p.output().recv_timeout(Duration::from_millis(300)) {
                        seen.push_str(&String::from_utf8_lossy(&chunk));
                    }
                    let ok = p.wait().is_ok_and(|s| s.success());
                    return (ok, seen, came);
                }
                Err(_) => {}
            }
        }
        came = i + 1;
        before(i);
        // An answer sooner than a person could read is ignored (the prompt's own rule).
        std::thread::sleep(Duration::from_millis(900));
        p.write_input(answer).unwrap();
    }
    let ok = p.wait().unwrap().success();
    while let Ok(chunk) = p.output().recv_timeout(Duration::from_millis(300)) {
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    (ok, seen, came)
}
