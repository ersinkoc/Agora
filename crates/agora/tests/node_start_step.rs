//! ADR-0160: a real node (`agora node run`) starts its confined terminal agents through `agora start-step`, its own image, so they
//! still start after an update has replaced the program's file on disk and before the node restarts into it (the step is the running
//! node's own version, never the file now at its path), and get the namespaces the node's fork gave them. Linux only: on other Unix
//! systems, and where agents cannot be confined, it says so and does nothing; on Windows it is not built.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "short_socket/mod.rs"]
mod short_socket;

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
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "needs the confining start step (agora_platform::START_STEP_SUPPORTED, Linux only): macOS holds confined terminal agents (StartConfined), not adapters; t-10675"
)]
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
    fake_agent_bin::hide_installed_host(&dir, &home.join("manifests"));
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    // The agent says whether it runs confined (Landlock sets no-new-privileges) and in which user namespace, in a file of its folder.
    std::fs::write(
        home.join("manifests/probe.toml"),
        "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"/bin/sh\", \"-c\", \"echo \\\"$(grep NoNewPrivs /proc/$$/status | tr -d '\\\\t ') $(readlink /proc/$$/ns/user)\\\" >> probe.log\"]\n",
    )
    .unwrap();
    // The node's own start through the step (not the holder's, which `sandbox.hold` would give by default).
    std::fs::write(
        home.join("data/policy"),
        "sandbox.kind.probe = worktree\nsandbox.hold = off\n",
    )
    .unwrap();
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
    node_answers(&home);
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

/// t-12328 (ADR-0047 Amendment B): an agent the node starts through the step under `worktree-offline` gets the socket filter too: the
/// step rebuilds the ruleset from the plan's parts, and the filter must travel with them. The agent reports its seccomp mode and
/// whether it could send UDP to this machine.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "needs the confining start step (agora_platform::START_STEP_SUPPORTED, Linux only)"
)]
fn an_offline_agent_started_through_the_step_makes_no_udp_socket() {
    if !agora_platform::START_STEP_SUPPORTED
        || !agora_platform::sandbox_supported()
        || !agora_platform::offline_supported()
    {
        eprintln!("skipped: no start step, or no offline confinement on this machine");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("agora-nso-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (home, repo) = (dir.join("node"), dir.join("demo"));
    for d in [&home.join("manifests"), &home.join("data"), &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    fake_agent_bin::hide_installed_host(&dir, &home.join("manifests"));
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::write(
        home.join("manifests/probe.toml"),
        "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"/bin/bash\", \"-c\", \"{ grep Seccomp: /proc/$$/status | tr -d '\\\\t '; (echo x > /dev/udp/127.0.0.1/9) 2>/dev/null && echo udp-open || echo udp-closed; } >> probe.log\"]\n",
    )
    .unwrap();
    std::fs::write(
        home.join("data/policy"),
        "sandbox.kind.probe = worktree-offline\nsandbox.hold = off\n",
    )
    .unwrap();
    let node = NodeProc(
        Command::new(AGORA)
            .args(["node", "run", "--project"])
            .arg(&repo)
            .env("AGORA_HOME", &home)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start node"),
        dir.clone(),
    );
    node_answers(&home);
    let (code, said) = cli(&home, &["agent", "start", "probe", "--project", "demo"]);
    assert_eq!(code, 0, "{said}");
    let got = lines(&repo.join("probe.log"), 2);
    assert_eq!(got, ["Seccomp:2", "udp-closed"]);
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
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "needs the confining start step (agora_platform::START_STEP_SUPPORTED, Linux only): macOS holds confined terminal agents (StartConfined), not adapters; t-10675"
)]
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
    fake_agent_bin::hide_installed_host(&dir, &home.join("manifests"));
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
            "sandbox.kind.fake = worktree\nsandbox.read = {}\nsandbox.hold = off\n",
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
    node_answers(&home);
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

/// A node run as the login service runs it (`agora supervise node`), so it has its holder. Dropped: its agents are stopped, it ends,
/// and its folder goes.
struct Service {
    supervisor: Child,
    home: PathBuf,
    dir: PathBuf,
    /// Set by [`Self::down_keeping_agents`]: the drop then stops nothing and keeps the folder for the next service.
    kept: bool,
}

/// Waits until the node answers its CLI. Its socket exists before the control token the CLI presents is written (the token is
/// written after the bind, behind the node's lock), so the socket file alone is not enough: a start right after it was refused once.
fn node_answers(home: &Path) {
    let end = Instant::now() + Duration::from_secs(60);
    while cli(home, &["agent", "list"]).0 != 0 {
        assert!(Instant::now() < end, "the node did not answer");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The program the service runs: CI's namespace job names a root-owned copy an AppArmor profile lets make user namespaces
/// (`AGORA_STEP_NODE_PROGRAM`, the same build), so a held start's step, run from that node's image, gets the profile as the node's own
/// start does (ADR-0160 Amendment A, "Not proved yet"); elsewhere the test's own build.
fn node_program() -> PathBuf {
    std::env::var_os("AGORA_STEP_NODE_PROGRAM").map_or_else(|| PathBuf::from(AGORA), PathBuf::from)
}

/// CI's namespace job: confined agents must get user and mount namespaces of their own there.
fn namespaces_expected() -> bool {
    std::env::var_os("AGORA_STEP_EXPECT_NAMESPACES").is_some()
}

impl Service {
    fn start(home: &Path, dir: &Path) -> Service {
        Self::start_with(home, dir, &[])
    }

    fn start_with(home: &Path, dir: &Path, env: &[(&str, &str)]) -> Service {
        let supervisor = Command::new(node_program())
            .args(["supervise", "node", "--home"])
            .arg(home)
            .arg("--log")
            .env("AGORA_HOME", home)
            .envs(env.iter().copied())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the service");
        node_answers(home);
        Service {
            supervisor,
            home: home.to_path_buf(),
            dir: dir.to_path_buf(),
            kept: false,
        }
    }

    /// `agora down`: the node and its supervisor end, the agents its holder keeps go on.
    fn down_keeping_agents(mut self) {
        let (code, said) = cli(&self.home, &["down"]);
        assert_eq!(code, 0, "down: {said}");
        let _ = self.supervisor.wait();
        // Nothing more to stop here: the next service stops what is left.
        self.kept = true;
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        if std::thread::panicking() {
            eprintln!("{}", logs_tail(&self.home));
        }
        let _ = cli(&self.home, &["down", "--agents"]);
        let _ = self.supervisor.kill();
        let _ = self.supervisor.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Whether `pid` runs (not gone, not a zombie).
/// The running children of `pid` (macOS: `ps`).
#[cfg(target_os = "macos")]
fn children_of(pid: u32) -> Vec<u32> {
    let out = Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid=,stat="])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (child, parent, state) = (f.next()?, f.next()?, f.next()?);
            (parent.parse::<u32>().ok()? == pid && !state.starts_with(['Z', 'X']))
                .then(|| child.parse().ok())?
        })
        .collect()
}

/// The pid of `home`'s holder while it runs (`run/hold.pid`, and a process that is `agora hold`).
#[cfg(target_os = "macos")]
fn holder_running(home: &Path) -> Option<u32> {
    let pid: u32 = std::fs::read_to_string(home.join("run/hold.pid"))
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let out = Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "command="])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .any(|a| a == "hold")
        .then_some(pid)
}

/// Whether `pid` runs (not gone, not a zombie: macOS reports a zombie as ended).
#[cfg(target_os = "macos")]
fn running(pid: u32) -> bool {
    agora_platform::process_start_time(pid).is_some()
}

/// The running children of `pid` (its parent pid read from `/proc/<child>/stat`, past the program name).
#[cfg(not(target_os = "macos"))]
fn children_of(pid: u32) -> Vec<u32> {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    dir.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|child| {
            std::fs::read_to_string(format!("/proc/{child}/stat"))
                .ok()
                .and_then(|s| {
                    let (_, rest) = s.rsplit_once(')')?;
                    let mut f = rest.split_whitespace();
                    let state = f.next()?;
                    let parent = f.next()?.parse::<u32>().ok()?;
                    Some(parent == pid && !matches!(state, "Z" | "X"))
                })
                .unwrap_or(false)
        })
        .collect()
}

/// The pid of `home`'s holder while it runs (`run/hold.pid`, and a process that is `agora hold`).
#[cfg(not(target_os = "macos"))]
fn holder_running(home: &Path) -> Option<u32> {
    let pid: u32 = std::fs::read_to_string(home.join("run/hold.pid"))
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let args = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    args.split(|b| *b == 0).any(|a| a == b"hold").then_some(pid)
}

/// The last lines of every log under `home` (the node's, its supervisor's, the holder's), for a failure's message.
fn logs_tail(home: &Path) -> String {
    fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() && depth > 0 {
                walk(&path, depth - 1, out);
            } else if path.extension().is_some_and(|x| x == "log") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(home, 3, &mut files);
    files.sort();
    let mut said = String::new();
    for f in files {
        let text = String::from_utf8_lossy(&std::fs::read(&f).unwrap_or_default()).into_owned();
        let lines: Vec<&str> = text.lines().collect();
        said.push_str(&format!("--- {}\n", f.display()));
        for l in &lines[lines.len().saturating_sub(30)..] {
            said.push_str(l);
            said.push('\n');
        }
    }
    said
}

#[cfg(not(target_os = "macos"))]
fn running(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|s| {
            s.rsplit_once(')')
                .map(|(_, rest)| rest.trim_start().starts_with(['Z', 'X']))
        })
        .is_some_and(|ended| !ended)
}

