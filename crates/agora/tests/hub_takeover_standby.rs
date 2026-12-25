//! ADR-0086 step 4 (t-947 slice 4e): `agora hub takeover --from-standby`, real processes in scratch homes. A hub with a record of
//! epoch 1, a machine whose standby follows it; while the old hub answers, or the lag is not known, or this machine knows a newer
//! record, or the old hub's name is wrong, nothing is taken over and the machine is as it was (no hub folder, the standby listed and
//! running again). The hub killed (by its own process only), the takeover makes epoch 2 from the copy, ends the standby role, and the
//! new hub starts with an audit chain that verifies across the epoch. This machine's node, running from before the takeover, follows
//! the record and then the new hub's moved listener without a restart (t-966). No real login service is ever reached (a fake `systemctl` first on
//! `PATH`, a fake Task Scheduler program, a scratch `HOME` and `XDG_CONFIG_HOME`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn agora(home: &Path, args: &[&str]) -> Command {
    if matches!(args, ["node", "run", ..]) {
        fake_agent_bin::hide_installed_host(home, &home.join("manifests"));
    }
    let mut c = Command::new(AGORA);
    c.args(args).env("AGORA_HOME", home).env("AGORA_LANG", "en");
    no_login_service(&mut c, home);
    c
}

/// Every command, the hub's and `Drop`'s included, runs with no login service anywhere, beside its scratch home (t-3488): a fake
/// `systemctl` first on `PATH` that knows no unit (Linux), and a fake Task Scheduler program, `AGORA_SCHTASKS` (taken by debug builds,
/// Windows), that lists no task and refuses every change. On macOS (t-6052), debug builds take `AGORA_LAUNCH_AGENTS`, an empty scratch
/// folder, and `AGORA_LAUNCHCTL`, a fake that answers the login session but knows no job and refuses every change. The real systemctl,
/// the real Task Scheduler and the Mac's own LaunchAgents and launchd (where this machine's own `agora-node` job may be registered) are
/// never reached. Each call of the fake scheduler and the fake launchctl is logged; see [`scheduler_left_alone`].
fn no_login_service(c: &mut Command, home: &Path) {
    let fake = fake_bin(home);
    let ctl = fake.join("systemctl");
    if !ctl.exists() {
        std::fs::write(
            &ctl,
            "#!/bin/sh
echo not-found
exit 1
",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&ctl, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let scheduler = fake.join("schtasks.cmd");
    if !scheduler.exists() {
        // `/query /fo csv /nh` (the task list) answers with no task; `/query /tn <name> /xml` and every change fail.
        std::fs::write(
            &scheduler,
            "@echo off
echo %*>>\"%~dp0schtasks.log\"
if /i \"%~1\"==\"/query\" if /i \"%~2\"==\"/fo\" exit /b 0
exit /b 1
",
        )
        .unwrap();
    }
    let launchctl = fake.join("launchctl");
    if !launchctl.exists() {
        // `print gui/<uid>` (the login session) answers; `print gui/<uid>/<label>` knows no job; every change fails.
        std::fs::write(
            &launchctl,
            "#!/bin/sh
echo \"$*\" >>\"$(dirname \"$0\")/launchctl.log\"
case \"$*\" in
  \"print gui/\"*/*) exit 113;;
  \"print gui/\"*) exit 0;;
esac
exit 1
",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&launchctl, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let launch_agents = fake.join("LaunchAgents");
    std::fs::create_dir_all(&launch_agents).unwrap();
    let path = std::env::join_paths(std::iter::once(fake.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    c.env("PATH", path)
        .env("AGORA_SCHTASKS", &scheduler)
        .env("AGORA_LAUNCHCTL", &launchctl)
        .env("AGORA_LAUNCH_AGENTS", &launch_agents);
}

/// The folder of the fake login service programs: beside the scratch homes, which all share one parent.
fn fake_bin(home: &Path) -> PathBuf {
    let fake = home.parent().unwrap().join("fake-bin");
    std::fs::create_dir_all(&fake).unwrap();
    fake
}

/// The fake scheduler was asked for nothing but its task list and task files: no task was made, run, ended or deleted; the fake
/// launchctl only for what launchd has. Returns how often the scheduler was asked (on Windows; elsewhere it is never run).
fn scheduler_left_alone(home: &Path) -> usize {
    let log = std::fs::read_to_string(fake_bin(home).join("schtasks.log")).unwrap_or_default();
    for call in log.lines() {
        let verb = call
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        assert_eq!(
            verb, "/query",
            "the scheduler was asked to change a task: {call}"
        );
    }
    // t-6052: the fake launchctl (macOS) was only asked what launchd has, never to load, start, stop or remove a job.
    let launchd = std::fs::read_to_string(fake_bin(home).join("launchctl.log")).unwrap_or_default();
    for call in launchd.lines() {
        assert_eq!(
            call.split_whitespace().next(),
            Some("print"),
            "launchctl was asked to change a job: {call}"
        );
    }
    log.lines().count()
}

fn run(home: &Path, args: &[&str]) -> String {
    let out = agora(home, args).output().unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "agora {args:?}: {text}");
    text
}

fn wait(what: &str, within: Duration, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + within;
    while !ok() {
        assert!(Instant::now() < end, "{what} did not happen");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn max(db: &Path, sql: &str) -> i64 {
    if !db.exists() {
        return -1;
    }
    let Ok(conn) =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
    else {
        return -1;
    };
    conn.query_row(sql, [], |r| r.get::<_, Option<i64>>(0))
        .ok()
        .flatten()
        .unwrap_or(-1)
}

/// Whether the hub of `db` last recorded `node`'s standby as up to date (`StandbyFollowingChanged`, the hub's own fact). It records that
/// only once it counts the copy attached (ADR-0086 4d-4), which a copy whose database already matches the hub's may not be yet: it
/// is attached from the hub's receipt of its acknowledgement, after the copy committed.
fn hub_counts_attached(db: &Path, node: &str) -> bool {
    hub_counts_attached_after(db, node, 0)
}

/// A restarted hub may still have the previous run's UpToDate event.
fn hub_counts_attached_after(db: &Path, node: &str, after: i64) -> bool {
    use agora_protocol::v1::{event::Body, Event, StandbyFollowing};
    use prost::Message as _;
    let Ok(conn) =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
    else {
        return false;
    };
    let Ok(mut rows) =
        conn.prepare("SELECT payload FROM events WHERE producer = 'hub' AND pos > ?1 ORDER BY pos")
    else {
        return false;
    };
    let Ok(payloads) = rows.query_map([after], |r| r.get::<_, Vec<u8>>(0)) else {
        return false;
    };
    let mut last = None;
    for payload in payloads.flatten() {
        if let Ok(Event {
            body: Some(Body::StandbyFollowingChanged(f)),
            ..
        }) = Event::decode(payload.as_slice())
        {
            if f.node_id == node {
                last = Some(f.state);
            }
        }
    }
    last == Some(StandbyFollowing::UpToDate as i32)
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A hub running on `port` from `hub_dir`; its first line read (it is up).
fn hub(home: &Path, hub_dir: &Path, port: u16) -> Proc {
    let mut child = agora(
        home,
        &[
            "hub",
            "run",
            "--listen",
            &format!("127.0.0.1:{port}"),
            "--hub-dir",
        ],
    )
    .arg(hub_dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut err = child.stderr.take().unwrap();
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    if !line.contains("running on") {
        // Once under load it ended without a line: say how it ended and what it wrote. One that still runs is ended, so the read ends.
        let end = Instant::now() + Duration::from_secs(2);
        let mut status = child.try_wait().unwrap();
        while status.is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
            status = child.try_wait().unwrap();
        }
        let _ = child.kill();
        let _ = child.wait();
        let mut said = Vec::new();
        let _ = std::io::Read::read_to_end(&mut err, &mut said);
        panic!(
            "the hub on port {port} did not say that it runs; first line {line:?}, ended: {status:?} (None: it still ran), errors: {}",
            String::from_utf8_lossy(&said)
        );
    }
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
    std::thread::spawn(move || std::io::copy(&mut err, &mut std::io::sink()));
    Proc(child)
}

struct Machine {
    root: PathBuf,
    laptop: PathBuf,
}

/// A failed test still ends the standby role it started (its supervisor is no child of the test's): `agora down` in the scratch home.
impl Drop for Machine {
    fn drop(&mut self) {
        if self.laptop.exists() {
            let _ = self.agora(&["down"]);
        }
    }
}

impl Machine {
    /// A command on the standby machine, with no login service anywhere ([`no_login_service`]) and a scratch `HOME` and
    /// `XDG_CONFIG_HOME`.
    fn agora(&self, args: &[&str]) -> (bool, String) {
        self.agora_with(&[], args)
    }

    fn agora_with(&self, env: &[(&str, &str)], args: &[&str]) -> (bool, String) {
        let out = agora(&self.laptop, args)
            .envs(env.iter().copied())
            .env("HOME", self.root.join("fake-home"))
            .env("XDG_CONFIG_HOME", self.root.join("fake-config"))
            .env("AGORA_STANDBY_RETRY_MS", "300")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned()
                + &String::from_utf8_lossy(&out.stderr),
        )
    }

    fn standby_running(&self) -> bool {
        std::fs::read_to_string(self.laptop.join("run").join("standby.lock"))
            .ok()
            .is_some_and(|t| {
                let mut w = t.split_whitespace();
                match (
                    w.next().and_then(|p| p.parse::<u32>().ok()),
                    w.next().and_then(|s| s.parse::<u64>().ok()),
                ) {
                    (Some(pid), Some(start)) => {
                        agora_platform::process_start_time(pid) == Some(start)
                    }
                    _ => false,
                }
            })
    }

    fn standby_listed(&self) -> bool {
        std::fs::read_to_string(self.laptop.join("machine.toml"))
            .is_ok_and(|m| m.contains("\"standby\""))
    }

    /// Nothing was taken over from a standby that was not running: no hub folder here, the standby still listed, not started by it.
    fn as_it_was_stopped(&self, out: &str) {
        assert!(
            !self.laptop.join("hub").exists(),
            "a hub folder was left: {out}"
        );
        assert!(self.standby_listed(), "{out}");
        assert!(!self.standby_running(), "{out}");
    }

    /// Nothing was taken over: no hub folder here, the standby still listed and (again) running.
    fn as_it_was(&self, out: &str) {
        assert!(
            !self.laptop.join("hub").exists(),
            "a hub folder was left: {out}"
        );
        assert!(self.standby_listed(), "{out}");
        wait("the standby running again", Duration::from_secs(15), || {
            self.standby_running()
        });
    }
}

#[test]
fn a_standby_copy_takes_over_only_when_it_should() {
    let root = std::env::temp_dir().join(format!("agora-takeover-standby-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (hub_home, hub_dir, laptop) =
        (root.join("hub-home"), root.join("hub"), root.join("laptop"));
    for d in [&hub_home, &laptop, &hub_dir] {
        std::fs::create_dir_all(d).unwrap();
    }
    let port = free_port();
    // The owner's terminal key, on both machines (the owner's device, signing the old record and the takeover).
    let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(hub_home.join("tui-device.p8"), &pkcs8).unwrap();
    std::fs::write(laptop.join("tui-device.p8"), &pkcs8).unwrap();
    // The old hub before its first start: its CA, the owner's device, and its record of epoch 1 (as the owner's window publishes it).
    let ca = agora_hub::ca::Ca::generate("blackview").unwrap();
    std::fs::write(hub_dir.join("ca.pem"), ca.cert_pem()).unwrap();
    std::fs::write(hub_dir.join("ca.key"), ca.key_pem()).unwrap();
    {
        let hub = agora_hub::hub::Hub::open(
            agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap(),
        )
        .unwrap();
        agora_hub::devices::Devices::new(hub.store())
            .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
            .unwrap();
        let mut r = agora_protocol::v1::HubRecord {
            group_id: hub.group_id().unwrap(),
            epoch: 1,
            serial: 1,
            hub_name: "blackview".into(),
            addresses: vec![format!("127.0.0.1:{port}")],
            ca_fingerprint: agora_hub::hub_record::ca_fingerprint(ca.cert_pem()).unwrap(),
            ca_cert_pem: ca.cert_pem().to_string(),
            issued_at_ms: 1,
            signer_device_id: device.id.clone(),
            ..Default::default()
        };
        r.signature = device
            .sign(&agora_protocol::hub_record::signed_message(&r))
            .unwrap();
        hub.publish_hub_record(r, 1).unwrap();
    }
    let mut old_hub = Some(hub(&hub_home, &hub_dir, port));
    let hub_db = hub_dir.join("hub.db");

    // The machine joins, trusts the owner's key as the owner's, is allowed, and keeps the standby copy.
    let code_text = run(
        &hub_home,
        &["hub", "code", "--hub-dir", hub_dir.to_str().unwrap()],
    );
    let code = code_text
        .split("Enrollment code: ")
        .nth(1)
        .and_then(|r| r.split(' ').next())
        .expect(&code_text)
        .to_string();
    run(
        &laptop,
        &[
            "node",
            "enroll",
            "--hub",
            &format!("wss://localhost:{port}"),
            "--ca",
            hub_dir.join("ca.pem").to_str().unwrap(),
            "--code",
            &code,
            "--id",
            "laptop",
        ],
    );
    let fp = agora_node::device_trust::fingerprint(&device.public_key())
        .to_uppercase()
        .replace('-', " ");
    run(
        &laptop,
        &[
            "node",
            "trust",
            "--from-hub",
            "--yes",
            "--fingerprint",
            &fp,
            "--data",
            laptop.join("data").to_str().unwrap(),
        ],
    );
    run(
        &hub_home,
        &[
            "hub",
            "standby",
            "allow",
            "laptop",
            "--hub-dir",
            hub_dir.to_str().unwrap(),
        ],
    );
    let m = Machine {
        root: root.clone(),
        laptop: laptop.clone(),
    };
    let (ok, out) = m.agora(&["hub", "standby", "enable"]);
    assert!(ok, "{out}");
    let copy = laptop.join("standby").join("standby.db");
    // The hub counts the copy attached (it records it up to date) before the copy holding everything is enough: a direct writer asks
    // the hub, and a copy not yet attached there reads as "no standby connected" (CI 47806312380, Windows).
    wait("the copy catching up", Duration::from_secs(30), || {
        hub_counts_attached(&hub_db, "laptop")
            && max(&copy, "SELECT MAX(pos) FROM events")
                == max(&hub_db, "SELECT MAX(pos) FROM events")
            && max(&copy, "SELECT MAX(id) FROM audit") == max(&hub_db, "SELECT MAX(id) FROM audit")
    });
    // ADR-0086 Amendment C: with the standby attached, a direct writer returns with the copy already holding its change (no feed round
    // waited for), and says so.
    let hub_dir_arg = hub_dir.to_str().unwrap();
    let added = run(
        &hub_home,
        &["hub", "user", "add", "dana", "--hub-dir", hub_dir_arg],
    );
    assert!(
        added.contains("The standby copy already holds this change."),
        "{added}"
    );
    assert_eq!(
        max(&copy, "SELECT COUNT(*) FROM users WHERE id = 'dana'"),
        1,
        "{added}"
    );
    let changed = run(
        &hub_home,
        &[
            "hub",
            "user",
            "role",
            "dana",
            "viewer",
            "--hub-dir",
            hub_dir_arg,
        ],
    );
    assert!(
        changed.contains("The standby copy already holds this change."),
        "{changed}"
    );
    assert_eq!(
        max(
            &copy,
            "SELECT COUNT(*) FROM users WHERE id = 'dana' AND role = 'viewer'"
        ),
        1,
        "{changed}"
    );
    let takeover = |extra: &[&str]| {
        let new_port = free_port().to_string();
        let mut args = vec!["hub", "takeover", "--from-standby", "--listen"];
        let listen = format!("127.0.0.1:{new_port}");
        args.push(&listen);
        args.extend_from_slice(extra);
        m.agora(&args)
    };
    let standby = laptop.join("standby");
    let words = |name: &str| -> Vec<u64> {
        std::fs::read_to_string(standby.join(name))
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|w| w.parse().ok())
            .collect()
    };
    // A restart can leave head and acked equal at an older position. The copy may also commit an
    // event before publishing its acknowledgement. Check all four positions together, reading the
    // live hub last, before asking for a takeover with zero positions of lag allowed.
    let caught_up = || {
        let (s, h, a) = (words("session"), words("head"), words("acked"));
        s.len() == 3
            && h.len() == 2
            && a.len() == 3
            && s[2] <= h[1]
            && h[0] == a[0]
            && agora_platform::process_start_time(s[0] as u32) == Some(s[1])
            && standby
                .join(agora_hub::standby_copy::HEAD_STREAM_FILE)
                .is_file()
            && max(&copy, "SELECT MAX(pos) FROM events") == h[0] as i64
            && max(&hub_db, "SELECT MAX(pos) FROM events") == h[0] as i64
    };
    let wait_known = || {
        wait(
            "the copy acknowledging the hub's current position",
            Duration::from_secs(30),
            caught_up,
        )
    };
    let hub_writes = || {
        run(
            &hub_home,
            &["hub", "code", "--hub-dir", hub_dir.to_str().unwrap()],
        );
    };
    wait_known();

    // The interactive decline (a wrong name typed at the question) needs a terminal, which this test has none of: it ends on the same
    // path (`Err` → restore) as the not-asked case right below.
    // Without `--yes` and with nobody to ask: the offer, a warning that the old hub answers, and nothing taken over.
    let (ok, out) = takeover(&[]);
    assert!(
        !ok && out.contains("Careful: the previous machine still answers"),
        "{out}"
    );
    m.as_it_was(&out);
    wait_known();
    // ADR-0086 Amendment D (F2403): the hub and the standby agree on the head, so it comes with every events frame and the lag is
    // known: unattended, no `--accept-unknown-lag` is needed, and only the old hub that answers refuses it.
    assert!(
        standby
            .join(agora_hub::standby_copy::HEAD_STREAM_FILE)
            .is_file(),
        "the head is on the stream"
    );
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview"]);
    assert!(
        !ok && !out.contains("cannot be proven") && out.contains("previous machine still answers"),
        "{out}"
    );
    m.as_it_was(&out);
    wait_known();
    // The old hub still answers: unattended, nothing is taken over.
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview", "--accept-unknown-lag"]);
    assert!(
        !ok && out.contains("previous machine still answers"),
        "{out}"
    );
    m.as_it_was(&out);
    wait_known();
    // At its last contact the copy lacked 50 positions, a second after the head (agent-113's review: positions, not seconds):
    // unattended, refused; `--max-behind-positions 100` lets it through without `--accept-unknown-lag` (Amendment D: a known lag),
    // then refused here by the old hub that answers.
    let lacking = || {
        let (s, a) = (words("session"), words("acked"));
        std::fs::write(standby.join("head"), format!("{} {}\n", a[0] + 50, s[2])).unwrap();
        std::fs::write(
            standby.join("acked"),
            format!("{} {} {}\n", a[0], a[1], s[2] + 1000),
        )
        .unwrap();
    };
    // The run keeping the copy is alive and rewrites `head` and `acked` with every frame it gets, so on a starved core it can put the
    // true files back between the two writes above and the takeover reading them: then the copy lacks nothing and the answer is the
    // old hub's, not the lag. That is the test's race, not a refusal missing, so it tries again (a few times) until the lag it wrote is
    // the one read.
    let mut tries = 0;
    let (ok, out) = loop {
        lacking();
        let (ok, out) = takeover(&["--yes", "--old-hub", "blackview"]);
        if out.contains("lacked 50 positions") || tries == 5 {
            break (ok, out);
        }
        tries += 1;
        m.as_it_was(&out);
        wait_known();
    };
    assert!(
        !ok && out.contains("lacked 50 positions, more than the 0 allowed"),
        "{out}"
    );
    m.as_it_was(&out);
    wait_known();
    lacking();
    let (ok, out) = takeover(&[
        "--yes",
        "--old-hub",
        "blackview",
        "--max-behind-positions",
        "100",
    ]);
    assert!(
        !ok && !out.contains("more than the") && out.contains("previous machine still answers"),
        "{out}"
    );
    m.as_it_was(&out);
    wait_known();

    // Ruling (a): the standby stopped, the hub wrote more, then the hub was lost: how far behind the copy is cannot be told, so an
    // unattended takeover is refused.
    let (ok, out) = m.agora(&["down"]);
    assert!(ok && !m.standby_running(), "{out}");
    hub_writes();
    drop(old_hub.take());
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview"]);
    assert!(!ok && out.contains("is not known"), "{out}");
    m.as_it_was_stopped(&out);
    // The standby stopped (nothing writes its files now), each refused before anything changes:
    // the hub it last asked stepped down for a newer epoch (agent-113's review: someone took over already);
    let state = standby.join("state");
    let state_text = std::fs::read_to_string(&state).unwrap();
    std::fs::write(&state, "refused 1 hub.superseded\n").unwrap();
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview"]);
    assert!(
        !ok && out.contains("A newer address for your Agora is already saved"),
        "{out}"
    );
    m.as_it_was_stopped(&out);
    // fenced off by it before, and only `down` since (agent-113's review: the last word does not hide it);
    std::fs::write(&state, "down 1 closed\n").unwrap();
    std::fs::write(standby.join("fenced"), "hub.superseded 1\n").unwrap();
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview"]);
    assert!(
        !ok && out.contains("A newer address for your Agora is already saved"),
        "{out}"
    );
    m.as_it_was_stopped(&out);
    std::fs::remove_file(standby.join("fenced")).unwrap();
    // `--replace` with a standby copy: refused as a wrong use, before anything;
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview", "--replace"]);
    assert!(!ok, "{out}");
    m.as_it_was_stopped(&out);
    // a word this build does not know;
    std::fs::write(&state, "a_newer_word 1 \n").unwrap();
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview"]);
    assert!(!ok && out.contains("last said \"a_newer_word\""), "{out}");
    m.as_it_was_stopped(&out);
    std::fs::write(&state, &state_text).unwrap();
    // a hub record kept by this machine's node that cannot be read (it could be a newer one);
    let kept = laptop.join("data").join(agora_node::hub_record::FILE);
    assert!(!kept.exists());
    std::fs::write(&kept, b"not a record").unwrap();
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview"]);
    assert!(!ok && out.contains("cannot be read"), "{out}");
    m.as_it_was_stopped(&out);
    // a record of epoch 2, of this group, kept by this machine's node (as a node that followed a takeover keeps it);
    {
        use prost::Message;
        let group = rusqlite::Connection::open_with_flags(
            &copy,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap()
        .query_row(
            "SELECT value FROM settings WHERE key = 'hub.group_id'",
            [],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .unwrap();
        let newer = agora_protocol::v1::HubRecord {
            group_id: String::from_utf8(group).unwrap(),
            epoch: 2,
            serial: 1,
            hub_name: "mac".into(),
            ..Default::default()
        };
        std::fs::write(&kept, newer.encode_to_vec()).unwrap();
    }
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview"]);
    assert!(
        !ok && out.contains("A newer address for your Agora is already saved"),
        "{out}"
    );
    m.as_it_was_stopped(&out);
    std::fs::remove_file(&kept).unwrap();
    // the hub said this machine was removed;
    std::fs::write(standby.join("revoked"), "revoked 1\n").unwrap();
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview"]);
    assert!(!ok && out.contains("this machine was removed"), "{out}");
    m.as_it_was_stopped(&out);
    std::fs::remove_file(standby.join("revoked")).unwrap();
    // the hub folder holds something already (kept as it was, nothing added).
    let used = laptop.join("hub");
    std::fs::create_dir(&used).unwrap();
    std::fs::write(used.join("mine"), b"x").unwrap();
    let (ok, out) = takeover(&["--yes", "--old-hub", "blackview"]);
    assert!(!ok && out.contains("is in use"), "{out}");
    assert!(
        out.contains("--hub-dir DIR") && out.contains("new, empty folder"),
        "{out}"
    );
    assert!(
        out.contains("every later agora hub command") && !out.contains("--replace"),
        "{out}"
    );
    let names: Vec<_> = std::fs::read_dir(&used)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("mine")], "{out}");
    std::fs::remove_dir_all(&used).unwrap();

    // The old hub back, the standby again and caught up with it; then the old hub lost (killed by its own process only).
    let back = |old_hub: &mut Option<Proc>| {
        let previous = max(&hub_db, "SELECT MAX(pos) FROM events");
        assert!(previous >= 0);
        *old_hub = Some(hub(&hub_home, &hub_dir, port));
        let (ok, out) = m.agora(&["hub", "standby", "enable"]);
        assert!(ok, "{out}");
        wait("the standby running", Duration::from_secs(15), || {
            m.standby_running()
        });
        // Attaching writes one more event. Losing the hub between learning that head and
        // acknowledging it leaves a real lag of one throughout the outage.
        wait(
            "the copy acknowledging this hub's attachment",
            Duration::from_secs(30),
            || hub_counts_attached_after(&hub_db, "laptop", previous) && caught_up(),
        );
        drop(old_hub.take());
    };
    // Kill this command alone without unwinding. Each next try must get its own folder, and the final
    // normal takeover below must still work. Reconnect before each stop so the copy has a known lag.
    #[cfg(debug_assertions)]
    {
        let attempts = || {
            std::fs::read_dir(&laptop)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with(".takeover-")
                })
                .collect::<Vec<_>>()
        };
        let mut stop = |step: &str, dest: &Path| {
            back(&mut old_hub);
            let out = agora(
                &laptop,
                &[
                    "hub",
                    "takeover",
                    "--from-standby",
                    "--hub-dir",
                    dest.to_str().unwrap(),
                    "--listen",
                    &format!("127.0.0.1:{}", free_port()),
                    "--yes",
                    "--old-hub",
                    "blackview",
                    "--accept-unknown-lag",
                ],
            )
            .env("HOME", root.join("fake-home"))
            .env("XDG_CONFIG_HOME", root.join("fake-config"))
            .env("AGORA_TEST_TAKEOVER_STOP", step)
            .stdin(Stdio::null())
            .output()
            .unwrap();
            assert_eq!(out.status.code(), Some(91), "{step}: {out:?}");
        };
        let dest = laptop.join("hub");
        let mut earlier = vec![];
        for step in ["created", "export", "keys", "database", "record", "publish"] {
            stop(step, &dest);
            assert!(!dest.exists());
            let dirs = attempts();
            assert_eq!(dirs.len(), earlier.len() + 1);
            assert!(earlier.iter().all(|d| dirs.contains(d)));
            earlier = dirs;
        }
        let orphan = earlier
            .iter()
            .find(|p| p.join("hub-record-epoch2.bin").is_file())
            .unwrap();
        for action in ["run", "takeover", "import"] {
            let (ok, out) = m.agora(&["hub", action, "--hub-dir", orphan.to_str().unwrap()]);
            assert!(!ok && !out.contains("ready to start"), "{out}");
        }
        let complete = laptop.join("published");
        stop("published", &complete);
        for n in ["hub.db", "ca.pem", "ca.key", "hub-record-epoch2.bin"] {
            assert!(complete.join(n).is_file(), "{n}");
        }
        for step in ["ca.key", "ca.pem", "hub-record-epoch2.bin", "hub.db"] {
            let d = laptop.join(format!("stop-{step}"));
            std::fs::create_dir(&d).unwrap();
            std::fs::write(d.join("hub.db.lock"), b"").unwrap();
            stop(step, &d);
            assert!(d.join("hub.db.lock").exists());
            assert_eq!(d.join("hub.db").exists(), step == "hub.db");
            let (ok, out) = takeover(&[
                "--yes",
                "--old-hub",
                "blackview",
                "--accept-unknown-lag",
                "--hub-dir",
                d.to_str().unwrap(),
            ]);
            assert!(!ok && out.contains("--hub-dir DIR"), "{out}");
        }
        let (ok, out) = takeover(&["--yes", "--old-hub", "other", "--accept-unknown-lag"]);
        assert!(
            !ok && out.contains("private keys") && out.contains(".takeover-"),
            "{out}"
        );
        assert!(earlier.iter().all(|d| d.is_dir()));
        assert!(!dest.exists());
    }
    back(&mut old_hub);
    // The old hub's name typed wrong: nothing changes (and the standby, started again, no longer knows its lag: the hub is gone).
    let (ok, out) = takeover(&["--yes", "--old-hub", "mac", "--accept-unknown-lag"]);
    assert!(
        !ok && out.contains("The export is from \"blackview\". You entered \"mac\"."),
        "{out}"
    );
    m.as_it_was(&out);
    back(&mut old_hub);

    // t-966: this machine's node runs from before the takeover (started with the old hub's CA), and is never restarted below.
    let link_up = || {
        std::fs::read_to_string(laptop.join("data").join(agora_node::link_state::FILE))
            .is_ok_and(|s| s.starts_with("up"))
    };
    let node = Proc(
        agora(&laptop, &["node", "run"])
            .env("HOME", root.join("fake-home"))
            .env("XDG_CONFIG_HOME", root.join("fake-config"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait("the node started", Duration::from_secs(20), || {
        laptop
            .join("data")
            .join(agora_node::link_state::FILE)
            .exists()
    });

    // The takeover: epoch 2 from the copy, the standby role ended, the copy kept.
    let new_port = free_port();
    let (ok, out) = m.agora(&[
        "hub",
        "takeover",
        "--from-standby",
        "--listen",
        &format!("127.0.0.1:{new_port}"),
        "--yes",
        "--old-hub",
        "blackview",
    ]);
    assert!(ok, "{out}");
    // ADR-0086 Amendment D: the head came on the stream and the run heard it all along, so the lag is known (none here, the copy had
    // caught up): no `--accept-unknown-lag`, and no audit row for an unknown lag.
    assert!(
        out.contains("lacked 0 positions behind your Agora")
            && out.contains("ready to start here")
            && out.contains(&format!("agora hub run --listen 127.0.0.1:{new_port}\""))
            && !out.contains("now runs your Agora"),
        "{out}"
    );
    let new_dir = laptop.join("hub");
    assert!(new_dir.join("hub-record-epoch2.bin").exists(), "{out}");
    let lag_rows: i64 = rusqlite::Connection::open_with_flags(
        new_dir.join("hub.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap()
    .query_row(
        "SELECT COUNT(*) FROM audit WHERE action LIKE 'hub.takeover_lag_unknown[since=%' AND outcome = 'accepted'",
        [],
        |r| r.get(0),
    )
    .unwrap();
    assert_eq!(lag_rows, 0, "a known lag is no unknown one");
    assert!(
        !new_dir.join("hub.db.from-standby").exists(),
        "the export goes"
    );
    assert!(
        !m.standby_listed() && !m.standby_running(),
        "the standby role ends"
    );
    assert!(copy.exists(), "the copy is kept");
    // The new hub starts on the copy, and its audit chain verifies across the epoch.
    let new_hub = hub(&laptop, &new_dir, new_port);
    // t-966: the running node follows the takeover's record (the owner's command) and reaches the new hub.
    let new_fp = agora_hub::hub_record::ca_fingerprint(
        &std::fs::read_to_string(new_dir.join("ca.pem")).unwrap(),
    )
    .unwrap();
    let (ok, out) = m.agora(&[
        "node",
        "follow",
        new_dir.join("hub-record-epoch2.bin").to_str().unwrap(),
        "--yes",
        "--fingerprint",
        &new_fp,
    ]);
    assert!(ok, "{out}");
    // The record names this machine by its host name; the front door writes its own hub's address as `localhost` (`own_hub_url`),
    // here by hand. The node read the folder's address with the CA it started with only (t-966): this is the CA the record pinned.
    std::fs::write(
        laptop.join("link").join("url"),
        format!("wss://localhost:{new_port}"),
    )
    .unwrap();
    wait(
        "the node reaching the new hub",
        Duration::from_secs(60),
        link_up,
    );
    // The new hub moves its listener, and the link folder names the new address (what the front door writes when its own hub binds
    // a new listener): the node, never restarted, reaches the hub there.
    drop(new_hub);
    wait(
        "the node seeing the hub gone",
        Duration::from_secs(30),
        || !link_up(),
    );
    let moved_port = free_port();
    let new_hub = hub(&laptop, &new_dir, moved_port);
    std::fs::write(
        laptop.join("link").join("url"),
        format!("wss://localhost:{moved_port}"),
    )
    .unwrap();
    wait(
        "the node following the moved listener",
        Duration::from_secs(90),
        link_up,
    );
    drop(node);
    drop(new_hub);
    let out = agora(
        &laptop,
        &[
            "hub",
            "audit",
            "verify",
            "--hub-dir",
            new_dir.to_str().unwrap(),
        ],
    )
    .output()
    .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    // The takeover ended the standby role, asking whether its login service is registered: on Windows the fake answered.
    let asked = scheduler_left_alone(&laptop);
    assert!(
        !cfg!(windows) || asked > 0,
        "the fake scheduler was never asked"
    );
    // Every process of this machine ends before the folder goes: Windows deletes no file a process still has open.
    drop(m);
    let _ = std::fs::remove_dir_all(&root);
}

/// ADR-0086 step 5's ground (t-3558 S0, `docs/reviews/2026-12-06-automatic-hub-takeover-plan.md`): two machines keep a standby copy of
/// one hub. The hub lost, the first takes over (epoch 2). The second, once its machine follows the new record and its node renewed its
/// certificate at the new hub (a standby follows only with a certificate of the hub's own CA), keeps its copy of the new hub: the
/// hub's replicated grant is in force there, and a copy of the epoch before gets a snapshot of the new epoch, never a continuation. From that copy, a takeover while the new hub answers is refused, and the second copy is never fenced by the new hub.
/// What this does not show, and step 5's votes are for: before the second machine hears of epoch 2, nothing but the owner keeps it from
/// taking over too (P4: two records of one epoch are then refused by every machine).
#[test]
fn a_second_standby_follows_the_new_hub_and_cannot_take_over_from_it() {
    let root = std::env::temp_dir().join(format!("agora-two-standbys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (hub_home, hub_dir) = (root.join("hub-home"), root.join("hub"));
    for d in [&hub_home, &hub_dir] {
        std::fs::create_dir_all(d).unwrap();
    }
    let port = free_port();
    let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(hub_home.join("tui-device.p8"), &pkcs8).unwrap();
    let ca = agora_hub::ca::Ca::generate("blackview").unwrap();
    std::fs::write(hub_dir.join("ca.pem"), ca.cert_pem()).unwrap();
    std::fs::write(hub_dir.join("ca.key"), ca.key_pem()).unwrap();
    {
        let hub = agora_hub::hub::Hub::open(
            agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap(),
        )
        .unwrap();
        agora_hub::devices::Devices::new(hub.store())
            .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
            .unwrap();
        let mut r = agora_protocol::v1::HubRecord {
            group_id: hub.group_id().unwrap(),
            epoch: 1,
            serial: 1,
            hub_name: "blackview".into(),
            addresses: vec![format!("127.0.0.1:{port}")],
            ca_fingerprint: agora_hub::hub_record::ca_fingerprint(ca.cert_pem()).unwrap(),
            ca_cert_pem: ca.cert_pem().to_string(),
            issued_at_ms: 1,
            signer_device_id: device.id.clone(),
            ..Default::default()
        };
        r.signature = device
            .sign(&agora_protocol::hub_record::signed_message(&r))
            .unwrap();
        hub.publish_hub_record(r, 1).unwrap();
    }
    let mut old_hub = Some(hub(&hub_home, &hub_dir, port));
    let hub_db = hub_dir.join("hub.db");
    let hub_arg = hub_dir.to_str().unwrap();
    let fp = agora_node::device_trust::fingerprint(&device.public_key())
        .to_uppercase()
        .replace('-', " ");
    // Each machine joins, trusts the owner's key as the owner's, is allowed, and keeps a standby copy that catches up.
    let standby = |name: &str| -> Machine {
        let machine = root.join(name).join("agora");
        std::fs::create_dir_all(&machine).unwrap();
        std::fs::write(machine.join("tui-device.p8"), &pkcs8).unwrap();
        let code_text = run(&hub_home, &["hub", "code", "--hub-dir", hub_arg]);
        let code = code_text
            .split("Enrollment code: ")
            .nth(1)
            .and_then(|r| r.split(' ').next())
            .expect(&code_text)
            .to_string();
        run(
            &machine,
            &[
                "node",
                "enroll",
                "--hub",
                &format!("wss://localhost:{port}"),
                "--ca",
                hub_dir.join("ca.pem").to_str().unwrap(),
                "--code",
                &code,
                "--id",
                name,
            ],
        );
        run(
            &machine,
            &[
                "node",
                "trust",
                "--from-hub",
                "--yes",
                "--fingerprint",
                &fp,
                "--data",
                machine.join("data").to_str().unwrap(),
            ],
        );
        run(
            &hub_home,
            &["hub", "standby", "allow", name, "--hub-dir", hub_arg],
        );
        let m = Machine {
            root: root.join(name),
            laptop: machine,
        };
        let (ok, out) = m.agora(&["hub", "standby", "enable"]);
        assert!(ok, "{out}");
        m
    };
    let (first, second) = (standby("laptop"), standby("desk"));
    let copy = |m: &Machine| m.laptop.join("standby").join("standby.db");
    let caught_up = |m: &Machine, db: &Path| {
        max(&copy(m), "SELECT MAX(pos) FROM events") == max(db, "SELECT MAX(pos) FROM events")
            && max(&copy(m), "SELECT MAX(id) FROM audit") == max(db, "SELECT MAX(id) FROM audit")
    };
    for m in [&first, &second] {
        wait("a copy catching up", Duration::from_secs(30), || {
            caught_up(m, &hub_db)
        });
    }
    // The first machine's run knows its lag (it learned the hub's head after it started), so an unattended takeover may go ahead.
    let known = |m: &Machine| {
        let words = |name: &str| -> Vec<u64> {
            std::fs::read_to_string(m.laptop.join("standby").join(name))
                .unwrap_or_default()
                .split_whitespace()
                .filter_map(|w| w.parse().ok())
                .collect()
        };
        let (s, h) = (words("session"), words("head"));
        s.len() == 3
            && h.len() == 2
            && s[2] <= h[1]
            && agora_platform::process_start_time(s[0] as u32) == Some(s[1])
    };
    wait("the lag known", Duration::from_secs(30), || known(&first));

    // The hub lost; the first machine takes over as "mac" (epoch 2).
    drop(old_hub.take());
    let new_port = free_port();
    let (ok, out) = first.agora(&[
        "hub",
        "takeover",
        "--from-standby",
        "--listen",
        &format!("127.0.0.1:{new_port}"),
        "--name",
        "mac",
        "--yes",
        "--old-hub",
        "blackview",
    ]);
    assert!(ok, "{out}");
    let new_dir = first.laptop.join("hub");
    let new_db = new_dir.join("hub.db");
    // The second machine joined minutes before: its first renewal at the new hub, from a certificate of the CA before, is not held
    // to the hour of the hub before (t-3616).
    let new_hub = hub(&first.laptop, &new_dir, new_port);
    // The second machine has heard nothing yet: its standby still dials the hub that is gone, and its copy is of epoch 1.
    assert!(second.standby_running());
    assert!(
        !second.laptop.join("standby").join("fenced").exists(),
        "nothing fenced the second copy"
    );

    // The second machine follows the record (the owner's command) and dials the new hub there (the front door writes its hub's
    // address as `localhost`).
    let new_fp = agora_hub::hub_record::ca_fingerprint(
        &std::fs::read_to_string(new_dir.join("ca.pem")).unwrap(),
    )
    .unwrap();
    let (ok, out) = second.agora(&[
        "node",
        "follow",
        new_dir.join("hub-record-epoch2.bin").to_str().unwrap(),
        "--yes",
        "--fingerprint",
        &new_fp,
    ]);
    assert!(ok, "{out}");
    std::fs::write(
        second.laptop.join("link").join("url"),
        format!("wss://localhost:{new_port}"),
    )
    .unwrap();
    // Its node reaches the new hub and renews its certificate there (ADR-0086 section 3): the new hub refuses a standby with a
    // certificate of the CA before.
    let link_up = || {
        std::fs::read_to_string(
            second
                .laptop
                .join("data")
                .join(agora_node::link_state::FILE),
        )
        .is_ok_and(|s| s.starts_with("up"))
    };
    let node = Proc(
        agora(&second.laptop, &["node", "run"])
            .env("HOME", root.join("desk").join("fake-home"))
            .env("XDG_CONFIG_HOME", root.join("desk").join("fake-config"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait(
        "the second node reaching the new hub",
        Duration::from_secs(60),
        link_up,
    );
    // Its standby keeps a copy of the new hub: the grant the old hub kept is in force on the new one, and a copy of the epoch before
    // is given a snapshot, then follows. Nothing fences it.
    let state = second.laptop.join("standby").join("state");
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let now = std::fs::read_to_string(&state).unwrap_or_default();
        if now.starts_with("following ")
            && now.contains(&new_port.to_string())
            && caught_up(&second, &new_db)
        {
            break;
        }
        assert!(
            Instant::now() < end,
            "the second copy is not following the new hub: state {now:?}, fenced {:?}, copy {} of {}",
            std::fs::read_to_string(second.laptop.join("standby").join("fenced")).ok(),
            max(&copy(&second), "SELECT MAX(pos) FROM events"),
            max(&new_db, "SELECT MAX(pos) FROM events"),
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        !second.laptop.join("standby").join("fenced").exists(),
        "{:?}",
        std::fs::read_to_string(&state)
    );
    let takeovers = max(
        &copy(&second),
        "SELECT COUNT(*) FROM audit WHERE action = 'hub.takeover[epoch=2]'",
    );
    assert_eq!(takeovers, 1, "the copy holds the new hub's takeover row");
    // From that copy, while the new hub answers, the second machine takes nothing over, and stays the new hub's standby.
    wait("the lag known", Duration::from_secs(30), || known(&second));
    let (ok, out) = second.agora(&[
        "hub",
        "takeover",
        "--from-standby",
        "--listen",
        &format!("127.0.0.1:{}", free_port()),
        "--yes",
        "--old-hub",
        "mac",
    ]);
    assert!(
        !ok && out.contains("previous machine still answers"),
        "{out}"
    );
    second.as_it_was(&out);
    drop(node);
    drop(new_hub);
    drop(second);
    drop(first);
    let _ = std::fs::remove_dir_all(&root);
}

/// ADR-0086 Amendment E (t-3558 S6b): a hub of epoch 1 (a screen password set) and a machine whose standby follows it, caught up with
/// its lag known; the hub then lost. The takeover a won round starts runs here as the candidate starts it (`--auto`), with the round's
/// file written as the round writes it.
struct AutoRig {
    root: PathBuf,
    laptop: PathBuf,
    standby: PathBuf,
    record: agora_protocol::v1::HubRecord,
    port: u16,
    m: Machine,
}

impl AutoRig {
    fn new(name: &str) -> AutoRig {
        let root =
            std::env::temp_dir().join(format!("agora-takeover-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (hub_home, hub_dir, laptop) =
            (root.join("hub-home"), root.join("hub"), root.join("laptop"));
        for d in [&hub_home, &laptop, &hub_dir] {
            std::fs::create_dir_all(d).unwrap();
        }
        fake_agent_bin::hide_installed_host(&root, &laptop.join("manifests"));
        let port = free_port();
        let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
        std::fs::write(hub_home.join("tui-device.p8"), &pkcs8).unwrap();
        std::fs::write(laptop.join("tui-device.p8"), &pkcs8).unwrap();
        let ca = agora_hub::ca::Ca::generate("blackview").unwrap();
        std::fs::write(hub_dir.join("ca.pem"), ca.cert_pem()).unwrap();
        std::fs::write(hub_dir.join("ca.key"), ca.key_pem()).unwrap();
        let record = {
            let hub = agora_hub::hub::Hub::open(
                agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap(),
            )
            .unwrap();
            agora_hub::devices::Devices::new(hub.store())
                .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
                .unwrap();
            // A screen password, so the new hub may listen on every address of a machine that reaches the internet.
            agora_hub::password::ScreenPassword::with_iterations(hub.store(), 1)
                .set("a long enough screen password")
                .unwrap();
            let mut r = agora_protocol::v1::HubRecord {
                group_id: hub.group_id().unwrap(),
                epoch: 1,
                serial: 1,
                hub_name: "blackview".into(),
                addresses: vec![format!("127.0.0.1:{port}")],
                ca_fingerprint: agora_hub::hub_record::ca_fingerprint(ca.cert_pem()).unwrap(),
                ca_cert_pem: ca.cert_pem().to_string(),
                issued_at_ms: 1,
                signer_device_id: device.id.clone(),
                ..Default::default()
            };
            r.signature = device
                .sign(&agora_protocol::hub_record::signed_message(&r))
                .unwrap();
            hub.publish_hub_record(r.clone(), 1).unwrap();
            r
        };
        let mut old_hub = Some(hub(&hub_home, &hub_dir, port));
        let hub_db = hub_dir.join("hub.db");
        let code_text = run(
            &hub_home,
            &["hub", "code", "--hub-dir", hub_dir.to_str().unwrap()],
        );
        let code = code_text
            .split("Enrollment code: ")
            .nth(1)
            .and_then(|r| r.split(' ').next())
            .expect(&code_text)
            .to_string();
        run(
            &laptop,
            &[
                "node",
                "enroll",
                "--hub",
                &format!("wss://localhost:{port}"),
                "--ca",
                hub_dir.join("ca.pem").to_str().unwrap(),
                "--code",
                &code,
                "--id",
                "laptop",
            ],
        );
        let fp = agora_node::device_trust::fingerprint(&device.public_key())
            .to_uppercase()
            .replace('-', " ");
        run(
            &laptop,
            &[
                "node",
                "trust",
                "--from-hub",
                "--yes",
                "--fingerprint",
                &fp,
                "--data",
                laptop.join("data").to_str().unwrap(),
            ],
        );
        run(
            &hub_home,
            &[
                "hub",
                "standby",
                "allow",
                "laptop",
                "--hub-dir",
                hub_dir.to_str().unwrap(),
            ],
        );
        let m = Machine {
            root: root.clone(),
            laptop: laptop.clone(),
        };
        let (ok, out) = m.agora(&["hub", "standby", "enable"]);
        assert!(ok, "{out}");
        let standby = laptop.join("standby");
        let copy = standby.join("standby.db");
        wait("the copy catching up", Duration::from_secs(30), || {
            hub_counts_attached(&hub_db, "laptop")
                && max(&copy, "SELECT MAX(pos) FROM events")
                    == max(&hub_db, "SELECT MAX(pos) FROM events")
                && max(&copy, "SELECT MAX(id) FROM audit")
                    == max(&hub_db, "SELECT MAX(id) FROM audit")
        });
        let words = |name: &str| -> Vec<u64> {
            std::fs::read_to_string(standby.join(name))
                .unwrap_or_default()
                .split_whitespace()
                .filter_map(|w| w.parse().ok())
                .collect()
        };
        // The lag known and none, as an automatic takeover needs it (`standbyrun::could_take_over`, stricter than a typed one, which
        // takes a lower bound of none): the run keeping the copy is alive and learned the hub's head after it started, on the stream (its
        // marker), and the copy acknowledged that head. A hub lost before then leaves the lag unknown for the whole outage. And the hub
        // done writing: its last position the copy's head, unchanged for 2 s. A position written after the copy acked the head (the hub
        // still settling after the standby attached) and lost with the hub before it reached the copy is a true lag of one, and the
        // automatic takeover refuses it (CI 48693465104, Windows: head 3, acked 2).
        let mut steady: Option<(i64, Instant)> = None;
        wait("the lag known and none", Duration::from_secs(30), || {
            let (s, h, a) = (words("session"), words("head"), words("acked"));
            let caught_up = s.len() == 3
                && h.len() == 2
                && a.len() == 3
                && s[2] <= h[1]
                && a[0] >= h[0]
                && max(&hub_db, "SELECT MAX(pos) FROM events") == h[0] as i64
                && standby
                    .join(agora_hub::standby_copy::HEAD_STREAM_FILE)
                    .is_file()
                && agora_platform::process_start_time(s[0] as u32) == Some(s[1]);
            if !caught_up {
                steady = None;
                return false;
            }
            match steady {
                Some((head, since)) if head == h[0] as i64 => {
                    since.elapsed() >= Duration::from_secs(2)
                }
                _ => {
                    steady = Some((h[0] as i64, Instant::now()));
                    false
                }
            }
        });
        // The hub is lost; the standby runs on.
        drop(old_hub.take());
        AutoRig {
            root,
            laptop,
            standby,
            record,
            port,
            m,
        }
    }

    fn listen(&self) -> String {
        format!("0.0.0.0:{}", self.port)
    }

    /// The automatic takeover, as a won round starts it. A refusal's output ends with the standby's files the lag is read from, so a
    /// failing step says which of them it saw.
    fn auto(&self, listen: &str) -> (bool, String) {
        self.auto_with(listen, &[])
    }

    fn auto_with(&self, listen: &str, env: &[(&str, &str)]) -> (bool, String) {
        let (ok, mut out) = self.m.agora_with(
            env,
            &[
                "hub",
                "takeover",
                "--from-standby",
                "--yes",
                "--old-hub",
                "blackview",
                "--auto",
                "--listen",
                listen,
            ],
        );
        if !ok {
            for name in ["session", "head", "acked", "head-stream", "state"] {
                let text = std::fs::read_to_string(self.standby.join(name));
                out.push_str(&format!(
                    "\n[standby {name}] {}",
                    text.as_deref().map_or("(none)", str::trim)
                ));
            }
        }
        (ok, out)
    }

    fn won_file(&self) -> PathBuf {
        self.standby.join("auto-takeover")
    }

    /// The round's file, as the round writes it: private (a file others can write is refused).
    fn won(&self, ago_ms: u64) {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
            - ago_ms;
        agora_platform::write_private(
            &self.won_file(),
            format!(
                "epoch 1\nrecord {}\ncandidate laptop\nvoters laptop mac\nat {at}\n",
                agora_hub::hub_record::takeover_hash(&self.record)
            )
            .as_bytes(),
        )
        .unwrap();
    }
}

impl Drop for AutoRig {
    fn drop(&mut self) {
        let _ = self.m.agora(&["down"]);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Without the round's file, with one too old, or on another listen than the old record's port, nothing is taken over and the standby
/// never stopped. With it: epoch 2 from the copy, a record with none of the takeover part's four fields, the voters audited, the hub
/// started on the old record's port from this machine's roles, and this machine's node following it.
#[cfg(debug_assertions)]
#[test]
fn a_won_round_stopped_at_publication_does_not_start_or_announce_a_hub() {
    let rig = AutoRig::new("won-interrupted");
    rig.won(0);
    let out = agora(
        &rig.laptop,
        &[
            "hub",
            "takeover",
            "--from-standby",
            "--yes",
            "--old-hub",
            "blackview",
            "--auto",
            "--listen",
            &rig.listen(),
        ],
    )
    .env("HOME", rig.m.root.join("fake-home"))
    .env("XDG_CONFIG_HOME", rig.m.root.join("fake-config"))
    .env("AGORA_TEST_TAKEOVER_STOP", "publish")
    .stdin(Stdio::null())
    .output()
    .unwrap();
    assert_eq!(out.status.code(), Some(91), "{out:?}");
    assert!(!rig.won_file().exists());
    assert!(!rig.laptop.join("hub").exists());
    assert!(!String::from_utf8_lossy(&out.stdout).contains("hub-record-epoch"));
    let (ok, _) = rig.auto(&rig.listen());
    assert!(!ok && !rig.laptop.join("hub").exists());
    let d = rig.laptop.join("hub");
    std::fs::create_dir(&d).unwrap();
    std::fs::write(d.join("ca.pem"), b"keep").unwrap();
    rig.won(0);
    let (ok, out) = rig.auto(&rig.listen());
    assert!(
        !ok && out.contains("--hub-dir DIR") && out.contains(d.to_str().unwrap()),
        "{out}"
    );
    assert_eq!(std::fs::read(d.join("ca.pem")).unwrap(), b"keep");
}

#[test]
fn a_won_round_takes_over_starts_the_hub_and_follows_it() {
    let rig = AutoRig::new("auto");
    let (m, laptop, port) = (&rig.m, &rig.laptop, rig.port);
    let listen = rig.listen();
    let won_file = rig.won_file();
    // Typed by a person, or without `--yes`: refused as a wrong use.
    let (ok, out) = m.agora(&["hub", "takeover", "--from-standby", "--auto"]);
    assert!(!ok && out.contains("not understood"), "{out}");
    // No round won.
    let (ok, out) = rig.auto(&listen);
    assert!(!ok && out.contains("did not start (round)"), "{out}");
    m.as_it_was(&out);
    // A round won too long ago: refused, and its file is gone.
    rig.won(31_000);
    let (ok, out) = rig.auto(&listen);
    assert!(!ok && out.contains("did not start (round)"), "{out}");
    assert!(!won_file.exists(), "the file is taken once");
    m.as_it_was(&out);
    // Another listen than the old record's port.
    rig.won(0);
    let (ok, out) = rig.auto(&format!("0.0.0.0:{}", free_port()));
    assert!(!ok && out.contains("did not start (listen)"), "{out}");
    m.as_it_was(&out);

    // The round won now: taken over, the hub started from this machine's roles, and its node following it.
    rig.won(0);
    let (ok, out) = rig.auto(&listen);
    assert!(ok, "{out}");
    assert!(!won_file.exists());
    let new_dir = laptop.join("hub");
    let file = new_dir.join("hub-record-epoch2.bin");
    let r2 = agora_node::hub_record::read_file(&file).expect("the record of epoch 2");
    assert_eq!(r2.epoch, 2);
    assert!(
        r2.takeover_members.is_empty()
            && r2.auto_takeover_until_ms == 0
            && r2.takeover_signature.is_empty()
            && r2.takeover_hub_node_id.is_empty(),
        "a takeover's record carries no takeover part"
    );
    let machine = std::fs::read_to_string(laptop.join("machine.toml")).unwrap();
    assert!(
        machine.contains("\"hub\"")
            && !machine.contains("\"standby\"")
            && machine.contains(&format!("hub_listen = \"{listen}\"")),
        "{machine}"
    );
    wait("the new hub answering", Duration::from_secs(30), || {
        std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
    });
    assert_eq!(
        max(
            &new_dir.join("hub.db"),
            "SELECT COUNT(*) FROM audit WHERE action = 'hub.takeover_auto[epoch=2,voters=laptop+mac]'"
        ),
        1,
        "{out}"
    );
    let kept = agora_node::hub_record::read(&laptop.join("data")).expect("the node follows");
    assert_eq!(kept.epoch, 2, "{out}");
    let (ok, out) = m.agora(&["down"]);
    assert!(ok, "{out}");
    scheduler_left_alone(laptop);
}

/// t-13612: a row of the activity log that a takeover writes itself and that cannot be saved is said, each once, and changes nothing
/// about the takeover: the hub runs here, and only the step that really failed (the node cannot take the record) fails the command.
#[cfg(all(unix, debug_assertions))]
#[test]
fn a_takeover_says_which_of_its_log_entries_are_missing() {
    use std::os::unix::fs::PermissionsExt as _;
    let rig = AutoRig::new("auto-unlogged");
    let data = rig.laptop.join("data");
    let mode = |m| std::fs::set_permissions(&data, std::fs::Permissions::from_mode(m)).unwrap();
    rig.won(0);
    mode(0o500);
    let (ok, out) = rig.auto_with(&rig.listen(), &[("AGORA_TEST_TAKEOVER_UNLOGGED", "1")]);
    mode(0o700);
    assert!(
        !ok && out.contains("some steps after it did not work (node_follow)"),
        "{out}"
    );
    let db = rig.laptop.join("hub").join("hub.db");
    assert_eq!(
        max(
            &db,
            "SELECT COUNT(*) FROM audit WHERE action LIKE 'hub.takeover_auto%'"
        ),
        0
    );
    wait("the new hub answering", Duration::from_secs(30), || {
        std::net::TcpStream::connect(("127.0.0.1", rig.port)).is_ok()
    });
    for entry in [
        "hub.takeover_auto[epoch=2,voters=laptop+mac]",
        "hub.takeover_auto_after[step=node_follow]",
    ] {
        assert_eq!(out.matches(entry).count(), 1, "{entry}: {out}");
    }
}

/// One attempt per outage: a standby started again after the hub was lost does not know how far behind its copy is, so the takeover a
/// won round starts refuses before it stops anything, and the candidate (which checks the same) would not ask again.
#[test]
fn a_standby_started_again_in_the_outage_does_not_take_over() {
    let rig = AutoRig::new("again");
    let m = &rig.m;
    let (ok, out) = m.agora(&["down"]);
    assert!(ok && !m.standby_running(), "{out}");
    let (ok, out) = m.agora(&["hub", "standby", "enable"]);
    assert!(ok, "{out}");
    wait("the standby running again", Duration::from_secs(15), || {
        m.standby_running()
    });
    rig.won(0);
    let (ok, out) = rig.auto(&rig.listen());
    assert!(!ok && out.contains("did not start (lag)"), "{out}");
    m.as_it_was(&out);
    assert!(!rig.won_file().exists());
}

/// Stop must interrupt a reconnect even when the old address accepts TCP but never answers.
#[test]
fn a_standby_stops_while_reconnecting_to_a_silent_hub() {
    let rig = AutoRig::new("silent");
    let listener = std::net::TcpListener::bind(("127.0.0.1", rig.port)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut silent = None;
    wait(
        "the standby reconnecting",
        Duration::from_secs(15),
        || match listener.accept() {
            Ok((socket, _)) => {
                silent = Some(socket);
                true
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => false,
            Err(e) => panic!("accept: {e}"),
        },
    );
    let (ok, out) = rig.m.agora(&["down"]);
    drop(silent);
    assert!(ok && !rig.m.standby_running(), "{out}");
}

/// While the person reads the takeover's question, this machine's node takes the record of another machine's takeover: the right name
/// then takes nothing over (two hubs of one epoch, two CAs), and the machine is as it was.
#[test]
fn a_takeover_made_elsewhere_while_the_question_stands_stops_this_one() {
    use agora_platform::{spawn, PtyConfig};
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let rig = AutoRig::new("elsewhere-meanwhile");
    let base = agora(&rig.laptop, &[]);
    let mut cfg = PtyConfig::new(vec![
        AGORA.into(),
        "hub".into(),
        "takeover".into(),
        "--from-standby".into(),
        "--listen".into(),
        "192.0.2.10:7443".into(),
        "--name".into(),
        "laptop.example".into(),
    ]);
    // What a command on this machine runs with (`Machine::agora`): no login service, scratch folders.
    let mut with = base;
    with.env("HOME", rig.root.join("fake-home"))
        .env("XDG_CONFIG_HOME", rig.root.join("fake-config"));
    for (k, v) in with.get_envs() {
        if let Some(v) = v {
            cfg.env.push((
                k.to_string_lossy().into_owned(),
                v.to_string_lossy().into_owned(),
            ));
        }
    }
    let mut p = spawn(&cfg).expect("spawn takeover");
    let mut seen = String::new();
    let end = Instant::now() + Duration::from_secs(40);
    while !seen.contains("type the previous machine\u{2019}s name") {
        assert!(Instant::now() < end, "never asked; got: {seen:?}");
        if let Ok(chunk) = p.output().recv_timeout(Duration::from_millis(100)) {
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
    }
    // Another machine took over meanwhile: the node keeps that record (its signature was the node's to check).
    let mut other = rig.record.clone();
    other.epoch = 2;
    other.hub_name = "mac".into();
    agora_node::hub_record::keep(&rig.laptop.join("data"), &other, "").unwrap();
    std::thread::sleep(Duration::from_millis(900));
    p.write_input(b"blackview\r").unwrap();
    let status = p.wait().unwrap();
    while let Ok(chunk) = p.output().recv_timeout(Duration::from_millis(300)) {
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    let hub_db = rig.laptop.join("hub").join("hub.db");
    assert!(!hub_db.exists(), "a second hub of epoch 2 was made: {seen}");
    assert!(!status.success(), "{seen}");
    rig.m.as_it_was(&seen);
}
#[test]
fn a_record_without_a_database_must_not_start_an_empty_replacement() {
    let root = std::env::temp_dir().join(format!("agora-partial-record-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let mut failures = Vec::new();
    for case in ["missing", "empty"] {
        let home = root.join(case);
        let dir = home.join("hub");
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("hub.db");
        let record = dir.join("hub-record-epoch2.bin");
        std::fs::write(&record, b"preserve").unwrap();
        if case == "empty" {
            std::fs::write(&db, b"").unwrap();
        }
        let mut child = Proc(
            agora(
                &home,
                &[
                    "hub",
                    "run",
                    "--hub-dir",
                    dir.to_str().unwrap(),
                    "--listen",
                    &format!("127.0.0.1:{}", free_port()),
                ],
            )
            .env("HOME", &home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
        );
        wait(
            "refusal or database creation",
            Duration::from_secs(10),
            || child.0.try_wait().unwrap().is_some() || db.metadata().is_ok_and(|m| m.len() > 0),
        );
        if db.metadata().is_ok_and(|m| m.len() > 0) {
            failures.push(case);
            continue;
        }
        let mut error = String::new();
        std::io::Read::read_to_string(&mut child.0.stderr.take().unwrap(), &mut error).unwrap();
        assert!(!child.0.wait().unwrap().success());
        assert!(
            error.contains("takeover")
                && error.contains("--hub-dir")
                && error.contains(dir.to_str().unwrap()),
            "{error}"
        );
        assert_eq!(std::fs::read(&record).unwrap(), b"preserve");
        assert_eq!(db.exists(), case == "empty");
        assert!(!dir.join("ca.key").exists());
    }
    let _ = std::fs::remove_dir_all(&root);
    assert!(
        failures.is_empty(),
        "started an empty database: {failures:?}"
    );
}
