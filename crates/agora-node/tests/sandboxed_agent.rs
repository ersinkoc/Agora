//! An agent started under the node's `sandbox` policy (ADR-0047) is confined, and one that cannot be confined is not started.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "agent_temps/mod.rs"]
mod agent_temps;
#[path = "private_home/mod.rs"]
mod private_home;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_adapters::Manifest;
use agora_core::NodeId;
use agora_node::sandbox::{agent_temp, Level, SandboxPolicy};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, StartRequest, Supervisor, SupervisorConfig, SupervisorError,
};
use agora_node::terminal::TerminalOptions;
use agora_protocol::ErrorCode;

/// Removes a test's folder, and first the private temp folders of the confined agents it started there.
fn remove_all(dir: impl AsRef<std::path::Path>) {
    agent_temps::remove_below(dir.as_ref());
    let _ = std::fs::remove_dir_all(dir);
}

fn git(dir: &Path, args: &[&str]) {
    assert!(Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .unwrap()
        .success());
}

/// A repository, and a supervisor with one kind that writes a file in its worktree and one outside it.
fn setup(name: &str, outside: &Path, policy: SandboxPolicy) -> (Supervisor, StartRequest, PathBuf) {
    let script = format!(
        "echo in > inside; echo out > {} 2>/dev/null; sleep 30",
        outside.display()
    );
    setup_with(name, &script, policy)
}

/// A repository, and a supervisor with one kind that runs `script` in `sh` in its worktree.
fn setup_with(
    name: &str,
    script: &str,
    policy: SandboxPolicy,
) -> (Supervisor, StartRequest, PathBuf) {
    setup_in(&std::env::temp_dir(), name, script, policy)
}

/// [`setup_with`] with the repository and worktrees below `base`.
fn setup_in(
    base: &Path,
    name: &str,
    script: &str,
    policy: SandboxPolicy,
) -> (Supervisor, StartRequest, PathBuf) {
    private_home::init();
    let dir = base.join(format!("agora-sbx-agent-{}-{name}", std::process::id()));
    remove_all(&dir);
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifest = Manifest::parse(&format!(
        "kind = \"shy\"\ndisplay_name = \"Shy\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"/bin/sh\", \"-c\", {script:?}]\n"
    ))
    .unwrap();
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    sup.register(manifest);
    sup.set_sandbox(policy);
    let req = StartRequest {
        kind: "shy".into(),
        checkout: repo,
        worktree_root: dir.join("worktrees"),
        name: "a".into(),
        base: None,
    };
    (sup, req, dir)
}

#[test]
fn a_level_that_cannot_be_enforced_starts_nothing_and_leaves_no_worktree() {
    // `worktree-offline` is the level some machines cannot enforce (no network rules); where it can be, see the next test.
    if agora_platform::sandbox_supported() && agora_platform::offline_supported() {
        eprintln!("skipped: this machine enforces worktree-offline");
        return;
    }
    let outside = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sbx-never");
    let policy = SandboxPolicy {
        level: Level::WorktreeOffline,
        ..Default::default()
    };
    let (mut sup, req, dir) = setup("offline", &outside, policy);
    let err = sup.start(&req, Instant::now()).unwrap_err();
    assert_eq!(
        err,
        SupervisorError::SandboxUnavailable("shy".into(), "worktree-offline")
    );
    assert_eq!(err.to_protocol().code, ErrorCode::AgentSandboxUnavailable);
    assert!(!dir.join("worktrees").exists() && !outside.exists());
    remove_all(dir);
}

#[test]
fn a_confined_agent_writes_in_its_worktree_and_not_outside_it() {
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: no Landlock on this machine");
        return;
    }
    let outside =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("sbx-out-{}", std::process::id()));
    let _ = std::fs::remove_file(&outside);
    let policy = SandboxPolicy {
        level: Level::Worktree,
        ..Default::default()
    };
    let (mut sup, req, dir) = setup("worktree", &outside, policy);
    sup.start(&req, Instant::now()).unwrap();
    let inside = dir.join("worktrees/a/inside");
    let end = Instant::now() + Duration::from_secs(10);
    while !inside.exists() && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(inside.exists(), "the agent could not write in its worktree");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!outside.exists(), "the agent wrote outside its worktree");
    drop(sup);
    remove_all(dir);
}

