//! ADR-0086 Amendment E (t-6793, S8): the automatic takeover on real processes in scratch homes. A hub on one home with its own node, two
//! more machines each with a node and a standby that keeps a copy and answers votes, the owner's signed record naming those two in its
//! takeover part. The drills below kill, pause or cut the hub and watch what the standbys do.
//!
//! **These drills run on a standby that states `hub.auto_takeover.v1` by a test seam, at a scaled clock, on loopback ports.** They are
//! **not** evidence for S6c and not a reason to release the word: S6c, stating the capability in a release, waits for the maintainer's
//! drill on the real machines (docs/reviews/2026-12-10-takeover-drill-runbook.md, t-6638). What they prove is S4 to S6b, the lease, the
//! vote and the takeover, end to end on real processes, as a regression suite.
//!
//! The seams (`--features test-seams`, ADR-0086 E S8; a default build has none of them, and this file is not built without the feature):
//! - `AGORA_STATE_AUTO_TAKEOVER=1`: the standby states the capability in its replication Hello, so the hub takes a takeover part;
//! - `AGORA_VOTE_PORT` and `AGORA_VOTE_PEERS`: three machines on one host cannot all use UDP 7446, so each standby answers on a port of
//!   its own and a candidate asks the others on loopback;
//! - `AGORA_TEST_CLOCK_SCALE=N`: **the standby's monotonic clock runs N times faster.** At the scale used here ([`SCALE`], 30) the hub's
//!   90 s of silence is 3 s, and a candidate's wait (90 s, then 30 s a place in the list) 3 s, 4 s. The consts and the rules are the
//!   real ones; only the standby's elapsed time is scaled. The hub's own lease clock is **not** scaled, so A2, which shows the order of
//!   the two, runs its standbys unscaled too. Read a drill that takes seconds as 90 s of silence on a clock 30 times faster, not as a real 90 s.
//!
//! Every test is `#[ignore]`d (each starts several processes and waits); run them by name, one at a time, under a scratch TMPDIR (never
//! `/tmp`), with the feature on:
//! `TMPDIR=$HOME/.cache/agt-tests-drill cargo test -p agora --features test-seams --test takeover_auto_drill -- --ignored --test-threads=1 --nocapture`
//! No real login service is reached (a fake `systemctl` first on `PATH`, a scratch `HOME` and `XDG_CONFIG_HOME`; on macOS a fake
//! `AGORA_LAUNCHCTL` and an empty `AGORA_LAUNCH_AGENTS`), and every process is the test's own child or is ended by `agora down` in its
//! scratch home.
//!
//! Not here, and why. Each is proved where its rules live, or is not a drill of this rig:
//! - **A4** (an expired or withdrawn grant, a machine not on the list: no takeover), **A6** (a standby paused under 90 s: nothing
//!   happens) and **A7** (two machines only: automatic takeover cannot be switched on) are the rules `agora_core::auto_takeover` tests
//!   (`the_part_is_off_unless_signed_listed_distinct_and_unexpired`, the vote book, the every-assignment majority test) and the decision
//!   chain `standbyrun::tests::a_candidate_asks_only_when_its_takeover_would_pass` and `a_refused_takeover_spends_no_vote_and_sends_nothing`;
//!   a process-level "nothing happened" would only wait past the threshold to see the same refusals those tests assert exactly.
//! - **A3** (two candidates at once, one wins because one vote is given per epoch) is `a_member_votes_once_per_epoch_…` and the
//!   every-assignment majority test. A candidate's wait is 90 s plus 30 s a place in the list, so in this rig laptop always asks before
//!   desk; a real collision would need one standby paused just before its round, which is A5's shape.
//! - **"The node follows the new hub"** is by design the owner's `agora node follow` with the fingerprint check (ADR-0086, an automatic
//!   takeover's record is an ordinary one; runbook 3.4). After A1 only the winner's own node is connected to the new hub, and blackview's
//!   and desk's stay down until it is run: the real run showed exactly that for 30 s. The follow itself is
//!   `hub_takeover_standby.rs::a_second_standby_follows_the_new_hub_and_cannot_take_over_from_it`, and the winner's own node
//!   `a_won_round_takes_over_starts_the_hub_and_follows_it`.
//! - **"The agent keeps answering"** while the hub dies and a standby takes over (nodes are autonomous, invariant 1) is not asserted here;
//!   it would need a project, a manifest and a repository on each node, which `takeover_drill.rs` (`full_takeover`) already has and
//!   shows with its fake agent under load.
//! - **A5** (a SIGSTOPped hub) is the last test below, and it found that a paused hub is **not** taken over: see its doc. It needed no
//!   hub clock seam. **A2** (a hub cut from its standbys) runs on the real clocks behind a loopback relay that is cut; what one host
//!   cannot show of it is in its doc.
//! - The operating system's side of UDP 7446 (a firewall, Local Network, broadcast, the IPv6 group) is `vote_port_os.rs`, which the
//!   Windows and macOS machines run.
#![cfg(feature = "test-seams")]
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

