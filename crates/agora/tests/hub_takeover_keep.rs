//! ADR-0086 Amendment F: after a takeover typed at a terminal, "Should this machine run your Agora from now on?". No, Enter and a machine
//! that runs something else leave everything as before; yes saves the hub role once, starts the hub and lets this machine follow the
//! signed record, which no step and no retry signs again. Scratch homes only, and no login service in reach.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/login_services.rs"]
mod login_services;
#[path = "support/takeover_setup.rs"]
mod takeover_setup;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use agora_hub::store::{EventStore, SqliteStore};
use agora_protocol::v1::HubRecord;

use login_services::{fake_bin, no_login_service};
use takeover_setup::{at_a_terminal, setup, Setup, FROM_NOW_ON, OLD_NAME};

const LOGIN: &str = "Start Agora when you log in?";

/// Ends what the machine runs, also when a test fails.
struct Rig(Setup);

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.agora(&["down"]);
        let _ = std::fs::remove_dir_all(&self.0.root);
    }
}

impl Rig {
    fn new(name: &str) -> Rig {
        Rig(setup(name, true, true))
    }

    fn hub_dir(&self) -> PathBuf {
        self.0.root.join("hub")
    }

    fn agora(&self, args: &[&str]) -> (bool, String) {
        let mut c = Command::new(env!("CARGO_BIN_EXE_agora"));
        c.args(args)
            .env("AGORA_HOME", &self.0.home)
            .env("AGORA_LANG", "en");
        no_login_service(&mut c, &self.0.home);
        let out = c
            .env("HOME", self.0.root.join("fake-home"))
            .env("XDG_CONFIG_HOME", self.0.root.join("fake-config"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned()
                + &String::from_utf8_lossy(&out.stderr),
        )
    }

    /// The takeover on `listen`, the old name typed, then `answers`.
    fn takeover(&self, listen: &str, answers: &[(&str, &[u8])]) -> (bool, String, usize) {
        let (export, dir) = (self.0.export.display().to_string(), self.hub_dir());
        let mut steps: Vec<(&str, &[u8])> = vec![(OLD_NAME, b"blackview\r")];
        steps.extend_from_slice(answers);
        let (ok, seen, came) = at_a_terminal(
            &self.0.home,
            &[
                "hub",
                "takeover",
                "--from",
                &export,
                "--listen",
                listen,
                "--name",
                "mac.example",
                "--hub-dir",
                dir.to_str().unwrap(),
            ],
            &steps,
            |_| (),
        );
        (ok, seen, came - 1)
    }

    fn settings(&self) -> Option<String> {
        std::fs::read_to_string(self.0.home.join("machine.toml")).ok()
    }

    fn save_settings(&self, roles: &str, hub_dir: &Path, listen: &str) -> String {
        let hub_dir = serde_json::to_string(hub_dir.to_str().unwrap()).unwrap();
        let text = format!(
            "roles = {roles}\nui = \"none\"\nhub_listen = \"{listen}\"\nhub_names = []\nhub_dir = {hub_dir}\nnode_projects = []\nresume = \"auto\"\n"
        );
        agora_platform::write_private(&self.0.home.join("machine.toml"), text.as_bytes()).unwrap();
        text
    }

    fn record(&self) -> HubRecord {
        let store = SqliteStore::open(&self.hub_dir().join("hub.db")).unwrap();
        let (view, _) = agora_hub::projection::View::rebuild(&store).unwrap();
        view.hub_record.unwrap()
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn answers(listen: &str) -> bool {
    std::net::TcpStream::connect(listen).is_ok()
}

/// Yes: the settings hold the hub (and what they held), it answers, this machine follows epoch 2, and the record is the one signed at
/// the takeover, also after the hub was stopped and `agora` started it again.
#[test]
fn yes_makes_this_machine_run_the_hub_from_now_on() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let r = Rig::new("keep-yes");
    r.save_settings("[\"node\"]", &r.0.home.join("hub"), "");
    let listen = format!("127.0.0.1:{}", free_port());
    let (ok, seen, came) = r.takeover(&listen, &[(FROM_NOW_ON, b"y\r"), (LOGIN, b"n\r")]);
    assert!(ok, "{seen}");
    assert_eq!(came, 2, "{seen}");
    // What it would save was said before the name was typed.
    let plan = seen.find("This machine (").expect(&seen);
    assert!(plan < seen.find(OLD_NAME).unwrap(), "{seen}");
    assert!(seen.contains("This machine runs your Agora now"), "{seen}");
    assert!(!seen.contains("Keep this terminal open"), "{seen}");
    let saved = r.settings().unwrap();
    assert!(saved.contains("\"node\", \"hub\""), "{saved}");
    assert!(saved.contains(&listen), "{saved}");
    assert!(saved.contains("mac.example"), "{saved}");
    assert!(saved.contains("resume = \"auto\""), "{saved}");
    assert!(answers(&listen), "{seen}");
    assert_eq!(agora_node::hub_record::epoch(&r.0.home.join("data")), 2);
    let signed =
        agora_node::hub_record::read_file(&r.hub_dir().join("hub-record-epoch2.bin")).unwrap();
    assert_eq!(r.record(), signed);
    // After a stop, plain `agora` starts it again from the settings.
    let (ok, out) = r.agora(&["down"]);
    assert!(ok, "{out}");
    assert!(!answers(&listen), "{out}");
    let (ok, out) = r.agora(&["--ui", "none"]);
    assert!(ok, "{out}");
    assert!(answers(&listen), "{out}");
    assert_eq!(r.record(), signed);
}

/// Enter, a no and any other word: the takeover is done, nothing is saved or started, and the person is told how to start the hub.
#[test]
fn anything_but_yes_changes_nothing_on_this_machine() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    for (i, typed) in [&b"\r"[..], b"n\r", b"blackview\r"].into_iter().enumerate() {
        let r = Rig::new(&format!("keep-no-{i}"));
        let listen = format!("127.0.0.1:{}", free_port());
        let (ok, seen, came) = r.takeover(&listen, &[(FROM_NOW_ON, typed)]);
        assert!(ok, "{seen}");
        assert_eq!(came, 1, "{seen}");
        assert!(seen.contains("Keep this terminal open"), "{seen}");
        assert_eq!(r.settings(), None, "{seen}");
        assert!(!answers(&listen), "{seen}");
        assert_eq!(agora_node::hub_record::epoch(&r.0.home.join("data")), 0);
        assert_eq!(r.record().epoch, 2);
    }
}

/// A machine that runs another Agora, one whose settings cannot be read, and one set up to run exactly this hub are not asked; the first
/// two are told why before the name is typed, and keep their settings to the byte.
#[test]
fn a_machine_with_another_hub_is_told_and_not_asked() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let listen = format!("127.0.0.1:{}", free_port());
    let both = "[\"hub\", \"node\"]";
    for (name, says) in [
        ("other", "set up to run another Agora"),
        ("unreadable", "settings cannot be read"),
        ("same", "Run \"agora\" to start it"),
    ] {
        let r = Rig::new(&format!("keep-{name}"));
        let before = match name {
            "other" => r.save_settings(both, &r.0.root.join("other"), "127.0.0.1:1"),
            "same" => r.save_settings(both, &r.hub_dir(), &listen),
            _ => {
                let text = "roles = [";
                agora_platform::write_private(&r.0.home.join("machine.toml"), text.as_bytes())
                    .unwrap();
                text.to_string()
            }
        };
        let (ok, seen, came) = r.takeover(&listen, &[(FROM_NOW_ON, b"y\r")]);
        assert!(ok, "{seen}");
        assert_eq!(came, 0, "{name}: {seen}");
        let said = seen.find(says).unwrap_or_else(|| panic!("{name}: {seen}"));
        assert_eq!(
            said < seen.find(OLD_NAME).unwrap(),
            name != "same",
            "{seen}"
        );
        assert_eq!(r.settings().unwrap(), before, "{seen}");
        assert!(!answers(&listen), "{seen}");
        assert_eq!(r.record().epoch, 2);
    }
}

