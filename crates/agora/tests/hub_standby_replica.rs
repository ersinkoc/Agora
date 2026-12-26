//! ADR-0086 step 4 (t-947 slice 4c1): `agora hub standby run` against a running hub, real processes in scratch homes. A machine enrolls,
//! trusts the owner's terminal key as the owner's, and is allowed; its standby then keeps a copy that follows the hub, listens on no
//! port, keeps its copy when the hub refuses it without a signed withdrawal, deletes it on the owner's signed withdrawal, makes it
//! again when allowed again, and deletes it when the machine itself is revoked.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn agora(home: &Path, args: &[&str]) -> Command {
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
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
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

/// The TCP ports `pid` listens on (Linux `/proc`; `None` where it cannot be read).
fn listening(pid: u32) -> Option<Vec<String>> {
    let fds = std::fs::read_dir(format!("/proc/{pid}/fd")).ok()?;
    let inodes: Vec<String> = fds
        .flatten()
        .filter_map(|e| std::fs::read_link(e.path()).ok())
        .filter_map(|l| {
            let l = l.to_string_lossy().into_owned();
            l.strip_prefix("socket:[")
                .and_then(|r| r.strip_suffix(']'))
                .map(str::to_string)
        })
        .collect();
    let mut out = Vec::new();
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        // A table that cannot be read is an error, never an empty answer (agent-113's review).
        let text = std::fs::read_to_string(table).ok()?;
        for line in text.lines().skip(1) {
            let f: Vec<&str> = line.split_whitespace().collect();
            // local_address, rem_address, st (0A = LISTEN), …, inode
            if f.len() > 9 && f[3] == "0A" && inodes.iter().any(|i| i == f[9]) {
                out.push(f[1].to_string());
            }
        }
    }
    Some(out)
}

fn hub(home: &Path, hub_dir: &Path) -> (Proc, String) {
    let mut child = agora(
        home,
        &["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"],
    )
    .arg(hub_dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    let addr = line
        .split("running on ")
        .nth(1)
        .and_then(|r| r.split(". Its").next())
        .expect(&line)
        .trim()
        .to_string();
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
    (Proc(child), addr)
}

struct Setup {
    root: PathBuf,
    hub: Proc,
    hub_home: PathBuf,
    hub_dir: PathBuf,
    owner: PathBuf,
    laptop: PathBuf,
}

/// A running hub, the owner's terminal key registered as the owner's device, machine `laptop` enrolled, trusting that key as the
/// owner's, and allowed to keep a standby copy.
fn setup(name: &str) -> Setup {
    let root = std::env::temp_dir().join(format!("agora-standby-{name}-{}", std::process::id()));

    let _ = std::fs::remove_dir_all(&root);
    let (hub_home, hub_dir, owner, laptop) = (
        root.join("hub-home"),
        root.join("hub"),
        root.join("owner"),
        root.join("laptop"),
    );
    for d in [&hub_home, &owner, &laptop] {
        std::fs::create_dir_all(d).unwrap();
    }
    let (_hub, addr) = hub(&hub_home, &hub_dir);
    let port = addr.rsplit(':').next().unwrap().to_string();
    let hub_db = hub_dir.join("hub.db");

    // The owner's terminal key, registered as the owner's device (as `agora tui` leaves it).
    let (device, pkcs8) = agora_tui::device::Device::generate().unwrap();
    std::fs::write(owner.join("tui-device.p8"), &pkcs8).unwrap();
    {
        let store = agora_hub::store::SqliteStore::open(&hub_db).unwrap();
        agora_hub::devices::Devices::new(&store)
            .register("owner", &device.registration("Terminal", 1).unwrap(), 1)
            .unwrap();
    }
    // The machine enrolls, then trusts the owner's key as the owner's.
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
    let data = laptop.join("data");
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
            data.to_str().unwrap(),
        ],
    );
    let allow = |verb: &str| {
        run(
            &owner,
            &[
                "hub",
                "standby",
                verb,
                "laptop",
                "--hub-dir",
                hub_dir.to_str().unwrap(),
            ],
        );
    };
    allow("allow");
    Setup {
        root,
        hub: _hub,
        hub_home,
        hub_dir,
        owner,
        laptop,
    }
}

