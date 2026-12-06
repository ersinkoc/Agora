//! ADR-0118 step 3: a terminal agent's hook reports its state end to end, through a real node and the real `agora agent report`. The
//! agent is `agora-fake-agent --script` (never a real one); a frame's `report` runs `agora agent report` as a hook would, with the
//! socket and token the node gave the agent. Its screen matches no rule, so every state seen is the report's.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "short_socket/mod.rs"]
mod short_socket;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn fake_agent() -> String {
    fake_agent_bin::path()
}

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

struct Rig {
    node: Option<Child>,
    home: PathBuf,
    repo: PathBuf,
    /// A confined rig's home, out of the agent's reach; removed after the node ends (fields drop after `drop`).
    _dir: Option<short_socket::SocketDir>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        if self.node.is_some() {
            let _ = self.cli(&["agent", "stop", "agent-1"]);
        }
        if let Some(mut n) = self.node.take() {
            let _ = n.kill();
            let _ = n.wait();
        }
        if let Some(d) = &self._dir {
            remove_agent_temps(d.path());
        }
        remove_agent_temps(&self.repo);
        let _ = std::fs::remove_dir_all(&self.home);
        // A confined rig's folder holds the project and the agent's program beside the home: it goes too (before, every run left
        // `srep-*` folders in the target's temp folder). When it is the test's own folder, the SocketDir leaves it to the test.
        if let Some(d) = &self._dir {
            let _ = std::fs::remove_dir_all(d.path());
        }
    }
}

impl Rig {
    fn cli(&self, args: &[&str]) -> (i32, String, String) {
        let out = Command::new(AGORA)
            .args(args)
            .current_dir(&self.repo)
            .env("AGORA_HOME", &self.home)
            .env("AGORA_LANG", "en")
            .output()
            .expect("run agora");
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    fn state(&self) -> String {
        let (_, out, _) = self.cli(&["agent", "list"]);
        out.lines()
            .find(|l| l.starts_with("agent-1\t"))
            .and_then(|l| l.split('\t').nth(2))
            .unwrap_or_default()
            .to_string()
    }

    fn wait_state(&self, want: &str) {
        let end = Instant::now() + Duration::from_secs(40);
        let mut last = String::new();
        while Instant::now() < end {
            last = self.state();
            if last == want {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("agent-1 never became {want} (last {last:?})");
    }
}

const CLAUDE_LIKE_HOOKS: &str = "[hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\nsession = \"session_id\"\n\
[[hooks.event]]\nname = \"UserPromptSubmit\"\nstate = \"working\"\n\
[[hooks.event]]\nname = \"Notification\"\nmatcher = \"permission_prompt\"\nstate = \"blocked\"\n\
[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n";

fn sh_on_path() -> bool {
    std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| d.join("sh").is_file() || d.join("sh.exe").is_file())
    })
}

/// Every file under `dir` whose path ends with `tail`.
fn find(dir: &Path, tail: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(find(&p, tail));
        } else if p.to_string_lossy().replace('\\', "/").ends_with(tail) {
            out.push(p);
        }
    }
    out
}

fn rig(tag: &str, hooks: bool, script: &str) -> Option<Rig> {
    rig_with(tag, if hooks { DIRECT_HOOKS } else { "" }, script)
}

const DIRECT_HOOKS: &str =
    "[hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\n\
[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n";

fn rig_with(tag: &str, hooks: &str, script: &str) -> Option<Rig> {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return None;
    }
    let home = std::env::temp_dir().join(format!("agora-selfrep-{tag}-{}", std::process::id()));
    let repo = home.join("demo");
    rig_in(home, repo, None, "", fake_agent(), hooks, script, AGORA)
}

