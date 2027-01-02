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
use std::time::{Duration, Instant};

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
        let s = setup(name, true, true);
        // The nodes these tests start never look for an agent program the person has installed.
        fake_agent_bin::hide_installed_host(&s.home, &s.home.join("manifests"));
        Rig(s)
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

#[path = "support/ports.rs"]
mod ports;
use ports::free_port;

/// Retry bootstrap on a fresh, private fixture. A failed bind must not cause a
/// second takeover to be signed against the already changed fixture.
fn takeover_on_free_port<C>(
    name: &str,
    pick: impl FnMut() -> u16,
    mut prepare: impl FnMut(&Rig) -> C,
    answers: &[(&str, &[u8])],
) -> (Rig, C, String, String, usize) {
    let ((rig, prepared, seen, came), port) =
        ports::start_on_free_port("127.0.0.1", pick, |port| {
            let rig = Rig::new(name);
            let prepared = prepare(&rig);
            let since = ports::StartLogs::new(&rig.0.home);
            let listen = format!("127.0.0.1:{port}");
            let (ok, seen, came) = rig.takeover(&listen, answers);
            if ok {
                Ok((rig, prepared, seen, came))
            } else {
                let failure = format!("{seen}{}", since.read());
                drop(prepared);
                drop(rig);
                Err(failure)
            }
        });
    (rig, prepared, format!("127.0.0.1:{port}"), seen, came)
}

fn answers(listen: &str) -> bool {
    std::net::TcpStream::connect(listen).is_ok()
}

#[test]
fn t19018_an_occupied_first_port_retries_takeover_on_a_fresh_fixture() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let taken = held.local_addr().unwrap().port();
    let mut first = Some(taken);
    let attempts = std::cell::Cell::new(0usize);
    let (r, (), listen, seen, came) = takeover_on_free_port(
        "keep-port-retry",
        || first.take().unwrap_or_else(free_port),
        |r| {
            attempts.set(attempts.get() + 1);
            r.save_settings("[\"node\"]", &r.0.home.join("hub"), "");
        },
        &[(FROM_NOW_ON, b"y\r"), (LOGIN, b"n\r")],
    );
    assert!(first.is_none());
    assert!(attempts.get() >= 2);
    assert_ne!(listen, held.local_addr().unwrap().to_string());
    assert_eq!(came, 2, "{seen}");
    assert!(answers(&listen), "{seen}");
    assert_eq!(agora_node::hub_record::epoch(&r.0.home.join("data")), 2);
    let signed =
        agora_node::hub_record::read_file(&r.hub_dir().join("hub-record-epoch2.bin")).unwrap();
    assert_eq!(r.record(), signed, "the successful fixture signs only once");
}

/// Yes: the settings hold the hub (and what they held), it answers, this machine follows epoch 2, and the record is the one signed at
/// the takeover, also after the hub was stopped and `agora` started it again.
#[test]
fn yes_makes_this_machine_run_the_hub_from_now_on() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let (r, (), listen, seen, came) = takeover_on_free_port(
        "keep-yes",
        free_port,
        |r| {
            r.save_settings("[\"node\"]", &r.0.home.join("hub"), "");
        },
        &[(FROM_NOW_ON, b"y\r"), (LOGIN, b"n\r")],
    );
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

/// A machine whose node starts at login gets the hub registered the same way, and nobody is asked about starting at login. This systemd
/// stand-in registers but starts nothing, so the hub comes up under Agora's own supervisor.
#[test]
fn the_hub_is_registered_where_the_node_is() {
    if std::env::consts::OS == "linux" {
        with_the_node_at_login("keep-service", false);
    }
}

/// The hub's login service is there and on already, which starts nothing by itself: the hub comes up all the same.
#[test]
fn a_hub_service_that_is_on_already_still_gets_its_hub_started() {
    if std::env::consts::OS == "linux" {
        with_the_node_at_login("keep-service-on", true);
    }
}