fn allow(s: &Setup, verb: &str) {
    run(
        &s.owner,
        &[
            "hub",
            "standby",
            verb,
            "laptop",
            "--hub-dir",
            s.hub_dir.to_str().unwrap(),
        ],
    );
}

#[test]
fn a_standby_follows_the_hub_and_deletes_its_copy_only_when_it_must() {
    let s = setup("run");
    let (hub_home, hub_dir, laptop) = (s.hub_home.clone(), s.hub_dir.clone(), s.laptop.clone());
    let hub_db = hub_dir.join("hub.db");
    let allow = |verb: &str| allow(&s, verb);

    // The standby: follows, and listens on nothing.
    // The standby's own words are kept, so a wait that times out (on a CI runner) says which way the standby went.
    let standby_log = s.root.join("standby.log");
    let standby = Proc(
        agora(&laptop, &["hub", "standby", "run"])
            .env("AGORA_STANDBY_RETRY_MS", "300")
            .stdout(std::fs::File::create(&standby_log).unwrap())
            .stderr(std::fs::File::create(s.root.join("standby.err")).unwrap())
            .spawn()
            .unwrap(),
    );
    let dir: PathBuf = laptop.join("standby");
    let copy = dir.join("standby.db");
    let caught_up = || {
        max(&copy, "SELECT MAX(pos) FROM events") == max(&hub_db, "SELECT MAX(pos) FROM events")
            && max(&copy, "SELECT MAX(id) FROM audit") == max(&hub_db, "SELECT MAX(id) FROM audit")
    };
    wait("the copy catching up", Duration::from_secs(30), caught_up);
    // Where `/proc` can say (Linux), it must: the check never skips silently there.
    if Path::new("/proc/self/net/tcp").exists() {
        let ports = listening(standby.0.id()).expect("the standby's sockets");
        assert!(ports.is_empty(), "the standby listens on {ports:?}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "the standby's folder is private");
    }
    // It keeps following: a new audit row (an enrollment code) reaches it.
    run(
        &hub_home,
        &["hub", "code", "--hub-dir", hub_dir.to_str().unwrap()],
    );
    wait("the new audit row", Duration::from_secs(30), caught_up);

    // The signer removed on the hub: refused without a signed withdrawal, so the copy is kept.
    let set_signer = |revoked: i64| {
        rusqlite::Connection::open(&hub_db)
            .unwrap()
            .execute(
                "UPDATE user_devices SET revoked_ms = ?1 WHERE user_id = 'owner'",
                [revoked],
            )
            .unwrap();
    };
    set_signer(5);
    let state = || std::fs::read_to_string(dir.join("state")).unwrap_or_default();
    // A wait that says, when it times out, what the standby last wrote and said (its state, its acknowledgement, its output).
    let wait_said = |what: &str, within: Duration, ok: &mut dyn FnMut() -> bool| {
        let end = Instant::now() + within;
        while !ok() {
            if Instant::now() >= end {
                let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
                let tail = |path: &Path| {
                    let text = std::fs::read_to_string(path).unwrap_or_default();
                    let lines: Vec<&str> = text.lines().collect();
                    lines[lines.len().saturating_sub(40)..].join("\n")
                };
                panic!(
                    "{what} did not happen\nstate: {}\nacked: {}\ndeleted: {}\nstandby out:\n{}\nstandby err:\n{}",
                    read("state").trim(),
                    read("acked").trim(),
                    read("deleted").trim(),
                    tail(&standby_log),
                    tail(&s.root.join("standby.err")),
                );
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    wait_said("refused", Duration::from_secs(30), &mut || {
        state().starts_with("refused")
    });
    assert!(
        copy.exists(),
        "kept on a refusal without a signed withdrawal"
    );
    let said = || std::fs::read_to_string(&standby_log).unwrap_or_default();
    assert!(said().contains("The copy is kept"), "{}", said());
    set_signer(0);
    // Served again, proven by an acknowledgement after this moment (`following` is written as soon as the connection opens, before
    // the hub serves or refuses anything); a new audit row gives the hub something to send.
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    run(
        &hub_home,
        &["hub", "code", "--hub-dir", hub_dir.to_str().unwrap()],
    );
    wait_said("served again", Duration::from_secs(30), &mut || {
        state().starts_with("following")
            && std::fs::read_to_string(dir.join("acked"))
                .ok()
                .and_then(|a| a.split_whitespace().nth(2)?.parse::<u64>().ok())
                .is_some_and(|at| at >= since)
    });

    // The owner's signed withdrawal: the copy is deleted, and why is kept.
    allow("withdraw");
    wait_said("the copy deleted", Duration::from_secs(30), &mut || {
        !copy.exists() && dir.join("deleted").exists()
    });
    let deleted = std::fs::read_to_string(dir.join("deleted")).unwrap();
    assert!(deleted.starts_with("withdrawn "), "{deleted}");
    // Refused again and again after the withdrawal, the standby makes no copy (CI run 47345581791: an empty one came back at every
    // retry and was then said to be kept).
    let no_copy = "this machine holds no standby copy";
    let after_deletion = |text: &str| {
        text.split_once("The copy was deleted")
            .map_or(0, |(_, rest)| rest.matches(no_copy).count())
    };
    wait_said(
        "refused three times since",
        Duration::from_secs(30),
        &mut || after_deletion(&said()) >= 3,
    );
    assert!(!copy.exists(), "no copy made by the refused retries");
    assert!(
        !dir.join("standby.db-wal").exists(),
        "nor its write-ahead log"
    );
    assert!(
        !said()
            .split_once("The copy was deleted")
            .is_some_and(|(_, rest)| rest.contains("The copy is kept")),
        "never said to be kept after it was deleted: {}",
        said()
    );

    // Allowed again: a new copy.
    allow("allow");
    // Served again: a new copy, and the deletion's marker goes with its first acknowledgement.
    wait("a new copy", Duration::from_secs(30), || {
        caught_up() && !dir.join("deleted").exists()
    });

    // The machine itself revoked on the hub: the copy is kept and marked since when (agent-113's decision: a hub can say it to every
    // standby, and deleting on a revoked machine cannot be relied on); the owner removes it by hand.
    rusqlite::Connection::open(&hub_db)
        .unwrap()
        .execute(
            "UPDATE devices SET revoked_ms = 9 WHERE node_id = 'laptop'",
            [],
        )
        .unwrap();
    wait("marked revoked", Duration::from_secs(30), || {
        state().starts_with("revoked") && dir.join("revoked").exists()
    });
    assert!(copy.exists(), "kept on a revocation");
    drop(standby);
    scheduler_left_alone(&s.laptop);
    // The hub ends before its folder goes: Windows deletes no file a process still has open.
    drop(s.hub);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// The hub process's CPU time (user + system, in clock ticks) and resident memory (kB), from `/proc` (`None` where it cannot be read).
fn cpu_and_rss(pid: u32) -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after = stat.rsplit_once(") ")?.1;
    let f: Vec<&str> = after.split_whitespace().collect();
    let ticks = f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?;
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let rss = status
        .lines()
        .find(|l| l.starts_with("VmRSS:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    Some((ticks, rss))
}

/// What one standby costs the hub when nothing happens: its CPU time and memory over 60 s without a standby, then 60 s with one
/// following (the 50 ms look for new events, the grant checked every second, a feed round every 4 s). Linux only. Run by hand:
/// `cargo test --release -p agora --test hub_standby_replica standby_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn standby_cost() {
    let s = setup("cost");
    let pid = s.hub.0.id();
    if cpu_and_rss(pid).is_none() {
        return;
    }
    let measure = |label: &str| {
        let (t0, _) = cpu_and_rss(pid).unwrap();
        let mut peak = 0;
        for _ in 0..60 {
            std::thread::sleep(Duration::from_secs(1));
            peak = peak.max(cpu_and_rss(pid).unwrap().1);
        }
        let (t1, rss) = cpu_and_rss(pid).unwrap();
        // Clock ticks are 100 a second on Linux.
        println!(
            "STANDBY_COST hub {label}: CPU {:.2} % of a core over 60 s ({} ticks), RSS {} kB (peak {peak} kB)",
            (t1 - t0) as f64 / 60.0,
            t1 - t0,
            rss
        );
    };
    std::thread::sleep(Duration::from_secs(5));
    measure("without a standby");
    let standby = Proc(
        agora(&s.laptop, &["hub", "standby", "run"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let copy = s.laptop.join("standby").join("standby.db");
    wait("the copy", Duration::from_secs(30), || copy.exists());
    std::thread::sleep(Duration::from_secs(5));
    measure("with one standby following");
    if let Some((t, rss)) = cpu_and_rss(standby.0.id()) {
        println!("STANDBY_COST the standby itself: {t} ticks since its start, RSS {rss} kB");
    }
    drop(standby);
    scheduler_left_alone(&s.laptop);
    // The hub ends before its folder goes: Windows deletes no file a process still has open.
    drop(s.hub);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// Commands run as the standby machine with no login service anywhere ([`no_login_service`]), and a scratch `HOME` and
/// `XDG_CONFIG_HOME`: the user's own services are never reached.
fn isolated(s: &Setup, args: &[&str]) -> (bool, String) {
    let out = agora(&s.laptop, args)
        .env("HOME", s.root.join("fake-home"))
        .env("XDG_CONFIG_HOME", s.root.join("fake-config"))
        .env("AGORA_STANDBY_RETRY_MS", "300")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr),
    )
}

/// ADR-0086 step 4 (t-947 slice 4c2): the standby is a role of the machine. `enable` lists it in `machine.toml` and starts it under its
/// supervisor; `agora status` says how it follows, from its files; `agora down` stops it; `enable` again starts it; `disable` stops it,
/// takes it out and keeps the copy (naming its folder); `--delete-copy --yes` deletes the copy. The hub's own machine cannot enable it.
#[test]
fn the_standby_is_a_role_of_the_machine() {
    let s = setup("role");
    let hub_db = s.hub_dir.join("hub.db");
    let dir = s.laptop.join("standby");
    let copy = dir.join("standby.db");
    let caught_up = || {
        max(&copy, "SELECT MAX(pos) FROM events") == max(&hub_db, "SELECT MAX(pos) FROM events")
            && max(&copy, "SELECT MAX(id) FROM audit") == max(&hub_db, "SELECT MAX(id) FROM audit")
    };
    let lock = s.laptop.join("run").join("standby.lock");
    // Alive as `agora` itself tells: the lock's process with the start time it wrote (any system, not only one with `/proc`).
    let running = || {
        std::fs::read_to_string(&lock).ok().is_some_and(|t| {
            let mut w = t.split_whitespace();
            match (
                w.next().and_then(|p| p.parse::<u32>().ok()),
                w.next().and_then(|s| s.parse::<u64>().ok()),
            ) {
                (Some(pid), Some(start)) => agora_platform::process_start_time(pid) == Some(start),
                _ => false,
            }
        })
    };

    // A freshly mounted empty destination does not mean this machine runs the service.
    let target = s.laptop.join("hub");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("keep"), b"mine").unwrap();
    let (ok, out) = isolated(&s, &["hub", "standby", "enable"]);
    assert!(
        !ok && out.contains(target.to_str().unwrap()) && out.contains("in use"),
        "{out}"
    );
    std::fs::remove_file(target.join("keep")).unwrap();
    let (ok, out) = isolated(&s, &["hub", "standby", "enable"]);
    assert!(ok, "{out}");
    assert!(out.contains("now keeps a standby copy"), "{out}");
    // A machine that joined with `agora node enroll` gets the machine file `agora join` writes (it runs the node), with the standby.
    let machine = std::fs::read_to_string(s.laptop.join("machine.toml")).unwrap();
    assert!(
        machine.contains("\"standby\"") && machine.contains("\"node\""),
        "{machine}"
    );
    wait("the copy catching up", Duration::from_secs(30), caught_up);
    assert!(running());
    // The copy commits a batch before it writes the `acked` file `agora status` reads (standbyrun.rs `on_ack`), so a status read the
    // moment the databases match can still say "nothing committed yet": wait for the line, as a person would see it within a moment.
    let mut out = String::new();
    wait(
        "agora status saying the copy follows",
        Duration::from_secs(15),
        || {
            out = isolated(&s, &["status"]).1;
            out.contains("Standby copy: following your Agora")
        },
    );
    assert!(out.contains("standby copy"), "the role is named: {out}");

    let (ok, out) = isolated(&s, &["down"]);
    assert!(ok, "{out}");
    wait("the standby stopped", Duration::from_secs(15), || {
        !running()
    });
    let (_, out) = isolated(&s, &["status"]);
    assert!(
        out.contains("Standby copy: not running.") && !out.contains("following your Agora"),
        "{out}"
    );
    std::fs::write(target.join("hub.db.lock"), b"").unwrap();
    std::fs::create_dir(target.join(format!(".takeover-{}", "a".repeat(32)))).unwrap();
    let (ok, out) = isolated(&s, &["hub", "standby", "enable"]);
    assert!(ok, "{out}");
    wait(
        "the standby started again",
        Duration::from_secs(15),
        running,
    );

    // Deleting needs a yes: without a terminal and without --yes it is refused, and nothing happened (still listed and running).
    let (ok, out) = isolated(&s, &["hub", "standby", "disable", "--delete-copy"]);
    assert!(!ok && out.contains("needs a yes"), "{out}");
    assert!(running(), "nothing happened");
    assert!(std::fs::read_to_string(s.laptop.join("machine.toml"))
        .unwrap()
        .contains("\"standby\""));

    let (ok, out) = isolated(&s, &["hub", "standby", "disable"]);
    assert!(ok, "{out}");
    assert!(
        out.contains("no longer keeps a standby copy") && out.contains("Its last copy is kept in"),
        "{out}"
    );
    wait("the standby stopped", Duration::from_secs(15), || {
        !running()
    });
    let machine = std::fs::read_to_string(s.laptop.join("machine.toml")).unwrap();
    assert!(
        !machine.contains("\"standby\"") && machine.contains("\"node\""),
        "{machine}"
    );
    assert!(copy.exists(), "disable keeps the copy");
    assert!(
        !dir.join("state").exists(),
        "what it last said goes with it"
    );
    // A supervisor started for a role the machine no longer lists (a login service left behind) refuses.
    let out = agora(
        &s.laptop,
        &["supervise", "standby", "--home", s.laptop.to_str().unwrap()],
    )
    .output()
    .unwrap();
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !out.status.success() && text.contains("no longer keeps a standby copy"),
        "{text}"
    );
    let (ok, out) = isolated(&s, &["hub", "standby", "disable", "--delete-copy", "--yes"]);
    assert!(ok && out.contains("was deleted"), "{out}");
    assert!(!copy.exists());
    // No standby folder at all: nothing to delete, and that is not a failure.
    std::fs::remove_dir_all(&dir).unwrap();
    let (ok, out) = isolated(&s, &["hub", "standby", "disable", "--delete-copy", "--yes"]);
    assert!(ok, "{out}");

    // The hub's own machine: no standby of itself.
    let out = agora(
        &s.hub_home,
        &[
            "hub",
            "standby",
            "enable",
            "--hub-dir",
            s.hub_dir.to_str().unwrap(),
        ],
    )
    .output()
    .unwrap();
    let text =
        String::from_utf8_lossy(&out.stderr).into_owned() + &String::from_utf8_lossy(&out.stdout);
    assert!(
        !out.status.success() && text.contains("runs your Agora itself"),
        "{text}"
    );
    // `enable` asked whether a login service is registered: on Windows the fake answered, never the real Task Scheduler.
    let asked = scheduler_left_alone(&s.laptop);
    assert!(
        !cfg!(windows) || asked > 0,
        "the fake scheduler was never asked"
    );
    // The hub ends before its folder goes: Windows deletes no file a process still has open.
    drop(s.hub);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// t-15525: the node of a release, started by its supervisor, ends a standby copy that still runs an earlier one, once; the copy goes
/// on where it was, in the same file. A standby from before says no version, which is what this one is made to look like.
#[test]
fn a_standby_of_an_earlier_release_goes_on_with_the_nodes() {
    let s = setup("move");
    let hub_db = s.hub_dir.join("hub.db");
    let copy = s.laptop.join("standby").join("standby.db");
    let run = s.laptop.join("run");
    let caught_up =
        || max(&copy, "SELECT MAX(pos) FROM events") == max(&hub_db, "SELECT MAX(pos) FROM events");
    let session =
        || std::fs::read_to_string(s.laptop.join("standby").join("session")).unwrap_or_default();
    let (ok, out) = isolated(&s, &["hub", "standby", "enable"]);
    assert!(ok, "{out}");
    wait("the copy catching up", Duration::from_secs(30), caught_up);
    let (first, supervisor) = (
        session(),
        std::fs::read_to_string(run.join("standby.lock")).unwrap(),
    );
    let version = run.join("standby.version");
    wait("the standby's version", Duration::from_secs(15), || {
        version.exists()
    });
    std::fs::remove_file(&version).unwrap();
    // A mark in the copy that only this file has: a copy made anew would not hold it.
    let mark = "CREATE TABLE IF NOT EXISTS test_same_file (n INTEGER)";
    rusqlite::Connection::open(&copy)
        .unwrap()
        .execute_batch(mark)
        .unwrap();

    // The node as its login service starts it.
    std::fs::create_dir_all(s.laptop.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(&s.laptop, &s.laptop.join("manifests"));
    let home = s.laptop.to_str().unwrap();
    let node = Proc(
        agora(&s.laptop, &["supervise", "node", "--home", home, "--log"])
            .env("HOME", s.root.join("fake-home"))
            .env("XDG_CONFIG_HOME", s.root.join("fake-config"))
            .env("AGORA_STANDBY_MOVE_MS", "500")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait(
        "the standby starting again",
        Duration::from_secs(60),
        || version.exists() && session() != first,
    );
    let second = session();
    let pid = second.split_whitespace().next().unwrap().to_string();
    assert_eq!(
        std::fs::read_to_string(&version).unwrap().trim(),
        format!("{} {pid}", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        std::fs::read_to_string(run.join("standby.lock")).unwrap(),
        supervisor,
        "its supervisor stays"
    );
    assert!(!run.join("standby.update").exists(), "its note was taken");
    wait("the copy following", Duration::from_secs(30), caught_up);
    assert_eq!(max(&copy, "SELECT COUNT(*) FROM test_same_file"), 0);
    let log =
        std::fs::read_to_string(s.laptop.join("logs").join("standby.log")).unwrap_or_default();
    assert_eq!(
        log.matches("the standby copy starts again now to go on with it")
            .count(),
        1,
        "{log}"
    );
    // Once: it runs the node's release now.
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(session(), second);

    let (ok, out) = isolated(&s, &["down"]);
    assert!(ok, "{out}");
    drop(node);
    scheduler_left_alone(&s.laptop);
    drop(s.hub);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// t-15600: nothing answers for a standby, so after one crash `agora status` went on saying that it was not running and would start again
/// shortly. It says so while its supervisor waits, and that it runs once it does.
#[test]
fn a_standby_that_runs_again_after_a_crash_is_shown_as_running() {
    let s = setup("again");
    let version = s.laptop.join("run").join("standby.version");
    let pid = || -> Option<u32> {
        let text = std::fs::read_to_string(&version).ok()?;
        text.split_whitespace().nth(1)?.parse().ok()
    };
    let status = || isolated(&s, &["status"]).1;
    let (ok, out) = isolated(&s, &["hub", "standby", "enable"]);
    assert!(ok, "{out}");
    wait("the standby's version", Duration::from_secs(15), || {
        pid().is_some()
    });
    let first = pid().unwrap();
    let out = status();
    assert!(
        out.contains(&format!("is running (process {first},")),
        "{out}"
    );

    // Within 10 s of its start an end is a refusal, which is not started again.
    std::thread::sleep(Duration::from_secs(12));
    let id = agora_platform::process_identity(first).unwrap();
    agora_platform::kill_one_if_same(&id).unwrap();
    const WAITS: &str = "starts it again shortly (restart 1 of 5)";
    wait("the crash being told", Duration::from_secs(15), || {
        status().contains(WAITS)
    });

    wait(
        "the standby starting again",
        Duration::from_secs(60),
        || pid().is_some_and(|p| p != first),
    );
    let again = pid().unwrap();
    let out = status();
    assert!(
        out.contains(&format!("is running (process {again},"))
            && out.contains("restarted once in the last 10 minutes")
            && !out.contains(WAITS),
        "{out}"
    );

    let (ok, out) = isolated(&s, &["down"]);
    assert!(ok, "{out}");
    scheduler_left_alone(&s.laptop);
    drop(s.hub);
    let _ = std::fs::remove_dir_all(&s.root);
}

/// t-15525: the node ends an earlier standby by force. A standby killed 20 times, at any moment of its run, while the hub writes: the
/// copy is whole every time, never falls back, and is never made anew.
#[test]
fn a_standby_killed_at_any_moment_goes_on_with_the_same_copy() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let s = setup("killed");
    let hub_db = s.hub_dir.join("hub.db");
    let copy = s.laptop.join("standby").join("standby.db");
    const EVENTS: &str = "SELECT MAX(pos) FROM events";
    let caught_up = || max(&copy, EVENTS) == max(&hub_db, EVENTS);
    let standby = || {
        Proc(
            agora(&s.laptop, &["hub", "standby", "run"])
                .env("AGORA_STANDBY_RETRY_MS", "300")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        )
    };
    let first = standby();
    wait("the copy catching up", Duration::from_secs(30), caught_up);
    drop(first);
    // Only this file holds it: a copy made anew would not.
    rusqlite::Connection::open(&copy)
        .unwrap()
        .execute_batch("CREATE TABLE test_same_file (n INTEGER)")
        .unwrap();

    let (stop, written) = (AtomicBool::new(false), AtomicUsize::new(0));
    let store = agora_hub::store::SqliteStore::open(&hub_db).unwrap();
    std::thread::scope(|t| {
        t.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                let seq = written.fetch_add(1, Ordering::Relaxed) as u64 + 1;
                store
                    .append_batch_with_setting("writer", seq, &[(seq, vec![7; 2000])], None)
                    .unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        // The writer ends too when a check below fails.
        struct Stop<'a>(&'a AtomicBool);
        impl Drop for Stop<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let _stop = Stop(&stop);
        let (mut reached, mut moved) = (max(&copy, EVENTS), 0);
        for round in 0..20 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_nanos();
            let ran = Duration::from_millis(300 + u64::from(nanos / 1000 % 2500));
            let killed = standby();
            std::thread::sleep(ran);
            drop(killed);
            let conn = rusqlite::Connection::open(&copy).unwrap();
            let whole: String = conn
                .query_row("PRAGMA integrity_check", [], |r| r.get(0))
                .unwrap();
            assert_eq!(whole, "ok", "round {round}, killed after {ran:?}");
            drop(conn);
            let now = max(&copy, EVENTS);
            assert!(now >= reached, "round {round}: {now} after {reached}");
            moved += usize::from(now > reached);
            reached = now;
            assert_eq!(max(&copy, "SELECT COUNT(*) FROM test_same_file"), 0);
        }
        // The control: it was killed while it copied, not before.
        assert!(moved >= 3, "the copy grew in {moved} of 20 rounds");
    });
    assert!(written.load(Ordering::Relaxed) > 20);
    let last = standby();
    wait("the copy catching up", Duration::from_secs(60), caught_up);
    assert_eq!(max(&copy, "SELECT COUNT(*) FROM test_same_file"), 0);
    drop(last);
    drop(s.hub);
    let _ = std::fs::remove_dir_all(&s.root);
}