/// Whether this machine runs the held confined terminal tests: Linux through the start step, macOS through `StartConfined` (t-6584
/// step 7), with a confinement and a holder.
fn held_supported() -> bool {
    (agora_platform::START_STEP_SUPPORTED || cfg!(target_os = "macos"))
        && agora_platform::sandbox_supported()
        && agora_platform::HOLDER_BUILT
}

/// The test's own user namespace (Linux); macOS has none, and nothing compares with it there.
fn own_user_namespace() -> PathBuf {
    std::fs::read_link("/proc/self/ns/user").unwrap_or_default()
}

/// What the probe's first field says about a confined agent: Linux's `NoNewPrivs: 1`, which the agent reads about itself. macOS has
/// no such file: its first field is `Sandboxed:?`, and the system's own answer (`sandbox_check`, through the platform) stands in.
fn confined_by_system(pid: u32, holder: u32, privs: &str) -> bool {
    if cfg!(target_os = "macos") {
        privs == "Sandboxed:?" && agora_platform::confined_as_planned(pid, holder, false)
    } else {
        privs == "NoNewPrivs: 1"
    }
}

/// A node's folder for the held confined starts (ADR-0160 Amendment A): a project, a folder outside it, the `probe` kind (it writes
/// whether it runs confined, its parent, its pid and whether a write outside its folder went through, then stays), and a policy that
/// confines it with no `sandbox.hold` line (the default holds). Returns the test's folder, the node's, the project's and the outside one.
fn held_probe_home(tag: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    held_probe_home_with(tag, false)
}

/// [`held_probe_home`]; with `mesh`, the kind is given the mesh (`[mcp]`, its configuration file named after `--mcp-config`), and in
/// place of `exec sleep` the agent stays as the same shell, which, each time the test leaves a file `ask` in its folder, asks its mesh
/// for `workspace_status` through the server its configuration names (the real `agora mesh stdio` bridge, started by the agent as an
/// agent's MCP client starts it) and appends `reached`, or what failed, to `mesh.log` (`mesh_probe.py`, beside it).
fn held_probe_home_with(tag: &str, mesh: bool) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    // On Linux keep the node outside the shared temporary folder (T16).
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("agora-nsh-{tag}-{}", std::process::id()));
    let dir = short_socket::fixture_root(dir);
    let _ = std::fs::remove_dir_all(&dir);
    let (home, repo, outside) = (dir.join("node"), dir.join("demo"), dir.join("outside"));
    for d in [&home.join("manifests"), &home.join("data"), &repo, &outside] {
        std::fs::create_dir_all(d).unwrap();
    }
    fake_agent_bin::hide_installed_host(&dir, &home.join("manifests"));
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    // The agent says whether it runs confined, who its parent is, its own pid, whether a write outside its folder went through, its
    // Git file and its user namespace; then it stays (`exec sleep`, the same process).
    // With the mesh, `sh -c` is given `--mcp-config FILE` after its script: `$0` and `$1`.
    let stay = if mesh {
        "while :; do if [ -f ask ]; then rm -f ask; /usr/bin/python3 -I mesh_probe.py \"$1\" >> mesh.log 2>&1; echo -- end >> mesh.log; fi; sleep 0.2; done"
    } else {
        "exec sleep 600"
    };
    // Linux reads `NoNewPrivs` and its user namespace from /proc; macOS has neither (its first field is `Sandboxed:?`, judged by the
    // system's own check from outside, and the last is `none`).
    let (first, last) = if cfg!(target_os = "macos") {
        ("echo Sandboxed:?", "echo none")
    } else {
        (
            "grep NoNewPrivs /proc/$$/status",
            "readlink /proc/$$/ns/user",
        )
    };
    let script = format!(
        "echo \"$({first})|$PPID|$$|$( (echo x > {}) 2>/dev/null && echo wrote || echo refused)|$GIT_CONFIG_GLOBAL|$({last})\" >> probe.log; {stay}",
        outside.join("x").display()
    );
    let launch = serde_json::to_string(&["/bin/sh", "-c", script.as_str()]).unwrap();
    let mcp = if mesh {
        "[mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{config_file}\"]\n"
    } else {
        ""
    };
    std::fs::write(
        home.join("manifests/probe.toml"),
        format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n{mcp}"),
    )
    .unwrap();
    if mesh {
        std::fs::write(repo.join("mesh_probe.py"), MESH_PROBE).unwrap();
    }
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"node\"]\nui = \"none\"\nnode_projects = [{}]\n",
            serde_json::to_string(&repo.to_string_lossy()).unwrap()
        ),
    )
    .unwrap();
    // No `sandbox.hold` line: the default (on since the default-on commit) holds confined agents.
    let policy = home.join("data/policy");
    std::fs::write(&policy, "sandbox.kind.probe = worktree\n").unwrap();
    (dir, home, repo, outside)
}

