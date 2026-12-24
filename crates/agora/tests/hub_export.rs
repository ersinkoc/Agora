//! ADR-0086 section 2, step 1: `agora hub export` / `agora hub import` as a person runs them. The test the ADR names: a hub folder seeded
//! with marker `ca.key`, `token` and `server-cert.pem` files beside a real database; the export holds none of them and none of the
//! one-time codes, and the files an export and an import create or change are listed (never the CA, the token or the server
//! certificate). Then the imports: a new folder, a folder with state (refused, then `--replace`), a running hub, and files that are not
//! for it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use agora_hub::store::{EventStore, SqliteStore};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn agora(home: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(AGORA)
        .args(args)
        .env("AGORA_HOME", home)
        .env("AGORA_LANG", "en")
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-hubexport-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Every file under `dir` with its bytes (a file's content and its modification time are what "changed" means here). A file the system
/// will not let this process read (on Windows the running hub's lock file is locked) stands for its length, so a change of size still
/// shows and nothing else of the test is weakened.
fn files(dir: &Path) -> BTreeMap<String, (Vec<u8>, std::time::SystemTime)> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_file() {
            let m = std::fs::metadata(&p).unwrap();
            let bytes = std::fs::read(&p)
                .unwrap_or_else(|_| format!("unreadable, {} bytes", m.len()).into_bytes());
            out.insert(
                e.file_name().to_string_lossy().into_owned(),
                (bytes, m.modified().unwrap()),
            );
        }
    }
    out
}

const SECRETS: &[(&str, &str)] = &[
    (
        "ca.key",
        "-----BEGIN PRIVATE KEY-----\nMARKER-CA-KEY-0123456789\n-----END PRIVATE KEY-----\n",
    ),
    ("token", "MARKER-TOKEN-0123456789\n"),
    (
        "server-cert.pem",
        "-----BEGIN CERTIFICATE-----\nMARKER-SERVER-CERT-0123456789\n-----END CERTIFICATE-----\n",
    ),
    (
        "ca.pem",
        "-----BEGIN CERTIFICATE-----\nMARKER-CA-PEM-0123456789\n-----END CERTIFICATE-----\n",
    ),
];

/// A hub folder with a real database (events, a person, a machine, a pending one-time code) and the marker files beside it.
fn seeded_hub(root: &Path) -> PathBuf {
    let dir = root.join("hub");
    std::fs::create_dir_all(&dir).unwrap();
    let s = SqliteStore::open(&dir.join("hub.db")).unwrap();
    for i in 1..=3 {
        s.append("laptop", i, 0, &[i as u8]).unwrap();
    }
    s.set_setting("k", b"v").unwrap();
    drop(s);
    // A pending enrollment code and a sign-in code (an export leaves them out).
    seed_one_time_codes(&dir.join("hub.db"));
    for (name, text) in SECRETS {
        std::fs::write(dir.join(name), text).unwrap();
    }
    dir
}

/// Seeds one-time codes through the hub's own enrollment and sign-in code paths. (That their rows' bytes are gone from an export is
/// tested with a marker in `agora-hub`'s store tests.)
fn seed_one_time_codes(db: &Path) {
    let store = SqliteStore::open(db).unwrap();
    let code = agora_hub::enroll::Enrollment::new(&store)
        .create_code(agora_hub::server::now_ms())
        .unwrap();
    let sign_in = agora_hub::signin::SignIn::new(
        &store,
        std::sync::Arc::new(agora_hub::enroll::Lockout::new()),
    )
    .create_code(agora_hub::server::now_ms())
    .unwrap();
    assert!(!code.is_empty() && !sign_in.is_empty());
}

fn holds(bytes: &[u8], marker: &[u8]) -> bool {
    bytes.windows(marker.len()).any(|w| w == marker)
}

