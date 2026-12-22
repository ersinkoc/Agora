//! t-13471: a machine with many agents does not run out of open files. The node, the holder and the hub raise their own soft limit;
//! every program they start gets back the one Agora was given (a program that uses `select` breaks on a descriptor past 1023).
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_platform::{
    offline_supported, raise_open_files, sandbox_supported, spawn, spawn_detached,
    spawn_through_step, start_piped_forked, start_piped_through_step, HeldProcess, HeldTerminal,
    PipedStart, PtyConfig, Sandbox, START_STEP_SUPPORTED,
};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");
const HELPER: &str = "AGORA_OPEN_FILES_HELPER";
/// What the helper and the node are given. Small enough that a node which does not raise it cannot hold [`AGENTS`].
const GIVEN: &str = "72";
const AGENTS: usize = 12;

fn scratch(tag: &str) -> PathBuf {
    // Short: Unix socket paths are limited to about 100 bytes.
    let d = std::env::temp_dir().join(format!("agora-of-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(&d).unwrap()
}

/// `program` under a soft limit of [`GIVEN`], its hard one untouched.
fn limited(program: &Path) -> Command {
    let mut c = Command::new("/bin/sh");
    c.arg("-c")
        .arg(format!("ulimit -Sn {GIVEN} && exec \"$0\" \"$@\""))
        .arg(program);
    c
}

/// Writes the soft limit it runs under to `$1`, whole or not at all.
const SAYS: &str = "ulimit -Sn > \"$1.part\" && mv \"$1.part\" \"$1\"";

fn said(file: &Path) -> String {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(text) = std::fs::read_to_string(file) {
            return text.trim().to_string();
        }
        assert!(Instant::now() < end, "{} was never written", file.display());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs as a program of its own ([`each_way_of_starting_gives_the_limit_back`]): the limit is a whole process's.
#[test]
fn helper() {
    let Ok(dir) = std::env::var(HELPER) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let (given, now) = raise_open_files().unwrap().unwrap();
    assert_eq!(given.to_string(), GIVEN);
    assert!(now > given, "raised to {now}");
    // Raised once: a second call neither lowers it nor forgets what was given.
    assert_eq!(raise_open_files().unwrap(), Some((now, now)));

    let argv = |file: &Path| -> Vec<String> {
        ["/bin/sh", "-c", SAYS, "sh", file.to_str().unwrap()]
            .map(String::from)
            .to_vec()
    };
    let piped = |file: &Path| PipedStart {
        program: "/bin/sh".into(),
        args: argv(file)[1..].iter().map(Into::into).collect(),
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        cwd: None,
        sandbox: None,
        pass: None,
        pipe_stderr: false,
        end_with_parent: true,
        background: false,
        scope: None,
        memory_max: None,
    };
    let path = [("PATH".to_string(), "/usr/bin:/bin".to_string())];
    let mut ways: Vec<(String, PathBuf)> = Vec::new();
    let mut way = |name: &str| {
        let file = dir.join(name);
        ways.push((name.to_string(), file.clone()));
        file
    };
    let pty = spawn(&PtyConfig::new(argv(&way("terminal")))).unwrap();
    let held = HeldTerminal::start_agent(&PtyConfig::new(argv(&way("held-terminal")))).unwrap();
    let held_piped = HeldProcess::start(&argv(&way("held-piped")), None, &path).unwrap();
    let forked = start_piped_forked(&piped(&way("piped"))).unwrap();
    let detached = argv(&way("detached"));
    spawn_detached(
        Command::new(&detached[0]).args(&detached[1..]),
        &dir.join("detached.log"),
    )
    .unwrap();
    // A job: a program on pipes in the background (ADR-0197).
    let job = |file: &Path| PipedStart {
        background: true,
        ..piped(file)
    };
    let mut ended = vec![start_piped_forked(&job(&way("job"))).unwrap()];
    let mut terminals = Vec::new();
    // Confined: the limit is given back under the rules, whose system call filter (offline) must let that pass.
    let mut rules = vec![("", None)];
    if sandbox_supported() {
        for (name, offline) in [("-confined", false), ("-offline", true)] {
            let sandbox = Sandbox {
                read: [
                    "/usr", "/lib", "/lib64", "/bin", "/etc", "/proc", "/private",
                ]
                .map(PathBuf::from)
                .into_iter()
                .filter(|p| p.exists())
                .collect(),
                write: vec![dir.clone(), "/dev".into()],
                offline,
                ..Default::default()
            };
            if !offline || offline_supported() {
                rules.push((name, Some(sandbox)));
            }
        }
    }
    let mut named = |name: String| {
        let file = dir.join(&name);
        ways.push((name, file.clone()));
        file
    };
    let step = Path::new(AGORA);
    for (rule, sandbox) in rules {
        let terminal = |file: &Path| {
            let mut config = PtyConfig::new(argv(file));
            config.sandbox.clone_from(&sandbox);
            config
        };
        let on_pipes = |s: PipedStart| PipedStart {
            sandbox: sandbox.clone(),
            ..s
        };
        if sandbox.is_some() {
            terminals.push(spawn(&terminal(&named(format!("terminal{rule}")))).unwrap());
            let s = on_pipes(piped(&named(format!("piped{rule}"))));
            ended.push(start_piped_forked(&s).unwrap());
        }
        if START_STEP_SUPPORTED {
            let config = terminal(&named(format!("terminal-step{rule}")));
            terminals.push(spawn_through_step(&config, None, step).unwrap());
            for s in [
                piped(&named(format!("piped-step{rule}"))),
                job(&named(format!("job-step{rule}"))),
            ] {
                ended.push(start_piped_through_step(&on_pipes(s), step).unwrap());
            }
        }
    }
    for (name, file) in &ways {
        assert_eq!(said(file), GIVEN, "{name}");
    }
    ended.push(forked);
    for child in &mut ended {
        let _ = child.wait();
    }
    drop((pty, held, held_piped, terminals));
    let names: Vec<&str> = ways.iter().map(|(name, _)| name.as_str()).collect();
    println!("gave it back: {}", names.join(" "));
    std::fs::write(dir.join("done"), names.join(" ")).unwrap();
}

#[test]
fn each_way_of_starting_gives_the_limit_back() {
    let dir = scratch("ways");
    let out = limited(&std::env::current_exe().unwrap())
        .args(["--exact", "helper", "--nocapture"])
        .env(HELPER, &dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let ways = std::fs::read_to_string(dir.join("done")).unwrap();
    println!("{ways}");
    let n = ways.split(' ').count();
    let mut want = if START_STEP_SUPPORTED { 9 } else { 6 };
    if sandbox_supported() {
        want += if START_STEP_SUPPORTED { 5 } else { 2 };
    }
    // The offline rules on top, where this machine has them.
    assert!(n >= want, "{want} ways at least: {ways}");
    let _ = std::fs::remove_dir_all(dir);
}

struct Ends(Child);

impl Drop for Ends {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A node (and the holder it starts) under a small soft limit holds more agents than that limit has room for, and each agent runs
/// under the limit the node was given. Before, the last ones were refused, with words that said the folder's project had changed.
#[test]
fn a_node_holds_more_agents_than_the_limit_it_was_given_has_room_for() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let home = scratch("node");
    let repo = home.join("demo");
    std::fs::create_dir_all(home.join("manifests")).unwrap();
    std::fs::create_dir_all(home.join("said")).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["commit", "-q", "--allow-empty", "-m", "init"][..],
    ] {
        let done = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-C"])
            .arg(&repo)
            .args(args)
            .status()
            .unwrap();
        assert!(done.success());
    }
    std::fs::write(
        home.join("manifests/says.toml"),
        format!(
            "kind = \"says\"\ndisplay_name = \"Says\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"/bin/sh\", \"-c\", \"ulimit -Sn > {0}/said/$$.part && mv {0}/said/$$.part {0}/said/$$; exec sleep 600\"]\n",
            home.display()
        ),
    )
    .unwrap();
    let log = home.join("node.log");
    let node = Ends(
        limited(Path::new(AGORA))
            .current_dir(&home)
            .args(["node", "run", "--project"])
            .arg(&repo)
            .env("AGORA_HOME", &home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    let end = Instant::now() + Duration::from_secs(60);
    while !home.join("node.sock").exists() {
        assert!(Instant::now() < end, "the node did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    let cli = |args: &[&str]| {
        let out = Command::new(AGORA)
            .args(args)
            .env("AGORA_HOME", &home)
            .env("AGORA_LANG", "en")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (
            out.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        )
    };
    let refused: Vec<String> = (1..=AGENTS)
        .map(|n| (n, cli(&["agent", "start", "says", "--project", "demo"])))
        .filter(|(_, (ok, _))| !ok)
        .map(|(n, (_, said))| format!("{n}: {}", said.trim()))
        .collect();
    let limits = || -> Vec<String> {
        std::fs::read_dir(home.join("said"))
            .unwrap()
            .map(|f| f.unwrap().path())
            .filter(|f| f.extension().is_none())
            .map(|f| said(&f))
            .collect()
    };
    let end = Instant::now() + Duration::from_secs(30);
    while limits().len() < AGENTS - refused.len() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    let limits = limits();
    let _ = cli(&["down", "--agents"]);
    drop(node);
    let mut text = String::new();
    let _ = std::fs::File::open(&log).and_then(|mut f| f.read_to_string(&mut text));
    assert!(refused.is_empty(), "refused: {refused:#?}\n{text}");
    assert_eq!(limits, vec![GIVEN.to_string(); AGENTS], "{text}");
    let _ = std::fs::remove_dir_all(home);
}