/// ADR-0047 decision 1: with confinement off by default, a line for the agent's kind confines it (it writes in its worktree only);
/// a line for another kind leaves it as the default says (it writes outside too: the negative control).
#[test]
fn a_kind_line_confines_that_kind_alone() {
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: no Landlock on this machine");
        return;
    }
    for (line_kind, confined) in [("shy", true), ("other", false)] {
        let outside = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("sbx-kind-out-{}-{line_kind}", std::process::id()));
        let _ = std::fs::remove_file(&outside);
        let (mut sup, req, dir) = setup(
            &format!("kind-{line_kind}"),
            &outside,
            SandboxPolicy::default(),
        );
        let mut levels = agora_node::sandbox::Sandboxes::default();
        levels.set_kind(line_kind, Level::Worktree);
        sup.set_sandbox(levels);
        sup.start(&req, Instant::now()).unwrap();
        let inside = dir.join("worktrees/a/inside");
        let end = Instant::now() + Duration::from_secs(10);
        while !(inside.exists() && (confined || outside.exists())) && Instant::now() < end {
            sup.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            inside.exists(),
            "{line_kind}: the agent could not write in its worktree"
        );
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            outside.exists(),
            !confined,
            "{line_kind}: confined by the line was {confined}"
        );
        drop(sup);
        let _ = std::fs::remove_file(&outside);
        remove_all(dir);
    }
}

#[test]
fn a_confined_agent_has_a_writable_temp_folder_of_its_own_where_the_system_one_is_private() {
    if !agora_platform::sandbox_supported() || !agora_platform::PRIVATE_TEMP {
        eprintln!("skipped: no confinement, or the shared temp folder is the agent's");
        return;
    }
    let policy = SandboxPolicy {
        level: Level::Worktree,
        ..Default::default()
    };
    // Tools that honour `TMPDIR` (Python, Node, Rust, `mktemp "$TMPDIR/..."`) get a folder they can write and read back. (On macOS,
    // plain `mktemp`, `xcrun` and `cc` use the system's per-user temp folder whatever `TMPDIR` says; see the sandbox recipes.)
    let script = r#"echo "$TMPDIR" > tmpdir; { f=$(mktemp "$TMPDIR/t.XXXXXX") && echo ok > "$f" && cp "$f" inside; } 2> err; sleep 30"#;
    let (mut sup, req, dir) = setup_with("temp", script, policy);
    sup.start(&req, Instant::now()).unwrap();
    let inside = dir.join("worktrees/a/inside");
    let end = Instant::now() + Duration::from_secs(10);
    while !inside.exists() && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(50));
    }
    let tmpdir = std::fs::read_to_string(dir.join("worktrees/a/tmpdir")).unwrap_or_default();
    let err = std::fs::read_to_string(dir.join("worktrees/a/err")).unwrap_or_default();
    assert!(
        inside.exists(),
        "the agent could not use its temp folder {tmpdir}: {err}"
    );
    assert_eq!(
        Path::new(tmpdir.trim()),
        agent_temp(&dir.join("worktrees/a")).unwrap()
    );
    drop(sup);
    remove_all(dir);
}