#[test]
fn an_export_carries_no_key_token_certificate_or_one_time_code_and_touches_nothing_else() {
    let root = tmp("export");
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let dir = seeded_hub(&root);
    let out_dir = root.join("out");
    std::fs::create_dir_all(&out_dir).unwrap();
    let before = files(&dir);
    let out = out_dir.join("hub-export.db");
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "export",
            out.to_str().unwrap(),
            "--hub-dir",
            dir.to_str().unwrap(),
        ],
    );
    assert!(ok, "{text}");
    assert!(text.contains("keep it like a backup"), "{text}");
    // Exactly one file was made where it was asked for: no staging folder or journal is left.
    let made: Vec<_> = std::fs::read_dir(&out_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(made, vec![std::ffi::OsString::from("hub-export.db")]);
    // The export holds none of the hub folder's other files.
    let bytes = std::fs::read(&out).unwrap();
    for marker in [
        "MARKER-CA-KEY",
        "MARKER-TOKEN",
        "MARKER-SERVER-CERT",
        "MARKER-CA-PEM",
        "PRIVATE KEY",
    ] {
        assert!(
            !holds(&bytes, marker.as_bytes()),
            "{marker} is in the export"
        );
    }
    // The CA, the token and the server certificate were not touched (nor read into anything); only the database's own files may
    // have changed (opening it).
    let after = files(&dir);
    for (name, _) in SECRETS {
        assert_eq!(before.get(*name), after.get(*name), "{name} changed");
    }
    for name in after.keys() {
        assert!(
            before.contains_key(name) || name.starts_with("hub.db"),
            "export made {name} in the hub folder"
        );
    }
    // The export is the hub's state without the one-time codes; it is never written over.
    let e = SqliteStore::open(&out).unwrap();
    assert_eq!(e.acked("laptop").unwrap(), 3);
    assert_eq!(e.setting("k").unwrap().as_deref(), Some(&b"v"[..]));
    drop(e);
    assert!(agora_hub::store::has_state(&out));
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "export",
            out.to_str().unwrap(),
            "--hub-dir",
            dir.to_str().unwrap(),
        ],
    );
    assert!(!ok && text.contains("already exists"), "{text}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The hint depends on the destination's settings. No real service or connection is needed.
#[test]
fn import_describes_the_next_start_without_setting_up_or_replacing_a_link() {
    let root = tmp("import-start");
    let source = seeded_hub(&root);
    let export = root.join("export.db");
    let (ok, text) = agora(
        &root,
        &[
            "hub",
            "export",
            export.to_str().unwrap(),
            "--hub-dir",
            source.to_str().unwrap(),
        ],
    );
    assert!(ok, "{text}");
    for language in ["en", "tr"] {
        for case in ["plain", "special", "configured", "linked", "other", "node"] {
            let home = root.join(format!("{language}-{case}"));
            std::fs::create_dir_all(&home).unwrap();
            let default = home.join("hub");
            let destination = if matches!(case, "special" | "other") {
                home.join("a hub")
            } else {
                default.clone()
            };
            let settings = home.join("machine.toml");
            if case != "plain" && case != "special" {
                let folder = default
                    .display()
                    .to_string()
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"");
                let roles = if case == "node" {
                    r#"["node"]"#
                } else {
                    r#"["hub","node"]"#
                };
                std::fs::write(&settings,format!("roles = {roles}\nui = \"none\"\nhub_dir = \"{folder}\"\nhub_listen = \"0.0.0.0:19405\"\n")).unwrap();
            }
            let id = home.join("link/node-id");
            if matches!(case, "linked" | "other" | "node") {
                std::fs::create_dir_all(home.join("link")).unwrap();
                std::fs::write(&id, "old-id").unwrap();
            }
            let before = (std::fs::read(&settings).ok(), std::fs::read(&id).ok());
            let result = Command::new(AGORA)
                .args(["hub", "import"])
                .arg(&export)
                .arg("--hub-dir")
                .arg(&destination)
                .env("AGORA_HOME", &home)
                .env("AGORA_LANG", language)
                .stdin(Stdio::null())
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&result.stdout);
            assert!(
                result.status.success(),
                "{case}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            if case == "linked" {
                assert!(
                    text.contains("agora pair open --hub-dir '") && text.contains("agora down"),
                    "{text}"
                );
            }
            if case == "special" {
                assert!(
                    text.contains("127.0.0.1:7443 --hub-dir '") && text.contains("a hub'"),
                    "{text}"
                );
            }
            let configured = matches!(case, "configured" | "linked");
            assert_eq!(text.contains("agora status"), configured, "{case}: {text}");
            assert_eq!(
                text.contains("agora hub run --listen"),
                !configured,
                "{case}: {text}"
            );
            assert_eq!(
                text.contains("machine.toml"),
                case == "plain",
                "{case}: {text}"
            );
            assert_eq!(
                text.contains("agora join 127.0.0.1:19405 --id"),
                case == "linked",
                "{case}: {text}"
            );
            assert_eq!(
                text.contains("--replace"),
                case == "linked",
                "{case}: {text}"
            );
            assert_eq!(
                before,
                (std::fs::read(&settings).ok(), std::fs::read(&id).ok())
            );
            assert!(!destination.join("ca.pem").exists());
        }
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_import_goes_into_a_new_folder_and_never_over_state_without_replace_nor_under_a_running_hub() {
    let root = tmp("import");
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let dir = seeded_hub(&root);
    let export = root.join("hub-export.db");
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "export",
            export.to_str().unwrap(),
            "--hub-dir",
            dir.to_str().unwrap(),
        ],
    );
    assert!(ok, "{text}");

    // A new folder: imported; it has no CA, which is said; nothing but the database is made.
    let fresh = root.join("fresh");
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "import",
            export.to_str().unwrap(),
            "--hub-dir",
            fresh.to_str().unwrap(),
        ],
    );
    assert!(ok, "{text}");
    assert!(
        text.contains("no certificate authority yet") && text.contains("agora join"),
        "{text}"
    );
    let names: Vec<String> = files(&fresh).into_keys().collect();
    // And its lock, which stays (t-13124).
    assert_eq!(names, ["hub.db", "hub.db.lock"]);
    // A hub started on it sees the imported state (the restore drill, with a second hub folder).
    let mut hub = Command::new(AGORA)
        .args([
            "hub",
            "run",
            "--listen",
            "127.0.0.1:0",
            "--hub-dir",
            fresh.to_str().unwrap(),
        ])
        .env("AGORA_HOME", &home)
        .env("AGORA_LANG", "en")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(hub.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains("running on"), "{line}");
    let addr = line
        .split("running on ")
        .nth(1)
        .and_then(|r| r.split(". Its").next())
        .unwrap()
        .trim()
        .to_string();
    let s = SqliteStore::open(&fresh.join("hub.db")).unwrap();
    assert_eq!(s.acked("laptop").unwrap(), 3);
    drop(s);
    // While it runs, an import into its folder is refused and changes nothing.
    std::fs::write(fresh.join("listen"), &addr).unwrap();
    let held = files(&fresh).get("hub.db").cloned();
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "import",
            export.to_str().unwrap(),
            "--replace",
            "--hub-dir",
            fresh.to_str().unwrap(),
        ],
    );
    assert!(!ok && text.contains("An Agora is running"), "{text}");
    assert_eq!(
        files(&fresh).get("hub.db").map(|f| f.0.len()),
        held.map(|f| f.0.len())
    );
    hub.kill().unwrap();
    let _ = hub.wait();

    // A folder with state: refused without --replace, nothing moved; with it, the old database is kept dated and the CA is kept.
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "import",
            export.to_str().unwrap(),
            "--hub-dir",
            dir.to_str().unwrap(),
        ],
    );
    assert!(
        !ok && text.contains("already holds an Agora's data"),
        "{text}"
    );
    assert!(!files(&dir)
        .keys()
        .any(|n| n.starts_with("hub.db.before-import")));
    let secrets_before: Vec<_> = SECRETS
        .iter()
        .map(|(n, _)| std::fs::read(dir.join(n)).unwrap())
        .collect();
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "import",
            export.to_str().unwrap(),
            "--replace",
            "--hub-dir",
            dir.to_str().unwrap(),
        ],
    );
    assert!(ok, "{text}");
    assert!(
        text.contains("is kept as it is") && text.contains("hub.db.before-import-"),
        "{text}"
    );
    assert!(files(&dir)
        .keys()
        .any(|n| n.starts_with("hub.db.before-import-")));
    let secrets_after: Vec<_> = SECRETS
        .iter()
        .map(|(n, _)| std::fs::read(dir.join(n)).unwrap())
        .collect();
    assert_eq!(
        secrets_before, secrets_after,
        "the CA, token or certificate files changed"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_import_refuses_what_is_not_a_hub_database_this_program_knows() {
    let root = tmp("refuse");
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let target = root.join("target");
    let junk = root.join("junk.db");
    std::fs::write(&junk, b"not a database at all").unwrap();
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "import",
            junk.to_str().unwrap(),
            "--hub-dir",
            target.to_str().unwrap(),
        ],
    );
    assert!(!ok && text.contains("not an Agora database"), "{text}");
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "import",
            root.join("missing.db").to_str().unwrap(),
            "--hub-dir",
            target.to_str().unwrap(),
        ],
    );
    assert!(!ok && text.contains("not an Agora database"), "{text}");
    // A hub database from a newer Agora.
    let newer = root.join("newer.db");
    SqliteStore::open(&newer)
        .unwrap()
        .set_setting("k", b"v")
        .unwrap();
    set_user_version(&newer, 9_999);
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "import",
            newer.to_str().unwrap(),
            "--hub-dir",
            target.to_str().unwrap(),
        ],
    );
    assert!(!ok && text.contains("newer Agora"), "{text}");
    // Nothing was made for any of them.
    assert!(!target.exists() || files(&target).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// Sets a database's schema version as a newer program would leave it: SQLite keeps `user_version` in the file's header, 4 bytes
/// big-endian at offset 60.
fn set_user_version(db: &Path, v: u32) {
    let mut bytes = std::fs::read(db).unwrap();
    bytes[60..64].copy_from_slice(&v.to_be_bytes());
    std::fs::write(db, bytes).unwrap();
}

/// t-832 F2270: a hub database whose last commits are still in its write-ahead log (a hub that stopped without closing it: a crash, or
/// the disk of a machine that died) is imported as SQLite reads it, log included, so the import holds what it checked. A plain copy of
/// the file took only the main file: here 4096 bytes, no hub state at all, and the import said it succeeded.
#[test]
fn an_import_carries_what_is_still_in_the_write_ahead_log() {
    let root = tmp("wal");
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let old = root.join("old");
    std::fs::create_dir_all(&old).unwrap();
    let store = SqliteStore::open(&old.join("hub.db")).unwrap();
    store.append("laptop", 1, 0, b"e").unwrap();
    store.set_setting("k", b"in the log").unwrap();
    // The connection is never closed, as after a crash, so nothing is moved from the log into the file.
    std::mem::forget(store);
    assert!(std::fs::metadata(old.join("hub.db-wal")).is_ok_and(|m| m.len() > 0));
    let fresh = root.join("fresh");
    let (ok, text) = agora(
        &home,
        &[
            "hub",
            "import",
            old.join("hub.db").to_str().unwrap(),
            "--hub-dir",
            fresh.to_str().unwrap(),
        ],
    );
    assert!(ok, "{text}");
    let got = SqliteStore::open(&fresh.join("hub.db")).unwrap();
    assert_eq!(
        got.setting("k").unwrap().as_deref(),
        Some(b"in the log".as_slice())
    );
    assert_eq!(got.events_after(0, 10).unwrap().len(), 1);
    drop(got);
    // Only the database is made: no copy in progress is left behind.
    let names: Vec<String> = files(&fresh)
        .into_keys()
        .filter(|n| !n.starts_with("hub.db-"))
        .collect();
    // And its lock, which stays (t-13124).
    assert_eq!(names, ["hub.db", "hub.db.lock"]);
    let _ = std::fs::remove_dir_all(&root);
}
