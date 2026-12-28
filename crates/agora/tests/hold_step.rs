//! ADR-0160 Amendment A (t-6584 step 2): a real holder (`agora hold`) starts the confining step from the image descriptor the node
//! sends (`StartStep`, Linux), keeps the agent "starting" until `Keep`, and forgets it on `Stop`, `Release`, the link closing or its
//! own end. The node's half is played by `agora_platform::HeldStepTest`, whose plan has no confinement (that is steps 3 and 4).
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use agora_node::holder_link::{socket_path, Client, LinkError, Refusal, Reply, Request, StepMode};
use agora_platform::{HeldStepTest, TerminalHandle};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct Rig {
    home: PathBuf,
    holder: Child,
}

impl Rig {
    /// A holder started as a careless starter would, with descriptors 7, 8 and 9 left open (not close-on-exec): none may reach a step.
    fn new(tag: &str) -> Rig {
        Self::with_limits(tag, ":")
    }

    fn with_limits(tag: &str, limits: &str) -> Rig {
        let home =
            std::env::temp_dir().join(format!("agora-hold-step-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        agora_platform::ensure_private_dir(&home.join("run")).unwrap();
        let extra = home.join("extra");
        std::fs::write(&extra, b"x").unwrap();
        let log = std::fs::File::create(home.join("hold.stderr")).unwrap();
        let holder = Command::new("sh")
            .arg("-c")
            .arg(format!(
                r#"{limits} && exec "$0" hold --home "$1" 7<"$2" 8>>"$2" 9<&0"#
            ))
            .arg(AGORA)
            .arg(&home)
            .arg(&extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        let rig = Rig { home, holder };
        let key = agora_node::holder_link::key_path(&socket_path(&rig.home));
        let end = Instant::now() + Duration::from_secs(15);
        while !socket_path(&rig.home).exists() || !key.exists() {
            assert!(Instant::now() < end, "the holder never listened");
            std::thread::sleep(Duration::from_millis(20));
        }
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).unwrap();
        std::fs::write(
            rig.home.join("run/node.lock"),
            format!("{me} {start} test\n"),
        )
        .unwrap();
        rig
    }

    /// An attached node of link version 9.
    fn node(&self) -> Client {
        let end = Instant::now() + Duration::from_secs(10);
        let mut c = loop {
            match Client::connect(&socket_path(&self.home)) {
                Ok(c) => break c,
                Err(LinkError::Refused(Refusal::Busy, _)) if Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(25))
                }
                Err(e) => panic!("connect: {e}"),
            }
        };
        assert_eq!(c.version, agora_node::holder_link::LINK_VERSION_TOKEN);
        assert!(c.attach().unwrap().is_empty());
        c
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.holder.kill();
        let _ = self.holder.wait();
        if std::thread::panicking() {
            eprintln!(
                "the holder's stderr:\n{}",
                std::fs::read_to_string(self.home.join("hold.stderr")).unwrap_or_default()
            );
        } else {
            let _ = std::fs::remove_dir_all(&self.home);
        }
    }
}

fn start_step(c: &mut Client, agent: &str, t: &HeldStepTest, mode: StepMode) -> Reply {
    let beside: Vec<&TerminalHandle> = t.beside.iter().collect();
    c.exchange_beside(
        &Request::StartStep {
            agent: agent.into(),
            mode,
            cols: 80,
            rows: 24,
        },
        &beside,
    )
    .unwrap()
}

fn spawned(reply: Reply, agent: &str) -> u32 {
    match reply {
        Reply::Spawned { agent: a, pid } if a == agent => pid,
        other => panic!("expected Spawned for {agent}, got {other:?}"),
    }
}

fn refused(code: Refusal) -> Reply {
    Reply::Refused {
        code,
        holder_version: agora_node::holder_link::LINK_VERSION,
    }
}

fn listed(c: &mut Client, agent: &str) -> bool {
    c.list().unwrap().iter().any(|a| a.agent == agent)
}

