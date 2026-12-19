//! ADR-0160 option (c): a terminal agent started through `agora start-step` (the real binary) gets what the fork path gives it, and a
//! step that cannot apply its plan in full runs nothing. Where there is no start step (every OS but Linux), the step refuses at once.
//! Namespaces (ADR-0151) are not checked here: where this runs they may be refused by the machine (an AppArmor restriction), and then
//! both paths start without them; `confined_namespaces` in agora-platform covers them where the machine allows.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_platform::{
    prepare_agent_namespaces, sandbox_supported, spawn, spawn_in, spawn_through_step, HeldFolder,
    NamespaceSupport, ProcessLimits, PtyConfig, Sandbox, START_STEP_SUPPORTED,
    START_STEP_UNSUPPORTED,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn agora() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_agora"))
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agora-step-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(&d).unwrap()
}

/// [`spawn_through_step`] with a stand-in step this test has just written: a fork of another test running meanwhile holds a copy of
/// the file's descriptor until it execs, and the kernel refuses to run a file open for writing ("text file busy"), so that is tried
/// again for a moment.
#[cfg(unix)]
fn through_written_step(
    cfg: &agora_platform::PtyConfig,
    step: &Path,
) -> std::io::Result<Box<dyn agora_platform::Pty>> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match spawn_through_step(cfg, None, step) {
            Err(e)
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy && Instant::now() < end =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            r => return r,
        }
    }
}

/// Everything the started program printed, until it ended (10 s at most).
fn output(pty: Box<dyn agora_platform::Pty>) -> String {
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        match pty.output().recv_timeout(Duration::from_millis(100)) {
            Ok(b) => out.extend(b),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    String::from_utf8_lossy(&out).replace('\r', "")
}

fn sh(script: &str) -> PtyConfig {
    PtyConfig::new(vec!["/bin/sh".into(), "-c".into(), script.into()])
}

/// What a started shell says of itself, the same whichever process it is: its session and process group are its own, the terminal
/// is its controlling one and it is in the foreground; its signals, privileges, descriptors, folder, mask, limits and environment.
/// Its descriptors are listed by one plain `ls` the shell waits on (t-4747): under a pipeline the shell holds a pipe end of its own
/// while `ls` reads, which a busy machine lists as an extra "3" (`start_step_piped.rs`).
/// Its status is read by the shell itself (`read`, no child): a shell blocks every signal while it forks a child, so a `grep` of the
/// shell's status could catch that moment, not the mask the shell was started with.
const FACTS: &str = r#"set -- $(sed 's/^.*) //' /proc/$$/stat)
[ "$3" = $$ ] && echo own-group
[ "$4" = $$ ] && echo own-session
[ "$5" != 0 ] && echo has-terminal
[ "$6" = $$ ] && echo foreground
[ "$(readlink /proc/$$/ns/user)" != "$AGORA_STEP_PARENT_USERNS" ] && echo own-user-namespace
while read -r l; do case $l in SigIgn:*|SigBlk:*|NoNewPrivs:*|Seccomp:*|CapEff:*|CapBnd:*|CapAmb:*) echo "$l";; esac; done < /proc/$$/status
printf 'fds '; ls -m /proc/$$/fd
echo cwd $(pwd -P)
echo umask $(umask)
echo cpu $(ulimit -t) as $(ulimit -v)
env | grep -v '^_=' | sort | sed 's/^/env /'
echo end-of-facts"#;

fn facts(out: &str) -> Vec<String> {
    assert!(
        out.contains("end-of-facts"),
        "the shell did not finish: {out}"
    );
    out.lines()
        .map(str::to_owned)
        .filter(|l| !l.is_empty())
        .collect()
}

