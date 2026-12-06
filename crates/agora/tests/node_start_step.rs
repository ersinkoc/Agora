//! ADR-0160: a real node (`agora node run`) starts its confined terminal agents through `agora start-step`, its own image, so they
//! still start after an update has replaced the program's file on disk and before the node restarts into it (the step is the running
//! node's own version, never the file now at its path), and get the namespaces the node's fork gave them. Linux only: on other Unix
//! systems, and where agents cannot be confined, it says so and does nothing; on Windows it is not built.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .expect("git")
        .success();
    assert!(ok, "git {args:?}");
}

struct NodeProc(Child, PathBuf);

impl Drop for NodeProc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

fn cli(home: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(AGORA)
        .args(args)
        .env("AGORA_HOME", home)
        .env("AGORA_LANG", "en")
        .output()
        .expect("run agora");
    (
        out.status.code().unwrap_or(-1),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// The first `n` lines of `file`, once something has written that many (15 s at most).
fn lines(file: &Path, n: usize) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let done: Vec<String> = text
            .split_inclusive('\n')
            .filter(|l| l.ends_with('\n'))
            .map(|l| l.trim_end().to_string())
            .collect();
        if done.len() >= n {
            return done[..n].to_vec();
        }
        assert!(
            Instant::now() < end,
            "{} has {} of {n} lines",
            file.display(),
            done.len()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_node_whose_program_was_replaced_still_starts_confined_agents() {
    if !agora_platform::START_STEP_SUPPORTED || !agora_platform::sandbox_supported() {
        eprintln!("skipped: no start step or no confinement on this machine");
        return;
    }
    // Outside the system temp folder: a node whose home lies under a folder every agent may write (`/tmp`) refuses every confined
    // start (T16).
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("agora-nss-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // The node's own folder beside the project, never around it (a confined start inside the node's home is `directory.protected`).
    let (home, repo, bin) = (dir.join("node"), dir.join("demo"), dir.join("bin"));
    for d in [&home.join("manifests"), &home.join("data"), &repo, &bin] {
        std::fs::create_dir_all(d).unwrap();
    }
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    // The agent says whether it runs confined (Landlock sets no-new-privileges) and in which user namespace, in a file of its folder.
    std::fs::write(
        home.join("manifests/probe.toml"),
        "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"/bin/sh\", \"-c\", \"echo \\\"$(grep NoNewPrivs /proc/$$/status | tr -d '\\\\t ') $(readlink /proc/$$/ns/user)\\\" >> probe.log\"]\n",
    )
    .unwrap();
    std::fs::write(home.join("data/policy"), "sandbox.kind.probe = worktree\n").unwrap();
    // CI's namespace job names a root-owned program an AppArmor profile lets make user namespaces (ADR-0151 decision 4), and expects
    // the step started from the node's own image to get them as the node's fork did. Elsewhere the node runs from its own copy of the
    // program (a link to the same file where the folders share a volume), and gets namespaces where the machine gives them to anyone.
    let named = std::env::var_os("AGORA_STEP_NODE_PROGRAM").map(PathBuf::from);
    let program = named.clone().unwrap_or_else(|| bin.join("agora"));
    if named.is_none() && std::fs::hard_link(AGORA, &program).is_err() {
        std::fs::copy(AGORA, &program).unwrap();
    }
    let namespaces = std::env::var_os("AGORA_STEP_EXPECT_NAMESPACES").is_some()
        || agora_platform::prepare_agent_namespaces() == agora_platform::NamespaceSupport::Yes;
    let ours = std::fs::read_link("/proc/self/ns/user").unwrap();
    let node = NodeProc(
        Command::new(&program)
            .args(["node", "run", "--project"])
            .arg(&repo)
            .env("AGORA_HOME", &home)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start node"),
        dir.clone(),
    );
    let end = Instant::now() + Duration::from_secs(60);
    while !home.join("node.sock").exists() {
        assert!(Instant::now() < end, "node did not create its socket");
        std::thread::sleep(Duration::from_millis(50));
    }
    let log = repo.join("probe.log");
    let start = |n: usize| {
        let (code, said) = cli(&home, &["agent", "start", "probe", "--project", "demo"]);
        assert_eq!(code, 0, "start {n}: {said}");
        let line = lines(&log, n).pop().unwrap();
        let (privs, userns) = line.split_once(' ').unwrap();
        assert_eq!(privs, "NoNewPrivs:1", "start {n}: {line}");
        assert_eq!(
            Path::new(userns) != ours,
            namespaces,
            "start {n}: its user namespace {userns}, the test's {}",
            ours.display()
        );
    };
    start(1);
    if named.is_none() {
        // An update puts a new program at the path (here one that is no agora at all); the node has not restarted into it.
        let next = bin.join("agora.next");
        std::fs::write(&next, "#!/bin/sh\nexit 99\n").unwrap();
        std::fs::set_permissions(&next, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        std::fs::rename(&next, &program).unwrap();
        start(2);
    }
    if !namespaces {
        eprintln!("skipped: the namespace fact (this machine gives confined agents no namespaces of their own)");
    }
    drop(node);
}

/// The pids of this process's children whose program is `exe`.
fn children_running(parent: u32, exe: &Path) -> Vec<u32> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let ppid = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(1));
        if ppid == Some(&parent.to_string())
            && std::fs::read_link(entry.path().join("exe")).is_ok_and(|e| e == exe)
        {
            found.push(pid);
        }
    }
    found
}

/// ADR-0160 step 4: a real node starts its adapters (here the fake agent's L3 adapter, confined by its kind's line) through the start
/// step as well: the adapter runs confined, as the node's own child, and gets its session; again after the program file was replaced.
/// These assertions alone cannot tell the step from a fork (a Landlock-confined fork child has `NoNewPrivs` too, and the replaced
/// file means nothing to a fork): the proof that the node's adapters go through the step is that this test fails when the step's
/// pipes mode skips its steps (`linuxstep::become_agent`'s `pre_exec` reduced to `Ok(())`: the `NoNewPrivs` assertion fails).
#[test]
fn a_node_starts_its_confined_adapters_through_the_step() {
    if !agora_platform::START_STEP_SUPPORTED || !agora_platform::sandbox_supported() {
        eprintln!("skipped: no start step or no confinement on this machine");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("agora-nsa-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (home, repo, bin) = (dir.join("node"), dir.join("demo"), dir.join("bin"));
    for d in [&home.join("manifests"), &home.join("data"), &repo, &bin] {
        std::fs::create_dir_all(d).unwrap();
    }
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let fake = std::fs::canonicalize(fake_agent_bin::path()).unwrap();
    let command = format!("[{:?}, \"--adapter\"]", fake.display().to_string());
    std::fs::write(
        home.join("manifests/fake.toml"),
        format!("kind = \"fake\"\ndisplay_name = \"Fake\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {command}\n"),
    )
    .unwrap();
    // The fake agent lives under the build's folder, which a confined process may not otherwise read.
    std::fs::write(
        home.join("data/policy"),
        format!(
            "sandbox.kind.fake = worktree\nsandbox.read = {}\n",
            fake.display()
        ),
    )
    .unwrap();
    let program = bin.join("agora");
    if std::fs::hard_link(AGORA, &program).is_err() {
        std::fs::copy(AGORA, &program).unwrap();
    }
    let node = NodeProc(
        Command::new(&program)
            .args(["node", "run", "--project"])
            .arg(&repo)
            .env("AGORA_HOME", &home)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start node"),
        dir.clone(),
    );
    let end = Instant::now() + Duration::from_secs(60);
    while !home.join("node.sock").exists() {
        assert!(Instant::now() < end, "node did not create its socket");
        std::thread::sleep(Duration::from_millis(50));
    }
    let start = |n: usize| {
        let (code, said) = cli(&home, &["agent", "start", "fake", "--project", "demo"]);
        assert_eq!(code, 0, "start {n}: {said}");
        let id = format!("agent-{n}");
        // The adapter has its session once its agent is idle.
        let (code, said) = cli(
            &home,
            &["agent", "wait", &id, "--until", "idle", "--timeout", "60"],
        );
        assert_eq!(code, 0, "wait {n}: {said}");
        let adapters = children_running(node.0.id(), &fake);
        assert_eq!(adapters.len(), n, "start {n}: {adapters:?}");
        for pid in adapters {
            let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
            assert!(
                status.contains("NoNewPrivs:\t1"),
                "start {n}: {pid} {status}"
            );
        }
    };
    start(1);
    let next = bin.join("agora.next");
    std::fs::write(&next, "#!/bin/sh\nexit 99\n").unwrap();
    std::fs::set_permissions(&next, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::rename(&next, &program).unwrap();
    start(2);
    drop(node);
}