/// The scale of the standby's clock in these drills (see the header).
const SCALE: &str = "30";

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn free_udp_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn wait(what: &str, within: Duration, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + within;
    while !ok() {
        assert!(Instant::now() < end, "{what} did not happen");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The rig's own program file, a second name of the built one (a copy where that cannot be), so a drill may replace it as an update does.
fn program(root: &Path) -> PathBuf {
    let file = root.join("bin").join("agora");
    if !file.exists() {
        std::fs::create_dir_all(root.join("bin")).unwrap();
        if std::fs::hard_link(AGORA, &file).is_err() {
            std::fs::copy(AGORA, &file).unwrap();
        }
    }
    file
}

/// A command of `home`'s machine: no login service anywhere, a scratch `HOME` and `XDG_CONFIG_HOME` beside it.
fn agora(home: &Path, args: &[&str]) -> Command {
    let root = home.parent().unwrap();
    let fake = root.join("fake-bin");
    std::fs::create_dir_all(&fake).unwrap();
    let ctl = fake.join("systemctl");
    if !ctl.exists() {
        std::fs::write(&ctl, "#!/bin/sh\necho not-found\nexit 1\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&ctl, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let launchctl = fake.join("launchctl");
    if !launchctl.exists() {
        std::fs::write(
            &launchctl,
            "#!/bin/sh\ncase \"$*\" in\n  \"print gui/\"*/*) exit 113;;\n  \"print gui/\"*) exit 0;;\nesac\nexit 1\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&launchctl, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let launch_agents = fake.join("LaunchAgents");
    std::fs::create_dir_all(&launch_agents).unwrap();
    let path = std::env::join_paths(std::iter::once(fake.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let mut c = Command::new(program(root));
    c.args(args)
        .env("AGORA_HOME", home)
        .env("AGORA_LANG", "en")
        .env("PATH", path)
        .env("AGORA_LAUNCHCTL", &launchctl)
        .env("AGORA_LAUNCH_AGENTS", &launch_agents)
        .env("HOME", root.join("fake-home"))
        .env("XDG_CONFIG_HOME", root.join("fake-config"))
        .stdin(Stdio::null());
    c
}

fn run(home: &Path, args: &[&str]) -> String {
    let out = agora(home, args).output().unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "agora {args:?}: {text}");
    text
}

/// A hub running from `hub_dir` on `port`; its first line read (it is up).
fn hub(home: &Path, hub_dir: &Path, port: u16) -> Proc {
    let mut child = agora(
        home,
        &[
            "hub",
            "run",
            "--listen",
            &format!("0.0.0.0:{port}"),
            "--hub-dir",
        ],
    )
    .arg(hub_dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.contains("running on"), "{line}");
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
    Proc(child)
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

/// A machine of the drill: its home, its name, and the vote port its standby answers on.
struct Machine {
    name: String,
    home: PathBuf,
    port: u16,
    /// Its standby's clock runs [`SCALE`] times faster.
    scaled: bool,
}

impl Machine {
    /// A command of this machine's standby side, with the drill's seams: the capability stated, this machine's vote port, the other
    /// machines' ports to ask, and the scaled clock.
    fn seamed(&self, args: &[&str], peers: &[u16]) -> Command {
        let mut c = agora(&self.home, args);
        c.env("AGORA_STATE_AUTO_TAKEOVER", "1")
            .env("AGORA_VOTE_PORT", self.port.to_string())
            .env(
                "AGORA_VOTE_PEERS",
                peers
                    .iter()
                    .map(u16::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
            )
            .env("AGORA_STANDBY_RETRY_MS", "300");
        if self.scaled {
            c.env("AGORA_TEST_CLOCK_SCALE", SCALE);
        }
        c
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        if self.home.exists() {
            // Said, not asserted: a panic here, while a failed drill unwinds, would end the run with the other machines still up.
            match agora(&self.home, &["down"]).output() {
                Ok(o) if o.status.success() => {}
                o => eprintln!(
                    "{}: `agora down` failed, its processes may still run: {o:?}",
                    self.name
                ),
            }
        }
    }
}

/// A TCP relay on loopback before the hub at `to`, on `port`, for a cut that needs no root: cut, it ends what it carries and closes its
/// listener, so a machine behind it is refused, as by an address where nothing is; healed, it listens on the same port again. The hub runs
/// on throughout.
struct Relay {
    port: u16,
    to: u16,
    cut: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Relay {
    fn new(to: u16) -> Relay {
        use std::net::{Shutdown, TcpListener, TcpStream};
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let cut = std::sync::Arc::new(AtomicBool::new(false));
        let off = std::sync::Arc::clone(&cut);
        // It ends with the test's process.
        std::thread::spawn(move || {
            let mut listener = Some(listener);
            let mut carried: Vec<TcpStream> = Vec::new();
            loop {
                if off.load(SeqCst) {
                    listener = None;
                    for s in carried.drain(..) {
                        let _ = s.shutdown(Shutdown::Both);
                    }
                } else if listener.is_none() {
                    listener = TcpListener::bind(("127.0.0.1", port)).ok();
                }
                let accepted = listener.as_ref().and_then(|l| {
                    let _ = l.set_nonblocking(true);
                    l.accept().ok()
                });
                let Some((inbound, _)) = accepted else {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                };
                let _ = inbound.set_nonblocking(false);
                let Ok(outbound) = TcpStream::connect(("127.0.0.1", to)) else {
                    continue;
                };
                for (mut from, mut into) in [
                    (inbound.try_clone().unwrap(), outbound.try_clone().unwrap()),
                    (outbound.try_clone().unwrap(), inbound.try_clone().unwrap()),
                ] {
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut from, &mut into);
                        let _ = from.shutdown(Shutdown::Both);
                        let _ = into.shutdown(Shutdown::Both);
                    });
                }
                carried.extend([inbound, outbound]);
            }
        });
        Relay { port, to, cut }
    }

    fn set_cut(&self, cut: bool) {
        self.cut.store(cut, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The scratch folder of a drill: removed at the end, a failed one kept for reading when `AGORA_DRILL_KEEP` is set.
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        if std::env::var_os("AGORA_DRILL_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// The rig: a hub of epoch 1 on its own machine ("blackview") with its node, and two machines ("laptop", "desk"), each with a node that
/// joined it, trusts the owner's key, holds a standby permission and keeps a standby copy that has caught up, and the owner's signed
/// record whose takeover part lists both (laptop first), in force for a day. `hub` is the running hub.
struct Rig {
    hub_home: PathBuf,
    hub_dir: PathBuf,
    port: u16,
    hub: Option<Proc>,
    /// The nodes of the hub's own machine and of the two others, running (the hub knows a machine by its node's connection).
    _nodes: Vec<Proc>,
    machines: Vec<Machine>,
    /// Last: fields are dropped in this order, and a machine's `agora down` needs its home.
    _root: Root,
}

impl Rig {
    fn new(name: &str) -> Rig {
        Self::build(name, None, true)
    }

    /// `relay`: the two other machines, and the record's address, reach the hub only through it; the hub's own node goes straight.
    fn build(name: &str, relay: Option<&Relay>, scaled: bool) -> Rig {
        let root = std::env::temp_dir().join(format!("agora-auto-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let guard = Root(root.clone());
        let (hub_home, hub_dir) = (root.join("blackview").join("agora"), root.join("hub"));
        for d in [&hub_home, &hub_dir] {
            std::fs::create_dir_all(d).unwrap();
        }
        fake_agent_bin::hide_installed_host(&hub_home, &hub_home.join("manifests"));
        let port = relay.map_or_else(free_port, |r| r.to);
        let shown = relay.map_or(port, |r| r.port);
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
            // A screen password, so the hub may listen on every address a takeover's record names.
            agora_hub::password::ScreenPassword::with_iterations(hub.store(), 1)
                .set("a long enough screen password")
                .unwrap();
            let mut r = agora_protocol::v1::HubRecord {
                group_id: hub.group_id().unwrap(),
                epoch: 1,
                serial: 1,
                hub_name: "blackview".into(),
                addresses: vec![format!("127.0.0.1:{shown}")],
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
        let hub_proc = hub(&hub_home, &hub_dir, port);
        let hub_arg = hub_dir.to_str().unwrap().to_string();
        let fp = agora_node::device_trust::fingerprint(&device.public_key())
            .to_uppercase()
            .replace('-', " ");
        let enroll = |home: &Path, id: &str, port: u16| {
            let code_text = run(&hub_home, &["hub", "code", "--hub-dir", &hub_arg]);
            let code = code_text
                .split("Enrollment code: ")
                .nth(1)
                .and_then(|r| r.split(' ').next())
                .expect(&code_text)
                .to_string();
            run(
                home,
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
                    id,
                ],
            );
            run(
                home,
                &[
                    "node",
                    "trust",
                    "--from-hub",
                    "--yes",
                    "--fingerprint",
                    &fp,
                    "--data",
                    home.join("data").to_str().unwrap(),
                ],
            );
        };
        // The hub's own machine has a node of its own: the hub knows which machine it runs on.
        enroll(&hub_home, "blackview", port);
        let mut machines = Vec::new();
        for member in ["laptop", "desk"] {
            let home = root.join(member).join("agora");
            std::fs::create_dir_all(&home).unwrap();
            fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
            std::fs::write(home.join("tui-device.p8"), &pkcs8).unwrap();
            enroll(&home, member, shown);
            run(
                &hub_home,
                &["hub", "standby", "allow", member, "--hub-dir", &hub_arg],
            );
            machines.push(Machine {
                name: member.to_string(),
                home,
                port: free_udp_port(),
                scaled,
            });
        }
        // Each standby asks the others, on their ports.
        let ports: Vec<u16> = machines.iter().map(|m| m.port).collect();
        for m in &machines {
            let others: Vec<u16> = ports.iter().copied().filter(|p| *p != m.port).collect();
            let out = m
                .seamed(&["hub", "standby", "enable"], &others)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let hub_db = hub_dir.join("hub.db");
        for m in &machines {
            let copy = m.home.join("standby").join("standby.db");
            wait("a copy catching up", Duration::from_secs(60), || {
                max(&copy, "SELECT MAX(pos) FROM events")
                    == max(&hub_db, "SELECT MAX(pos) FROM events")
            });
        }
        // Every machine's node runs, so the hub's snapshot lists each and marks the one that runs from the hub's own home.
        let mut nodes = Vec::new();
        for home in std::iter::once(&hub_home).chain(machines.iter().map(|m| &m.home)) {
            nodes.push(Proc(
                agora(home, &["node", "run"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap(),
            ));
            wait("a node joining", Duration::from_secs(60), || {
                std::fs::read_to_string(home.join("data").join(agora_node::link_state::FILE))
                    .is_ok_and(|s| s.starts_with("up"))
            });
        }
        Rig {
            _root: guard,
            hub_home,
            hub_dir,
            port,
            hub: Some(hub_proc),
            _nodes: nodes,
            machines,
        }
    }

    fn hub_db(&self) -> PathBuf {
        self.hub_dir.join("hub.db")
    }
}

/// The rig comes up: a hub of epoch 1, two machines each with a node and a standby whose copy caught up with the hub's events and audit.
/// The takeover part is the next step (A1 builds on it).
#[test]
#[ignore = "starts a hub, three nodes and two standbys; run by name under a scratch TMPDIR"]
fn the_rig_comes_up_with_two_standbys_following_the_hub() {
    let rig = Rig::new("rig");
    assert!(rig.hub.is_some());
    assert_eq!(rig.machines.len(), 2);
    let head = max(&rig.hub_db(), "SELECT MAX(pos) FROM events");
    assert!(head > 0, "the hub has events");
    for m in &rig.machines {
        let copy = m.home.join("standby").join("standby.db");
        assert_eq!(
            max(&copy, "SELECT MAX(pos) FROM events"),
            head,
            "{}'s copy",
            m.name
        );
    }
    let _ = (&rig.hub_home, rig.port);
}

/// The owner signs the takeover part naming both machines (laptop first); the hub takes it because their standbys state the capability.
/// Returns the command's words.
impl Rig {
    fn publish_part(&self) -> String {
        let out = agora(
            &self.hub_home,
            &[
                "hub",
                "record",
                "--takeover",
                "laptop,desk",
                "--days",
                "1",
                "--yes",
                "--hub-dir",
                self.hub_dir.to_str().unwrap(),
            ],
        )
        .output()
        .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{text}");
        text
    }
}

/// A1, the hub killed: the owner has signed the takeover part for laptop then desk; the hub's process is killed. Within the (scaled)
/// silence and the candidate's wait, exactly one standby wins the vote and takes over: the new hub (epoch 2) runs from its machine.
#[test]
#[ignore = "starts a hub, three nodes and two standbys; run by name under a scratch TMPDIR"]
fn a1_a_killed_hub_is_taken_over_by_exactly_one_standby() {
    killed_hub_is_taken_over("a1", false);
}

/// F518969: the same when an update replaced the program under the running standbys: Linux names the file they run "... (deleted)", and
/// the takeover is started from the one that is there now.
#[test]
#[ignore = "starts a hub, three nodes and two standbys; run by name under a scratch TMPDIR"]
fn a1_a_standby_whose_program_was_replaced_takes_over_too() {
    killed_hub_is_taken_over("a1-replaced", true);
}

fn killed_hub_is_taken_over(name: &str, replaced: bool) {
    let mut rig = Rig::new(name);
    rig.publish_part();
    // Both standbys have to have taken the part and opened their vote listener before the hub goes: a copy caught up with the record.
    let hub_db = rig.hub_db();
    for m in &rig.machines {
        let copy = m.home.join("standby").join("standby.db");
        wait(
            "the part reaching the copy",
            Duration::from_secs(60),
            || {
                max(&copy, "SELECT MAX(pos) FROM events")
                    == max(&hub_db, "SELECT MAX(pos) FROM events")
            },
        );
    }
    if replaced {
        let root = rig.machines[0].home.parent().unwrap();
        std::fs::remove_file(program(root)).unwrap();
        program(root);
    }
    let killed = Instant::now();
    drop(rig.hub.take());
    // One of them takes over: a hub folder appears on its machine and a hub of epoch 2 answers there.
    let mut winner: Option<usize> = None;
    wait("a standby taking over", Duration::from_secs(120), || {
        winner = rig
            .machines
            .iter()
            .position(|m| m.home.join("hub").join("hub.db").exists());
        winner.is_some()
    });
    let winner = winner.unwrap();
    eprintln!(
        "{} took over {:.1}s after the hub was killed",
        rig.machines[winner].name,
        killed.elapsed().as_secs_f64()
    );
    // Exactly one: the other has no hub folder.
    for (i, m) in rig.machines.iter().enumerate() {
        if i != winner {
            assert!(
                !m.home.join("hub").join("hub.db").exists(),
                "{} took over as well",
                m.name
            );
        }
    }
    // The first on the owner's list won, and its new hub's audit says how: a takeover of epoch 2 by the vote of both machines.
    assert_eq!(rig.machines[winner].name, "laptop", "the list's first");
    let new_db = rig.machines[winner].home.join("hub").join("hub.db");
    wait("the takeover's audit rows", Duration::from_secs(30), || {
        audit_rows(&new_db, "hub.takeover[epoch=2]") == 1
            && audit_rows(&new_db, "hub.takeover_auto[epoch=2,voters=desk+laptop]") == 1
    });
    assert!(
        rig.machines[winner]
            .home
            .join("hub")
            .join("hub-record-epoch2.bin")
            .is_file(),
        "the record of epoch 2"
    );
    // Its hub is started last, after the record: the drill ends only then, or `agora down` finds none and the hub stays behind.
    let lock = rig.machines[winner].home.join("run").join("hub.lock");
    wait("the winner's hub starting", Duration::from_secs(30), || {
        lock.exists()
    });
}

/// Sends `signal` (`STOP`, `CONT`) to a process of the drill.
fn signal(pid: u32, signal: &str) {
    let ok = Command::new("kill")
        .args([&format!("-{signal}"), &pid.to_string()])
        .status()
        .unwrap()
        .success();
    assert!(ok, "kill -{signal} {pid}");
}

/// The last lines of a machine's standby log, for the failure message of a drill that waited for a takeover.
fn standby_log_tail(m: &Machine) -> String {
    let text = std::fs::read_to_string(m.home.join("logs").join("standby.log")).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(12)..].join("\n")
}

/// A5, a paused hub (ADR-0086 Amendment E, the plan's S8): the hub's process is stopped (SIGSTOP), as a wedged one is: its kernel still
/// accepts connections and nothing answers them. The plan expected the standbys to take it over once the (scaled) silence and the
/// candidate's wait had passed, and the hub to step down on SIGCONT. **Run on 2026-12-14 that does not happen, and this test pins what
/// does:** the standbys' probe of the old hub's addresses (`takeovercmd::probe`) is a TCP connect, which a stopped process's kernel
/// completes, so both standbys log `old_hub_answers` and never ask for a vote; no second hub starts, and the woken hub is still the hub
/// (it is never superseded). That keeps the one-hub rule (no split brain) and leaves a wedged hub without a takeover: a decision for the maintainer (the probe
/// could need an answer, not only a connection; the follow-up line is added with it). When it does, this test turns
/// into the plan's A5 (a standby takes over; the hub steps down on SIGCONT) and A1 stays the control that a killed hub is taken over.
#[test]
#[ignore = "starts a hub, three nodes and two standbys; run by name under a scratch TMPDIR"]
fn a5_a_paused_hub_is_not_taken_over_because_its_kernel_still_answers() {
    let mut rig = Rig::new("a5");
    rig.publish_part();
    let hub_db = rig.hub_db();
    for m in &rig.machines {
        let copy = m.home.join("standby").join("standby.db");
        wait(
            "the part reaching the copy",
            Duration::from_secs(60),
            || {
                max(&copy, "SELECT MAX(pos) FROM events")
                    == max(&hub_db, "SELECT MAX(pos) FROM events")
            },
        );
    }
    let pid = rig.hub.as_ref().unwrap().0.id();
    signal(pid, "STOP");
    // A1 took over in about 12 s; four times that, with the hub stopped the whole time, and no standby has started one.
    let end = Instant::now() + Duration::from_secs(50);
    let mut refused = [false, false];
    while Instant::now() < end && !(refused[0] && refused[1]) {
        for (i, m) in rig.machines.iter().enumerate() {
            refused[i] = standby_log_tail(m).contains("(old_hub_answers)");
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    std::thread::sleep(Duration::from_secs(10));
    let logs: Vec<String> = rig.machines.iter().map(standby_log_tail).collect();
    signal(pid, "CONT");
    for (m, log) in rig.machines.iter().zip(&logs) {
        assert!(
            log.contains("(old_hub_answers)"),
            "{} did not refuse for the old hub answering; its log:\n{log}",
            m.name
        );
        assert!(
            !m.home.join("hub").join("hub.db").exists(),
            "{} took over a paused hub",
            m.name
        );
    }
    // The woken hub is still the hub: its process lives and no record of another epoch reached it.
    std::thread::sleep(Duration::from_secs(5));
    assert!(
        rig.hub.as_mut().unwrap().0.try_wait().unwrap().is_none(),
        "the woken hub ended"
    );
    assert_eq!(audit_rows(&hub_db, "hub.superseded[epoch=2]"), 0);
}

/// A2, the hub cut off alone (the plan's S8), **on the real clocks** (about two and a half minutes), since what it shows is their order: the
/// hub runs on but hears none of its two standbys, so by its 60 s lease it stops serving before either standby's 90 s of silence is over
/// and it may ask for votes; when the link is back before anyone took over, it serves again and is still the hub.
///
/// What one host cannot show is the takeover itself while the old hub lives: the owner's record names the machine's own addresses, where
/// the old hub goes on answering past the relay, so both standbys rightly refuse (`old_hub_answers`), and a winner's hub would listen on
/// the port the old one holds. That a majority takes over once is A1; that the old hub then steps down over a healed link is
/// `hub_takeover_partition.rs`. Both in one run need two hosts or two network namespaces.
#[test]
#[ignore = "starts a hub, three nodes and two standbys, and takes minutes; run by name under a scratch TMPDIR"]
fn a2_a_hub_cut_off_stops_serving_before_a_standby_may_ask_and_serves_again_when_healed() {
    let relay = Relay::new(free_port());
    let mut rig = Rig::build("a2", Some(&relay), false);
    rig.publish_part();
    let hub_db = rig.hub_db();
    for m in &rig.machines {
        let copy = m.home.join("standby").join("standby.db");
        wait(
            "the part reaching the copy",
            Duration::from_secs(60),
            || {
                max(&copy, "SELECT MAX(pos) FROM events")
                    == max(&hub_db, "SELECT MAX(pos) FROM events")
            },
        );
    }
    // The hub enforces its lease and holds it: it has paused nobody.
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(
        audit_rows(&hub_db, LAPSED),
        0,
        "the lease holds before the cut"
    );
    relay.set_cut(true);
    let cut = Instant::now();
    let asks = |m: &Machine| standby_log_tail(m).contains("may ask for votes");
    wait("the hub's lease to lapse", Duration::from_secs(75), || {
        audit_rows(&hub_db, LAPSED) == 1
    });
    let lapsed = cut.elapsed();
    assert!(lapsed > Duration::from_secs(30), "by its lease: {lapsed:?}");
    assert!(
        !rig.machines.iter().any(asks),
        "a standby may ask while the hub may still serve"
    );
    // The first on the owner's list, then the other 30 s later.
    let mut may_ask = [None, None];
    wait(
        "both standbys wanting to ask",
        Duration::from_secs(120),
        || {
            for (at, m) in may_ask.iter_mut().zip(&rig.machines) {
                if at.is_none() && asks(m) {
                    *at = Some(cut.elapsed());
                }
            }
            may_ask.iter().all(Option::is_some)
        },
    );
    eprintln!("after the cut: the hub stopped serving at {lapsed:?}, the standbys might ask at {may_ask:?}");
    assert!(may_ask[0] < may_ask[1], "the list's first asks first");
    for m in &rig.machines {
        assert!(standby_log_tail(m).contains("(old_hub_answers)"));
        assert!(!m.home.join("hub").join("hub.db").exists(), "{}", m.name);
    }
    assert_eq!(audit_rows(&hub_db, "hub.lease_regained"), 0, "still cut");
    relay.set_cut(false);
    let healed = Instant::now();
    wait("the hub serving again", Duration::from_secs(60), || {
        audit_rows(&hub_db, "hub.lease_regained") == 1
    });
    eprintln!(
        "it served again {:?} after the link was back",
        healed.elapsed()
    );
    assert!(
        rig.hub.as_mut().unwrap().0.try_wait().unwrap().is_none(),
        "the hub ran on throughout"
    );
    assert_eq!(audit_rows(&hub_db, "hub.superseded[epoch=2]"), 0);
}

/// The hub alone of three.
const LAPSED: &str = "hub.lease_lapsed[heard=1,of=3]";

/// How many audit rows of the hub at `db` have exactly this action.
fn audit_rows(db: &Path, action: &str) -> i64 {
    let Ok(conn) =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
    else {
        return -1;
    };
    conn.query_row(
        "SELECT COUNT(*) FROM audit WHERE action = ?1",
        [action],
        |r| r.get(0),
    )
    .unwrap_or(-1)
}