fn base(dir: &Path) -> PtyConfig {
    let mut cfg = sh(FACTS);
    cfg.cwd = Some(dir.to_path_buf());
    cfg.env = vec![
        ("AGORA_STEP_MARK".into(), "x y".into()),
        (
            "AGORA_STEP_PARENT_USERNS".into(),
            std::fs::read_link("/proc/self/ns/user")
                .unwrap()
                .display()
                .to_string(),
        ),
    ];
    cfg.env_remove = vec!["CARGO_PKG_*".into()];
    cfg.limits = ProcessLimits {
        cpu_seconds: Some(500),
        memory_bytes: Some(64 << 30),
    };
    cfg
}

/// Parity: the same start through the step and through a fork of this process gives the agent the same process, unconfined and
/// confined, in a folder by its path and in a held one.
#[test]
fn the_step_gives_the_agent_what_the_fork_gives_it() {
    if !START_STEP_SUPPORTED {
        return;
    }
    let dir = scratch("parity");
    // As a node does at its start: where the machine allows it, a confined agent gets a user namespace of its own (ADR-0151), and the
    // step must give it one as the fork does. CI's namespace job runs this where the probe says yes; it may not skip there.
    let namespaces = prepare_agent_namespaces() == NamespaceSupport::Yes;
    if !namespaces {
        eprintln!("skipped: the namespace fact (this machine gives confined agents no namespaces of their own)");
    }
    let mut cases = vec![("unconfined", base(&dir))];
    if sandbox_supported() {
        let mut confined = base(&dir);
        confined.sandbox = Some(Sandbox {
            read: ["/usr", "/lib", "/lib64", "/bin", "/etc", "/proc"]
                .map(PathBuf::from)
                .to_vec(),
            write: vec![dir.clone(), "/dev".into()],
            ..Default::default()
        });
        cases.push(("confined", confined));
    } else {
        eprintln!("this machine cannot confine: the confined case is skipped");
    }
    for (name, cfg) in cases {
        let forked = facts(&output(spawn(&cfg).unwrap()));
        let stepped = facts(&output(spawn_through_step(&cfg, None, agora()).unwrap()));
        assert_eq!(stepped, forked, "{name}");
        for want in ["own-group", "own-session", "has-terminal", "foreground"] {
            assert!(
                stepped.iter().any(|l| l == want),
                "{name}: {want}: {stepped:?}"
            );
        }
        assert!(
            stepped.iter().any(|l| l.trim_end() == "fds 0, 1, 2"),
            "{name}: {stepped:?}"
        );
        assert!(
            stepped.iter().any(|l| l == "cpu 500 as 67108864"),
            "{name}: {stepped:?}"
        );
        assert!(
            stepped.iter().any(|l| l == "env AGORA_STEP_MARK=x y"),
            "{name}: {stepped:?}"
        );
        assert!(
            !stepped.iter().any(|l| l.starts_with("env CARGO_PKG_")),
            "{name}"
        );
        assert_eq!(
            stepped.iter().any(|l| l == "own-user-namespace"),
            name == "confined" && namespaces,
            "{name}: {stepped:?}"
        );
        let no_new_privs = if name == "confined" {
            "NoNewPrivs:\t1"
        } else {
            "NoNewPrivs:\t0"
        };
        assert!(
            stepped.iter().any(|l| l == no_new_privs),
            "{name}: {stepped:?}"
        );

        let held = HeldFolder::open(&dir).unwrap();
        let forked = facts(&output(spawn_in(&cfg, &held).unwrap()));
        let stepped = facts(&output(
            spawn_through_step(&cfg, Some(&held), agora()).unwrap(),
        ));
        assert_eq!(stepped, forked, "{name}, held");
        assert!(
            stepped
                .iter()
                .any(|l| *l == format!("cwd {}", dir.display())),
            "{name}: {stepped:?}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Landlock through the step: the agent writes where it was allowed and nowhere else.
#[test]
fn a_confined_agent_started_by_the_step_writes_only_where_it_was_allowed() {
    if !START_STEP_SUPPORTED || !sandbox_supported() {
        return;
    }
    let dir = scratch("landlock");
    let (allowed, denied) = (dir.join("work"), dir.join("elsewhere"));
    std::fs::create_dir_all(&allowed).unwrap();
    std::fs::create_dir_all(&denied).unwrap();
    let mut cfg = sh(&format!(
        "echo in > {a}/ok && echo wrote-allowed; echo out > {d}/no 2>/dev/null || echo refused-write",
        a = allowed.display(),
        d = denied.display()
    ));
    cfg.sandbox = Some(Sandbox {
        read: ["/usr", "/lib", "/lib64", "/bin", "/etc", "/proc"]
            .map(PathBuf::from)
            .to_vec(),
        write: vec![allowed.clone(), "/dev".into()],
        ..Default::default()
    });
    let out = output(spawn_through_step(&cfg, None, agora()).unwrap());
    assert!(
        out.contains("wrote-allowed") && out.contains("refused-write"),
        "{out}"
    );
    assert!(allowed.join("ok").exists() && !denied.join("no").exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// ADR-0162 (b): bytes passed on a descriptor reach an agent started by the step as they reach one forked: the variable names a
/// descriptor from 3 that is open in the agent and holds exactly the bytes, then the end; no other descriptor is added; also confined.
#[test]
fn a_passed_descriptor_reaches_the_agent_through_the_step_as_through_the_fork() {
    if !START_STEP_SUPPORTED {
        return;
    }
    let bytes: Vec<u8> = (0..=255u8).collect();
    let want: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    // bash, for a redirection from a descriptor named by a variable of any number of digits. The descriptors are listed by one plain
    // `ls` (t-4747: no pipeline), and the passed one's number, which differs between the paths, is put as N afterwards.
    let script = r#"echo "fd=$LOGIN_FD"; printf 'fds '; ls -m /proc/$$/fd; printf 'got '; od -An -tx1 -v <&"$LOGIN_FD" | tr -d ' \n'; echo; echo end-of-facts"#;
    let normal = |out: String| -> String {
        let n = out
            .lines()
            .find_map(|l| l.strip_prefix("fd="))
            .unwrap_or_else(|| panic!("{out}"))
            .trim()
            .to_string();
        assert!(n.parse::<i32>().unwrap() >= 3, "{out}");
        out.lines()
            .map(|l| match l.strip_prefix("fds ") {
                Some(fds) => {
                    // `ls` sorts the names as text ("10" before "2"): by number here, so where the passed one stands does not depend
                    // on the number it got (a binary that runs its tests at once hands out higher ones).
                    let mut fds: Vec<&str> = fds.split(", ").map(str::trim).collect();
                    fds.sort_by_key(|f| f.parse::<u32>().unwrap_or(u32::MAX));
                    let fds: Vec<&str> = fds
                        .into_iter()
                        .map(|f| if f == n { "N" } else { f })
                        .collect();
                    format!("fds {}", fds.join(", "))
                }
                None if l.starts_with("fd=") => "fd=N".to_string(),
                None => l.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut cases = vec![("unconfined", None)];
    if sandbox_supported() {
        cases.push((
            "confined",
            Some(Sandbox {
                read: ["/usr", "/lib", "/lib64", "/bin", "/etc", "/proc"]
                    .map(PathBuf::from)
                    .to_vec(),
                write: vec!["/dev".into()],
                ..Default::default()
            }),
        ));
    }
    for (name, sandbox) in cases {
        let start = |through: bool| {
            let mut cfg = PtyConfig::new(vec!["/bin/bash".into(), "-c".into(), script.into()]);
            cfg.sandbox = sandbox.clone();
            cfg.pass = Some(agora_platform::pass_bytes("LOGIN_FD", bytes.clone()).unwrap());
            let pty = if through {
                spawn_through_step(&cfg, None, agora()).unwrap()
            } else {
                spawn(&cfg).unwrap()
            };
            normal(output(pty))
        };
        let (forked, stepped) = (start(false), start(true));
        assert!(forked.contains("end-of-facts"), "{name}: {forked}");
        assert!(
            forked.contains("fds 0, 1, 2, N\n") && forked.contains(&format!("got {want}")),
            "{name}: {forked}"
        );
        assert_eq!(forked, stepped, "{name}");
    }
}

/// A start that cannot happen fails as the fork path's does, and runs nothing.
#[test]
fn a_program_that_is_not_there_fails_the_start_as_a_fork_would() {
    if !START_STEP_SUPPORTED {
        return;
    }
    let cfg = PtyConfig::new(vec!["/nonexistent/agora-step-program".into()]);
    let forked = spawn(&cfg).err().unwrap();
    let stepped = spawn_through_step(&cfg, None, agora()).err().unwrap();
    assert_eq!(stepped.kind(), forked.kind());
    assert_eq!(stepped.raw_os_error(), forked.raw_os_error());
    // A folder that is gone: refused before the agent's `exec`.
    let mut cfg = sh("echo ran");
    cfg.cwd = Some("/nonexistent/agora-step-folder".into());
    let forked = spawn(&cfg).err().unwrap();
    let stepped = spawn_through_step(&cfg, None, agora()).err().unwrap();
    assert_eq!(stepped.raw_os_error(), forked.raw_os_error());
}

/// A step not started by a node (standard input is no socket) refuses at once and says nothing; where there is no start step at
/// all it refuses with its own code.
#[test]
fn a_step_run_by_hand_refuses_and_prints_nothing() {
    let out = std::process::Command::new(agora())
        .arg(agora_platform::START_STEP_ARG)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let want = if START_STEP_SUPPORTED {
        124
    } else {
        i32::from(START_STEP_UNSUPPORTED)
    };
    assert_eq!(out.status.code(), Some(want));
    assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
}

/// A plan of another version, or one without the descriptors it names, is refused with its own code and a report, never run.
#[cfg(unix)]
#[test]
fn a_plan_the_step_does_not_take_is_refused_with_a_report() {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    if !START_STEP_SUPPORTED {
        return;
    }
    let good = include_bytes!("../../agora-platform/fixtures/start-step-plan-v1.bin").to_vec();
    // A version the step does not speak (1 and 2 are spoken since ADR-0162 (b)): refused as a version.
    let mut other = good.clone();
    other[4] = 3;
    // Version 2 is the plan that passes a descriptor: without its PASS flag it is malformed, not another version.
    let mut v2_no_pass = good.clone();
    v2_no_pass[4] = 2;
    // The fixture names three descriptors; none is sent.
    for (plan, code) in [(other, 120u8), (v2_no_pass, 122u8), (good, 123u8)] {
        let (mut node, step) = UnixStream::pair().unwrap();
        let mut child = std::process::Command::new(agora())
            .arg(agora_platform::START_STEP_ARG)
            .env_clear()
            .stdin(std::process::Stdio::from(std::os::fd::OwnedFd::from(step)))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut message = (plan.len() as u32).to_le_bytes().to_vec();
        message.extend_from_slice(&plan);
        node.write_all(&message).unwrap();
        let mut report = Vec::new();
        node.read_to_end(&mut report).unwrap();
        assert_eq!(report, [code, 0, 0, 0, 0]);
        assert_eq!(child.wait().unwrap().code(), Some(i32::from(code)));
    }
}

/// A step that ends before it has read the whole plan (here: one that refuses at once) makes the node's send fail; the start's
/// error is then the step's own report, not the broken pipe.
#[cfg(unix)]
#[test]
fn a_step_that_ends_early_is_known_by_its_report() {
    if !START_STEP_SUPPORTED {
        return;
    }
    let dir = scratch("early");
    let step = dir.join("step");
    // A refusal report (stage 121, a plan of the wrong length; no errno) on the socket it was given as its standard input.
    std::fs::write(&step, "#!/bin/sh\nprintf '\\171\\000\\000\\000\\000' >&0\n").unwrap();
    std::fs::set_permissions(&step, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut cfg = sh("echo ran");
    // Far more than a socket buffers, so the send is still under way when the step has ended.
    cfg.env = vec![("AGORA_STEP_BULK".into(), "x".repeat(4 << 20))];
    let Err(e) = through_written_step(&cfg, &step) else {
        panic!("a step that refused started an agent");
    };
    assert!(e.raw_os_error().is_none(), "{e:?}");
    assert!(e.to_string().ends_with("Length"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The step is started with no environment: the agent's own (here an `LD_PRELOAD`) reaches only the agent, never the unconfined
/// step. A stand-in step writes what it was given and ends without a word: that is a refused start, never a started agent (an older
/// agora on disk, which has no start step, ends the same way).
#[cfg(unix)]
#[test]
fn the_step_itself_gets_none_of_the_agents_environment() {
    if !START_STEP_SUPPORTED {
        return;
    }
    let dir = scratch("env");
    let seen = dir.join("seen");
    let step = dir.join("step");
    std::fs::write(
        &step,
        format!(
            "#!/bin/sh\necho \"$@\" > {s}\nenv >> {s}\n",
            s = seen.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&step, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut cfg = sh("echo ran");
    cfg.env = vec![(
        "LD_PRELOAD".into(),
        "/nonexistent/agora-step-mark.so".into(),
    )];
    // It never said it took the plan: not a start.
    assert!(through_written_step(&cfg, &step).is_err());
    let seen = std::fs::read_to_string(&seen).unwrap();
    assert!(
        seen.starts_with(&format!("{}\n", agora_platform::START_STEP_ARG)),
        "{seen}"
    );
    assert!(!seen.contains("agora-step-mark"), "{seen}");
    assert!(!seen.contains("LD_PRELOAD"), "{seen}");
    let _ = std::fs::remove_dir_all(dir);
}

/// ADR-0160 Amendment A (t-6584 step 4): a confined start that asks the holder first. A holder that cannot (`NotHere`) has the same
/// start run the agent here, confined as without a holder (the login and descriptors are taken once, so it cannot be a second start);
/// the holder was handed the image, the step's socket and a copy of the master. A holder link that fails runs nothing.
#[cfg(unix)]
#[test]
fn a_confined_start_the_holder_cannot_take_runs_here_confined_and_one_whose_ask_fails_runs_nothing()
{
    use agora_platform::{spawn_confined_through_holder_with_step, ConfinedStart, HeldSpawn};
    if !START_STEP_SUPPORTED || !sandbox_supported() {
        return;
    }
    let dir = scratch("held-confined");
    let (allowed, denied) = (dir.join("work"), dir.join("elsewhere"));
    std::fs::create_dir_all(&allowed).unwrap();
    std::fs::create_dir_all(&denied).unwrap();
    let confined = |marker: &str| {
        let mut cfg = sh(&format!(
            "echo in > {a}/{marker} && echo wrote-allowed; echo out > {d}/{marker} 2>/dev/null || echo refused-write",
            a = allowed.display(),
            d = denied.display()
        ));
        cfg.sandbox = Some(Sandbox {
            read: ["/usr", "/lib", "/lib64", "/bin", "/etc", "/proc"]
                .map(PathBuf::from)
                .to_vec(),
            write: vec![allowed.clone(), "/dev".into()],
            ..Default::default()
        });
        cfg
    };
    let mut handed = 0;
    let started =
        spawn_confined_through_holder_with_step(&confined("a"), None, agora(), &mut |beside, _| {
            handed = beside.len();
            Ok(HeldSpawn::NotHere)
        })
        .unwrap();
    assert_eq!(handed, 3, "the image, the step's socket and the master");
    let ConfinedStart::Here(pty) = started else {
        panic!("NotHere was kept by no holder");
    };
    let out = output(pty);
    assert!(
        out.contains("wrote-allowed") && out.contains("refused-write"),
        "{out}"
    );
    assert!(allowed.join("a").exists() && !denied.join("a").exists());

    let failed =
        spawn_confined_through_holder_with_step(&confined("b"), None, agora(), &mut |_, _| {
            Err(std::io::Error::other("the holder link failed"))
        });
    assert!(failed.is_err());
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !allowed.join("b").exists(),
        "an agent ran after the ask failed"
    );

    // Not confined: never asked, nothing started.
    let mut asked = false;
    let plain = spawn_confined_through_holder_with_step(&sh("true"), None, agora(), &mut |_, _| {
        asked = true;
        Ok(HeldSpawn::NotHere)
    });
    assert_eq!(
        plain.err().map(|e| e.kind()),
        Some(std::io::ErrorKind::Unsupported)
    );
    assert!(!asked);
    let _ = std::fs::remove_dir_all(dir);
}

/// t-10976: the "node" of [`a_node_killed_before_the_steps_plan_leaves_no_agent_running`], run as this test binary again: it starts
/// a shell through the real step that writes `ran` at once, and is told the step's pid. When `die` is set it writes the pid down and ends
/// at once (a node killed in that instant: its end of the step's socket closes before any plan was sent). Otherwise it waits a moment
/// in the hook and writes down whether the shell had run by then (`seen`: `ran` or `not yet`), then lets the start go on.
#[cfg(target_os = "linux")]
fn step_node(dir: &Path, die: bool) {
    let ran = dir.join("ran");
    let mut cfg = sh(&format!("echo yes > '{}'", ran.display()));
    let (pid_file, seen) = (dir.join("pid"), dir.join("seen"));
    cfg.spawned = Some(agora_platform::SpawnedHook(std::sync::Arc::new(
        move |pid| {
            std::fs::write(&pid_file, pid.to_string()).unwrap();
            if die {
                std::process::exit(0);
            }
            std::thread::sleep(Duration::from_millis(300));
            let by_then = if ran.exists() { "ran" } else { "not yet" };
            std::fs::write(&seen, by_then).unwrap();
        },
    )));
    let pty = spawn_through_step(&cfg, None, agora()).unwrap();
    let _ = output(pty);
}

/// t-10976: a start through the step tells its caller the step's pid before the step has its plan, so the agent's program runs only
/// after the caller is done with it (it had not run while the caller waited in the hook, and runs once it returns), and a caller
/// killed in between leaves a step that ends with nothing run.
#[cfg(target_os = "linux")]
#[test]
fn a_node_killed_before_the_steps_plan_leaves_no_agent_running() {
    const ROLE: &str = "AGORA_TEST_STEP_NODE";
    if let Some(dir) = std::env::var_os(ROLE) {
        let die = std::env::var_os("AGORA_TEST_STEP_NODE_DIES").is_some();
        step_node(Path::new(&dir), die);
        return;
    }
    for die in [true, false] {
        let dir = scratch(if die { "node-dies" } else { "node-lives" });
        let mut node = std::process::Command::new(std::env::current_exe().unwrap());
        node.args([
            "--exact",
            "a_node_killed_before_the_steps_plan_leaves_no_agent_running",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(ROLE, &dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
        if die {
            node.env("AGORA_TEST_STEP_NODE_DIES", "1");
        } else {
            node.env_remove("AGORA_TEST_STEP_NODE_DIES");
        }
        assert!(node.status().unwrap().success());
        let pid: u32 = std::fs::read_to_string(dir.join("pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while Path::new(&format!("/proc/{pid}")).exists() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        // A moment more for a program that would still write.
        std::thread::sleep(Duration::from_millis(300));
        let ran = dir.join("ran").exists();
        let seen = std::fs::read_to_string(dir.join("seen")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        if die {
            assert!(
                !Path::new(&format!("/proc/{pid}")).exists(),
                "the step outlived its node"
            );
            assert!(!ran, "the agent's program ran although its node died first");
        } else {
            assert_eq!(
                seen, "not yet",
                "the agent's program ran before its node was told its pid"
            );
            assert!(ran, "the agent's program did not run with its node alive");
        }
    }
}