fn with_the_node_at_login(name: &str, hub_on: bool) {
    let (r, (fake, units, node), listen, seen, came) = takeover_on_free_port(
        name,
        free_port,
        |r| {
            let fake = fake_bin(&r.0.home);
            let systemctl = fake.join("systemctl");
            std::fs::write(
                &systemctl,
                r#"#!/bin/sh
d=$(dirname "$0"); u="$XDG_CONFIG_HOME/systemd/user"
echo "$*" >> "$d/systemctl.log"
shift
case "$1" in
  is-enabled) [ -f "$u/$2" ] && [ -e "$d/on-$2" ] && { echo enabled; exit 0; }
    echo not-found; exit 1;;
  enable) touch "$d/on-$2";;
  show) [ -f "$u/$6" ] && echo "FragmentPath=$u/$6" || echo "FragmentPath="; echo "DropInPaths=";;
esac
exit 0
"#,
            )
            .unwrap();
            assert!(Command::new("chmod")
                .arg("755")
                .arg(&systemctl)
                .status()
                .unwrap()
                .success());
            let units = r.0.root.join("fake-config/systemd/user");
            std::fs::create_dir_all(&units).unwrap();
            let home = r.0.home.canonicalize().unwrap();
            let node = format!(
        "# Login service (ADR-0062 item 6): written and removed by its own service command; edits are not kept.\n[Service]\nWorkingDirectory={}\n",
        home.display()
    );
            std::fs::write(units.join("agora-node.service"), &node).unwrap();
            std::fs::write(fake.join("on-agora-node.service"), "").unwrap();
            if hub_on {
                std::fs::write(units.join("agora-hub.service"), &node).unwrap();
                std::fs::write(fake.join("on-agora-hub.service"), "").unwrap();
            }
            r.save_settings("[\"node\"]", &r.0.home.join("hub"), "");
            (fake, units, node)
        },
        &[(FROM_NOW_ON, b"y\r"), (LOGIN, b"n\r")],
    );
    assert_eq!(came, 1, "{seen}");
    assert!(answers(&listen), "{seen}");
    assert!(seen.contains("(starts when you log in)"), "{seen}");
    let home = r.0.home.canonicalize().unwrap();
    let hub = std::fs::read_to_string(units.join("agora-hub.service")).unwrap();
    assert!(
        hub.contains(&format!("WorkingDirectory={}", home.display())),
        "{hub}"
    );
    assert!(fake.join("on-agora-hub.service").exists());
    assert_eq!(
        std::fs::read_to_string(units.join("agora-node.service")).unwrap(),
        node
    );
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
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(&r.0.export, dir.join("hub.db")).unwrap();
    let port = free_port();
    let listen = format!("127.0.0.1:{port}");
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
    let first_start = std::cell::Cell::new(true);
    let start = |typed: &[u8]| {
        if !first_start.replace(false) {
            // Later starts must expose this home's hub lingering after down.
            return at_a_terminal(&home, &["--ui", "none"], &[(RETIRE, typed)], |_| ());
        }
        // The stepped-down record already names this address. Keep it fixed;
        // only a transient address-in-use result is retried, at most five times.
        ports::start_on_free_port(
            "127.0.0.1",
            || port,
            |_| {
                let since = ports::StartLogs::new(&home);
                let result = at_a_terminal(&home, &["--ui", "none"], &[(RETIRE, typed)], |_| ());
                let failure = format!("{}{}", result.1, since.read());
                if !result.0 && ports::addr_in_use(&failure) {
                    let _ = r.agora(&["down"]);
                    Err(failure)
                } else {
                    // Other outcomes remain visible to the original assertions.
                    Ok(result)
                }
            },
        )
        .0
    };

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