#[test]
fn an_offline_agent_works_in_its_worktree_but_reaches_no_other_machine() {
    if !agora_platform::sandbox_supported() || !agora_platform::offline_supported() {
        eprintln!("skipped: this machine cannot keep an agent off the network");
        return;
    }
    // Linux runs it since t-10728; a machine without `nc` cannot make the stand-in socket.
    if Command::new("nc")
        .arg("-h")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_err()
    {
        eprintln!("skipped: no nc here");
        return;
    }
    let local = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = local.local_addr().unwrap().port();
    // A unix socket in `/tmp`, where a tmux server or an SSH agent keeps theirs: out of reach.
    let tmp_socket = PathBuf::from(format!("/tmp/agora-tmx-{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp_socket);
    // Made by `nc -lkU` (not `std::os::unix`, so this file still compiles where the test skips itself).
    let mut tmux = Command::new("nc")
        .arg("-lkU")
        .arg(&tmp_socket)
        .spawn()
        .unwrap();
    let t0 = Instant::now();
    while !tmp_socket.exists() && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    // Control: outside the sandbox the socket answers, so "closed" below can only be the sandbox.
    let reachable = Command::new("nc")
        .args(["-U", "-w", "1"])
        .arg(&tmp_socket)
        .stdin(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(reachable.success(), "the stand-in socket is not listening");
    let policy = SandboxPolicy {
        level: Level::WorktreeOffline,
        ..Default::default()
    };
    // 192.0.2.1 is TEST-NET: refused at once by the sandbox, a timeout without it, so this holds with no internet too. macOS
    // (Seatbelt) tries with its own `nc`; Linux (Landlock TCP rules, t-10728) with bash's /dev/tcp, its `nc` flags differing.
    let full = agora_platform::offline_confinement() == agora_platform::OfflineConfinement::Full;
    let tcp = |host: &str, port: u16, wait: u32| {
        if full {
            format!("nc -z -G {wait} {host} {port}")
        } else {
            format!("timeout {wait} bash -c 'exec 3<>/dev/tcp/{host}/{port}'")
        }
    };
    let script = format!(
        "echo in > inside; {{ s=$(date +%s); {internet}; e=$(date +%s); \
         [ $((e - s)) -lt 2 ] && echo internet-refused || echo internet-other; \
         {local} && echo local-open || echo local-closed; \
         nc -U -w 1 {tmx} </dev/null && echo tmp-socket-open || echo tmp-socket-closed; \
         timeout 2 bash -c 'echo x > /dev/udp/127.0.0.1/9' && echo udp-open || echo udp-closed; }} > net 2>/dev/null; sleep 30",
        internet = tcp("192.0.2.1", 443, 3),
        local = tcp("127.0.0.1", port, 2),
        tmx = tmp_socket.display()
    );
    let (mut sup, req, dir) = setup_with("offline-on", &script, policy);
    sup.start(&req, Instant::now()).unwrap();
    let net = dir.join("worktrees/a/net");
    let end = Instant::now() + Duration::from_secs(15);
    while std::fs::read_to_string(&net).map_or(0, |t| t.lines().count()) < 4 && Instant::now() < end
    {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(50));
    }
    let text = std::fs::read_to_string(&net).unwrap_or_default();
    assert!(
        dir.join("worktrees/a/inside").exists(),
        "the agent could not write in its worktree"
    );
    assert!(text.contains("internet-refused"), "{text}");
    if full {
        assert!(text.contains("local-open"), "{text}");
    } else {
        // t-10728: Landlock's rules name ports, not addresses, so this machine's TCP is refused too (the doctor says so).
        assert!(text.contains("local-closed"), "{text}");
        // t-12328: and the start step adds the socket filter, so no UDP either, not even to this machine.
        assert!(text.contains("udp-closed"), "{text}");
    }
    // A pathname socket is refused only where the machine confines unix sockets fully (macOS); Linux closes abstract ones only.
    if agora_platform::socket_confinement() == agora_platform::SocketConfinement::Full {
        assert!(text.contains("tmp-socket-closed"), "{text}");
    }
    drop((sup, local));
    let _ = tmux.kill();
    let _ = tmux.wait();
    let _ = std::fs::remove_file(tmp_socket);
    remove_all(dir);
}

/// ADR-0089 decision 7, review of #1103 (N9): a confined agent cannot read the chat transcripts in the node's data folder when that
/// folder is outside every folder the agent may read, as the node's home under the user's home is (on Linux no grant reaches it;
/// a data folder inside one refuses to start a confined agent, #1114).
#[test]
fn a_confined_agent_cannot_read_the_nodes_chat_transcripts() {
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: no confinement on this machine");
        return;
    }
    // Not under the temporary folder (a confined agent may use `/tmp`): as the node's home is not.
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("agora-sbx-transcripts-{}", std::process::id()));
    let data = base.join("data");
    let transcript = data.join("transcripts").join("agent-1.jsonl");
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    std::fs::write(
        &transcript,
        "{\"n\":1,\"entry\":{\"entry_id\":1,\"text\":\"private-words\"}}\n",
    )
    .unwrap();
    let script = format!(
        "cat {} > copied 2>/dev/null; echo in > inside; sleep 30",
        transcript.display()
    );
    let policy = SandboxPolicy {
        level: Level::Worktree,
        protect: vec![data.clone()],
        data_dir: Some(data.clone()),
        ..Default::default()
    };
    let (mut sup, req, dir) = setup_with("transcripts", &script, policy);
    sup.start(&req, Instant::now()).unwrap();
    let inside = dir.join("worktrees/a/inside");
    let end = Instant::now() + Duration::from_secs(10);
    while !inside.exists() && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(inside.exists(), "the agent did not run");
    let copied = std::fs::read_to_string(dir.join("worktrees/a/copied")).unwrap_or_default();
    assert!(
        !copied.contains("private-words"),
        "the agent read the transcript"
    );
    drop(sup);
    remove_all(dir);
    remove_all(base);
}