/// [`rig_with`] with the agent confined at `level` (`sandbox = LEVEL` in the node's policy), its home in a folder out of the agent's
/// reach (a node refuses a confined start whose grants reach its own folders).
fn confined_rig(tag: &str, level: &str, hooks: &str, script: &str) -> Rig {
    let dir = short_socket::SocketDir::new(
        &Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("srep-{tag}-{}", std::process::id())),
        &format!("srep-{tag}"),
    );
    // The project beside the node's home, not in it: a confined agent never starts in a folder the node keeps closed.
    let (home, repo) = (dir.path().join("h"), dir.path().join("demo"));
    let _ = std::fs::remove_dir_all(&repo);
    // The agent's program in a folder of its own: its folder is granted, and the node's program must not be found there by chance.
    let program = dir.path().join("bin/agora-fake-agent");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::copy(fake_agent(), &program).unwrap();
    rig_in(
        home,
        repo,
        Some(dir),
        &format!("sandbox = {level}\n"),
        program.display().to_string(),
        hooks,
        script,
        AGORA,
    )
    .unwrap()
}

// A test rig: every part is the caller's choice, the reporter program the last (T80's reparented one).
#[allow(clippy::too_many_arguments)]
fn rig_in(
    home: PathBuf,
    repo: PathBuf,
    dir: Option<short_socket::SocketDir>,
    policy: &str,
    program: String,
    hooks: &str,
    script: &str,
    reporter: &str,
) -> Option<Rig> {
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::create_dir_all(home.join("manifests")).unwrap();
    // In the project, which a confined agent may read (the node's home is closed to it).
    let script_path = repo.join(".fake-script.toml");
    std::fs::write(&script_path, script).unwrap();
    let q = |s: &str| serde_json::to_string(s).unwrap();
    // ADR-0091 step 4: `[status_line]` needs engine 10.
    let min_engine = if hooks.contains("[status_line]") {
        10
    } else {
        1
    };
    let launch = serde_json::to_string(&[
        program,
        "--script".into(),
        script_path.display().to_string(),
    ])
    .unwrap();
    std::fs::write(
        home.join("manifests/hooky.toml"),
        format!(
            "kind = \"hooky\"\ndisplay_name = \"Hooky\"\nversion = \"1\"\nmin_engine = {min_engine}\n[process]\nlaunch = {launch}\n\
             [process.env]\nAGORA_FAKE_REPORTER = {}\n{hooks}\
             [[rules]]\nid = \"never\"\nstate = \"working\"\npriority = 1\nregion = \"bottom_lines(2)\"\ncontains = \"NEVER-ON-SCREEN\"\n",
            q(reporter)
        ),
    )
    .unwrap();
    if !policy.is_empty() {
        std::fs::create_dir_all(home.join("data")).unwrap();
        std::fs::write(home.join("data/policy"), policy).unwrap();
    }
    let mut rig = Rig {
        node: None,
        home,
        repo: repo.clone(),
        _dir: dir,
    };
    rig.node = Some(
        Command::new(AGORA)
            .args(["node", "run", "--project"])
            .arg(&repo)
            .env("AGORA_HOME", &rig.home)
            // ADR-0091 step 4: where `STATUS_LINE` finds the person's own settings.
            .env("HOOKY_CONFIG_DIR", status_config_dir())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start node"),
    );
    let sock = rig.home.join("node.sock");
    let end = Instant::now() + Duration::from_secs(60);
    while !sock.exists() {
        assert!(Instant::now() < end, "node did not create its socket");
        std::thread::sleep(Duration::from_millis(50));
    }
    let (code, out, err) = rig.cli(&["agent", "start", "hooky", "--project", "demo"]);
    assert_eq!(code, 0, "{out}{err}");
    Some(rig)
}

const SCRIPT: &str = "[[frame]]\ntext = \"Quiet screen\"\nreport = \"blocked\"\ndelay_ms = 3000\n\
[[frame]]\ntext = \"Still quiet\"\nreport = \"working\"\ndelay_ms = 3000\n\
[[frame]]\ntext = \"Quiet again\"\nreport = \"idle\"\ndelay_ms = 120000\n";