/// ADR-0160 Amendment A (t-6584 step 4): by default (no `sandbox.hold` line, on since the default-on commit) a confined terminal agent
/// is started through the machine's holder: it is the holder's child, confined as the node's own start confines it (`NoNewPrivs`, a
/// write outside its folder refused), and it keeps running when the node stops (`agora down`). With `sandbox.hold = off`, the next
/// node starts the next one itself, as before.
#[test]
fn a_held_confined_agent_is_the_holders_child_confined_as_before_and_outlives_its_node() {
    if !held_supported() {
        eprintln!("skipped: no start step, confinement or holder on this machine");
        return;
    }
    let (dir, home, repo, _) = held_probe_home("held");
    let policy = home.join("data/policy");
    let log = repo.join("probe.log");
    let ours = own_user_namespace();
    let probe = |n: usize| -> (String, u32, u32, String) {
        let (code, said) = cli(&home, &["agent", "start", "probe", "--project", "demo"]);
        assert_eq!(code, 0, "start {n}: {said}");
        let line = lines(&log, n).pop().unwrap();
        let parts: Vec<&str> = line.split('|').collect();
        assert_eq!(parts.len(), 6, "{line}");
        // CI's namespace job: the step the holder ran from the node's image got the profile's namespaces, as the node's own does.
        if namespaces_expected() {
            assert_ne!(
                Path::new(parts[5]),
                ours,
                "start {n}: no user namespace of its own: {line}"
            );
        }
        (
            parts[0].split_whitespace().collect::<Vec<_>>().join(" "),
            parts[1].parse().unwrap(),
            parts[2].parse().unwrap(),
            parts[3].to_string(),
        )
    };
    let holder = || -> u32 {
        std::fs::read_to_string(home.join("run/hold.pid"))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };

    let service = Service::start(&home, &dir);
    let (privs, parent, pid, write) = probe(1);
    assert!(confined_by_system(pid, parent, &privs), "confined: {privs}");
    assert_eq!(write, "refused", "a write outside its folder went through");
    assert_eq!(parent, holder(), "the agent is not the holder's child");
    let kept_holder = parent;
    // The node stops; the agent its holder keeps runs on, confined as it started.
    service.down_keeping_agents();
    assert!(running(pid), "the confined agent ended with its node");

    // With `sandbox.hold = off`, the next node starts the next confined agent itself, as before.
    std::fs::write(
        &policy,
        "sandbox.kind.probe = worktree\nsandbox.hold = off\n",
    )
    .unwrap();
    let _service = Service::start(&home, &dir);
    let (privs, parent, pid2, write) = probe(2);
    assert!(
        confined_by_system(pid2, parent, &privs),
        "confined: {privs}"
    );
    assert_eq!(write, "refused");
    assert_ne!(
        parent, kept_holder,
        "started through the holder with sandbox.hold off"
    );
    assert_ne!(
        parent,
        holder(),
        "started through the holder with sandbox.hold off"
    );
    assert!(running(pid), "the first agent ended");
}