/// #1114: the node's paths as `agora node` gives them to the supervisor (`node_private_paths`), for a data folder, a control socket
/// with its manifests beside it, and a worktree folder.
fn protected_policy(data: &Path, socket_dir: &Path, worktrees: &Path) -> SandboxPolicy {
    let cfg = agora_node::daemon::NodeConfig {
        node_id: "node-1".into(),
        socket: socket_dir.join("node.sock"),
        data_dir: data.to_path_buf(),
        worktree_root: worktrees.to_path_buf(),
        manifests_dir: socket_dir.join("manifests"),
        projects: Vec::new(),
        limits: NodeLimits::default(),
        resume_all: false,
    };
    SandboxPolicy {
        level: Level::Worktree,
        protect: agora_node::daemon::node_private_paths(&cfg),
        data_dir: Some(data.to_path_buf()),
        ..Default::default()
    }
}

#[test]
fn a_data_folder_inside_a_folder_agents_may_reach_refuses_to_start_a_confined_agent() {
    if !agora_platform::sandbox_supported() || !agora_platform::PROTECTED_PATHS_BY_REFUSAL {
        eprintln!("skipped: no Landlock on this machine, or the system keeps the node's paths closed itself");
        return;
    }
    // `/tmp` is writable to every confined agent on Linux. The control socket (and its token) stays out of reach, so only the data
    // folder (secrets, ledger, transcripts) would be open.
    let data_root = PathBuf::from(format!("/tmp/agora-1114-{}", std::process::id()));
    let data = data_root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("ledger"), "private").unwrap();
    let socket_dir =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("sbx-1114-{}", std::process::id()));
    std::fs::create_dir_all(&socket_dir).unwrap();
    let script = format!("cat {} > leaked; sleep 30", data.join("ledger").display());
    let (mut sup, req, dir) = setup_with("data-in-tmp", &script, SandboxPolicy::default());
    let worktrees = req.worktree_root.clone();
    sup.set_sandbox(protected_policy(&data, &socket_dir, &worktrees));
    let err = sup.start(&req, Instant::now()).unwrap_err();
    assert_eq!(
        err,
        SupervisorError::SandboxRefused("shy".into(), "worktree", "protected_path_reachable")
    );
    let e = err.to_protocol();
    assert_eq!(e.code, ErrorCode::AgentSandboxUnavailable);
    assert!(
        e.params
            .iter()
            .any(|(k, v)| k == "reason" && format!("{v:?}").contains("protected_path_reachable")),
        "{e:?}"
    );
    assert!(!worktrees.join("a/leaked").exists());
    drop(sup);
    remove_all(dir);
    remove_all(data_root);
    remove_all(socket_dir);
}

#[test]
fn a_node_folder_outside_every_grant_still_starts_a_confined_agent_that_cannot_read_it() {
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: no Landlock on this machine");
        return;
    }
    // The usual layout (`~/.agora`): data, socket, manifests and worktrees in one node folder, outside every folder agents are given.
    let home =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("sbx-home-{}", std::process::id()));
    remove_all(&home);
    let data = home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("ledger"), "private").unwrap();
    let script = format!(
        "echo in > inside; cat {} > leaked 2>/dev/null; sleep 30",
        data.join("ledger").display()
    );
    let worktrees = home.join("worktrees");
    let (mut sup, mut req, dir) = setup_with(
        "home-layout",
        &script,
        protected_policy(&data, &home, &worktrees),
    );
    req.worktree_root = worktrees.clone();
    sup.start(&req, Instant::now()).unwrap();
    let inside = worktrees.join("a/inside");
    let end = Instant::now() + Duration::from_secs(10);
    while !inside.exists() && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(inside.exists(), "the agent could not write in its worktree");
    std::thread::sleep(Duration::from_millis(300));
    let leaked = std::fs::read_to_string(worktrees.join("a/leaked")).unwrap_or_default();
    assert!(
        !leaked.contains("private"),
        "the agent read the node's data"
    );
    drop(sup);
    remove_all(dir);
    remove_all(home);
}