/// There and back: this machine runs the hub, another one takes over, and this machine keeps its hub's entry (the retire question
/// answered with Enter). A takeover back into the same folder is refused while the old hub runs, and without `--replace`, before
/// anything is signed and with words that say what to do; then it makes the next epoch, and plain `agora` serves it.
#[test]
fn a_move_back_into_the_same_folder_says_what_to_do_and_then_works() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let (a, (), listen, _, _) = takeover_on_free_port(
        "back",
        free_port,
        |a| {
            a.save_settings("[\"node\"]", &a.0.home.join("hub"), "");
        },
        &[(FROM_NOW_ON, b"y\r"), (LOGIN, b"n\r")],
    );
    let dir = a.hub_dir();
    let at_a = a.record();
    let export = |from: &Rig, name: &str| {
        let to = from.0.root.join(name);
        let (ok, out) = from.agora(&[
            "hub",
            "export",
            to.to_str().unwrap(),
            "--hub-dir",
            from.hub_dir().to_str().unwrap(),
        ]);
        assert!(ok, "{out}");
        to
    };
    let take = |on: &Rig, from: &Path, listen: &str, old: &str, more: &[&str]| {
        let (from, dir) = (from.display().to_string(), on.hub_dir());
        let mut args = vec!["hub", "takeover", "--from", &from, "--listen", listen];
        args.extend(["--name", "mac.example", "--hub-dir", dir.to_str().unwrap()]);
        args.extend(more);
        let typed = format!("{old}\r");
        at_a_terminal(
            &on.0.home,
            &args,
            &[(OLD_NAME, typed.as_bytes()), (FROM_NOW_ON, b"\r")],
            |_| (),
        )
    };
    let follow = |on: &Rig, r: &HubRecord, file: &Path| {
        let (ok, out) = on.agora(&[
            "node",
            "follow",
            file.to_str().unwrap(),
            "--yes",
            "--fingerprint",
            &r.ca_fingerprint,
        ]);
        assert!(ok, "{out}");
    };

    // Another of the owner's machines, which follows this one, takes over.
    let b = Rig::new("back-b");
    for f in ["tui-device.p8", "link", "data"] {
        let (from, to) = (a.0.home.join(f), b.0.home.join(f));
        if from.is_dir() {
            std::fs::remove_dir_all(&to).unwrap();
            std::fs::create_dir_all(&to).unwrap();
            for e in std::fs::read_dir(&from).unwrap().flatten() {
                if e.path().is_file() {
                    std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
                }
            }
        } else {
            std::fs::copy(from, to).unwrap();
        }
    }
    let other = format!("127.0.0.1:{}", free_port());
    let (ok, seen, _) = take(&b, &export(&a, "a.export"), &other, &at_a.hub_name, &[]);
    assert!(ok, "{seen}");
    let at_b = b.record();
    assert_eq!(at_b.epoch, 3);
    // This machine's hub learned it and stepped down; its node follows; the person keeps the hub's entry.
    let (ok, out) = a.agora(&["down"]);
    assert!(ok, "{out}");
    SqliteStore::open(&dir.join("hub.db"))
        .unwrap()
        .set_setting(
            agora_hub::hub_record::SUPERSEDED_KEY,
            &agora_hub::hub_record::encode(&at_b).unwrap(),
        )
        .unwrap();
    follow(&a, &at_b, &b.hub_dir().join("hub-record-epoch3.bin"));
    let (_, seen, came) = at_a_terminal(&a.0.home, &["--ui", "none"], &[(RETIRE, b"\r")], |_| ());
    assert_eq!(came, 1, "{seen}");
    assert!(answers(&listen), "the old hub runs, stepped down: {seen}");
    let runs = || {
        // On Windows a hub started in the test's terminal ends with it, maybe a moment later: it is started again from outside one.
        let (ok, out) = a.agora(&["down"]);
        assert!(ok, "{out}");
        // One that ends with its terminal can answer a moment longer, and a start would then say that the address is in use.
        let end = Instant::now() + Duration::from_secs(10);
        while answers(&listen) {
            assert!(Instant::now() < end, "{listen} still answers: {out}");
            std::thread::sleep(Duration::from_millis(50));
        }
        let (ok, out) = a.agora(&["--ui", "none"]);
        assert!(ok, "{out}");
        assert!(answers(&listen), "{out}");
    };
    runs();

    let back = export(&b, "b.export");
    let none_signed = |what: &str| {
        assert_eq!(a.record().epoch, 2, "{what}");
        assert!(!dir.join("hub-record-epoch4.bin").exists(), "{what}");
        assert_eq!(agora_node::hub_record::epoch(&a.0.home.join("data")), 3);
    };
    assert!(answers(&listen), "the old hub still runs");
    let (ok, seen, came) = take(&a, &back, &listen, &at_b.hub_name, &["--replace"]);
    assert!(!ok && came == 0, "{seen}");
    assert!(
        seen.contains("agora down") && seen.contains("--replace"),
        "{seen}"
    );
    none_signed("while it runs");
    let (ok, out) = a.agora(&["down"]);
    assert!(ok, "{out}");
    let (ok, seen, came) = take(&a, &back, &listen, &at_b.hub_name, &[]);
    assert!(!ok && came == 0, "{seen}");
    assert!(seen.contains("--replace"), "{seen}");
    none_signed("without --replace");

    // Its settings name this folder and address already, so nothing is asked.
    let (ok, seen, came) = take(&a, &back, &listen, &at_b.hub_name, &["--replace"]);
    assert!(ok, "{seen}");
    assert_eq!(came, 1, "{seen}");
    assert!(seen.contains("Run \"agora\" to start it"), "{seen}");
    let again = a.record();
    assert_eq!(again.epoch, 4);
    follow(&a, &again, &dir.join("hub-record-epoch4.bin"));
    let (_, seen, came) = at_a_terminal(&a.0.home, &["--ui", "none"], &[(RETIRE, b"\r")], |_| ());
    assert_eq!(came, 0, "{seen}");
    assert!(answers(&listen), "{seen}");
    runs();
    let (_, status) = a.agora(&["status"]);
    assert!(!status.contains("stepped down"), "{status}");
}
