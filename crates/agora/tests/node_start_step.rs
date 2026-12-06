//! ADR-0160: a real node (`agora node run`) starts its confined terminal agents through `agora start-step`, its own image, so they
//! still start after an update has replaced the program's file on disk and before the node restarts into it (the step is the running
//! node's own version, never the file now at its path), and get the namespaces the node's fork gave them. Linux only: on other Unix
//! systems, and where agents cannot be confined, it says so and does nothing; on Windows it is not built.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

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