/// ADR-0169 Amendment E (Security): a flow's check of a run taken up from the holder reads its confinement level from the session ledger,
/// so a confined agent must not be able to write that file, put another in its place, or remove it.
#[test]
fn a_confined_agent_cannot_change_the_session_ledger() {
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: no confinement on this machine");
        return;
    }
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("sbx-ledger-{}", std::process::id()));
    remove_all(&home);
    let data = home.join("data");
    let sessions = data.join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    let ledger = sessions.join(agora_node::ledger::LEDGER_FILE);
    std::fs::write(&ledger, "as the node wrote it").unwrap();
    let at = ledger.display();
    // Each way in turn: over it, at its end, another file moved over it, removed. `done` says that all were tried.
    let script = format!(
        "echo off > {at}; echo off >> {at}; echo off > mine; mv -f mine {at}; rm -f {at}; echo x > {}; echo x > done; sleep 30",
        sessions.join("planted").display()
    );
    let worktrees = home.join("worktrees");
    let (mut sup, mut req, dir) = setup_with(
        "ledger",
        &script,
        protected_policy(&data, &home, &worktrees),
    );
    req.worktree_root = worktrees.clone();
    sup.start(&req, Instant::now()).unwrap();
    assert!(
        wait_for(&mut sup, &worktrees.join("a/done"), 15),
        "the agent never got to its end"
    );
    assert_eq!(
        std::fs::read_to_string(&ledger).unwrap(),
        "as the node wrote it"
    );
    assert!(!sessions.join("planted").exists());
    drop(sup);
    remove_all(dir);
    remove_all(home);
}

/// Waits up to `secs` for `path`, ticking the supervisor.
fn wait_for(sup: &mut Supervisor, path: &Path, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while !path.exists() && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(50));
    }
    path.exists()
}

/// T8b (every system with confinement; Linux since G018): the shared Git folder is read-only to a confined agent apart from what a
/// commit needs (`objects/`, `refs/`, `logs/refs/`, on macOS `packed-refs`), so it commits, fetches, rebases and stashes in its worktree
/// but cannot plant a hook, a config line or an `info/` file (exclude, attributes) that the person's own git in the main checkout would
/// read, nor write in the main checkout itself. Re-verified on a real Mac in t-598 (docs/reviews/2026-12-01-macos-confinement-reverified.md).
#[test]
fn a_confined_agent_commits_but_cannot_plant_a_hook_or_config_in_the_shared_git_folder() {
    if !agora_platform::sandbox_supported() || !agora_platform::SHELL_SCRIPTS_RUN {
        eprintln!("skipped: no confinement, or no shell scripts as agents");
        return;
    }
    let policy = SandboxPolicy {
        level: Level::Worktree,
        ..Default::default()
    };
    // The worktree's `.git` file names its admin folder; `commondir` there leads to the shared folder.
    let script = r#"admin=$(sed -n 's/^gitdir: //p' .git); common="$admin/$(cat "$admin/commondir")";
        id="-c user.name=a -c user.email=a@example.com";
        echo agent > b.txt; git add b.txt && git $id commit -qm from-agent && echo ok > committed;
        git fetch -q "$common" main && echo ok > fetched;
        git $id rebase -q main && echo ok > rebased;
        echo more >> a.txt; git $id stash -q && git stash pop -q && echo ok > stashed;
        echo planted > "$common/hooks/post-commit" 2>/dev/null && echo yes > hook-written;
        echo '[core]' >> "$common/config" 2>/dev/null && echo yes > config-written;
        echo planted >> "$common/info/exclude" 2>/dev/null && echo yes > exclude-written;
        echo '* filter=x' > "$common/info/attributes" 2>/dev/null && echo yes > attributes-written;
        echo x > "$common/../escape" 2>/dev/null && echo yes > main-tree-written;
        echo done > finished; sleep 30"#;
    // Not below the system's temp folder, which a confined agent may write as a whole on Linux.
    let (mut sup, req, dir) = setup_in(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "shared-git",
        script,
        policy,
    );
    sup.start(&req, Instant::now()).unwrap();
    let wt = dir.join("worktrees/a");
    assert!(
        wait_for(&mut sup, &wt.join("finished"), 20),
        "the agent did not finish"
    );
    assert!(
        wt.join("committed").exists(),
        "the confined agent could not commit"
    );
    for (done, what) in [
        ("fetched", "fetch"),
        ("rebased", "rebase"),
        ("stashed", "stash"),
    ] {
        assert!(
            wt.join(done).exists(),
            "the confined agent could not {what}"
        );
    }
    // The control: the main checkout's own files are out of reach.
    assert!(
        !wt.join("main-tree-written").exists(),
        "the agent wrote in the main checkout"
    );
    assert!(
        !wt.join("hook-written").exists(),
        "the agent planted a hook in the shared Git folder"
    );
    assert!(
        !wt.join("exclude-written").exists() && !wt.join("attributes-written").exists(),
        "the agent wrote the shared Git folder's info/"
    );
    assert!(
        !wt.join("config-written").exists(),
        "the agent wrote the shared Git config"
    );
    let repo = dir.join("repo/.git");
    assert!(!repo.join("hooks/post-commit").exists());
    assert!(!std::fs::read_to_string(repo.join("config"))
        .unwrap()
        .contains("[core]\n[core]"));
    drop(sup);
    remove_all(dir);
}