/// The hub's login service starts another Agora folder: named before the name is typed, not asked, and the service stays as it is.
#[test]
fn a_login_service_of_another_folder_is_left_alone() {
    if std::env::consts::OS != "linux" {
        return;
    }
    let r = Rig::new("keep-other-service");
    let systemctl = fake_bin(&r.0.home).join("systemctl");
    std::fs::write(
        &systemctl,
        "#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/systemctl.log\"\ncase \"$*\" in\n  \"--user is-enabled agora-hub.service\") echo enabled; exit 0;;\n  \"--user show \"*) echo \"FragmentPath=$XDG_CONFIG_HOME/systemd/user/agora-hub.service\"; echo \"DropInPaths=\"; exit 0;;\nesac\necho not-found\nexit 1\n",
    )
    .unwrap();
    assert!(Command::new("chmod")
        .arg("755")
        .arg(&systemctl)
        .status()
        .unwrap()
        .success());
    let other = r.0.root.join("another");
    std::fs::create_dir_all(&other).unwrap();
    let units = r.0.root.join("fake-config/systemd/user");
    std::fs::create_dir_all(&units).unwrap();
    let unit = format!(
        "# Login service (ADR-0062 item 6): written and removed by its own service command; edits are not kept.\n[Service]\nWorkingDirectory={}\n",
        other.display()
    );
    std::fs::write(units.join("agora-hub.service"), &unit).unwrap();
    let listen = format!("127.0.0.1:{}", free_port());
    let (ok, seen, came) = r.takeover(&listen, &[(FROM_NOW_ON, b"y\r")]);
    assert!(ok, "{seen}");
    assert_eq!(came, 0, "{seen}");
    let named = format!("from the folder {}", other.display());
    assert!(seen.find(&named).expect(&seen) < seen.find(OLD_NAME).unwrap());
    assert_eq!(r.settings(), None);
    assert_eq!(
        std::fs::read_to_string(units.join("agora-hub.service")).unwrap(),
        unit
    );
    let asked = std::fs::read_to_string(fake_bin(&r.0.home).join("systemctl.log")).unwrap();
    for call in asked.lines() {
        assert!(
            call.contains("is-enabled") || call.contains("show") || call.contains("probe"),
            "{call}"
        );
    }
}