#[test]
fn a_hook_report_reaches_the_node_and_sets_the_state_the_screen_does_not_contradict() {
    let Some(rig) = rig("on", true, SCRIPT) else {
        return;
    };
    rig.wait_state("blocked");
    rig.wait_state("working");
    rig.wait_state("idle");
}

#[test]
fn a_kind_without_hooks_reports_nothing() {
    let Some(rig) = rig("off", false, SCRIPT) else {
        return;
    };
    // The same script runs the same command, but the node gave this agent no token: its state stays what the screen says (nothing).
    std::thread::sleep(Duration::from_secs(8));
    let state = rig.state();
    assert!(
        !["blocked", "working", "idle"].contains(&state.as_str()),
        "{state}"
    );
}

/// T80: a reporter whose parent ended before it connected was reparented, out of the agent's process tree: the real `agora agent
/// report`, with the agent's own socket and token, is refused, and the agent's state stays what its screen says (the accepted cost).
#[cfg(unix)]
#[test]
fn a_reparented_reporter_is_refused_though_it_holds_the_token() {
    if !sh_on_path() || !agora_platform::HOOK_COMMANDS_POSIX {
        eprintln!(
            "skipped: no `sh` on PATH, or hook commands are not run through it on this system"
        );
        return;
    }
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = std::env::temp_dir().join(format!("agora-selfrep-orphan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let bin = home.with_extension("bin");
    std::fs::create_dir_all(&bin).unwrap();
    // The reporter the fake agent runs ends at once; what it left behind reports only once it has been reaped (no sleep decides the
    // order), then leaves a mark.
    let done = bin.join("done");
    let wrapper = bin.join("detached-report");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh
( while kill -0 $$ 2>/dev/null; do sleep 0.05; done; '{AGORA}' \"$@\"; : > '{}' ) &
",
            done.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(
        &wrapper,
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    let script = "[[frame]]\ntext = \"Quiet screen\"\nreport = \"blocked\"\ndelay_ms = 120000\n";
    let repo = home.join("demo");
    let rig = rig_in(
        home,
        repo,
        None,
        "",
        fake_agent(),
        DIRECT_HOOKS,
        script,
        &wrapper.display().to_string(),
    )
    .unwrap();
    let end = Instant::now() + Duration::from_secs(40);
    while !done.exists() {
        assert!(Instant::now() < end, "the detached reporter never ran");
        std::thread::sleep(Duration::from_millis(50));
    }
    let state = rig.state();
    assert_ne!(state, "blocked", "a reparented reporter's word was taken");
    drop(rig);
    let _ = std::fs::remove_dir_all(&bin);
}

/// Step 4: the node writes the kind's hooks file, adds `--settings FILE` to the launch, and the agent's hooks (run through the shell, as
/// Claude Code runs them) report through the real command; the file goes when the agent ends.
#[test]
fn the_written_hooks_file_drives_the_reports_and_goes_with_the_agent() {
    if !sh_on_path() || !agora_platform::HOOK_COMMANDS_POSIX {
        eprintln!("skipped: no `sh` on PATH, or hooks files are not written on this system");
        return;
    }
    let Some(rig) = rig_with("file", CLAUDE_LIKE_HOOKS, HOOK_SCRIPT) else {
        return;
    };
    drives_and_goes(&rig);
}

/// ADR-0118 decision 8: a confined agent is given its hooks file alone, read only, where the system can open one file below the node's
/// folders (Linux and macOS); its hooks then report as an unconfined agent's do, at both confined levels.
#[test]
fn a_confined_agents_hooks_file_drives_its_reports_too() {
    if !sh_on_path()
        || !agora_platform::HOOK_COMMANDS_POSIX
        || !agora_platform::NODE_FILE_GRANT_WHEN_CONFINED
        || !agora_platform::sandbox_supported()
    {
        eprintln!("skipped: a confined agent gets no hooks file on this system");
        return;
    }
    for level in ["worktree", "worktree-offline"] {
        if level == "worktree-offline" && !agora_platform::offline_supported() {
            continue;
        }
        let rig = confined_rig(level, level, CLAUDE_LIKE_HOOKS, HOOK_SCRIPT);
        drives_and_goes(&rig);
    }
}

const HOOK_SCRIPT: &str = "[[frame]]\ntext = \"Quiet screen\"\nhook = \"Notification\"\nmatcher = \"permission_prompt\"\ndelay_ms = 3000\n\
    [[frame]]\ntext = \"Still quiet\"\nhook = \"UserPromptSubmit\"\ndelay_ms = 3000\n\
    [[frame]]\ntext = \"Quiet again\"\nhook = \"Stop\"\ndelay_ms = 120000\n";

/// The hooks file's reports set blocked, working and idle; the file is what the kind asked for and goes when the agent is stopped.
fn drives_and_goes(rig: &Rig) {
    rig.wait_state("blocked");
    let files = find(&rig.home, "hooks/agent-1.json");
    assert_eq!(files.len(), 1, "{files:?}");
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&files[0]).unwrap()).unwrap();
    assert_eq!(
        written["hooks"]["Notification"][0]["matcher"],
        "permission_prompt"
    );
    rig.wait_state("working");
    rig.wait_state("idle");
    let (code, _, err) = rig.cli(&["agent", "stop", "agent-1"]);
    assert_eq!(code, 0, "{err}");
    let end = Instant::now() + Duration::from_secs(10);
    while files[0].exists() {
        assert!(Instant::now() < end, "the hooks file outlived its agent");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// ADR-0091 step 4: the person's own settings for [`STATUS_LINE`], out of the node's home (which a rig removes first).
fn status_config_dir() -> PathBuf {
    std::env::temp_dir().join(format!("agora-selfrep-statuscfg-{}", std::process::id()))
}

const STATUS_LINE: &str = "[status_line]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{settings_file}\"]\n\
config_dir_env = \"HOOKY_CONFIG_DIR\"\nuser_settings = \"settings.json\"\n\
[[status_line.window]]\npercent = \"rate_limits.five_hour.used_percentage\"\nresets = \"rate_limits.five_hour.resets_at\"\nminutes = 300\n";

/// ADR-0091 step 4 end to end: the node starts the kind with its settings file; the tool runs the status line command it names
/// through the shell, as Claude Code does, and the real `agora agent statusline` runs the person's own command with the very same
/// input and gives back what it prints.
#[test]
fn the_status_line_reporter_runs_the_persons_own_line_with_the_same_input() {
    if !sh_on_path() || !agora_platform::HOOK_COMMANDS_POSIX {
        eprintln!("skipped: no `sh` on PATH, or settings files are not written on this system");
        return;
    }
    let cfg = status_config_dir();
    let _ = std::fs::remove_dir_all(&cfg);
    std::fs::create_dir_all(&cfg).unwrap();
    let got = cfg.join("chained-input");
    std::fs::write(
        cfg.join("settings.json"),
        serde_json::json!({"statusLine": {"type": "command", "command": format!("cat > '{}'; echo CHAINED", got.display())}})
            .to_string(),
    )
    .unwrap();
    let input = r#"{"session_id":"s","cwd":"/w","rate_limits":{"five_hour":{"used_percentage":12,"resets_at":1999999999}}}"#;
    let script = format!(
        "[[frame]]\ntext = \"Quiet screen\"\nstatusline = {}\ndelay_ms = 120000\n",
        serde_json::to_string(input).unwrap()
    );
    let Some(rig) = rig_with("status", STATUS_LINE, &script) else {
        return;
    };
    let end = Instant::now() + Duration::from_secs(40);
    while std::fs::read(&got).map_or(true, |b| b.len() < input.len()) {
        assert!(
            Instant::now() < end,
            "the person's own status line never ran"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(std::fs::read_to_string(&got).unwrap(), input);
    let files = find(&rig.home, "hooks/agent-1.json");
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&files[0]).unwrap()).unwrap();
    assert!(written["statusLine"]["command"]
        .as_str()
        .unwrap()
        .contains(" agent statusline --window "));
    drop(rig);
    let _ = std::fs::remove_dir_all(&cfg);
}

/// ADR-0118 verification: `agora agent report` prints nothing and exits 0 within its 2 s, whatever happens to the report: no socket
/// named, a socket nobody serves, and a refusal from the endpoint (read and dropped). A hook must never block a tool or add text.
#[test]
fn the_report_command_is_silent_and_succeeds_on_no_socket_a_dead_one_and_a_refusal() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let dir = std::env::temp_dir().join(format!("agora-rep4-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let report = |socket: Option<&Path>| {
        let mut cmd = Command::new(AGORA);
        cmd.args([
            "agent",
            "report",
            "--state",
            "blocked",
            "--event",
            "PermissionRequest",
        ])
        .env_remove("AGORA_AGENT_SOCKET")
        .env_remove("AGORA_REPORT_TOKEN")
        .stdin(Stdio::null());
        if let Some(s) = socket {
            cmd.env("AGORA_AGENT_SOCKET", s)
                .env("AGORA_REPORT_TOKEN", "0".repeat(64));
        }
        let t = Instant::now();
        let out = cmd.output().unwrap();
        (out, t.elapsed())
    };
    let silent = |what: &str, (out, took): (std::process::Output, Duration)| {
        assert!(out.status.success(), "{what}: {:?}", out.status);
        assert!(
            out.stdout.is_empty() && out.stderr.is_empty(),
            "{what}: {:?} {:?}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        // The command's own budget is 2 s; the rest is a loaded machine starting a process.
        assert!(took < Duration::from_secs(4), "{what}: {took:?}");
    };
    silent("no socket", report(None));
    // A socket file left by a listener that is gone: the connection is refused.
    let dead = dir.join("dead.sock");
    #[cfg(unix)]
    drop(std::os::unix::net::UnixListener::bind(&dead).unwrap());
    silent("a dead socket", report(Some(&dead)));
    // An endpoint that reads the report and refuses it, as the node does a wrong token.
    let live = dir.join("live.sock");
    let listener = agora_platform::local_listen(&live).unwrap();
    let served = std::thread::spawn(move || {
        use std::io::{BufRead, Write};
        let mut stream = listener.accept().unwrap();
        let mut line = String::new();
        std::io::BufReader::new(&mut stream)
            .read_line(&mut line)
            .unwrap();
        stream
            .write_all(
                b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-32000,\"message\":\"error\",\"data\":{\"code\":\"agent.report_refused\",\"params\":{\"reason\":\"token\"}}}}\n",
            )
            .unwrap();
        line
    });
    silent("a refusal", report(Some(&live)));
    let line = served.join().unwrap();
    assert!(
        line.contains("\"agora/report_state\"") && line.contains("\"blocked\""),
        "the endpoint read: {line}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Removes the private temp folder the node made for each agent that worked in a folder under `root` (`agent_temp`, in the system
/// temp folder). The node removes one only when it removes that worktree itself, which a test that deletes its whole folder never
/// lets it do, so every run left `agora-agent-*` folders behind. Only the folders named for this test's own worktrees are touched.
fn remove_agent_temps(root: &Path) {
    let mut todo = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        for d in [Some(dir.clone()), std::fs::canonicalize(&dir).ok()]
            .into_iter()
            .flatten()
        {
            let _ = std::fs::remove_dir_all(agora_node::sandbox::agent_temp(&d));
        }
        if depth == 6 {
            continue;
        }
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                todo.push((e.path(), depth + 1));
            }
        }
    }
}