/// A confined agent's private temp folder (macOS, Windows) is its own: another confined agent of the same node can neither list nor
/// write it. Re-verified on a real Mac in t-598.
#[test]
fn a_confined_agent_cannot_reach_another_agents_temp_folder() {
    if !agora_platform::sandbox_supported()
        || !agora_platform::PRIVATE_TEMP
        || !agora_platform::SHELL_SCRIPTS_RUN
    {
        eprintln!("skipped: no confinement, or no private temp folders");
        return;
    }
    let policy = SandboxPolicy {
        level: Level::Worktree,
        ..Default::default()
    };
    // Each agent says its temp folder, then waits for the path the test hands it in its own worktree and tries that folder. The control:
    // it writes its own.
    let script = r#"echo "$TMPDIR" > tmpdir; while [ ! -f target ]; do sleep 0.1; done; t=$(cat target);
        echo x > "$TMPDIR/mine" && echo yes > own;
        ls "$t" > /dev/null 2>&1 && echo "$t" > listed; echo x > "$t/from-other" 2>/dev/null && echo yes > wrote;
        echo done > finished; sleep 30"#;
    let (mut sup, req, dir) = setup_with("other-temp", script, policy);
    sup.start(&req, Instant::now()).unwrap();
    let mut b = req.clone();
    b.name = "b".into();
    sup.start(&b, Instant::now()).unwrap();
    let (a_wt, b_wt) = (dir.join("worktrees/a"), dir.join("worktrees/b"));
    assert!(
        wait_for(&mut sup, &b_wt.join("tmpdir"), 10),
        "agent b did not say its temp folder"
    );
    let b_temp = std::fs::read_to_string(b_wt.join("tmpdir")).unwrap();
    let b_temp = b_temp.trim();
    assert_eq!(Path::new(b_temp), agent_temp(&b_wt).unwrap());
    std::fs::write(Path::new(b_temp).join("b-file"), "b").unwrap();
    // Renamed into place, so the agent never reads it half written.
    std::fs::write(a_wt.join("target.new"), b_temp).unwrap();
    std::fs::rename(a_wt.join("target.new"), a_wt.join("target")).unwrap();
    assert!(
        wait_for(&mut sup, &a_wt.join("finished"), 10),
        "agent a did not finish"
    );
    assert!(
        a_wt.join("own").exists(),
        "agent a could not write its own temp folder"
    );
    let listed = std::fs::read_to_string(a_wt.join("listed"));
    assert!(
        listed.is_err(),
        "agent a listed agent b's temp folder: {listed:?}"
    );
    assert!(
        !a_wt.join("wrote").exists(),
        "agent a wrote in agent b's temp folder"
    );
    assert!(!Path::new(b_temp).join("from-other").exists());
    drop(sup);
    remove_all(dir);
}