/// The address is taken by another program: the takeover stands, the failed step and the command by hand are named, and once the address
/// is free plain `agora` starts the hub of the record that was signed.
#[test]
fn a_taken_address_is_said_and_a_retry_signs_nothing() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let r = Rig::new("keep-taken");
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let listen = taken.local_addr().unwrap().to_string();
    let (ok, seen, came) = r.takeover(&listen, &[(FROM_NOW_ON, b"y\r"), (LOGIN, b"n\r")]);
    assert!(!ok, "{seen}");
    assert_eq!(came, 1, "{seen}");
    assert!(seen.contains("did not start on this machine"), "{seen}");
    let by_hand = format!("agora hub run --listen {listen} --name mac.example --hub-dir");
    assert!(seen.contains(&by_hand), "{seen}");
    let signed = r.record();
    assert_eq!(signed.epoch, 2);
    drop(taken);
    let (ok, out) = r.agora(&["--ui", "none"]);
    assert!(ok, "{out}");
    assert!(answers(&listen), "{out}");
    assert_eq!(r.record(), signed);
}

/// The settings cannot be saved: said, with the command by hand; nothing is started, and the signed record stays.
#[test]
fn settings_that_cannot_be_saved_leave_the_takeover_and_the_command_by_hand() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let r = Rig::new("keep-unsaved");
    let listen = format!("127.0.0.1:{}", free_port());
    let (export, dir) = (r.0.export.display().to_string(), r.hub_dir());
    let (ok, seen, came) = at_a_terminal(
        &r.0.home,
        &[
            "hub",
            "takeover",
            "--from",
            &export,
            "--listen",
            &listen,
            "--name",
            "mac.example",
            "--hub-dir",
            dir.to_str().unwrap(),
        ],
        &[(OLD_NAME, b"blackview\r"), (FROM_NOW_ON, b"y\r")],
        // A folder in the settings' place.
        |step| {
            if step == 1 {
                std::fs::create_dir(r.0.home.join("machine.toml")).unwrap();
            }
        },
    );
    assert!(!ok, "{seen}");
    assert_eq!(came, 2, "{seen}");
    assert!(seen.contains("settings could not be saved"), "{seen}");
    assert!(seen.contains("agora hub run --listen"), "{seen}");
    assert!(!answers(&listen), "{seen}");
    assert_eq!(r.record().epoch, 2);
    std::fs::remove_dir(r.0.home.join("machine.toml")).unwrap();
}