/// A cold holder that misses the node's start deadline makes the node run the agent itself. That
/// is a valid fallback, but there would be no Keep reply to lose. Here the node adopts a running
/// holder. The outlives_its_node test above covers cold start and hold_node's without_a_holder
/// test covers fallback. The holder publishes its pid only after it starts listening.
fn ready_holder(home: &Path, dir: &Path) -> NodeProc {
    let log = home.join("fixture-holder.log");
    let child = Command::new(node_program())
        .stderr(std::fs::File::create(&log).unwrap())
        .args(["hold", "--home"])
        .arg(home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .expect("start the holder");
    let mut holder = NodeProc(child, dir.to_owned());
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let status = holder.0.try_wait().unwrap();
        assert!(
            status.is_none() && Instant::now() < end,
            "holder did not become ready ({status:?}): {}",
            std::fs::read_to_string(&log).unwrap_or_default()
        );
        if holder_running(home) == Some(holder.0.id()) {
            return holder;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A failure before Keep (for example a bad manifest) must not pass as a lost reply.
fn assert_keep_reply_lost(home: &Path) {
    let log = std::fs::read_to_string(home.join("logs/node.log")).unwrap();
    assert!(
        log.contains("AGORA_TEST_LOSE_KEEP_REPLY: dropped"),
        "the node did not drop a successful Keep reply:\n{log}"
    );
}

/// agent-246's read of t-6584 step 4: a `Keep` the holder made whose answer the node never got (the link failed after it). The node
/// fails the start and ends what the holder kept, through a new session that ends what it does not track: no agent is left running
/// that the node does not know, and the holder ends with it. The loss is a debug build's seam (`AGORA_TEST_LOSE_KEEP_REPLY`).
#[test]
fn a_held_confined_agent_whose_keep_answer_was_lost_is_ended_not_left_untracked() {
    if !held_supported() || !cfg!(debug_assertions) {
        eprintln!(
            "skipped: no start step, confinement or holder, or a release build without the seam"
        );
        return;
    }
    let (dir, home, repo, _) = held_probe_home("lost-keep");
    let _holder = ready_holder(&home, &dir);
    let _service = Service::start_with(&home, &dir, &[("AGORA_TEST_LOSE_KEEP_REPLY", "1")]);
    let (code, said) = cli(&home, &["agent", "start", "probe", "--project", "demo"]);
    assert_ne!(
        code, 0,
        "a start whose Keep answer was lost succeeded: {said}"
    );
    assert_keep_reply_lost(&home);
    // The holder kept the agent before its answer was lost; the node then ends it. It may be ended before its shell wrote its first
    // line (a slower start, as in its own namespaces on CI): what counts is that nothing the holder started for it is left.
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let left = holder_running(&home).map(children_of).unwrap_or_default();
        if left.is_empty() {
            break;
        }
        assert!(
            Instant::now() < end,
            "the holder still runs {left:?}, which the node does not track\n{}",
            logs_tail(&home)
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // When it did write, that very process is gone too.
    let text = std::fs::read_to_string(repo.join("probe.log")).unwrap_or_default();
    if let Some(pid) = text
        .lines()
        .next()
        .and_then(|l| l.split('|').nth(2)?.parse::<u32>().ok())
    {
        assert!(
            !running(pid),
            "the agent the node does not track still runs"
        );
    }
    let (_, listed) = cli(&home, &["agent", "list"]);
    assert!(!listed.contains("running"), "{listed}");
}

/// The session ledger's entry of `agent`, once `ready` says it is written as expected (20 s at most).
fn ledger_entry(
    home: &Path,
    agent: &str,
    ready: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let file = home.join("data/sessions/ledger.json");
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let entry = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| {
                v["entries"]
                    .as_array()?
                    .iter()
                    .find(|e| e["agent_id"] == agent)
                    .cloned()
            });
        match entry {
            Some(e) if ready(&e) => return e,
            other => assert!(Instant::now() < end, "{agent} in the ledger: {other:?}"),
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Starts the held confined probe as `agent-1` under a first node, waits until the ledger says how the holder confined it, stops
/// that node (the agent runs on) and starts the next one with `env`, which takes it up. Returns the next service, the agent's pid
/// and its Git file.
fn held_probe_taken_up(
    dir: &Path,
    home: &Path,
    repo: &Path,
    env: &[(&str, &str)],
) -> (Service, u32, PathBuf) {
    let service = Service::start(home, dir);
    let (code, said) = cli(home, &["agent", "start", "probe", "--project", "demo"]);
    assert_eq!(code, 0, "start: {said}");
    let line = lines(&repo.join("probe.log"), 1).pop().unwrap();
    let parts: Vec<&str> = line.split('|').collect();
    let pid: u32 = parts[2].parse().unwrap();
    let git = PathBuf::from(parts[4]);
    assert!(git.is_file(), "its Git file {}", git.display());
    let entry = ledger_entry(home, "agent-1", |e| {
        e["confined_by"] == agora_platform::CONFINED_BY
            && e["pid"] == pid
            && e["process_started"].as_u64() != Some(0)
    });
    assert_eq!(entry["confinement"], "worktree", "{entry}");
    assert_eq!(
        entry["git_config"],
        git.to_string_lossy().as_ref(),
        "{entry}"
    );
    service.down_keeping_agents();
    assert!(running(pid), "the confined agent ended with its node");
    assert!(git.is_file(), "its Git file went while it runs");
    let next = Service::start_with(home, dir, env);
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let (_, listed) = cli(home, &["agent", "list"]);
        if listed
            .lines()
            .any(|l| l.contains("agent-1") && l.contains("running"))
        {
            break;
        }
        assert!(Instant::now() < end, "agent-1 was not taken up: {listed}");
        std::thread::sleep(Duration::from_millis(100));
    }
    (next, pid, git)
}

/// t-13688, what a restart during an update meets: a held confined agent ends by itself, its node starts it again, and is stopped
/// before its loop comes round once more. The ledger it leaves names the new run's process, holder and confinement, and the next node
/// takes that run up as it was started: the same process, still confined, with its own Git file.
#[test]
fn a_held_confined_agent_its_node_started_again_right_before_it_stopped_is_taken_up_confined() {
    if !held_supported() {
        eprintln!("skipped: no start step, confinement or holder on this machine");
        return;
    }
    let (dir, home, repo, _) = held_probe_home("own-restart");
    let log = repo.join("probe.log");
    let service = Service::start(&home, &dir);
    let (code, said) = cli(&home, &["agent", "start", "probe", "--project", "demo"]);
    assert_eq!(code, 0, "start: {said}");
    let first = ledger_entry(&home, "agent-1", |e| {
        e["confined_by"] == agora_platform::CONFINED_BY && e["process_started"].as_u64() != Some(0)
    });
    let pid = u32::try_from(first["pid"].as_u64().unwrap()).unwrap();
    assert_eq!(lines(&log, 1).len(), 1);
    assert!(Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .unwrap()
        .success());
    // The node stops as soon as the new run is on disk.
    let file = home.join("data/sessions/ledger.json");
    let end = Instant::now() + Duration::from_secs(30);
    let new_run = || {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
        let entries = v["entries"].as_array()?;
        let e = entries.iter().find(|e| e["agent_id"] == "agent-1")?;
        (e["run"] != first["run"]).then_some(())
    };
    while new_run().is_none() {
        assert!(Instant::now() < end, "never started again");
        std::thread::sleep(Duration::from_millis(1));
    }
    service.down_keeping_agents();
    let line = lines(&log, 2).pop().unwrap();
    let parts: Vec<&str> = line.split('|').collect();
    let again: u32 = parts[2].parse().unwrap();
    assert!(running(again), "the new run ended with its node");
    let left = ledger_entry(&home, "agent-1", |_| true);
    assert_eq!(left["pid"], again, "{left}");
    assert_eq!(left["confined_by"], agora_platform::CONFINED_BY, "{left}");
    assert_ne!(left["holder_pid"].as_u64().unwrap_or(0), 0, "{left}");
    assert_eq!(left["git_config"], parts[4], "{left}");

    let _next = Service::start(&home, &dir);
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let (_, listed) = cli(&home, &["agent", "list"]);
        if listed
            .lines()
            .any(|l| l.contains("agent-1") && l.contains("running"))
        {
            break;
        }
        assert!(Instant::now() < end, "agent-1 was not taken up: {listed}");
        std::thread::sleep(Duration::from_millis(100));
    }
    // Some ticks later the next node still says so: what it checked, not only what it found written.
    std::thread::sleep(Duration::from_secs(1));
    let entry = ledger_entry(&home, "agent-1", |_| true);
    assert_eq!(entry["pid"], again, "a new process stands for it: {entry}");
    assert_eq!(entry["confinement"], "worktree", "{entry}");
    assert_eq!(entry["confined_by"], agora_platform::CONFINED_BY, "{entry}");
    assert!(running(again));
    assert_eq!(lines(&log, 2).len(), 2, "started once more");
}

/// t-13860: the ledger is written once after the last take-up, not once for each agent. A node that ends between the two leaves its
/// agents "interrupted" in the file; with `resume = auto` the next node still takes up every one that runs, as the same process,
/// starts none of them a second time and leaves none out. One that ended in between is brought back once, as after any restart.
#[test]
fn a_node_that_ends_before_it_wrote_its_take_ups_down_loses_and_doubles_no_agent() {
    ends_after_its_take_ups("before-ledger", First::Recorded);
}

/// t-13860: the same end when the ledger is written in between after all. An agent whose entry names no holder (its node ended before a
/// supervision pass wrote it) is taken up through the spawn record, which writes its holder and with it that the ones before it are
/// taken up. The next node must find them all the same.
#[test]
fn a_node_that_ends_when_only_some_of_its_take_ups_are_written_loses_and_doubles_no_agent() {
    ends_after_its_take_ups("some-in-ledger", First::WithoutHolderOf("agent-2"));
}

/// t-13860: a node that ends before its first supervision pass after a start has written what the pass writes with the start itself: its
/// agents are taken up as they were started, confined ones as confined.
#[test]
fn agents_whose_node_ended_right_after_their_start_are_taken_up_confined() {
    ends_after_its_take_ups("no-pass", First::EndedBeforeAPass);
}

/// How the first node of [`ends_after_its_take_ups`] left its three agents.
#[derive(PartialEq)]
enum First {
    Recorded,
    WithoutHolderOf(&'static str),
    EndedBeforeAPass,
}

/// The three tests above.
fn ends_after_its_take_ups(name: &str, first: First) {
    if !held_supported() || !cfg!(debug_assertions) {
        eprintln!(
            "skipped: no start step, confinement or holder, or a release build without the seam"
        );
        return;
    }
    let (dir, home, repo, _) = held_probe_home(name);
    // Every start and every resume appends its process and conversation.
    let run = |how: &str| {
        serde_json::to_string(&[
            "/bin/sh",
            "-c",
            &format!("echo \"{how} $$ $0\" >> runs.log; exec sleep 600"),
        ])
        .unwrap()
    };
    let with_id = |list: String| format!("{}, \"{{session_id}}\"]", list.trim_end_matches(']'));
    std::fs::write(
        home.join("manifests/probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {}\n[resume]\nargv = {}\n[session]\nid_args = [\"{{session_id}}\"]\n",
            run("start"),
            with_id(run("resume")),
        ),
    )
    .unwrap();
    std::fs::write(
        home.join("data/policy"),
        format!(
            "sandbox.kind.probe = worktree\nresume = auto\nresume.kinds = probe\nresume.folders = {}\n",
            repo.display()
        ),
    )
    .unwrap();
    let log = repo.join("runs.log");
    let no_pass = [("AGORA_TEST_PASS_RECORDS_NOTHING", "1")];
    let env = &no_pass[..usize::from(first == First::EndedBeforeAPass)];
    let service = Service::start_with(&home, &dir, env);
    let mut pids = Vec::new();
    for n in 1..=3 {
        let (code, said) = cli(&home, &["agent", "start", "probe", "--project", "demo"]);
        assert_eq!(code, 0, "start: {said}");
        let line = lines(&log, n).pop().unwrap();
        let pid: u32 = line.split(' ').nth(1).unwrap().parse().unwrap();
        ledger_entry(&home, &format!("agent-{n}"), |e| {
            e["session_id"].as_str().is_some_and(|s| !s.is_empty())
                // Without the holder the take-up writes the ledger early (the second test's case).
                && (first == First::EndedBeforeAPass
                    || e["pid"] == pid
                        && e["process_started"].as_u64() != Some(0)
                        && e["holder_pid"].as_u64().unwrap_or(0) != 0
                        && e["confined_by"] == agora_platform::CONFINED_BY)
        });
        pids.push(pid);
    }
    service.down_keeping_agents();
    if let First::WithoutHolderOf(agent) = first {
        let file = home.join("data/sessions/ledger.json");
        let mut ledger: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let entries = ledger["entries"].as_array_mut().unwrap();
        let e = entries.iter_mut().find(|e| e["agent_id"] == agent).unwrap();
        (e["holder_pid"], e["holder_started"]) = (0.into(), 0.into());
        std::fs::write(&file, ledger.to_string()).unwrap();
    }
    // This node takes all three up and ends before the ledger says so; an end this soon is not started again.
    let marker = dir.join("taken-up");
    let mut supervisor = Command::new(node_program())
        .args(["supervise", "node", "--home"])
        .arg(&home)
        .arg("--log")
        .env("AGORA_HOME", &home)
        .env("AGORA_TEST_END_AFTER_TAKE_UPS", &marker)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while std::fs::read_to_string(&marker).map_or(true, |n| n.is_empty()) {
        assert!(
            Instant::now() < end,
            "no node came to the end of its take-ups"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = supervisor.kill();
    let _ = supervisor.wait();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "3");
    for n in 1..=3 {
        let e = ledger_entry(&home, &format!("agent-{n}"), |_| true);
        let marked = e["interrupted_at_ms"].as_u64().unwrap_or(0) != 0;
        // The one before the agent without a holder is already written as taken up.
        let early = n == 1 && matches!(first, First::WithoutHolderOf(_));
        assert_eq!(marked, !early, "{e}");
    }
    assert!(
        pids.iter().all(|p| running(*p)),
        "an agent ended with its node"
    );
    // The third ends while no node is there.
    assert!(Command::new("kill")
        .args(["-9", &pids[2].to_string()])
        .status()
        .unwrap()
        .success());

    // A successful kill only sent the signal. If the third agent is still running
    // at take-up, an exit after reclaim is an ordinary end with no resume.
    let end = Instant::now() + Duration::from_secs(15);
    while running(pids[2]) {
        assert!(
            Instant::now() < end,
            "third agent (pid {}) still running before restart: {}",
            pids[2],
            logs_tail(&home)
        );
        std::thread::sleep(Duration::from_millis(50));
    }

    let _next = Service::start(&home, &dir);
    let back = lines(&log, 4).pop().unwrap();
    let (first, third) = (lines(&log, 3), back.split(' ').collect::<Vec<_>>());
    assert_eq!(third[0], "resume", "{back}");
    assert_eq!(
        Some(third[2]),
        first[2].split(' ').nth(2),
        "{back}: not the third"
    );
    let third: u32 = third[1].parse().unwrap();
    for (n, pid) in [(1, pids[0]), (2, pids[1]), (3, third)] {
        let e = ledger_entry(&home, &format!("agent-{n}"), |e| {
            e["pid"] == pid && e["interrupted_at_ms"].as_u64().unwrap_or(0) == 0
        });
        assert_eq!(e["confinement"], "worktree", "{e}");
    }
    // Longer than the gap between two rounds of resumes: nobody is started once more, and all three run.
    std::thread::sleep(Duration::from_secs(12));
    let runs = std::fs::read_to_string(&log).unwrap();
    assert_eq!(runs.lines().count(), 4, "{runs}");
    let (_, listed) = cli(&home, &["agent", "list"]);
    for n in 1..=3 {
        let id = format!("agent-{n}");
        assert!(
            listed
                .lines()
                .any(|l| l.contains(&id) && l.contains("running")),
            "{listed}"
        );
    }
    assert!([pids[0], pids[1], third].iter().all(|p| running(*p)));
}

/// t-15661 (ADR-0079 Amendments A and C): a second copy of the agents' list that cannot be written (a folder where its file is, as a
/// full disk leaves it) keeps the agent's row in the spawn record, also through a node that takes the agent up: that node keeps the
/// rows of the agents it took up until a written copy names their process. With the list damaged and a copy whose entry names no
/// process, the node after it still takes the agent up through that row, as the same process, and ends nothing.
#[test]
fn a_spawn_row_outlives_a_take_up_while_the_second_copy_cannot_be_written() {
    if !held_supported() {
        eprintln!("skipped: no start step, confinement or holder on this machine");
        return;
    }
    let (dir, home, _repo, _) = held_probe_home("copy-refused");
    let sessions = home.join("data/sessions");
    let (list, copy) = (
        sessions.join("ledger.json"),
        sessions.join("ledger-last.json"),
    );
    let spawned = home.join("data/spawned-processes.json");
    let names_row = |pid: u32| {
        std::fs::read(&spawned)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v.as_array().cloned())
            .is_some_and(|rows| {
                rows.iter()
                    .any(|r| r["agent"] == "agent-1" && r["pid"] == pid)
            })
    };
    let first = Service::start(&home, &dir);
    // From here the copy cannot be written: a folder is where its file was.
    let _ = std::fs::remove_file(&copy);
    std::fs::create_dir_all(copy.join("in the way")).unwrap();
    let (code, said) = cli(&home, &["agent", "start", "probe", "--project", "demo"]);
    assert_eq!(code, 0, "start: {said}");
    let entry = ledger_entry(&home, "agent-1", |e| {
        e["pid"].as_u64().unwrap_or(0) > 1
            && e["process_started"].as_u64() != Some(0)
            && e["holder_pid"].as_u64().unwrap_or(0) != 0
    });
    let pid = u32::try_from(entry["pid"].as_u64().unwrap()).unwrap();
    // A few supervision rounds: the ledger holds the process, no written copy names it, so its row stays.
    std::thread::sleep(Duration::from_secs(3));
    assert!(names_row(pid), "the first node kept the row");
    first.down_keeping_agents();
    assert!(running(pid), "the agent ended with its node");

    // The next node takes the agent up from the holder; the copy still cannot be written.
    let second = Service::start(&home, &dir);
    ledger_entry(&home, "agent-1", |e| {
        e["pid"] == pid && e["interrupted_at_ms"].as_u64().unwrap_or(0) == 0
    });
    std::thread::sleep(Duration::from_secs(3));
    second.down_keeping_agents();
    assert!(
        names_row(pid),
        "the node that took the agent up kept its row"
    );
    assert!(running(pid));

    // The list is damaged, and the copy names the agent and its holder but not its process.
    let mut ledger: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&list).unwrap()).unwrap();
    let entries = ledger["entries"].as_array_mut().unwrap();
    let e = entries
        .iter_mut()
        .find(|e| e["agent_id"] == "agent-1")
        .unwrap();
    (e["pid"], e["process_started"], e["process_boot"]) = (0.into(), 0.into(), "".into());
    std::fs::remove_dir_all(&copy).unwrap();
    std::fs::write(&copy, ledger.to_string()).unwrap();
    std::fs::write(&list, b"{not json").unwrap();

    let _third = Service::start(&home, &dir);
    let e = ledger_entry(&home, "agent-1", |e| e["pid"] == pid);
    assert_eq!(e["interrupted_at_ms"].as_u64().unwrap_or(0), 0, "{e}");
    std::thread::sleep(Duration::from_secs(3));
    assert!(running(pid), "the agent was ended: {}", logs_tail(&home));
    let (_, listed) = cli(&home, &["agent", "list"]);
    assert!(
        listed
            .lines()
            .any(|l| l.contains("agent-1") && l.contains("running")),
        "{listed}"
    );
}

/// ADR-0160 Amendment A (t-6584 step 5): the next node takes up the confined agent the holder kept, checks that it is still the
/// confined process the ledger recorded (the holder's child, `NoNewPrivs`, the same process), keeps its level, takes over its Git
/// file, and removes that file when the agent is stopped. Without the check's pass (`AGORA_TEST_TAKE_UP_UNCONFINED`, a debug build's
/// seam) see the next test.
#[test]
fn the_next_node_takes_up_a_held_confined_agent_still_confined_and_removes_its_git_file_at_its_end()
{
    if !held_supported() {
        eprintln!("skipped: no start step, confinement or holder on this machine");
        return;
    }
    let (dir, home, repo, _) = held_probe_home("take-up");
    let (_service, pid, git) = held_probe_taken_up(&dir, &home, &repo, &[]);
    assert!(running(pid));
    // The next node's ticks keep what it checked: the level and how the holder confined it.
    std::thread::sleep(Duration::from_secs(3));
    let entry = ledger_entry(&home, "agent-1", |_| true);
    assert_eq!(entry["confinement"], "worktree", "{entry}");
    assert_eq!(entry["confined_by"], agora_platform::CONFINED_BY, "{entry}");
    assert_eq!(
        entry["git_config"],
        git.to_string_lossy().as_ref(),
        "{entry}"
    );
    assert!(git.is_file(), "its Git file went while it runs");
    // Taken up and still confined: the system says so about the very process, now.
    assert!(
        agora_platform::confined_as_planned(pid, holder_running(&home).unwrap_or(0), false)
            || !cfg!(target_os = "macos"),
        "the taken-up agent is not sandboxed"
    );
    let (code, said) = cli(&home, &["agent", "stop", "agent-1"]);
    assert_eq!(code, 0, "stop: {said}");
    let end = Instant::now() + Duration::from_secs(20);
    while running(pid) || git.exists() {
        assert!(
            Instant::now() < end,
            "after the stop: runs {}, its Git file left {}",
            running(pid),
            git.exists()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Has the agent `pid` of [`a_held_confined_agent_keeps_its_report_token_after_its_take_up`] send one report numbered `seq` with the
/// token it was started with, and returns the node's answer.
fn report_from(repo: &Path, pid: u32, seq: u64) -> serde_json::Value {
    let answer = repo.join(format!("answer-{pid}"));
    let _ = std::fs::remove_file(&answer);
    let line = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state",
        "params": {"token": "@TOKEN@", "state": "working", "seq": seq}});
    // Whole or not at all: the agent looks for the file between two sleeps.
    let tmp = repo.join(format!("report-{pid}.tmp"));
    std::fs::write(&tmp, line.to_string()).unwrap();
    std::fs::rename(&tmp, repo.join(format!("report-{pid}"))).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(text) = std::fs::read_to_string(&answer) {
            return serde_json::from_str(&text).unwrap();
        }
        assert!(
            Instant::now() < end,
            "no answer to report {seq} of {pid}: {}",
            std::fs::read_to_string(repo.join("send.log")).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// ADR-0118 Amendment E (t-12359): a confined agent the holder started and kept is still known by its report token after the next
/// node took it up: a report from before the take-up is refused as stale, not for its token (`disabled`, as before the amendment),
/// and a new one is taken. Two agents, one after the other: the holder is not dumpable once it keeps the first one's token, and
/// still starts and keeps the second (agent-249's M1). Both are shown to be the holder's before the restart.
#[test]
fn a_held_confined_agent_keeps_its_report_token_after_its_take_up() {
    if !held_supported() {
        eprintln!("skipped: no start step, confinement or holder on this machine");
        return;
    }
    let (dir, home, repo, _) = held_probe_home("token");
    let fake = std::fs::canonicalize(fake_agent_bin::path()).unwrap();
    // The same shell stays: on the test's word (a file named after its pid) it sends the line in it as its own report.
    let script = format!(
        "echo \"$PPID|$$\" >> probe.log; while :; do if [ -f report-$$ ]; then l=$(cat report-$$); rm -f report-$$; \
         '{}' --send-report \"$l\" answer-$$ >> send.log 2>&1; fi; sleep 0.1; done",
        fake.display()
    );
    let launch = serde_json::to_string(&["/bin/sh", "-c", script.as_str()]).unwrap();
    std::fs::write(
        home.join("manifests/probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\n\
             [[hooks.event]]\nname = \"Notification\"\nstate = \"blocked\"\n"
        ),
    )
    .unwrap();
    // The fake agent lives under the build's folder, which a confined process may not otherwise read.
    std::fs::write(
        home.join("data/policy"),
        format!(
            "sandbox.kind.probe = worktree\nsandbox.read = {}\n",
            fake.display()
        ),
    )
    .unwrap();
    let service = Service::start(&home, &dir);
    let mut agents = Vec::new();
    for n in 1..=2 {
        let (code, said) = cli(&home, &["agent", "start", "probe", "--project", "demo"]);
        assert_eq!(code, 0, "start {n}: {said}");
        let line = lines(&repo.join("probe.log"), n).pop().unwrap();
        let (parent, pid) = line.split_once('|').unwrap();
        let (parent, pid): (u32, u32) = (parent.parse().unwrap(), pid.parse().unwrap());
        assert_eq!(
            Some(parent),
            holder_running(&home),
            "agent-{n} is not the holder's child\n{}",
            logs_tail(&home)
        );
        assert!(
            agora_platform::confined_as_planned(pid, parent, namespaces_expected()),
            "agent-{n} is not confined"
        );
        ledger_entry(&home, &format!("agent-{n}"), |e| {
            e["confined_by"] == agora_platform::CONFINED_BY
                && e["pid"] == pid
                && e["process_started"].as_u64() != Some(0)
        });
        let answer = report_from(&repo, pid, 1);
        assert!(answer.get("result").is_some(), "agent-{n}: {answer}");
        agents.push(pid);
    }
    service.down_keeping_agents();
    for pid in &agents {
        assert!(running(*pid), "a confined agent ended with its node");
    }
    let _service = Service::start(&home, &dir);
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let (_, listed) = cli(&home, &["agent", "list"]);
        let up = |id: &str| {
            listed
                .lines()
                .any(|l| l.contains(id) && l.contains("running"))
        };
        if up("agent-1") && up("agent-2") {
            break;
        }
        assert!(Instant::now() < end, "not both taken up: {listed}");
        std::thread::sleep(Duration::from_millis(100));
    }
    for (n, pid) in (1..).zip(agents) {
        let old = report_from(&repo, pid, 2);
        assert_eq!(
            old["error"]["data"]["reason"],
            "stale",
            "agent-{n}: {old}\n{}",
            logs_tail(&home)
        );
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros() as u64;
        let new = report_from(&repo, pid, now);
        assert!(new.get("result").is_some(), "agent-{n}: {new}");
        assert!(running(pid), "agent-{n} is not the same process");
    }
}

/// t-6584 step 5: a taken-up agent whose confinement does not check out (here forced by a debug build's seam,
/// `AGORA_TEST_TAKE_UP_UNCONFINED`) counts as unconfined from then on: its level is `off` and the record goes; it runs on, and its
/// Git file still goes with it.
#[test]
fn a_taken_up_agent_whose_confinement_does_not_check_out_counts_as_unconfined() {
    if !held_supported() || !cfg!(debug_assertions) {
        eprintln!(
            "skipped: no start step, confinement or holder, or a release build without the seam"
        );
        return;
    }
    let (dir, home, repo, _) = held_probe_home("take-up-off");
    let (_service, pid, git) = held_probe_taken_up(
        &dir,
        &home,
        &repo,
        &[("AGORA_TEST_TAKE_UP_UNCONFINED", "1")],
    );
    let entry = ledger_entry(&home, "agent-1", |e| e["confinement"] == "off");
    assert!(entry.get("confined_by").is_none(), "{entry}");
    assert!(running(pid), "the agent was ended, not taken up");
    let (code, said) = cli(&home, &["agent", "stop", "agent-1"]);
    assert_eq!(code, 0, "stop: {said}");
    let end = Instant::now() + Duration::from_secs(20);
    while running(pid) || git.exists() {
        assert!(
            Instant::now() < end,
            "after the stop: runs {}, its Git file left {}",
            running(pid),
            git.exists()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The agent's MCP client, as far as this test needs one: starts the `agora-mesh` server its configuration (the file in `argv[1]`)
/// names, initializes, calls `workspace_status` and prints `reached` when that has a result, else one line saying what failed (the
/// answer to `initialize`, or the bridge's exit code when it closed its input: it ends at once when its first connection fails). Its
/// last line is always that one line. 15 s at most.
const MESH_PROBE: &str = r#"import json, os, signal, subprocess, sys
def late(*_):
    print("failed: no answer in 15 s", flush=True)
    os._exit(1)
signal.signal(signal.SIGALRM, late)
signal.alarm(15)
server = json.load(open(sys.argv[1]))["mcpServers"]["agora-mesh"]
# The bridge waits for its first connection while nothing listens (20 s); a debug build's seam makes it 1 s here, for the ask with
# no node.
p = subprocess.Popen([server["command"], *server["args"]], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                     env=dict(os.environ, AGORA_TEST_BRIDGE_FIRST_WAIT_MS="1000"))
def send(m):
    p.stdin.write(json.dumps(m) + "\n")
    p.stdin.flush()
def answer(i):
    for line in p.stdout:
        m = json.loads(line)
        if m.get("id") == i:
            return m
def failed(what):
    try:
        code = p.wait(timeout=5)
    except subprocess.TimeoutExpired:
        code = "still running"
    print("failed: " + what + "; the bridge's exit code: " + str(code), flush=True)
    sys.exit(1)
try:
    send({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "probe", "version": "1"}}})
    first = answer(1)
    if not first or "result" not in first:
        failed("initialize answered " + json.dumps(first))
    send({"jsonrpc": "2.0", "method": "notifications/initialized"})
    send({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "workspace_status", "arguments": {}}})
except BrokenPipeError:
    failed("the bridge closed its input")
r = answer(2)
p.stdin.close()
ok = bool(r) and isinstance(r.get("result"), dict) and not r["result"].get("isError")
print("reached" if ok else "failed " + json.dumps(r))
"#;

/// Asks the mesh probe agent of `repo` to reach its mesh once (a file `ask`) and returns the last line this probe wrote, once the
/// agent marked its end (`-- end`; at most 15 s for the probe). Never the first new line: a failed probe writes several (the
/// bridge's own message, then the probe's), and on a slow machine the previous probe's could still be arriving when the next ask
/// counted the log, so its leftover was once read as the next answer (CI, after the take-up).
fn ask_mesh(repo: &Path) -> String {
    let log = repo.join("mesh.log");
    let ends = |text: &str| text.lines().filter(|l| *l == "-- end").count();
    let before = ends(&std::fs::read_to_string(&log).unwrap_or_default());
    std::fs::write(repo.join("ask"), "").unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        if ends(&text) > before {
            // The lines between the `before`-th end and the next one are this probe's; its last is its answer.
            return text
                .lines()
                .scan(0, |seen, l| {
                    let this = *seen;
                    if l == "-- end" {
                        *seen += 1;
                    }
                    Some((this, l))
                })
                .filter(|(n, l)| *n == before && *l != "-- end")
                .map(|(_, l)| l.to_string())
                .last()
                .unwrap_or_default();
        }
        assert!(Instant::now() < end, "the probe gave no answer: {text}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What the mesh probes of `repo` wrote so far, each ending at its `-- end`.
fn mesh_said(repo: &Path) -> String {
    std::fs::read_to_string(repo.join("mesh.log")).unwrap_or_default()
}

/// t-6584 step 5's follow-up (agent-224): a held confined agent given the mesh (`[mcp]`) reaches its mesh through its own bridge, and
/// still does after the next node took it up: the endpoint made again at the same path admits it, from inside its confinement (and
/// its own namespaces, where the machine gives them: CI's namespace job).
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "needs the confining start step (agora_platform::START_STEP_SUPPORTED, Linux only): macOS holds confined terminal agents (StartConfined), not adapters; t-10675"
)]
fn a_held_confined_agent_reaches_its_mesh_before_and_after_its_take_up() {
    if !agora_platform::START_STEP_SUPPORTED
        || !agora_platform::sandbox_supported()
        || !agora_platform::HOLDER_BUILT
        || !Path::new("/usr/bin/python3").is_file()
    {
        eprintln!(
            "skipped: no start step, confinement, holder or /usr/bin/python3 on this machine"
        );
        return;
    }
    let (dir, home, repo, _) = held_probe_home_with("mesh", true);
    let service = Service::start(&home, &dir);
    let (code, said) = cli(&home, &["agent", "start", "probe", "--project", "demo"]);
    assert_eq!(code, 0, "start: {said}");
    let line = lines(&repo.join("probe.log"), 1).pop().unwrap();
    assert!(line.starts_with("NoNewPrivs:\t1|"), "not confined: {line}");
    let pid: u32 = line.split('|').nth(2).unwrap().parse().unwrap();
    let said = ask_mesh(&repo);
    assert_eq!(
        said,
        "reached",
        "before the take-up; the probe's log:\n{}\n{}",
        mesh_said(&repo),
        logs_tail(&home)
    );
    ledger_entry(&home, "agent-1", |e| {
        e["confined_by"] == "step" && e["pid"] == pid
    });
    service.down_keeping_agents();
    assert!(running(pid), "the confined agent ended with its node");
    // With no node its mesh does not answer: what the probe says is the mesh's own answer, not a constant (its bridge waited its
    // first connection's bound, 1 s here, and ended).
    let alone = ask_mesh(&repo);
    assert_ne!(alone, "reached", "the mesh answered with no node");
    let _service = Service::start(&home, &dir);
    let entry = ledger_entry(&home, "agent-1", |e| {
        e["holder_pid"].as_u64() != Some(0) && e["interrupted_at_ms"] == 0
    });
    assert_eq!(entry["confinement"], "worktree", "{entry}");
    let said = ask_mesh(&repo);
    assert_eq!(
        said,
        "reached",
        "after the take-up; the probe's log:\n{}\n{}",
        mesh_said(&repo),
        logs_tail(&home)
    );
    assert!(running(pid), "not the same agent");
}

/// A node's folder for a held confined adapter (ADR-0160 Amendment A, t-6584 step 6): a project, the fake agent's L3 adapter (`fake`,
/// with `args` after `--adapter` and `--pid-file` naming `adapter.pid` in the project, which it writes first), and a policy that
/// confines it, says `sandbox.hold = on` and allows an agent that acts without asking only when it is confined
/// (`skip_permissions = confined_only`). Returns the test's folder, the node's and the project's.
fn held_adapter_home(tag: &str, args: &[&str]) -> (PathBuf, PathBuf, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("agora-nsha-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (home, repo) = (dir.join("node"), dir.join("demo"));
    for d in [&home.join("manifests"), &home.join("data"), &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    fake_agent_bin::hide_installed_host(&dir, &home.join("manifests"));
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let repo = std::fs::canonicalize(&repo).unwrap();
    let fake = std::fs::canonicalize(fake_agent_bin::path()).unwrap();
    let pid_file = format!("--pid-file={}", repo.join("adapter.pid").display());
    let mut command = vec![fake.display().to_string(), "--adapter".into(), pid_file];
    command.extend(args.iter().map(|a| a.to_string()));
    std::fs::write(
        home.join("manifests/fake.toml"),
        format!(
            "kind = \"fake\"\ndisplay_name = \"Fake\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = {}\n",
            serde_json::to_string(&command).unwrap()
        ),
    )
    .unwrap();
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"node\"]\nui = \"none\"\nnode_projects = [{}]\n",
            serde_json::to_string(&repo.to_string_lossy()).unwrap()
        ),
    )
    .unwrap();
    // The fake agent lives under the build's folder, which a confined process may not otherwise read.
    std::fs::write(
        home.join("data/policy"),
        format!(
            "sandbox.kind.fake = worktree\nsandbox.read = {}\nsandbox.hold = on\nskip_permissions = confined_only\n",
            fake.display()
        ),
    )
    .unwrap();
    (dir, home, repo)
}

/// The adapter's pid, from the file it writes first (20 s at most).
fn adapter_pid(repo: &Path) -> u32 {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(pid) = std::fs::read_to_string(repo.join("adapter.pid"))
            .ok()
            .and_then(|s| s.trim().parse().ok())
        {
            return pid;
        }
        assert!(Instant::now() < end, "the adapter did not write its pid");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `pid`'s parent, `NoNewPrivs` and Git file (`GIT_CONFIG_GLOBAL`), as `/proc` says.
fn held_facts(pid: u32) -> (u32, bool, PathBuf) {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let field = |name: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))
            .map(|v| v.trim().to_string())
            .unwrap()
    };
    let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap();
    let git = environ
        .split(|b| *b == 0)
        .find_map(|v| v.strip_prefix(b"GIT_CONFIG_GLOBAL="))
        .map(|v| PathBuf::from(String::from_utf8_lossy(v).into_owned()))
        .unwrap();
    (
        field("PPid:").parse().unwrap(),
        field("NoNewPrivs:") == "1",
        git,
    )
}

/// Starts the held confined adapter as `agent-1` under a first node and checks it: idle (its session open), the holder's child,
/// `NoNewPrivs` set, the ledger's record of how the holder confined it. Stops that node (the adapter runs on) and starts the next
/// one with `env`, which takes it up; with `listed`, until it lists the adapter running (a refused one is stopped at once). Returns
/// the next service, the adapter's pid and its Git file.
fn held_adapter_taken_up(
    dir: &Path,
    home: &Path,
    repo: &Path,
    env: &[(&str, &str)],
    listed: bool,
) -> (Service, u32, PathBuf) {
    let service = Service::start(home, dir);
    let (code, said) = cli(home, &["agent", "start", "fake", "--project", "demo"]);
    assert_eq!(code, 0, "start: {said}");
    let (code, said) = cli(
        home,
        &[
            "agent",
            "wait",
            "agent-1",
            "--until",
            "idle",
            "--timeout",
            "60",
        ],
    );
    assert_eq!(code, 0, "wait: {said}");
    let pid = adapter_pid(repo);
    let holder: u32 = std::fs::read_to_string(home.join("run/hold.pid"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let (parent, no_new_privs, git) = held_facts(pid);
    assert_eq!(parent, holder, "the adapter is not the holder's child");
    assert!(no_new_privs, "the held adapter is not confined");
    assert!(git.is_file(), "its Git file {}", git.display());
    let entry = ledger_entry(home, "agent-1", |e| {
        e["confined_by"] == "step" && e["pid"] == pid && e["process_started"].as_u64() != Some(0)
    });
    assert_eq!(entry["confinement"], "worktree", "{entry}");
    assert_eq!(
        entry["git_config"],
        git.to_string_lossy().as_ref(),
        "{entry}"
    );
    service.down_keeping_agents();
    assert!(
        running(pid),
        "the held confined adapter ended with its node"
    );
    let next = Service::start_with(home, dir, env);
    let end = Instant::now() + Duration::from_secs(20);
    if listed {
        loop {
            let (_, said) = cli(home, &["agent", "list"]);
            if said
                .lines()
                .any(|l| l.contains("agent-1") && l.contains("running"))
            {
                break;
            }
            assert!(Instant::now() < end, "agent-1 was not taken up: {said}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    (next, pid, git)
}

/// ADR-0160 Amendment A (t-6584 step 6): with `sandbox.hold = on` a confined adapter is started through the machine's holder (its
/// child, `NoNewPrivs`, its session open) and outlives its node. The next node takes it up still confined: it acts without asking
/// (it runs in `bypassPermissions`) under `skip_permissions = confined_only` and is not refused (agent-246: classified confined
/// before the take-up judges it), the ledger keeps its record, a prompt reaches it and its states come back through the holder's
/// pipes, and its stop ends it and removes its Git file.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "needs the confining start step (agora_platform::START_STEP_SUPPORTED, Linux only): macOS holds confined terminal agents (StartConfined), not adapters; t-10675"
)]
fn the_next_node_takes_up_a_held_confined_adapter_still_confined_and_removes_its_git_file_at_its_end(
) {
    if !agora_platform::START_STEP_SUPPORTED
        || !agora_platform::sandbox_supported()
        || !agora_platform::HOLDER_BUILT
    {
        eprintln!("skipped: no start step, confinement or holder on this machine");
        return;
    }
    let (dir, home, repo) =
        held_adapter_home("take-up", &["--modes", "--start-mode=bypassPermissions"]);
    let (_service, pid, git) = held_adapter_taken_up(&dir, &home, &repo, &[], true);
    // The next node's ticks judge it and keep what it checked.
    std::thread::sleep(Duration::from_secs(3));
    assert!(running(pid), "the taken-up confined adapter was refused");
    let entry = ledger_entry(&home, "agent-1", |_| true);
    assert_eq!(entry["confinement"], "worktree", "{entry}");
    assert_eq!(entry["confined_by"], "step", "{entry}");
    assert_eq!(
        entry["git_config"],
        git.to_string_lossy().as_ref(),
        "{entry}"
    );
    // Both ways through the holder's pipes: the prompt in, its states out.
    let (code, said) = cli(&home, &["agent", "prompt", "agent-1", "hold:x"]);
    assert_eq!(code, 0, "prompt: {said}");
    let (code, said) = cli(
        &home,
        &[
            "agent",
            "wait",
            "agent-1",
            "--until",
            "working",
            "--timeout",
            "30",
        ],
    );
    assert_eq!(code, 0, "working: {said}");
    std::fs::write(repo.join("go.txt"), "").unwrap();
    let (code, said) = cli(
        &home,
        &[
            "agent",
            "wait",
            "agent-1",
            "--until",
            "idle",
            "--timeout",
            "30",
        ],
    );
    assert_eq!(code, 0, "idle: {said}");
    assert!(repo.join("later.txt").exists(), "the prompt did not finish");
    let (code, said) = cli(&home, &["agent", "stop", "agent-1"]);
    assert_eq!(code, 0, "stop: {said}");
    let end = Instant::now() + Duration::from_secs(20);
    while running(pid) || git.exists() {
        assert!(
            Instant::now() < end,
            "after the stop: runs {}, its Git file left {}",
            running(pid),
            git.exists()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// t-6584 step 6: a taken-up adapter whose confinement does not check out (forced by the debug build's seam,
/// `AGORA_TEST_TAKE_UP_UNCONFINED`) counts as unconfined from the take-up on: its level is `off`, the record goes, and an adapter
/// that acts without asking is refused under `skip_permissions = confined_only`, as an unconfined one is.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "needs the confining start step (agora_platform::START_STEP_SUPPORTED, Linux only): macOS holds confined terminal agents (StartConfined), not adapters; t-10675"
)]
fn a_taken_up_adapter_whose_confinement_does_not_check_out_counts_as_unconfined() {
    if !agora_platform::START_STEP_SUPPORTED
        || !agora_platform::sandbox_supported()
        || !agora_platform::HOLDER_BUILT
        || !cfg!(debug_assertions)
    {
        eprintln!(
            "skipped: no start step, confinement or holder, or a release build without the seam"
        );
        return;
    }
    let (dir, home, repo) = held_adapter_home(
        "take-up-off",
        &["--modes", "--start-mode=bypassPermissions"],
    );
    let (_service, pid, _) = held_adapter_taken_up(
        &dir,
        &home,
        &repo,
        &[("AGORA_TEST_TAKE_UP_UNCONFINED", "1")],
        false,
    );
    // Written only by a take-up that adopted it (`counted_unconfined`), never for an agent ended as not taken up.
    let entry = ledger_entry(&home, "agent-1", |e| e["confinement"] == "off");
    assert!(entry.get("confined_by").is_none(), "{entry}");
    let end = Instant::now() + Duration::from_secs(20);
    while running(pid) {
        assert!(
            Instant::now() < end,
            "an unconfined adapter that acts without asking was not refused"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// agent-246's read of t-6584 step 4, for an adapter: a `Keep` the holder made whose answer the node never got. The start fails and
/// what the holder kept is ended: no adapter is left running that the node does not know.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "needs the confining start step (agora_platform::START_STEP_SUPPORTED, Linux only): macOS holds confined terminal agents (StartConfined), not adapters; t-10675"
)]
fn a_held_confined_adapter_whose_keep_answer_was_lost_is_ended_not_left_untracked() {
    if !agora_platform::START_STEP_SUPPORTED
        || !agora_platform::sandbox_supported()
        || !agora_platform::HOLDER_BUILT
        || !cfg!(debug_assertions)
    {
        eprintln!(
            "skipped: no start step, confinement or holder, or a release build without the seam"
        );
        return;
    }
    let (dir, home, repo) = held_adapter_home("lost-keep", &[]);
    let _holder = ready_holder(&home, &dir);
    let _service = Service::start_with(&home, &dir, &[("AGORA_TEST_LOSE_KEEP_REPLY", "1")]);
    let (code, said) = cli(&home, &["agent", "start", "fake", "--project", "demo"]);
    let pid = adapter_pid(&repo);
    // Its start may be refused at once or end as failed: either way it does not stay.
    let end = Instant::now() + Duration::from_secs(20);
    while running(pid) {
        assert!(
            Instant::now() < end,
            "the adapter the node does not track still runs (start said {code}: {said})"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_keep_reply_lost(&home);
    let (_, listed) = cli(&home, &["agent", "list"]);
    assert!(!listed.contains("running"), "{listed}");
}