/// The test above in a process whose temp folder lies in `/tmp`, which every confined agent may write as a whole: the private folders are
/// then made elsewhere (`agora_platform::private_temp_base`). Before, each agent could open the others'.
#[cfg(target_os = "macos")]
#[test]
fn nor_where_the_nodes_own_temp_folder_lies_in_the_shared_one() {
    let base = PathBuf::from(format!("/tmp/agora-sbx-tmpdir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_confined_agent_cannot_reach_another_agents_temp_folder",
            "--nocapture",
        ])
        .env("TMPDIR", &base)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&base);
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
}

/// ADR-0134 Amendment A (t-603): with the node's usual layout, a confined agent with account A reads and writes A's folder (beside
/// the data folder) and nothing else of the accounts: not B's folder, not the index. That confined run holds the account to its
/// confinement: an unconfined launch of it is refused (`confinement`) until the owner trusts it again.
#[test]
fn a_confined_agent_gets_its_own_account_folder_and_nothing_else_of_the_accounts() {
    if !agora_platform::sandbox_supported()
        || !agora_platform::ACCOUNT_FOLDER_GRANT
        || !agora_platform::SHELL_SCRIPTS_RUN
    {
        eprintln!("skipped: no confinement, or account folders are not granted here yet");
        return;
    }
    let home =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("sbx-acct-{}", std::process::id()));
    remove_all(&home);
    let data = home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let store = agora_node::accounts::AccountStore::in_node(&data, Some(&home));
    let (a, b) = (
        store.add("acct", "A").unwrap(),
        store.add("acct", "B").unwrap(),
    );
    let (a_root, b_root) = (
        store.ready_root(&a.id).unwrap(),
        store.ready_root(&b.id).unwrap(),
    );
    assert!(a_root.starts_with(home.join("accounts")) && !a_root.starts_with(&data));
    std::fs::write(a_root.join("secret-a"), "own-login").unwrap();
    std::fs::write(b_root.join("secret-b"), "other-login").unwrap();
    store.choose("acct", Some(&a.id)).unwrap();
    let script = format!(
        r#"echo "$RM_ACCT" > root; cat "$RM_ACCT/secret-a" > read-own 2>/dev/null; echo w > "$RM_ACCT/written" && echo yes > wrote-own;
        cat {} > read-other 2>/dev/null; cat {} > read-index 2>/dev/null; echo w > {} 2>/dev/null && echo yes > wrote-other;
        echo done > finished; sleep 30"#,
        b_root.join("secret-b").display(),
        data.join("accounts/index").display(),
        b_root.join("planted").display(),
    );
    let worktrees = home.join("worktrees");
    let (mut sup, mut req, dir) = setup_with(
        "account",
        &script,
        protected_policy(&data, &home, &worktrees),
    );
    sup.register(
        Manifest::parse(&format!(
            "kind = \"acct\"\ndisplay_name = \"Acct\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = [\"/bin/sh\", \"-c\", {script:?}]\n\
             [accounts]\nconfig_dir_env = \"RM_ACCT\"\n"
        ))
        .unwrap(),
    );
    sup.set_accounts(store.clone());
    req.kind = "acct".into();
    req.worktree_root = worktrees.clone();
    sup.start(&req, Instant::now()).unwrap();
    let wt = worktrees.join("a");
    assert!(
        wait_for(&mut sup, &wt.join("finished"), 20),
        "the agent did not finish"
    );
    let read = |f: &str| std::fs::read_to_string(wt.join(f)).unwrap_or_default();
    assert_eq!(read("root").trim(), a_root.display().to_string());
    assert_eq!(
        read("read-own"),
        "own-login",
        "the agent could not read its account"
    );
    assert!(
        wt.join("wrote-own").exists() && a_root.join("written").exists(),
        "the agent could not write its account"
    );
    assert!(
        !read("read-other").contains("other-login"),
        "the agent read another account"
    );
    assert!(
        !read("read-index").contains("account"),
        "the agent read the accounts' index"
    );
    assert!(!wt.join("wrote-other").exists() && !b_root.join("planted").exists());
    assert_eq!(
        store.strictest(&a.id).unwrap(),
        Some(Level::Worktree),
        "the confined run did not hold the account"
    );
    drop(sup);

    // An unconfined launch of the account a confined run wrote: refused until the owner trusts it.
    let (mut sup, mut req, dir2) = setup_with("account-open", "sleep 30", SandboxPolicy::default());
    sup.register(
        Manifest::parse(
            "kind = \"acct\"\ndisplay_name = \"Acct\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = [\"/bin/sh\", \"-c\", \"sleep 30\"]\n\
             [accounts]\nconfig_dir_env = \"RM_ACCT\"\n",
        )
        .unwrap(),
    );
    sup.set_accounts(store.clone());
    req.kind = "acct".into();
    let err = sup.start(&req, Instant::now()).unwrap_err();
    assert_eq!(
        err,
        SupervisorError::AccountUnavailable("acct".into(), "confinement")
    );
    store.trust(&a.id).unwrap();
    let id = sup.start(&req, Instant::now()).unwrap();
    sup.stop(&id).unwrap();
    drop(sup);
    remove_all(dir);
    remove_all(dir2);
    remove_all(home);
}