/// Whether `pid` is gone: no entry at all, so not a zombie either (reaped).
fn gone(pid: u32) -> bool {
    !Path::new(&format!("/proc/{pid}")).exists()
}

fn wait_gone(pid: u32) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if gone(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn parent_of(pid: u32) -> u32 {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    status
        .lines()
        .find_map(|l| l.strip_prefix("PPid:"))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

/// Only the original file limit reaches the step when the holder raises it (t-13471).
#[test]
fn the_step_gets_only_the_original_limit_when_the_holder_raises_it() {
    // A hard limit of 1024 leaves no room to raise a soft limit of 1024.
    let hard = Command::new("sh")
        .args(["-c", "ulimit -Hn"])
        .output()
        .unwrap();
    assert!(hard.status.success());
    let limit = match String::from_utf8(hard.stdout)
        .unwrap()
        .trim()
        .parse::<u64>()
    {
        Ok(n) if n <= 1024 => n / 2,
        _ => 1024,
    };
    let rig = Rig::with_limits("raised", &format!("ulimit -Sn {limit}"));
    let mut c = rig.node();
    let t = HeldStepTest::new(Path::new(AGORA), true).unwrap();
    let pid = spawned(start_step(&mut c, "s1", &t, StepMode::Terminal), "s1");
    let env = std::fs::read(format!("/proc/{pid}/environ")).unwrap();
    assert!(
        env == format!("AGORA_GIVEN_FILES={limit}\0").as_bytes(),
        "only the original limit"
    );
    c.stop("s1", true).unwrap();
}

/// The step runs the node's image by its descriptor, as the holder's child, with no environment and nothing of the holder's but its
/// socket and `/dev/null`; it stays out of every list until `Keep`, its id is taken meanwhile, and `Keep` makes it a held terminal.
#[test]
fn the_holder_runs_the_step_from_the_image_and_keeps_the_agent_only_on_keep() {
    // Give the holder no room to raise its limit, independent of the test runner's soft limit.
    let rig = Rig::with_limits("terminal", r#"ulimit -Sn "$(ulimit -Hn)""#);
    let mut c = rig.node();
    let mut t = HeldStepTest::new(Path::new(AGORA), true).unwrap();
    let pid = spawned(start_step(&mut c, "s1", &t, StepMode::Terminal), "s1");
    assert_eq!(
        parent_of(pid),
        rig.holder.id(),
        "the step is the holder's child"
    );
    assert_eq!(
        std::fs::canonicalize(format!("/proc/{pid}/exe")).unwrap(),
        std::fs::canonicalize(AGORA).unwrap()
    );
    assert!(
        std::fs::read(format!("/proc/{pid}/environ"))
            .unwrap()
            .is_empty(),
        "an empty environment"
    );
    // 0 is the step's socket, 1 and 2 are /dev/null, and nothing else the holder has open reached it (its listening socket, the
    // node's link, a held agent's terminal). The holder closes what a careless starter left open (7, 8 and 9 here) when it starts,
    // and the step's start marks every descriptor from 3 close-on-exec as well. The step may open files of its own (its runtime
    // loads a library at times), which name nothing of the holder's.
    let socket = std::fs::read_link(format!("/proc/{pid}/fd/0")).unwrap();
    let null = Path::new("/dev/null");
    let holders: Vec<PathBuf> = std::fs::read_dir(format!("/proc/{}/fd", rig.holder.id()))
        .unwrap()
        .filter_map(|e| std::fs::read_link(e.ok()?.path()).ok())
        .filter(|t| t != null)
        .collect();
    assert!(
        !holders.is_empty(),
        "the holder has descriptors to compare with"
    );
    for e in std::fs::read_dir(format!("/proc/{pid}/fd")).unwrap() {
        let Ok(e) = e else { continue };
        let n: u32 = e.file_name().to_str().unwrap().parse().unwrap();
        let Ok(target) = std::fs::read_link(e.path()) else {
            continue;
        };
        match n {
            0 => {}
            1 | 2 => assert_eq!(target, null, "descriptor {n}"),
            _ if target == socket => {}
            _ => assert!(
                !holders.contains(&target),
                "descriptor {n} is the holder's: {}",
                target.display()
            ),
        }
    }
    assert!(!listed(&mut c, "s1"), "a starting agent is not listed");
    let other = HeldStepTest::new(Path::new(AGORA), true).unwrap();
    assert_eq!(
        start_step(&mut c, "s1", &other, StepMode::Terminal),
        refused(Refusal::AgentExists)
    );
    // The step takes a plan and becomes the agent.
    assert!(
        t.send_plan(&["/bin/sleep", "600"]).unwrap(),
        "the agent's exec happened"
    );
    assert!(!listed(&mut c, "s1"), "still starting until Keep");
    let master = t.master().unwrap();
    assert_eq!(
        c.exchange_beside(&Request::Keep { agent: "s1".into() }, &[&master])
            .unwrap(),
        Reply::Ok
    );
    let list = c.list().unwrap();
    let kept = list.iter().find(|a| a.agent == "s1").expect("kept");
    assert_eq!(kept.pid, pid);
    c.stop("s1", true).unwrap();
}

/// A step that refuses (no plan comes) runs nothing: the holder reaps it on its tick and forgets it, so no zombie is left and it is
/// never listed.
#[test]
fn a_step_that_refuses_runs_nothing_and_leaves_no_zombie() {
    let rig = Rig::new("refuses");
    let mut c = rig.node();
    let mut t = HeldStepTest::new(Path::new(AGORA), true).unwrap();
    let pid = spawned(start_step(&mut c, "r1", &t, StepMode::Terminal), "r1");
    t.hang_up();
    assert!(wait_gone(pid), "the refused step was not reaped");
    assert!(!listed(&mut c, "r1"));
    // Its id is free again.
    let next = HeldStepTest::new(Path::new(AGORA), true).unwrap();
    let again = spawned(start_step(&mut c, "r1", &next, StepMode::Terminal), "r1");
    c.release("r1").unwrap();
    assert!(wait_gone(again));
}

/// A starting agent is ended and forgotten on `Stop`, on `Release`, and when the node's link closes.
#[test]
fn a_starting_agent_ends_on_stop_release_and_a_closed_link() {
    let rig = Rig::new("ends");
    let mut c = rig.node();
    let mut started = Vec::new();
    for agent in ["e1", "e2", "e3"] {
        let mut t = HeldStepTest::new(Path::new(AGORA), true).unwrap();
        let pid = spawned(start_step(&mut c, agent, &t, StepMode::Terminal), agent);
        assert!(t.send_plan(&["/bin/sleep", "600"]).unwrap());
        started.push((pid, t));
    }
    c.stop("e1", false).unwrap();
    assert!(wait_gone(started[0].0), "Stop");
    c.release("e2").unwrap();
    assert!(wait_gone(started[1].0), "Release");
    drop(c);
    assert!(wait_gone(started[2].0), "the link closed");
    let mut c = rig.node();
    assert!(c.list().unwrap().is_empty());
}

/// A pipe agent: `Keep` with a descriptor is refused and leaves it starting; without one it is kept, and its output reaches the node.
/// Its program tries to connect to the holder's socket: it is the holder's child, not the lock holder's, so it is not admitted
/// (the holder closes the connection without a word). Needs python3 for that client.
#[test]
fn a_pipe_agent_is_kept_and_is_not_admitted_on_the_link() {
    let rig = Rig::new("pipes");
    let mut c = rig.node();
    let mut t = HeldStepTest::new(Path::new(AGORA), false).unwrap();
    let pid = spawned(start_step(&mut c, "p1", &t, StepMode::Pipes), "p1");
    let probe = "import socket,sys\n\
                 s=socket.socket(socket.AF_UNIX)\n\
                 s.connect(sys.argv[1])\n\
                 s.settimeout(10)\n\
                 print('closed' if not s.recv(64) else 'answered', flush=True)\n\
                 sys.stdin.readline()\n";
    let socket = socket_path(&rig.home);
    assert!(t
        .send_plan(&[
            "/usr/bin/env",
            "python3",
            "-c",
            probe,
            socket.to_str().unwrap()
        ])
        .unwrap());
    let extra = agora_platform::pass_bytes("X", b"x".to_vec())
        .unwrap()
        .share()
        .unwrap();
    assert_eq!(
        c.exchange_beside(&Request::Keep { agent: "p1".into() }, &[&extra])
            .unwrap(),
        refused(Refusal::BadRequest)
    );
    assert!(!listed(&mut c, "p1"), "still starting after a refused Keep");
    assert_eq!(
        c.exchange_beside(&Request::Keep { agent: "p1".into() }, &[])
            .unwrap(),
        Reply::Ok
    );
    assert!(listed(&mut c, "p1"));
    let end = Instant::now() + Duration::from_secs(15);
    let mut lines = Vec::new();
    while lines.is_empty() && Instant::now() < end {
        lines = c.pipe_read("p1").unwrap().fresh;
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        lines,
        vec![b"closed".to_vec()],
        "the agent was admitted on the holder's link"
    );
    c.pipe_write("p1", b"").unwrap();
    c.stop("p1", true).unwrap();
    assert!(wait_gone(pid), "the kept pipe agent did not end on Stop");
}

/// Each descriptor must be of its kind before anything runs: a pipe where the image, the socket or the master belongs, and pipe ends
/// the wrong way round, are each `BadRequest`, and the holder has no child more after them.
#[test]
fn descriptors_of_the_wrong_kind_start_nothing() {
    let rig = Rig::new("kinds");
    let mut c = rig.node();
    let children = |holder: u32| -> usize {
        std::fs::read_dir(format!("/proc/{holder}/task"))
            .unwrap()
            .map(|t| {
                std::fs::read_to_string(t.unwrap().path().join("children"))
                    .unwrap_or_default()
                    .split_whitespace()
                    .count()
            })
            .sum()
    };
    let before = children(rig.holder.id());
    let pipe = || {
        agora_platform::pass_bytes("X", b"x".to_vec())
            .unwrap()
            .share()
            .unwrap()
    };
    for (slot, mode) in [
        (0usize, StepMode::Terminal),
        (1, StepMode::Terminal),
        (2, StepMode::Terminal),
    ] {
        let mut t = HeldStepTest::new(Path::new(AGORA), true).unwrap();
        t.beside[slot] = pipe();
        assert_eq!(
            start_step(&mut c, "k1", &t, mode),
            refused(Refusal::BadRequest),
            "slot {slot}"
        );
    }
    let mut t = HeldStepTest::new(Path::new(AGORA), false).unwrap();
    t.beside.swap(2, 3);
    assert_eq!(
        start_step(&mut c, "k1", &t, StepMode::Pipes),
        refused(Refusal::BadRequest),
        "pipes swapped"
    );
    // Terminal descriptors under the pipes mode, and the other way round, are the wrong count.
    let t = HeldStepTest::new(Path::new(AGORA), true).unwrap();
    assert_eq!(
        start_step(&mut c, "k1", &t, StepMode::Pipes),
        refused(Refusal::BadRequest)
    );
    assert_eq!(children(rig.holder.id()), before, "something was started");
    assert!(c.list().unwrap().is_empty());
}

/// The parent-death signal: a holder that ends while a step is starting takes the step with it (`SIGHUP`, as a held terminal gets).
#[test]
fn a_starting_step_ends_with_its_holder() {
    let mut rig = Rig::new("orphan");
    let mut c = rig.node();
    let t = HeldStepTest::new(Path::new(AGORA), true).unwrap();
    let pid = spawned(start_step(&mut c, "o1", &t, StepMode::Terminal), "o1");
    drop(c);
    // Ended hard, so it ends nothing itself: only the kernel's parent-death signal can end the step.
    let _ = rig.holder.kill();
    let _ = rig.holder.wait();
    let end = Instant::now() + Duration::from_secs(10);
    let running = |pid: u32| {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|s| {
                s.rsplit_once(')')
                    .map(|(_, rest)| rest.trim_start().chars().next())
            })
            .flatten()
            .is_some_and(|state| state != 'Z' && state != 'X')
    };
    while running(pid) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!running(pid), "the step outlived its holder");
    drop(t);
}

/// Who owns `/proc/<pid>/environ` of a process a holder that is not dumpable has just started, once it is `me`, or after ten seconds
/// whoever it is then. The start is answered when the program's `exec` closes the starter's close-on-exec pipe, and the kernel does that
/// a moment before it makes the new program dumpable again: read at once, the entry can still be root's (seen in CI).
fn owner_when_started(pid: u32, me: u32) -> u32 {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let entry = std::fs::metadata(format!("/proc/{pid}/environ")).unwrap();
        let owner = std::os::unix::fs::MetadataExt::uid(&entry);
        if owner == me || Instant::now() >= end {
            return owner;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// ADR-0118 Amendment E: a run the holder kept through `Keep` (the confined start on Linux) takes the report token for the pid its
/// `Spawned` named, as the node sends it; the next node gets it back in `Attach` with that terminal.
#[test]
fn a_kept_step_takes_its_report_token_and_the_next_node_gets_it_back() {
    use agora_node::holder_link::ReportToken;
    let rig = Rig::new("token");
    let mut c = rig.node();
    let mut t = HeldStepTest::new(Path::new(AGORA), true).unwrap();
    let pid = spawned(start_step(&mut c, "s1", &t, StepMode::Terminal), "s1");
    let token = ReportToken::from_bytes([3; 32]);
    assert!(
        c.run_token("s1", pid, &token).is_err(),
        "not before it is kept"
    );
    assert!(t.send_plan(&["/bin/sleep", "600"]).unwrap());
    let master = t.master().unwrap();
    assert_eq!(
        c.exchange_beside(&Request::Keep { agent: "s1".into() }, &[&master])
            .unwrap(),
        Reply::Ok
    );
    assert_eq!(c.run_token("s1", pid, &token).ok(), Some(true));
    drop(c);
    let end = Instant::now() + Duration::from_secs(10);
    let mut next = loop {
        match Client::connect(&socket_path(&rig.home)) {
            Ok(c) => break c,
            Err(LinkError::Refused(Refusal::Busy, _)) if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(25))
            }
            Err(e) => panic!("connect: {e}"),
        }
    };
    let held = next.attach().unwrap();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].info.info.pid, pid);
    assert!(held[0].terminal.is_some());
    assert_eq!(held[0].token.as_ref(), Some(&token));
    // agent-249's M1: the holder is not dumpable now, yet a confined start after it still enters its namespaces. The holder never
    // writes a namespace's maps itself: it runs its own image as the start step, and that step (which writes `/proc/self/uid_map`
    // when it enters them) has its own dumpable setting back from that exec. Its `/proc` entry is the user's, and it runs and is kept.
    let holder_owner = std::os::unix::fs::MetadataExt::uid(
        &std::fs::metadata(format!("/proc/{}/environ", rig.holder.id())).unwrap(),
    );
    assert_eq!(
        holder_owner, 0,
        "the holder keeping a token is still dumpable"
    );
    let mut second = HeldStepTest::new(Path::new(AGORA), true).unwrap();
    let step = spawned(
        start_step(&mut next, "s2", &second, StepMode::Terminal),
        "s2",
    );
    let me = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata("/proc/self").unwrap());
    assert_eq!(
        owner_when_started(step, me),
        me,
        "the start step after a token is not dumpable: it could not write its namespace maps"
    );
    assert!(second.send_plan(&["/bin/sleep", "600"]).unwrap());
    let master = second.master().unwrap();
    assert_eq!(
        next.exchange_beside(&Request::Keep { agent: "s2".into() }, &[&master])
            .unwrap(),
        Reply::Ok
    );
    assert!(listed(&mut next, "s2"));
    next.stop("s2", true).unwrap();
    next.stop("s1", true).unwrap();
}