const RETIRE: &str = "Stop starting it on this machine?";

/// The machine whose hub was taken over: nothing is asked while its node does not follow the new record; then once, and Enter keeps
/// everything and is not asked about again. Yes ends the hub and takes its role out, and nothing else.
#[test]
fn the_machine_that_was_taken_over_offers_once_to_stop_starting_its_hub() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let r = Rig::new("retire");
    let (home, dir) = (r.0.home.clone(), r.0.home.join("hub"));
    fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(&r.0.export, dir.join("hub.db")).unwrap();
    let listen = format!("127.0.0.1:{}", free_port());
    let before = r.save_settings("[\"hub\", \"node\"]", &dir, &listen);
    // Another machine took over: this hub stepped down for its record.
    let new_ca = agora_hub::ca::Ca::generate("mac").unwrap();
    let group = {
        let store = SqliteStore::open(&dir.join("hub.db")).unwrap();
        let (view, _) = agora_hub::projection::View::rebuild(&store).unwrap();
        view.hub_record.unwrap().group_id
    };
    let record = HubRecord {
        group_id: group,
        epoch: 2,
        serial: 1,
        hub_name: "mac".into(),
        addresses: vec!["mac.example:7443".into()],
        ca_fingerprint: agora_hub::hub_record::ca_fingerprint(new_ca.cert_pem()).unwrap(),
        ca_cert_pem: new_ca.cert_pem().to_string(),
        ..Default::default()
    };
    SqliteStore::open(&dir.join("hub.db"))
        .unwrap()
        .set_setting(
            agora_hub::hub_record::SUPERSEDED_KEY,
            &agora_hub::hub_record::encode(&record).unwrap(),
        )
        .unwrap();
    let start = |typed: &[u8]| at_a_terminal(&home, &["--ui", "none"], &[(RETIRE, typed)], |_| ());

    let (_, seen, came) = start(b"y\r");
    assert_eq!(came, 0, "its node does not follow the record yet: {seen}");
    assert_eq!(r.settings().unwrap(), before);

    agora_node::hub_record::keep(&home.join("data"), &record, "").unwrap();
    std::fs::write(home.join("link").join("ca.pem"), new_ca.cert_pem()).unwrap();
    let (_, seen, came) = start(b"\r");
    assert_eq!(came, 1, "{seen}");
    assert!(seen.contains("Your Agora moved to \"mac\""), "{seen}");
    assert_eq!(r.settings().unwrap(), before);
    let (_, seen, came) = start(b"y\r");
    assert_eq!(came, 0, "asked once: {seen}");
    // Without a terminal nobody is asked.
    std::fs::remove_file(dir.join("hub-role-kept")).unwrap();
    let (_, out) = r.agora(&["--ui", "none"]);
    assert!(!out.contains(RETIRE), "{out}");
    assert_eq!(r.settings().unwrap(), before);

    let (_, status) = r.agora(&["status"]);
    assert!(status.contains("Agora service is running"), "{status}");
    let (ok, seen, came) = start(b"y\r");
    assert!(ok, "{seen}");
    assert_eq!(came, 1, "{seen}");
    let saved = r.settings().unwrap();
    assert_eq!(
        saved.lines().filter(|l| l.starts_with("roles")).count(),
        1,
        "{saved}"
    );
    assert!(saved.contains("roles = [\"node\"]"), "{saved}");
    let rest = |t: &str| -> Vec<String> {
        t.lines()
            .filter(|l| !l.starts_with("roles") && l.contains('='))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(rest(&saved), rest(&before));
    assert!(dir.join("hub.db").exists());
    assert!(!answers(&listen), "{seen}");
}