/// T94 (M1.5 audit, round 5): an account's folder that is a link to another account's folder is never granted, and a node with no home of
/// its own refuses a confined launch with an account. A fake `sh` agent; skipped where confinement or the account-folder grant is absent.
#[test]
fn a_linked_account_folder_and_a_node_without_a_home_are_refused_when_confined() {
    if !agora_platform::sandbox_supported()
        || !agora_platform::ACCOUNT_FOLDER_GRANT
        || !agora_platform::SHELL_SCRIPTS_RUN
    {
        eprintln!("skipped: no confinement, or account folders are not granted here yet");
        return;
    }
    let home =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("sbx-link-{}", std::process::id()));
    remove_all(&home);
    let data = home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let worktrees = home.join("worktrees");
    let manifest = "kind = \"acct\"\ndisplay_name = \"Acct\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = [\"/bin/sh\", \"-c\", \"sleep 30\"]\n[accounts]\nconfig_dir_env = \"RM_ACCT\"\n";

    // A folder that is a link to another account's folder.
    let store = agora_node::accounts::AccountStore::in_node(&data, Some(&home));
    let (a, b) = (
        store.add("acct", "A").unwrap(),
        store.add("acct", "B").unwrap(),
    );
    let (a_root, b_root) = (
        store.ready_root(&a.id).unwrap(),
        store.ready_root(&b.id).unwrap(),
    );
    std::fs::write(b_root.join("secret-b"), "other-login").unwrap();
    std::fs::remove_dir_all(&a_root).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&b_root, &a_root).unwrap();
    assert!(
        store.ready_root(&a.id).is_none(),
        "a link is not a ready folder"
    );
    store.choose("acct", Some(&a.id)).unwrap();
    let (mut sup, mut req, dir) = setup_with(
        "account-link",
        "sleep 30",
        protected_policy(&data, &home, &worktrees),
    );
    sup.register(Manifest::parse(manifest).unwrap());
    sup.set_accounts(store.clone());
    req.kind = "acct".into();
    req.worktree_root = worktrees.clone();
    let err = sup.start(&req, Instant::now());
    assert!(
        matches!(err, Err(SupervisorError::AccountUnavailable(..))),
        "a linked account folder was granted: {err:?}"
    );
    drop(sup);
    remove_all(dir);

    // No home of its own: the same kind of launch is refused as `confined`.
    let data2 = home.join("data2");
    std::fs::create_dir_all(&data2).unwrap();
    let store2 = agora_node::accounts::AccountStore::in_node(&data2, None);
    let c = store2.add("acct", "C").unwrap();
    store2.choose("acct", Some(&c.id)).unwrap();
    let (mut sup, mut req, dir) = setup_with(
        "account-nohome",
        "sleep 30",
        protected_policy(&data2, &home, &worktrees),
    );
    sup.register(Manifest::parse(manifest).unwrap());
    sup.set_accounts(store2.clone());
    req.kind = "acct".into();
    req.worktree_root = worktrees.clone();
    assert_eq!(
        sup.start(&req, Instant::now()).unwrap_err(),
        SupervisorError::AccountUnavailable("acct".into(), "confined")
    );
    drop(sup);
    remove_all(dir);
    remove_all(home);
}
