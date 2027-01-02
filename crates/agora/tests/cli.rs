//! The Phase 2 exit criterion as a script: a node runs agents in worktrees and reports state, controlled
//! locally through the CLI. Real `agora` processes, real sockets, a real PTY for `terminal attach`; the
//! "agent" is a plain `sh` (never a real coding agent).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/login_stand_in.rs"]
mod login_stand_in;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use agora_platform::{spawn, PtyConfig};

mod short_socket;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

#[test]
fn help_for_the_address_command_and_the_status_alias_is_local() {
    for lang in ["en", "tr"] {
        let run = |args: &[&str]| {
            Command::new(AGORA)
                .env_clear()
                .env("AGORA_LANG", lang)
                .args(args)
                .stdin(Stdio::null())
                .output()
                .unwrap()
        };
        let status = run(&["status", "--help"]);
        assert!(status.status.success());
        for flag in ["--help", "-h"] {
            let open = run(&["open-url", flag]);
            assert!(open.status.success(), "{open:?}");
            assert!(String::from_utf8_lossy(&open.stdout).contains("agora open-url "));
            assert!(open.stderr.is_empty());
            let alias = run(&["wing", "status", flag]);
            assert!(alias.status.success());
            assert_eq!(alias.stdout, status.stdout);
        }
    }
}

/// A wrong value of `agent pause` says what is allowed, an adapter that is not there is named in the person's language, and a wrong
/// `agent wait` shows its own usage line and not the one of `agent pause`, whose option has the value `wait`.
#[test]
fn a_wrong_pause_value_a_missing_adapter_and_a_wrong_wait_are_told_in_their_own_words() {
    let home = std::env::temp_dir().join(format!("agora-cli-words-{}", std::process::id()));
    for (lang, missing) in [
        ("en", "nope is not installed."),
        ("tr", "nope kurulu değil."),
    ] {
        let run = |args: &[&str]| {
            let out = Command::new(AGORA)
                .env_clear()
                .env("AGORA_LANG", lang)
                .env("AGORA_HOME", &home)
                .args(args)
                .stdin(Stdio::null())
                .output()
                .unwrap();
            (out.status.code(), String::from_utf8(out.stderr).unwrap())
        };
        let pause = |more: [&str; 2]| run(&["agent", "pause", "--all", more[0], more[1]]);
        for minutes in ["0", "121"] {
            let (code, err) = pause(["--minutes", minutes]);
            let said = err.lines().next().unwrap();
            assert_eq!(code, Some(2), "{err}");
            assert!(
                said.contains("`--minutes`") && said.contains("120"),
                "{err}"
            );
        }
        let (code, err) = pause(["--after-restart", "later"]);
        let said = err.lines().next().unwrap();
        assert_eq!(code, Some(2), "{err}");
        assert!(said.contains("`go-on`") && said.contains("`wait`"), "{err}");
        let (code, err) = run(&["adapter", "remove", "nope"]);
        assert_eq!((code, err.trim()), (Some(1), missing));
        let (code, err) = run(&["agent", "wait"]);
        assert_eq!(code, Some(2), "{err}");
        assert!(
            err.contains("agora agent wait") && !err.contains("agora agent pause"),
            "{err}"
        );
    }
    assert!(!home.exists(), "a refused command made a home");
}

#[test]
fn duration_guidance_names_the_option_and_an_example_before_connecting() {
    for lang in ["en", "tr"] {
        let run = |args: &[&str]| {
            let out = Command::new(AGORA)
                .env_clear()
                .env("AGORA_LANG", lang)
                .args(args)
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(2), "{out:?}");
            assert!(out.stdout.is_empty());
            String::from_utf8(out.stderr).unwrap()
        };
        for args in [
            &["agent", "wait", "a", "--timeout", "2m"][..],
            &["agent", "wait", "a", "--timeout"],
            &["agent", "prompt", "a", "hi", "--wait", "--timeout", "+10"],
        ] {
            let err = run(args);
            assert!(err.contains("--timeout 120"), "{err}");
        }
        let err = run(&["agent", "prompt", "a", "hi", "--timeout", "15"]);
        assert!(err.contains("--wait --timeout 120"), "{err}");
        for args in [
            &["workspaces", "clean", "--older-than", "3years", "--dry-run"][..],
            &["workspaces", "clean", "--older-than"],
        ] {
            let err = run(args);
            assert!(err.contains("--older-than 7d"), "{err}");
        }
        let err = run(&["agent", "wait", "a", "--timeout", "15", "--unknown"]);
        assert!(!err.contains("--timeout 120"), "{err}");
    }
}

#[test]
fn agent_prompt_help_is_only_a_command_when_it_precedes_the_agent_id() {
    for lang in ["en", "tr"] {
        for flag in ["--help", "-h"] {
            let out = Command::new(AGORA)
                .env_clear()
                .env("AGORA_LANG", lang)
                .args(["agent", "prompt", flag])
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(stdout.contains("agora agent prompt "), "{stdout}");
            assert!(out.stderr.is_empty(), "{out:?}");
        }
    }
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

struct Setup {
    home: PathBuf,
    repo: PathBuf,
}

fn setup(name: &str) -> Setup {
    setup_in(&std::env::temp_dir(), name)
}

fn setup_in(base: &Path, name: &str) -> Setup {
    setup_at(base.join(format!("agora-cli-{}-{name}", std::process::id())))
}

/// A fresh node home at `home` (emptied first).
fn setup_at(home: PathBuf) -> Setup {
    let _ = std::fs::remove_dir_all(&home);
    let repo = home.join("demo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("README.md"), "hi").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    std::fs::create_dir_all(home.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
    std::fs::write(
        home.join("manifests/shell.toml"),
        "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
    )
    .unwrap();
    Setup { home, repo }
}

/// The home is removed with the setup: before, every run left its homes in the temp folder. Everything a test starts is declared
/// after its setup, so it ends first.
impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

struct NodeProc(Child);

impl Drop for NodeProc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start_node(s: &Setup) -> NodeProc {
    start_node_at(s, &s.home)
}
fn start_node_at(s: &Setup, cwd: &Path) -> NodeProc {
    // Owned before the wait: a node that is slow to start is still killed when the test gives up on it (left running, it held the
    // binary open and broke the next build).
    let node = NodeProc(
        Command::new(AGORA)
            .current_dir(cwd)
            .args(["node", "run", "--project"])
            .arg(&s.repo)
            .env("AGORA_HOME", &s.home)
            .envs(login_stand_in::env())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start node"),
    );
    let sock = s.home.join("node.sock");
    // A node on a busy Windows machine took up to 24 s to open its socket (measured), mostly in git.
    let end = Instant::now() + Duration::from_secs(60);
    while agora_platform::local_connect(&sock).is_err() {
        assert!(Instant::now() < end, "node did not create its socket");
        std::thread::sleep(Duration::from_millis(50));
    }
    node
}

#[test]
fn node_with_custom_data_reports_the_machine_link_before_it_connects() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let s = setup("link-path");
    let socket_dir = short_socket::SocketDir::new(&s.home, "link-path");
    let socket = socket_dir.path().join("node.sock");
    let link = s.home.join("link");
    std::fs::create_dir(&link).unwrap();
    // The link loader needs five files. A URL without a scheme and non-certificate contents make a hub connection impossible.
    for (name, value) in [
        ("node-id", "test-node"),
        ("url", "invalid-test-url"),
        ("ca.pem", "test ca"),
        ("cert.pem", "test certificate"),
        ("key.pem", "test key"),
    ] {
        std::fs::write(link.join(name), value).unwrap();
    }
    let stdout = s.home.join("node.stdout");
    let stderr = s.home.join("node.stderr");
    let data = s.home.join("custom-data");
    let mut node = NodeProc(
        Command::new(AGORA)
            .current_dir(&s.home)
            .args(["node", "run", "--socket"])
            .arg(&socket)
            .arg("--data")
            .arg(&data)
            .env("AGORA_HOME", &s.home)
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .stdout(std::fs::File::create(&stdout).unwrap())
            .stderr(std::fs::File::create(&stderr).unwrap())
            .spawn()
            .unwrap(),
    );
    let ready = format!(
        "The local service is running. Control socket: {}\n",
        socket.display()
    );
    let end = Instant::now() + Duration::from_secs(60);
    while std::fs::read_to_string(&stdout).unwrap() != ready {
        let exited = node.0.try_wait().unwrap().is_some();
        assert!(
            !exited && Instant::now() < end,
            "node did not become ready: {}",
            std::fs::read_to_string(&stderr).unwrap()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let diagnostic = std::fs::read_to_string(&stderr).unwrap();
    let expected = format!(
        "The local service reads the connection settings for your Agora from {}.",
        link.display()
    );
    assert!(diagnostic.contains(&expected), "{diagnostic}");
    assert!(data.join(agora_node::daemon::HOME_LOCK_FILE).is_file());
}

/// Run `agora <args>` and return (exit code, stdout, stderr).
fn cli(s: &Setup, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(AGORA)
        .args(args)
        .env("AGORA_HOME", &s.home)
        .envs(login_stand_in::env())
        // Text assertions below are English whatever the machine running the tests is set to.
        .env("AGORA_LANG", "en")
        .output()
        .expect("run agora");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn supported() -> bool {
    agora_platform::LOCAL_SOCKETS_SUPPORTED && agora_platform::PTY_SUPPORTED
}

/// Whether `sh` (the test agent) can be found on `PATH`. Every Unix has it; on Windows it comes with Git's `usr\bin`, which CI runners
/// put on `PATH` and a default Git for Windows install does not.
fn sh_on_path() -> bool {
    std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| d.join("sh").is_file() || d.join("sh.exe").is_file())
    })
}

/// The tests that start the `sh` agent run only where it can start; elsewhere they say why they did nothing.
fn shell_agents_supported() -> bool {
    if !supported() {
        return false;
    }
    if !sh_on_path() {
        eprintln!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
        return false;
    }
    true
}

#[test]
fn start_attach_stop_from_the_command_line() {
    if !shell_agents_supported() {
        return;
    }
    let s = setup("e2e");
    let _node = start_node(&s);

    // Start an agent in its own worktree.
    let (code, out, err) = cli(
        &s,
        &["agent", "start", "shell", "--project", "demo", "--worktree"],
    );
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.starts_with("Started agent agent-1 in "), "{out}");
    let worktree = out.trim().rsplit(" in ").next().unwrap().to_string();
    assert!(
        Path::new(&worktree).join("README.md").exists(),
        "own worktree: {worktree}"
    );
    assert!(std::fs::canonicalize(&worktree)
        .unwrap()
        .starts_with(std::fs::canonicalize(s.home.join("worktrees")).unwrap()));

    // F518972: an id that is not there is named as it was typed, not as the node names its terminal.
    let mut cfg = PtyConfig::new(vec![
        AGORA.into(),
        "terminal".into(),
        "attach".into(),
        "agent-9".into(),
    ]);
    cfg.env
        .push(("AGORA_HOME".into(), s.home.display().to_string()));
    cfg.env.push(("AGORA_LANG".into(), "en".into()));
    let missing = spawn(&cfg).expect("spawn attach");
    let (mut said, end) = (String::new(), Instant::now() + Duration::from_secs(15));
    while !said.contains("was not found") && Instant::now() < end {
        if let Ok(chunk) = missing.output().recv_timeout(Duration::from_millis(100)) {
            said.push_str(&String::from_utf8_lossy(&chunk));
        }
    }
    assert!(said.contains("Agent agent-9 was not found"), "{said}");
    drop(missing);

    // Attach in a real terminal: type a command, see its output, detach with Ctrl-].
    let mut cfg = PtyConfig::new(vec![
        AGORA.into(),
        "terminal".into(),
        "attach".into(),
        "agent-1".into(),
    ]);
    cfg.env
        .push(("AGORA_HOME".into(), s.home.display().to_string()));
    cfg.env.push(("AGORA_LANG".into(), "en".into()));
    let mut attach = spawn(&cfg).expect("spawn attach");
    attach.write_input(b"echo attached-$((6*7))\r").unwrap();
    let mut seen = String::new();
    let end = Instant::now() + Duration::from_secs(15);
    while !seen.contains("attached-42") {
        assert!(
            Instant::now() < end,
            "never saw the command output; got: {seen:?}"
        );
        if let Ok(chunk) = attach.output().recv_timeout(Duration::from_millis(100)) {
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
    }
    // Resizing the window resizes the agent's terminal: the shell inside reports the new size.
    attach.resize(101, 33).unwrap();
    // One Space first: Git for Windows' interactive sh drops the first key typed after its window changes size, with nothing of
    // Agora's in between (t-15545: no attach, no node, about one resize in four). Not a retry: whether the Space is eaten or not, the line
    // runs the same, and a key that Agora loses in the line itself still makes this red. `keys_through_attach_while_it_is_resized`
    // looks at our own path, key by key.
    attach.write_input(b" stty size\r").unwrap();
    let end = Instant::now() + Duration::from_secs(15);
    while !seen.contains("33 101") {
        assert!(
            Instant::now() < end,
            "the agent never saw the new size; got: {seen:?}"
        );
        if let Ok(chunk) = attach.output().recv_timeout(Duration::from_millis(100)) {
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
    }
    attach.write_input(&[0x1d]).unwrap();
    let status = attach.wait().unwrap();
    assert!(status.success(), "attach exited with {status:?}");
    while let Ok(chunk) = attach.output().recv_timeout(Duration::from_millis(500)) {
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert!(seen.contains("Detached from agent-1."), "{seen:?}");

    // The agent is still running after detaching; stop it.
    let (code, out, err) = cli(&s, &["agent", "stop", "agent-1"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(out.trim(), "Stopped agent agent-1");
}

/// Runs `agora terminal attach agent-1` in a real terminal, types `typed` once `ready` shows (if any), waits for `until` in its output,
/// detaches with Ctrl-], and returns everything it wrote to the terminal.
fn attach_session(s: &Setup, typed: &[u8], until: &str) -> Vec<u8> {
    let mut cfg = PtyConfig::new(vec![
        AGORA.into(),
        "terminal".into(),
        "attach".into(),
        "agent-1".into(),
    ]);
    cfg.env
        .push(("AGORA_HOME".into(), s.home.display().to_string()));
    cfg.env.push(("AGORA_LANG".into(), "en".into()));
    let mut attach = spawn(&cfg).expect("spawn attach");
    if !typed.is_empty() {
        attach.write_input(typed).unwrap();
    }
    let mut seen = Vec::new();
    let end = Instant::now() + Duration::from_secs(15);
    while !String::from_utf8_lossy(&seen).contains(until) {
        assert!(
            Instant::now() < end,
            "never saw {until:?}; got: {:?}",
            String::from_utf8_lossy(&seen)
        );
        if let Ok(chunk) = attach.output().recv_timeout(Duration::from_millis(100)) {
            seen.extend_from_slice(&chunk);
        }
    }
    attach.write_input(&[0x1d]).unwrap();
    let status = attach.wait().unwrap();
    assert!(status.success(), "attach exited with {status:?}");
    while let Ok(chunk) = attach.output().recv_timeout(Duration::from_millis(500)) {
        seen.extend_from_slice(&chunk);
    }
    seen
}

/// The first `n` bytes of `b` with control bytes escaped, for assertion messages.
fn shown(b: &[u8], n: usize) -> String {
    b.iter()
        .take(n)
        .map(|&c| match c {
            0x1b => "\\e".to_string(),
            0x20..=0x7e => (c as char).to_string(),
            _ => format!("\\x{c:02x}"),
        })
        .collect()
}

/// t-15545: no key typed through `agora terminal attach` is lost or doubled while its window is resized, on Windows, where the attach
/// has a pseudo-console of its own around it, so two are resized. The agent's shell runs a raw reader (`read -n1`, no line editing) that
/// writes each key it gets to a file: an interactive shell's own loss after a resize (Git for Windows' sh) is not ours to count.
#[cfg(windows)]
#[test]
fn keys_through_attach_while_it_is_resized() {
    if !shell_agents_supported() {
        return;
    }
    const KEYS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let s = setup("keys-resize");
    let _node = start_node(&s);
    let (code, _out, err) = cli(&s, &["agent", "start", "shell", "--project", "demo"]);
    assert_eq!(code, 0, "stderr: {err}");
    let reader = s.home.join("reader.sh");
    std::fs::write(
        &reader,
        "out=\"$1\"\necho ready > \"$out\"\nwhile IFS= read -r -s -n1 c; do [ \"$c\" = \"!\" ] && break; done\nwhile IFS= read -r -s -n1 c; do\n  [ \"$c\" = \"~\" ] && break\n  printf '%d\\n' \"'$c\" >> \"$out\"\ndone\necho end >> \"$out\"\n",
    )
    .unwrap();
    let mut cfg = PtyConfig::new(vec![
        AGORA.into(),
        "terminal".into(),
        "attach".into(),
        "agent-1".into(),
    ]);
    cfg.env
        .push(("AGORA_HOME".into(), s.home.display().to_string()));
    cfg.env.push(("AGORA_LANG".into(), "en".into()));
    let attach = spawn(&cfg).expect("spawn attach");
    let ctl = attach.control().unwrap();
    // Its output is read and let go, so the pseudo-console never waits on a full pipe.
    std::thread::spawn(move || while attach.output().recv().is_ok() {});
    let keys = s.home.join("keys.txt");
    let unix = |p: &Path| p.display().to_string().replace('\\', "/");
    let ready = || std::fs::read_to_string(&keys).is_ok_and(|t| t.starts_with("ready"));
    // The shell may not take a line before its first prompt: typed again until the reader runs.
    let line = format!("bash '{}' '{}'\r", unix(&reader), unix(&keys));
    let end = Instant::now() + Duration::from_secs(30);
    while !ready() {
        assert!(Instant::now() < end, "the reader never started");
        ctl.write_input(line.as_bytes()).unwrap();
        let wait = Instant::now() + Duration::from_secs(3);
        while !ready() && Instant::now() < wait {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    // What the reader records begins at this mark, so a start line typed twice never counts as keys.
    ctl.write_input(b"!").unwrap();
    let sizes = [(101u16, 33u16), (80, 24)];
    let n = 200;
    for i in 0..n {
        if i % 4 == 0 {
            let (cols, rows) = sizes[(i / 4) % 2];
            ctl.resize(cols, rows).unwrap();
        }
        ctl.write_input(&[KEYS[i % KEYS.len()]]).unwrap();
        std::thread::sleep(Duration::from_millis(10));
    }
    ctl.write_input(b"~").unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while !std::fs::read_to_string(&keys).is_ok_and(|t| t.ends_with("end\n")) {
        assert!(Instant::now() < end, "the reader never ended");
        std::thread::sleep(Duration::from_millis(50));
    }
    let got: Vec<u8> = std::fs::read_to_string(&keys)
        .unwrap()
        .lines()
        .filter_map(|l| l.parse::<u8>().ok())
        .collect();
    let sent: Vec<u8> = (0..n).map(|i| KEYS[i % KEYS.len()]).collect();
    assert_eq!(
        String::from_utf8_lossy(&got),
        String::from_utf8_lossy(&sent),
        "every key once, in order"
    );
    let _ = cli(&s, &["agent", "stop", "agent-1"]);
}

/// ADR-0100 and the review of #953: the node's repaint switches the program's modes on in the user's own terminal when attaching
/// late, and detaching switches them off again and gives the terminal back its own keyboard flags (the repaint's kitty pop is not
/// passed on, and only the entry attach pushed is popped).

#[test]
fn detaching_gives_the_users_terminal_back_its_own_modes() {
    use agora_vt::{AlacrittyTerminal, CursorShape, MouseEncoding, MouseTracking, Size, Terminal};
    if !shell_agents_supported() {
        return;
    }
    let s = setup("attach-modes");
    let _node = start_node(&s);
    let (code, _, err) = cli(&s, &["agent", "start", "shell", "--project", "demo"]);
    assert_eq!(code, 0, "stderr: {err}");
    // The program switches the alternate screen, mouse, focus, keypad, paste, keyboard flags and a cursor shape on.
    attach_session(
        &s,
        b"printf '\\033[?1049h\\033[?1003h\\033[?1006h\\033[?1004h\\033=\\033[?2004h\\033[>5u\\033[5 q'; echo MODES-$((1+1))\r",
        "MODES-2",
    );
    // A late attach: the repaint carries those modes.
    let late = attach_session(&s, b"", "\x1b[?1003h");
    // Printed (shown only when the test fails): what the user's terminal got, start and end.
    println!("start: {}", shown(&late, 300));
    println!(
        "end: {}",
        shown(&late[late.len().saturating_sub(300)..], 300)
    );
    // On Windows the test's terminal is ConPTY, which is a terminal itself: it writes its own start (win32-input-mode and focus
    // reports, `CSI ? 9001 h CSI ? 1004 h`) before anything of the program's, then passes through the modes it does not keep and
    // keeps the ones it does (pen, cursor visibility, autowrap, focus), writing its own at the end. Only that start is set aside here;
    // everything after it is checked as on the other systems.
    let body = late
        .strip_prefix(b"\x1b[?9001h\x1b[?1004h")
        .unwrap_or(&late);
    assert!(
        body.starts_with(b"\x1b[>0u"),
        "attach pushes its own keyboard entry first: {}",
        shown(&late, 300)
    );
    let text = String::from_utf8_lossy(&late);
    assert!(
        !text.contains("\x1b[<32u"),
        "the repaint's pop is not passed on"
    );
    let tail = &text[text.rfind("\x1b[?1003h").unwrap_or(0)..];
    assert!(
        tail.contains("\x1b[?1049l"),
        "detach leaves the alternate screen: {tail:?}"
    );
    // The user's terminal, with keyboard flags of its own (a shell or tmux pushed 1), after the whole session.
    let mut host = AlacrittyTerminal::new(Size { cols: 80, rows: 24 });
    host.feed(b"\x1b[>1u");
    let before = host.modes();
    host.feed(&late);
    let m = host.modes();
    assert!(!m.alt_screen, "back on the main screen");
    assert_eq!(m.mouse_tracking, MouseTracking::Off);
    assert_eq!(m.mouse_encoding, MouseEncoding::Default);
    assert!(!m.focus_reporting && !m.application_keypad && !m.bracketed_paste);
    assert_eq!(m.keyboard_flags, 1, "the terminal's own keyboard flags");
    // Alternate scroll is restored by XTRESTORE where the terminal has it; this emulator has not, so it ends off (xterm's default).
    assert!(!m.alternate_scroll);
    assert_eq!(
        m,
        agora_vt::Modes {
            alternate_scroll: false,
            ..before
        }
    );
    assert!(host.cursor().visible);
    assert_eq!(host.cursor().shape, CursorShape::Default);
}

/// The agent pushes keyboard entries on the main screen while attached and is still running at detach: detaching pops them and its
/// own entry, so the user's terminal is back on its own flags (review of #953).
#[test]
fn detaching_pops_what_the_agent_pushed_on_the_main_screen() {
    use agora_vt::{AlacrittyTerminal, Size, Terminal};
    if !shell_agents_supported() {
        return;
    }
    let s = setup("attach-pushes");
    let _node = start_node(&s);
    let (code, _, err) = cli(&s, &["agent", "start", "shell", "--project", "demo"]);
    assert_eq!(code, 0, "stderr: {err}");
    let session = attach_session(
        &s,
        b"printf '\\033[>5u\\033[>7u'; echo PUSHED-$((1+1))\r",
        "PUSHED-2",
    );
    let mut host = AlacrittyTerminal::new(Size { cols: 80, rows: 24 });
    host.feed(b"\x1b[>1u");
    host.feed(&session);
    assert_eq!(host.modes().keyboard_flags, 1, "the terminal's own flags");
    // Detaching from the main screen does not send `CSI ? 1049 l`: xterm and xterm.js would restore an old saved cursor on it and
    // write the next lines over the top of the screen.
    let text = String::from_utf8_lossy(&session);
    let tail = &text[text.rfind("PUSHED-2").unwrap_or(0)..];
    assert!(!tail.contains("\x1b[?1049l"), "{tail:?}");
}

#[test]
fn errors_are_rendered_from_codes_and_exit_nonzero() {
    if !shell_agents_supported() {
        return;
    }
    let s = setup("errors");
    let _node = start_node(&s);

    let (code, _, err) = cli(&s, &["agent", "stop", "agent-9"]);
    assert_eq!(code, 1);
    assert!(
        err.contains("agent.not_found") && err.contains("agent-9 was not found"),
        "{err}"
    );

    let (code, _, err) = cli(&s, &["agent", "prompt", "agent-9", "hello", "there"]);
    assert_eq!(code, 1);
    assert!(err.contains("agent.not_found"), "{err}");
    let (code, _, err) = cli(&s, &["agent", "prompt", "agent-9"]);
    assert_eq!(code, 2, "a prompt needs text: {err}");

    let (code, _, err) = cli(&s, &["agent", "start", "nope"]);
    assert_eq!(code, 1);
    assert!(err.contains("agent.kind_unknown"), "{err}");

    let (code, _, err) = cli(&s, &["agent", "start", "shell", "--project", "ghost"]);
    assert_eq!(code, 1);
    assert!(err.contains("project.not_found"), "{err}");

    // Listing (ADR-0025): empty first, then one tab-separated line per agent.
    let (code, out, _) = cli(&s, &["agent", "list"]);
    assert_eq!(code, 0);
    assert_eq!(out.trim(), "No agents on this machine.");
    let (code, _, err) = cli(
        &s,
        &["agent", "start", "shell", "--project", "demo", "--worktree"],
    );
    assert_eq!(code, 0, "{err}");
    let (code, out, _) = cli(&s, &["agent", "list"]);
    assert_eq!(code, 0);
    let cols: Vec<&str> = out.trim().split('\t').collect();
    assert_eq!(
        (cols[0], cols[1], cols[3]),
        ("agent-1", "shell", "running"),
        "{out}"
    );
    cli(&s, &["agent", "stop", "agent-1"]);
    let (_, out, _) = cli(&s, &["agent", "list"]);
    assert!(out.trim().ends_with("stopped"), "{out}");
}

/// The ledger entry of `id` as the node wrote it (`<home>/data/sessions/ledger.json`), `None` until it is there.
fn ledger_entry(s: &Setup, id: &str) -> Option<serde_json::Value> {
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(s.home.join("data/sessions/ledger.json")).ok()?)
            .ok()?;
    v["entries"]
        .as_array()?
        .iter()
        .find(|e| e["agent_id"] == id)
        .cloned()
}

/// The lines of `agora agent list`, once the node answers (a restarted node's socket appears before it serves).
fn agent_list_lines(s: &Setup) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let (code, out, err) = cli(s, &["agent", "list"]);
        if code == 0 {
            return out.lines().map(str::to_string).collect();
        }
        assert!(Instant::now() < end, "agent list failed: {err}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn status_distinguishes_unreadable_settings_from_a_new_machine() {
    let s = setup("bad-settings");
    let path = s.home.join("machine.toml");
    let (code, _, err) = cli(&s, &["status"]);
    assert_eq!(code, 1);
    assert!(err.contains("not set up"), "{err}");
    std::fs::write(&path, "roles = [").unwrap();
    let (code, _, err) = cli(&s, &["status"]);
    assert_eq!(code, 1);
    assert!(
        err.contains("machine.toml") && !err.contains("not set up"),
        "{err}"
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), "roles = [");
}

#[test]
fn a_saved_unreadable_list_is_named_until_the_copy_is_moved() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let s = setup("list-aside");
    std::fs::write(
        s.home.join("machine.toml"),
        "roles = [\"node\"]\nui = \"none\"\n",
    )
    .unwrap();
    let dir = s.home.join("data").join("sessions");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ledger.json"), "{broken").unwrap();
    let _node = start_node(&s);
    let aside = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .find(|f| {
            f.file_name()
                .to_string_lossy()
                .starts_with("ledger.json.unreadable-")
        })
        .unwrap()
        .path();
    let (code, stdout, err) = cli(&s, &["agent", "list"]);
    assert_eq!(code, 0);
    assert!(err.contains(&aside.display().to_string()), "{err}");
    assert!(!stdout.contains("unreadable-"));
    let other = s.home.join("different-data");
    let (code, clean, err) = cli(&s, &["agent", "list", "--data", other.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert_eq!(stdout, clean);
    assert!(!err.contains("unreadable-"));
    for command in ["status", "doctor"] {
        let (_, out, err) = cli(&s, &[command]);
        assert!(
            format!("{out}{err}").contains(&aside.display().to_string()),
            "{out}{err}"
        );
    }
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{broken");
    std::fs::rename(aside, s.home.join("saved-copy")).unwrap();
    std::fs::create_dir(dir.join("ledger.json.unreadable-1")).unwrap();
    std::fs::write(dir.join("ledger.json.unreadable-notes"), "notes").unwrap();
    let (code, after, err) = cli(&s, &["agent", "list"]);
    assert_eq!(code, 0);
    assert_eq!(stdout, after);
    assert!(!err.contains("unreadable-"));
    for command in ["status", "doctor"] {
        let (_, out, err) = cli(&s, &[command]);
        assert!(!format!("{out}{err}").contains("unreadable-"), "{out}{err}");
    }
    std::fs::write(dir.join("ledger.json.unreadable-1-2"), "second").unwrap();
    let (_, _, err) = cli(&s, &["agent", "list"]);
    assert!(err.contains("ledger.json.unreadable-1-2"), "{err}");
}

/// ADR-0107 (#1121): after the node was killed, `agora agent list` lists the agent it found interrupted with `interrupted` in the
/// fourth column and what can be done in a fifth, in id order with the agent that ended, whose line is the four columns it always was.
#[test]
fn agent_list_shows_the_agents_a_restarted_node_found_interrupted() {
    if !shell_agents_supported() {
        return;
    }
    let s = setup("interrupted");
    let node = start_node(&s);
    for _ in 0..2 {
        let (code, _, err) = cli(
            &s,
            &["agent", "start", "shell", "--project", "demo", "--worktree"],
        );
        assert_eq!(code, 0, "{err}");
    }
    let (code, _, err) = cli(&s, &["agent", "stop", "agent-1"]);
    assert_eq!(code, 0, "{err}");
    // The node records the end before it is killed, so agent-1 is an ended agent and only agent-2 was running.
    let end = Instant::now() + Duration::from_secs(30);
    while !ledger_entry(&s, "agent-1").is_some_and(|e| e["ended"] == true)
        || ledger_entry(&s, "agent-2").is_none()
    {
        assert!(
            Instant::now() < end,
            "the ledger never recorded both agents"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // Killed without stopping its agents; a new node starts on the same home.
    drop(node);
    let _ = std::fs::remove_file(s.home.join("node.sock"));
    let _node = start_node(&s);
    let lines = agent_list_lines(&s);
    assert_eq!(lines.len(), 2, "{lines:?}");
    let ended: Vec<&str> = lines[0].split('\t').collect();
    assert_eq!(ended.len(), 4, "{lines:?}");
    assert_eq!(
        (ended[0], ended[1], ended[3]),
        ("agent-1", "shell", "stopped"),
        "{lines:?}"
    );
    let cols: Vec<&str> = lines[1].split('\t').collect();
    assert_eq!(cols.len(), 5, "{lines:?}");
    assert_eq!(
        (cols[0], cols[1], cols[3]),
        ("agent-2", "shell", "interrupted"),
        "{lines:?}"
    );
    // A shell has no session to continue: Start again, once its process is gone. Where it outlived the node, stop ends it.
    if cols[4] == "still-running" {
        let (code, _, err) = cli(&s, &["agent", "stop", "agent-2"]);
        assert_eq!(code, 0, "{err}");
        let lines = agent_list_lines(&s);
        assert!(
            lines[1].ends_with("\tinterrupted\tstart-again"),
            "{lines:?}"
        );
    } else {
        assert_eq!(cols[4], "start-again", "{lines:?}");
    }
}

/// #1138 review F2: a node whose only agent is interrupted lists it, and does not also say it has no agents (that sentence is for no
/// line at all, not for no `agents` row).
#[test]
fn a_node_with_only_an_interrupted_agent_does_not_say_it_has_none() {
    if !shell_agents_supported() {
        return;
    }
    let s = setup("only-interrupted");
    let node = start_node(&s);
    let (code, _, err) = cli(
        &s,
        &["agent", "start", "shell", "--project", "demo", "--worktree"],
    );
    assert_eq!(code, 0, "{err}");
    let end = Instant::now() + Duration::from_secs(30);
    while ledger_entry(&s, "agent-1").is_none() {
        assert!(Instant::now() < end, "the ledger never recorded the agent");
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(node);
    let _ = std::fs::remove_file(s.home.join("node.sock"));
    let _node = start_node(&s);
    let lines = agent_list_lines(&s);
    assert!(
        !lines
            .iter()
            .any(|l| l.contains("No agents on this machine.")),
        "{lines:?}"
    );
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("agent-1\tshell\t"), "{lines:?}");
    assert!(lines[0].contains("\tinterrupted\t"), "{lines:?}");
    // A survivor is ended here, so the test leaves no `sh` behind.
    if lines[0].ends_with("\tstill-running") {
        let (code, _, err) = cli(&s, &["agent", "stop", "agent-1"]);
        assert_eq!(code, 0, "{err}");
    }
}

/// The fake agent: this test process's own copy, built once (`crates/agora-fake-agent/support/mod.rs`).
fn fake_agent() -> String {
    fake_agent_bin::path()
}

/// Kills the node and starts a new one on the same home; its agents were not stopped.
fn restart_node(s: &Setup, node: NodeProc) -> NodeProc {
    drop(node);
    let _ = std::fs::remove_file(s.home.join("node.sock"));
    start_node(s)
}

/// The fifth column of `id`'s line in `agora agent list` once its process from before the restart is gone: an agent whose process
/// outlived the node (`still-running`) is stopped first, as the list says.
fn interrupted_action(s: &Setup, id: &str) -> String {
    let line = |lines: &[String]| {
        lines
            .iter()
            .find(|l| l.starts_with(&format!("{id}\t")))
            .cloned()
            .unwrap_or_default()
    };
    let mut row = line(&agent_list_lines(s));
    if row.ends_with("\tstill-running") {
        let (code, _, err) = cli(s, &["agent", "stop", id]);
        assert_eq!(code, 0, "{err}");
        row = line(&agent_list_lines(s));
    }
    let cols: Vec<&str> = row.split('\t').collect();
    assert_eq!(cols.len(), 5, "{row:?}");
    assert_eq!(cols[3], "interrupted", "{row:?}");
    cols[4].to_string()
}

/// #1137: `agora agent resume` brings back an agent `agora agent list` shows as interrupted with `resume`: the same id, running again,
/// with its own session (the kind's `[resume]` command), and no longer listed as interrupted.
#[test]
fn agent_resume_brings_back_an_agent_a_restarted_node_found_interrupted() {
    if !supported() {
        return;
    }
    let s = setup("resume");
    let q = |v: Vec<String>| serde_json::to_string(&v).unwrap();
    let probe = |file: &str| {
        vec![
            fake_agent(),
            "--probe-directory".into(),
            s.home.join(file).to_string_lossy().into_owned(),
        ]
    };
    let mut resume = probe("resume-{pid}.json");
    resume.extend(["--resume".to_string(), "{session_id}".to_string()]);
    std::fs::write(
        s.home.join("manifests/probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"probe\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {}\n[resume]\nargv = {}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n",
            q(probe("start-{pid}.json")),
            q(resume)
        ),
    )
    .unwrap();
    let node = start_node(&s);
    let (code, _, err) = cli(
        &s,
        &["agent", "start", "probe", "--project", "demo", "--worktree"],
    );
    assert_eq!(code, 0, "{err}");
    // The node chose the session id at the start; it is in the ledger before the node is killed, so Resume is offered.
    let end = Instant::now() + Duration::from_secs(30);
    while !ledger_entry(&s, "agent-1")
        .is_some_and(|e| e["session_id"].as_str().is_some_and(|id| !id.is_empty()))
    {
        assert!(
            Instant::now() < end,
            "the ledger never recorded the session"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let _node = restart_node(&s, node);
    assert_eq!(interrupted_action(&s, "agent-1"), "resume");

    let (code, out, err) = cli(&s, &["agent", "resume", "agent-1"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("Resumed agent agent-1 in "), "{out}");
    let lines = agent_list_lines(&s);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let cols: Vec<&str> = lines[0].split('\t').collect();
    assert_eq!(cols.len(), 4, "no longer interrupted: {lines:?}");
    assert_eq!(
        (cols[0], cols[1], cols[3]),
        ("agent-1", "probe", "running"),
        "{lines:?}"
    );
    // With its own session: the kind's resume command, with the session id the node chose at the start.
    let session = ledger_entry(&s, "agent-1").unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let end = Instant::now() + Duration::from_secs(30);
    let resumed = loop {
        let found = std::fs::read_dir(&s.home)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("resume-"))
            .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
            .find_map(|e| {
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(e.path()).ok()?).ok()
            });
        if let Some(v) = found {
            break v;
        }
        assert!(Instant::now() < end, "the resumed agent never started");
        std::thread::sleep(Duration::from_millis(50));
    };
    let args: Vec<&str> = resumed["args"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a.as_str())
        .collect();
    assert!(
        args.windows(2).any(|w| w == ["--resume", session.as_str()]),
        "{args:?}"
    );
    let (code, _, err) = cli(&s, &["agent", "stop", "agent-1"]);
    assert_eq!(code, 0, "{err}");
}

/// #1137: what `agora agent resume` refuses, each in words from the node's code, and Start again (`--again`) for an agent with no
/// session to continue (`start-again` in the list).
#[test]
fn agent_resume_refuses_what_it_cannot_resume_and_starts_again() {
    if !shell_agents_supported() {
        return;
    }
    let s = setup("resume-refused");
    let node = start_node(&s);
    let (code, _, err) = cli(&s, &["agent", "resume"]);
    assert_eq!(code, 2, "an id is needed: {err}");
    // An id this node never knew.
    let (code, _, err) = cli(&s, &["agent", "resume", "agent-9"]);
    assert_eq!(code, 1);
    assert!(
        err.contains("agent.not_interrupted")
            && err.contains(
                "agent-9 was not stopped or interrupted, or it is no longer offered to restart."
            ),
        "{err}"
    );
    let (code, _, err) = cli(
        &s,
        &["agent", "start", "shell", "--project", "demo", "--worktree"],
    );
    assert_eq!(code, 0, "{err}");
    let end = Instant::now() + Duration::from_secs(30);
    while ledger_entry(&s, "agent-1").is_none() {
        assert!(Instant::now() < end, "the ledger never recorded the agent");
        std::thread::sleep(Duration::from_millis(50));
    }
    // A running agent was not interrupted.
    let (code, _, err) = cli(&s, &["agent", "resume", "agent-1"]);
    assert_eq!(code, 1);
    assert!(err.contains("agent.not_interrupted"), "{err}");

    let _node = restart_node(&s, node);
    assert_eq!(interrupted_action(&s, "agent-1"), "start-again");
    // A shell has no session to continue: only Start again.
    let (code, _, err) = cli(&s, &["agent", "resume", "agent-1"]);
    assert_eq!(code, 1);
    assert!(
        err.contains("agent.session_missing")
            && err.contains("agent-1 cannot continue its own session. Start it again instead."),
        "{err}"
    );
    let (code, out, err) = cli(&s, &["agent", "resume", "agent-1", "--again"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("Started agent agent-1 again in "), "{out}");
    let lines = agent_list_lines(&s);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let cols: Vec<&str> = lines[0].split('\t').collect();
    assert_eq!(
        (cols.len(), cols[0], cols[1], cols[3]),
        (4, "agent-1", "shell", "running"),
        "{lines:?}"
    );
    // Running again, so it is no longer offered.
    let (code, _, err) = cli(&s, &["agent", "resume", "agent-1", "--again"]);
    assert_eq!(code, 1);
    assert!(err.contains("agent.not_interrupted"), "{err}");
    let (code, _, err) = cli(&s, &["agent", "stop", "agent-1"]);
    assert_eq!(code, 0, "{err}");
    // ADR-0060 Amendment C: a person who stopped it can start it again (the ledger keeps the stopped run, 14 days).
    // The stop answers before the node has written the run's end into its ledger; until it has, the agent is still "running" to it.
    let end = Instant::now() + Duration::from_secs(30);
    let again = loop {
        let (code, out, err) = cli(&s, &["agent", "resume", "agent-1", "--again"]);
        if code == 0 || Instant::now() > end {
            break (code, out, err);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(again.0, 0, "{}", again.2);
    assert!(
        again.1.starts_with("Started agent agent-1 again in "),
        "{}",
        again.1
    );
    let (code, _, err) = cli(&s, &["agent", "stop", "agent-1"]);
    assert_eq!(code, 0, "{err}");
}

/// RM-19 (#903): `agora agent start` for a kind whose program this machine cannot find says so in words, with the program, for a
/// terminal kind and for an ACP kind (started through the bridge, which ends at once), as `agora agent kinds` already marks it missing.
#[test]
fn a_missing_agent_program_is_said_in_words() {
    if !supported() {
        return;
    }
    let s = setup("missing-program");
    std::fs::write(
        s.home.join("manifests/rm-missing.toml"),
        "kind = \"rm-missing\"\ndisplay_name = \"Missing\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"rm-no-such-program\"]\n",
    )
    .unwrap();
    std::fs::write(
        s.home.join("manifests/rm-missing-acp.toml"),
        "kind = \"rm-missing-acp\"\ndisplay_name = \"Missing ACP\"\nversion = \"1\"\nmin_engine = 1\n[structured]\nacp = { argv = [\"rm-no-such-acp-program\", \"acp\"] }\n",
    )
    .unwrap();
    let _node = start_node(&s);
    let (code, out, _) = cli(&s, &["agent", "kinds"]);
    assert_eq!(code, 0);
    assert!(out.contains("rm-missing\tMissing\tmissing"), "{out}");
    for (kind, program) in [
        ("rm-missing", "rm-no-such-program"),
        ("rm-missing-acp", "rm-no-such-acp-program"),
    ] {
        let (code, _, err) = cli(
            &s,
            &["agent", "start", kind, "--project", "demo", "--worktree"],
        );
        assert_eq!(code, 1, "{err}");
        assert!(err.contains("agent.program_missing"), "{err}");
        assert!(
            err.contains(&format!("cannot find {program} in its PATH")),
            "{err}"
        );
        assert!(!err.contains("Something went wrong"), "{err}");
    }
    let (_, out, _) = cli(&s, &["agent", "list"]);
    assert_eq!(out.trim(), "No agents on this machine.");
}

#[test]
fn without_a_node_the_cli_says_so_and_bad_arguments_print_usage() {
    if !supported() {
        return;
    }
    let s = setup("nonode");
    let (code, _, err) = cli(&s, &["agent", "stop", "agent-1"]);
    assert_eq!(code, 1);
    assert!(err.contains("No local service is listening"), "{err}");

    // t-9746: the usage of the command typed, not the page of all of them.
    let (code, _, err) = cli(&s, &["agent", "start"]);
    assert_eq!(code, 2);
    assert!(
        err.contains("Usage:") && err.contains("agora agent start KIND"),
        "{err}"
    );
    assert!(!err.contains("agora wing enroll"), "{err}");
    let (code, _, err) = cli(&s, &["frobnicate"]);
    assert_eq!(code, 2);
    assert!(
        err.contains("agora --help") && !err.contains("agora agent start"),
        "{err}"
    );
    let (code, out, _) = cli(&s, &["join", "--help"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("agora join [ADDRESS]") && !out.contains("agora wing enroll"),
        "{out}"
    );
    let (code, _, err) = cli(&s, &["agent", "stop", "--bogus"]);
    assert_eq!(code, 2);
    assert!(err.contains("not understood"), "{err}");

    // Attaching needs a terminal; with piped stdio it refuses instead of corrupting anything.
    let _node = start_node(&s);
    let (code, _, err) = cli(&s, &["terminal", "attach", "agent-1"]);
    assert_eq!(code, 1);
    assert!(err.contains("interactive terminal"), "{err}");
}

/// t-6783 (t-10722): a holder that speaks only link version 1 or 2 is refused by the node; doctor names it from the note the node leaves
/// (its process, its version, the agents it keeps unseen), as a warning (the exit status is the same), and never attaches to the holder
/// or ends anything.
#[test]
fn doctor_notes_a_holder_that_speaks_only_link_version_1() {
    if !agora_platform::HOLDER_BUILT {
        return;
    }
    let s = setup("doctor-old-holder");
    let (base_code, base_out, _) = cli(&s, &["doctor"]);
    assert!(!base_out.contains("agent keeper"), "{base_out}");

    // The stand-in waits on the pipe held by this test. Nothing listens on a socket for it.
    let mut fake = Command::new(fake_agent())
        .arg("--acp")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let start = agora_platform::process_start_time(fake.id()).unwrap();
    std::fs::create_dir_all(s.home.join("run")).unwrap();
    let note = s.home.join("run/hold.link");
    std::fs::write(&note, format!("1 {} {start}\n", fake.id())).unwrap();
    std::fs::write(
        s.home.join("run/hold.pid"),
        format!("{} {start} 2\n", fake.id()),
    )
    .unwrap();

    let (code, out, err) = cli(&s, &["doctor"]);
    assert_eq!(code, base_code, "{out}{err}");
    // Fluent may wrap the values in isolation marks; the words are what is checked.
    let plain = |o: &str| o.replace(['\u{2068}', '\u{2069}'], "");
    let out = plain(&out);
    let pid = fake.id();
    let refused = |version: u16| {
        format!("agent keeper (process {pid}) uses link version {version}, which this Agora no longer accepts")
    };
    assert!(out.contains(&refused(1)), "{out}");
    assert!(out.contains("the 2 agents it keeps"), "{out}");
    assert!(out.contains("agora down --agents"), "{out}");
    // Read only: no socket was made or used, and the holder still runs.
    assert!(!s.home.join("run/hold.sock").exists());
    assert!(fake.try_wait().unwrap().is_none());

    // A version 2 holder is refused the same way (below the proof, ADR-0137).
    std::fs::write(&note, format!("2 {} {start}\n", fake.id())).unwrap();
    let (code, out, err) = cli(&s, &["doctor"]);
    assert_eq!(code, base_code, "{out}{err}");
    let out = plain(&out);
    assert!(out.contains(&refused(2)), "{out}");
    assert!(!out.contains(&refused(1)), "{out}");

    // Version 1 but the holder has ended: nothing.
    std::fs::write(&note, format!("1 {} {start}\n", fake.id())).unwrap();
    drop(fake.stdin.take());
    assert!(fake.wait().unwrap().success());
    let (_, out, _) = cli(&s, &["doctor"]);
    assert!(!out.contains("agent keeper"), "{out}");
    let _ = std::fs::remove_dir_all(&s.home);
}

#[test]
fn trust_alternates_requires_the_node_and_declines_a_related_agent() {
    if !supported() {
        return;
    }
    let s = setup("trust-alt");
    let clone = s.home.join("reference");
    git(
        &s.repo,
        &[
            "clone",
            "--quiet",
            "--no-local",
            "--reference",
            s.repo.to_str().unwrap(),
            s.repo.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    let path = clone.to_str().unwrap();
    let register = ["node", "trust-alternates", path];
    let (code, _, err) = cli(&s, &register);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("Could not list agents"), "{err}");

    let launch = serde_json::to_string(&[
        fake_agent(),
        "--probe-directory".into(),
        "fixture-probe.json".into(),
    ])
    .unwrap();
    let manifest = format!(
        r#"kind = "example"
display_name = "Example"
version = "1"
min_engine = 1
[process]
launch = {launch}
"#
    );
    std::fs::write(s.home.join("manifests/example.toml"), manifest).unwrap();
    let _node = start_node(&s);
    let (code, out, err) = cli(&s, &register);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Trusted the recorded Git alternates"), "{out}");
    assert!(cli(&s, &["doctor"]).1.contains("Git alternates registered"));

    let (code, out, err) = cli(
        &s,
        &["agent", "start", "example", "--cwd", path, "--worktree"],
    );
    assert_eq!(code, 0, "{out}{err}");
    let (code, _, err) = cli(&s, &register);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("An agent is using"), "{err}");
    assert_eq!(cli(&s, &["agent", "stop", "agent-1"]).0, 0);

    let (code, _, err) = cli(&s, &["node", "trust-alternates", path, "--untrust"]);
    assert_eq!(code, 0, "{err}");
    assert!(!cli(&s, &["doctor"]).1.contains("Git alternates registered"));
}

#[test]
fn doctor_reports_agents_and_exits_zero_on_a_healthy_machine() {
    let s = setup("doctor");
    let (code, out, err) = cli(&s, &["doctor"]);
    // Without terminal support (Windows for now) doctor correctly reports a problem and exits 1.
    let expected = if agora_platform::PTY_SUPPORTED { 0 } else { 1 };
    assert_eq!(code, expected, "{out}{err}");
    assert!(out.contains("Git is available"), "{out}");
    // The built-in kinds and the folder's `shell`.
    let loaded = agora_node::manifests::load(std::path::Path::new(""))
        .0
        .len();
    assert!(
        out.contains(&format!("{loaded} agent descriptions loaded.")),
        "{out}"
    );
    // The manifest launches `sh`: doctor says where the kind came from and whether its program is found; a missing one is a note,
    // not a failure.
    if agora_platform::PTY_SUPPORTED {
        if sh_on_path() {
            assert!(
                out.contains("shell (from the manifests folder): `sh` is found"),
                "{out}"
            );
        } else {
            assert!(
                out.contains("[note] shell (from the manifests folder): this machine cannot find `sh` in its PATH"),
                "{out}"
            );
        }
    }
    assert!(out.contains("codex (built in): "), "{out}");
    // No node is running in this setup: a note, not a failure.
    assert!(out.contains("[note] No local service is running"), "{out}");
}

#[test]
fn doctor_names_a_program_in_a_fixed_folder_outside_path() {
    if !agora_platform::common_program_folders().contains(&"~/.local/bin") {
        return;
    }
    let s = setup("doctor-outside-path");
    let folder = s.home.join(".local/bin");
    std::fs::create_dir_all(&folder).unwrap();
    let program = "agora-outside-path-fixture.exe";
    let file = folder.join(program);
    std::fs::write(&file, []).unwrap();
    agora_platform::set_executable(&file, true).unwrap();
    std::fs::write(
        s.home.join("manifests/outside-path.toml"),
        format!("kind = \"outside-path\"\ndisplay_name = \"Outside PATH\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{program:?}]\n"),
    )
    .unwrap();
    let report = Command::new(AGORA)
        .arg("doctor")
        .env("AGORA_HOME", &s.home)
        .envs(login_stand_in::env())
        .env("HOME", &s.home)
        .env("AGORA_LANG", "en")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&report.stdout);
    assert!(
        text.contains(&format!("`{program}` is in `~/.local/bin`")),
        "{text}"
    );
    assert!(!text.contains(folder.to_string_lossy().as_ref()), "{text}");
}

/// ADR-0069 Amendment B (t-2572): a running node's kinds answer names the fixed folder off its PATH that holds a missing kind's program
/// (`AgentKind.found_outside`), and `agora agent kinds` prints it as a fourth column; a kind found nowhere keeps three.
#[test]
fn agent_kinds_names_a_program_in_a_fixed_folder_outside_path() {
    if !supported() || !agora_platform::common_program_folders().contains(&"~/.local/bin") {
        return;
    }
    let s = setup("kinds-outside-path");
    let folder = s.home.join(".local/bin");
    std::fs::create_dir_all(&folder).unwrap();
    let program = "agora-kinds-outside-fixture.exe";
    let file = folder.join(program);
    std::fs::write(&file, []).unwrap();
    agora_platform::set_executable(&file, true).unwrap();
    std::fs::write(
        s.home.join("manifests/outside-path.toml"),
        format!("kind = \"outside-path\"\ndisplay_name = \"Outside PATH\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{program:?}]\n"),
    )
    .unwrap();
    std::fs::write(
        s.home.join("manifests/nowhere.toml"),
        "kind = \"nowhere\"\ndisplay_name = \"Nowhere\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"agora-no-such-program\"]\n",
    )
    .unwrap();
    // The node looks in the fixed folders below its home (`HOME`), as `agora doctor` does.
    // Keep git available without exposing every installed agent to discovery in the test home.
    let git_dir = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .find(|dir| agora_platform::runnable_program_in(dir, "git"))
        .expect("git on PATH");
    #[cfg(unix)]
    let git_dir = {
        let git_only = s.home.join("test-bin");
        std::fs::create_dir(&git_only).unwrap();
        agora_platform::symlink(&git_dir.join("git"), &git_only.join("git")).unwrap();
        git_only
    };
    let _node = NodeProc(
        Command::new(AGORA)
            .current_dir(&s.home)
            .args(["node", "run", "--project"])
            .arg(&s.repo)
            .env("AGORA_HOME", &s.home)
            .envs(login_stand_in::env())
            .env("PATH", git_dir)
            .env("HOME", &s.home)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start node"),
    );
    let sock = s.home.join("node.sock");
    let end = Instant::now() + Duration::from_secs(60);
    while agora_platform::local_connect(&sock).is_err() {
        assert!(Instant::now() < end, "node did not create its socket");
        std::thread::sleep(Duration::from_millis(50));
    }
    let (code, out, _) = cli(&s, &["agent", "kinds"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("outside-path\tOutside PATH\tmissing\t~/.local/bin\n"),
        "{out}"
    );
    assert!(out.contains("nowhere\tNowhere\tmissing\n"), "{out}");
    assert!(!out.contains(folder.to_string_lossy().as_ref()), "{out}");
}

#[test]
fn node_stdio_carries_the_framed_protocol_over_pipes() {
    use agora_protocol::frame::DEFAULT_MAX_PAYLOAD;
    use agora_protocol::v1::{command_request::Command as Cmd, command_response::Result as Res};
    use agora_protocol::{Decoder, Frame};
    use prost::Message;

    if !supported() {
        return;
    }
    let s = setup("stdio");
    let _node = start_node(&s);
    let mut child = Command::new(AGORA)
        .args(["node", "stdio"])
        .env("AGORA_HOME", &s.home)
        .envs(login_stand_in::env())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let req = agora_protocol::v1::CommandRequest {
        request_id: "r1".into(),
        idempotency_key: String::new(),
        target_node: String::new(),
        command: Some(Cmd::AgentStop(agora_protocol::v1::AgentStop {
            agent_id: "agent-404".into(),
            stop_helpers: false,
        })),
    };
    let bytes = Frame {
        stream_id: 1,
        kind: 0,
        seq: None,
        payload: req.encode_to_vec(),
    }
    .encode(DEFAULT_MAX_PAYLOAD)
    .unwrap();
    child.stdin.as_mut().unwrap().write_all(&bytes).unwrap();

    let mut out = child.stdout.take().unwrap();
    let mut dec = Decoder::new(DEFAULT_MAX_PAYLOAD);
    let mut buf = [0u8; 4096];
    let frame = loop {
        let n = out.read(&mut buf).unwrap();
        assert!(n > 0, "bridge closed before answering");
        dec.push(&buf[..n]);
        if let Some(f) = dec.next_frame().unwrap() {
            break f;
        }
    };
    assert_eq!((frame.stream_id, frame.kind), (1, 1));
    let resp = agora_protocol::v1::CommandResponse::decode(frame.payload.as_slice()).unwrap();
    assert_eq!(resp.request_id, "r1");
    match resp.result {
        Some(Res::Err(e)) => assert_eq!(e.code, "agent.not_found"),
        other => panic!("expected agent.not_found, got {other:?}"),
    }
    // The remote side hanging up ends the bridge.
    drop(child.stdin.take());
    let status = child.wait().unwrap();
    assert!(status.success());
}

#[test]
fn node_stdio_without_a_node_says_so() {
    if !supported() {
        return;
    }
    let s = setup("stdio-none");
    let (code, _, err) = cli(&s, &["node", "stdio"]);
    assert_eq!(code, 1);
    assert!(err.contains("No local service is listening"), "{err}");
}

/// ADR-0158: a kind whose agent (the fake agent) starts its MCP configuration's own `agora-mesh` command for each connection a test
/// makes to its relay socket (`--relay-config`), so the bridge runs inside the agent's process tree as an agent's MCP client runs it.
fn write_relay_kind(s: &Setup, kind: &str) {
    let launch = serde_json::to_string(&[
        fake_agent(),
        "--probe-directory".into(),
        s.home
            .join("probe-{pid}.json")
            .to_string_lossy()
            .into_owned(),
        "--relay-config".into(),
    ])
    .unwrap();
    std::fs::write(
        s.home.join(format!("manifests/{kind}.toml")),
        format!("kind = \"{kind}\"\ndisplay_name = \"R\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"config_file\"\npath = \".mcp.json\"\nformat = \"json\"\n"),
    )
    .unwrap();
}

/// A line-by-line MCP client on the relay socket of agent `agent` (`<home>/r/<agent>.sock`), waiting for it to open.
fn relay_client(
    s: &Setup,
    agent: &str,
) -> (
    agora_platform::LocalStream,
    std::io::BufReader<agora_platform::LocalStream>,
) {
    let path = s.home.join("r").join(format!("{agent}.sock"));
    let end = std::time::Instant::now() + Duration::from_secs(20);
    let stream = loop {
        match agora_platform::local_connect(&path) {
            Ok(c) => break c,
            Err(e) => {
                assert!(std::time::Instant::now() < end, "{}: {e}", path.display());
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let reader = stream.try_clone().unwrap();
    reader
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    (stream, std::io::BufReader::new(reader))
}

#[test]
fn mesh_stdio_is_an_mcp_server_for_one_agent() {
    if !shell_agents_supported() {
        return;
    }
    let s = setup("mesh-stdio");
    write_relay_kind(&s, "relay");
    let _node = start_node(&s);
    let (code, out, err) = cli(
        &s,
        &["agent", "start", "relay", "--project", "demo", "--worktree"],
    );
    assert_eq!(code, 0, "{out}{err}");
    // `agora mesh stdio --socket <home>/m/agent-1.sock`, the command an agent's MCP configuration runs, started by the agent.
    let (mut stdin, mut out) = relay_client(&s, "agent-1");
    let mut ask = |req: &str| -> String {
        use std::io::BufRead;
        writeln!(stdin, "{req}").unwrap();
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        line
    };
    let init = ask(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
    );
    assert!(init.contains("agora-mesh"), "{init}");
    let tools = ask(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
    assert!(
        tools.contains("send_message") && tools.contains("handoff"),
        "{tools}"
    );
    let me = ask(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"agents_list","arguments":{}}}"#,
    );
    assert!(me.contains("agent-1"), "{me}");
    // ADR-0158: the same command run by this test process, outside the agent's tree, is refused and ends at once.
    let socket = s.home.join("m").join("agent-1.sock");
    let mut outside = Command::new(AGORA)
        .args(["mesh", "stdio", "--socket"])
        .arg(&socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut o_in = outside.stdin.take().unwrap();
    let mut o_out = std::io::BufReader::new(outside.stdout.take().unwrap());
    writeln!(
        o_in,
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18"}}}}"#
    )
    .unwrap();
    let mut line = String::new();
    std::io::BufRead::read_line(&mut o_out, &mut line).unwrap();
    assert!(line.contains("mesh.outside_agent"), "{line}");
    assert_eq!(outside.wait().unwrap().code(), Some(1));
}

/// What an agent's MCP client does: read the config the node wrote, run the command in it, speak MCP to it. The agent (the fake
/// agent's `--relay-config`) runs that command itself, as ADR-0158 requires of whatever speaks as it.
#[test]
fn the_injected_mcp_config_launches_a_working_mesh_server() {
    if !shell_agents_supported() {
        return;
    }
    let s = setup("inject-e2e");
    write_relay_kind(&s, "mcp-agent");
    let _node = start_node(&s);
    let (code, out, err) = cli(
        &s,
        &[
            "agent",
            "start",
            "mcp-agent",
            "--project",
            "demo",
            "--worktree",
        ],
    );
    assert_eq!(code, 0, "{out}{err}");
    let worktree = out.trim().rsplit(" in ").next().unwrap().to_string();
    let cfg: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(Path::new(&worktree).join(".mcp.json")).unwrap(),
    )
    .unwrap();
    let server = &cfg["mcpServers"]["agora-mesh"];
    assert_eq!(
        server["args"].as_array().unwrap()[..3],
        [
            serde_json::json!("mesh"),
            serde_json::json!("stdio"),
            serde_json::json!("--socket")
        ]
    );
    assert!(server["command"].as_str().is_some_and(|c| !c.is_empty()));
    let (mut stdin, mut out) = relay_client(&s, "agent-1");
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{}}}}"#
    )
    .unwrap();
    let mut line = String::new();
    std::io::BufRead::read_line(&mut out, &mut line).unwrap();
    assert!(line.contains("agora-mesh"), "{line}");
}

#[test]
fn trust_refuses_a_data_folder_that_holds_none_of_a_nodes_files() {
    // t-621's rest: `--data` given any other folder that already holds things, none of them a node's, wrote a trust file no node
    // reads. t-3206: one that is not there at all (a mistyped path looks just like a new data folder) is refused too, and nothing is
    // made. An empty folder (a data folder before its node's first start) or one that holds a node's files is still taken.
    let root = std::env::temp_dir().join(format!("agora-trustdata-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("home")).unwrap();
    let key = format!("04{}", "ab".repeat(64));
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_agora"))
            .args(args)
            .env("AGORA_HOME", root.join("home"))
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .output()
            .unwrap()
    };
    let enroll = |dir: &str| -> Vec<String> {
        [
            "node",
            "enroll",
            "--hub",
            "wss://localhost:1",
            "--ca",
            "-",
            "--code",
            "x",
            "--id",
            "laptop",
            "--data",
            dir,
        ]
        .map(String::from)
        .to_vec()
    };
    // Refused, nothing written: a folder of other things, the same reached through a link, and a file.
    let other = root.join("photos");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("cat.jpg"), b"x").unwrap();
    let file = root.join("notes.txt");
    std::fs::write(&file, b"x").unwrap();
    // Only Unix adds the link below, so elsewhere it is never pushed to (Windows CI's unused-mut).
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut refused = vec![other.clone(), file.clone()];
    #[cfg(unix)]
    {
        let link = root.join("link-to-photos");
        std::os::unix::fs::symlink(&other, &link).unwrap();
        refused.push(link);
    }
    for dir in &refused {
        let d = dir.to_str().unwrap();
        for args in [
            vec!["node", "trust", "phone", key.as_str(), "--data", d],
            vec!["node", "untrust", "phone", "--data", d],
            vec!["node", "trust", "--from-hub", "--data", d],
        ]
        .into_iter()
        .map(|a| a.into_iter().map(String::from).collect::<Vec<_>>())
        .chain([enroll(d)])
        {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let out = run(&args);
            let err = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{args:?}: {err}");
            assert!(
                err.contains("not an Agora data folder for this machine") && err.contains(d),
                "{args:?}: {err}"
            );
        }
    }
    assert_eq!(
        std::fs::read_dir(&other).unwrap().count(),
        1,
        "nothing written beside the photo"
    );
    // Refused, nothing made: a folder that is not there (a typo of a data folder's path).
    let fresh = root.join("fresh-data");
    let f = fresh.to_str().unwrap();
    for args in [
        vec!["node", "trust", "phone", key.as_str(), "--data", f],
        vec!["node", "untrust", "phone", "--data", f],
        vec!["node", "trust", "--from-hub", "--data", f],
    ]
    .into_iter()
    .map(|a| a.into_iter().map(String::from).collect::<Vec<_>>())
    .chain([enroll(f)])
    {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run(&args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {err}");
        assert!(
            err.contains("does not exist") && err.contains(f),
            "{args:?}: {err}"
        );
        assert!(
            std::fs::symlink_metadata(&fresh).is_err(),
            "{args:?} made the folder"
        );
    }
    // The Agora home's own data folder is taken while it is missing (the node's default, made for it), however it is spelled.
    for spelled in [root.join("home").join("data"), root.join("home/./data")] {
        let out = run(&[
            "node",
            "trust",
            "phone",
            &key,
            "--data",
            spelled.to_str().unwrap(),
        ]);
        assert!(
            out.status.success(),
            "{spelled:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(root.join("home/data/trusted-devices").exists());
        std::fs::remove_dir_all(root.join("home/data")).unwrap();
    }
    // Made by the person, it is taken like any empty one.
    std::fs::create_dir_all(&fresh).unwrap();
    // Taken: an empty folder, one a node ran on, and the one just made.
    let empty = root.join("empty-data");
    std::fs::create_dir_all(&empty).unwrap();
    let ran = root.join("ran-data");
    std::fs::create_dir_all(&ran).unwrap();
    std::fs::write(ran.join("data.lock"), b"").unwrap();
    for dir in [&empty, &ran, &fresh] {
        let out = run(&[
            "node",
            "trust",
            "tablet",
            &key,
            "--data",
            dir.to_str().unwrap(),
        ]);
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{dir:?}: {said}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(dir.join("trusted-devices").exists(), "{dir:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn trust_given_the_agora_home_as_data_refuses_and_names_the_data_folder() {
    // t-621: `--data` given the Agora home (which holds `data/`) used to write `<home>/trusted-devices`, which the node never reads,
    // and say the device could now answer approvals.
    let home = std::env::temp_dir().join(format!("agora-trusthome-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("data")).unwrap();
    let key = format!("04{}", "ab".repeat(64));
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_agora"))
            .args(args)
            .env("AGORA_HOME", &home)
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .output()
            .unwrap()
    };
    let home_arg = home.to_str().unwrap();
    for args in [
        &["node", "trust", "phone", &key, "--data", home_arg][..],
        &["node", "untrust", "phone", "--data", home_arg][..],
        &["node", "trust", "--from-hub", "--data", home_arg][..],
        &[
            "node",
            "enroll",
            "--hub",
            "wss://localhost:1",
            "--ca",
            "-",
            "--code",
            "x",
            "--id",
            "laptop",
            "--data",
            home_arg,
        ][..],
    ] {
        let out = run(args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{args:?}: {err}");
        let meant = home.join("data").display().to_string();
        assert!(
            err.contains(&meant),
            "{args:?} names the data folder: {err}"
        );
    }
    assert!(!home.join("trusted-devices").exists());
    assert!(!home.join("device-revocations").exists());
    // The data folder itself still works.
    let data = home.join("data");
    assert!(run(&[
        "node",
        "trust",
        "phone",
        &key,
        "--data",
        data.to_str().unwrap()
    ])
    .status
    .success());
    assert!(data.join("trusted-devices").exists());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_node_owner_can_trust_a_device_and_bad_input_trusts_nothing() {
    let home = std::env::temp_dir().join(format!("agora-trustcli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let key = format!("04{}", "ab".repeat(64));
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_agora"))
            .args(args)
            .env("AGORA_HOME", &home)
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .output()
            .unwrap()
    };
    assert!(run(&["node", "trust", "phone", &key]).status.success());
    let file = home.join("data/trusted-devices");
    // One line, the id and the key as before; ADR-0061 adds when its trust began (`since=`).
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(
        written.starts_with(&format!("phone {key} since=")),
        "{written}"
    );
    assert_eq!(written.lines().count(), 1);
    assert!(!run(&["node", "trust", "phone", "zz"]).status.success());
    assert!(!run(&["node", "trust", "phone"]).status.success());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn cli_guidance_for_an_unusable_cwd_names_the_folder_not_a_project() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let s = setup("bad-cwd");
    let _node = start_node(&s);
    std::fs::write(s.home.join("a file"), "keep").unwrap();
    for lang in ["en", "tr"] {
        let run = |cmd: &[&str], option: &str, value: &str| {
            let out = Command::new(AGORA)
                .args(cmd)
                .args([option, value])
                .current_dir(&s.home)
                .env("AGORA_HOME", &s.home)
                .env("AGORA_LANG", lang)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(1), "{out:?}");
            assert!(out.stdout.is_empty());
            String::from_utf8(out.stderr).unwrap()
        };
        for cmd in [&["agent", "start", "shell"][..], &["project", "init"]] {
            for (path, code) in [
                ("gone", "project.not_found"),
                ("a file", "protocol.invalid_message"),
            ] {
                let err = run(cmd, "--cwd", path);
                assert!(
                    err.contains(code) && err.contains(path) && err.contains("--cwd"),
                    "{err}"
                );
                assert!(
                    !err.contains("--project") && !err.contains("directory.path"),
                    "{err}"
                );
            }
        }
        let err = run(&["agent", "start", "shell"], "--project", "gone");
        assert!(
            err.contains("project.not_found") && err.contains("--project"),
            "{err}"
        );
    }
    assert_eq!(std::fs::read(s.home.join("a file")).unwrap(), b"keep");
    assert!(!s.home.join("gone").exists());
}

#[test]
fn a_registered_project_name_wins_over_same_named_folders_in_both_processes() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let s = setup("project-name");
    let caller = s.home.join("caller");
    let caller_demo = caller.join("demo");
    std::fs::create_dir_all(&caller_demo).unwrap();
    let _node = start_node_at(&s, &caller);
    for (option, value, expected) in [
        ("--project", "demo", s.repo.as_path()),
        ("--cwd", "demo", caller_demo.as_path()),
    ] {
        let out = Command::new(AGORA)
            .args(["agent", "start", "shell", option, value])
            .current_dir(&caller)
            .env("AGORA_HOME", &s.home)
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8(out.stdout).unwrap();
        let cwd = stdout.trim().rsplit(" in ").next().unwrap();
        assert_eq!(
            std::fs::canonicalize(cwd).unwrap(),
            std::fs::canonicalize(expected).unwrap()
        );
    }
}

/// ADR-0082: where the node confines agents on Linux, the control socket needs its token; `agora` reads it itself, so the commands and
/// their output are the same, and `agora node stdio` (the bridge a remote hub uses over ssh) carries a connection that is already
/// proved.
#[test]
fn with_a_confining_node_the_cli_reads_the_control_token_itself() {
    if !shell_agents_supported()
        || !agora_platform::CONTROL_TOKEN_REQUIRED
        || !agora_platform::sandbox_supported()
    {
        return;
    }
    // A folder agents are not granted (the system temp folder is writable to them, and the node refuses to start one then), short
    // enough for the node's sockets in a deep checkout (#1040). Declared before the node, so it is removed after the node ends.
    let dir = short_socket::SocketDir::new(
        &Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("agora-cli-{}-token", std::process::id())),
        "cli-token",
    );
    let s = setup_at(dir.path().to_path_buf());
    std::fs::create_dir_all(s.home.join("data")).unwrap();
    std::fs::write(s.home.join("data/policy"), "sandbox = worktree\n").unwrap();
    let _node = start_node(&s);
    let token = s.home.join("control.token");
    let end = Instant::now() + Duration::from_secs(20);
    while !token.exists() {
        assert!(Instant::now() < end, "no control token");
        std::thread::sleep(Duration::from_millis(50));
    }
    let (code, out, err) = cli(&s, &["agent", "list"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("No agents on this machine."), "{out}");

    // Without the file the client has nothing to present: refused, said in words.
    let hidden = s.home.join("hidden.token");
    std::fs::rename(&token, &hidden).unwrap();
    let (code, _, err) = cli(&s, &["agent", "list"]);
    assert_eq!(code, 1);
    assert!(err.contains("control token"), "{err}");
    std::fs::rename(&hidden, &token).unwrap();

    // The stdio bridge: one request frame in, its answer out.
    let mut bridge = Command::new(AGORA)
        .args(["node", "stdio"])
        .env("AGORA_HOME", &s.home)
        .envs(login_stand_in::env())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let req = agora_protocol::v1::CommandRequest {
        request_id: "1".into(),
        command: Some(agora_protocol::v1::command_request::Command::AgentList(
            agora_protocol::v1::AgentList::default(),
        )),
        ..Default::default()
    };
    let bytes = agora_protocol::Frame {
        stream_id: agora_protocol::frame::STREAM_COMMANDS,
        kind: 0,
        seq: None,
        payload: prost::Message::encode_to_vec(&req),
    }
    .encode(agora_protocol::frame::DEFAULT_MAX_PAYLOAD)
    .unwrap();
    bridge.stdin.as_mut().unwrap().write_all(&bytes).unwrap();
    let mut dec = agora_protocol::Decoder::new(agora_protocol::frame::DEFAULT_MAX_PAYLOAD);
    let mut out = bridge.stdout.take().unwrap();
    let mut buf = [0u8; 4096];
    let frame = loop {
        let n = out.read(&mut buf).unwrap();
        assert!(n > 0, "the bridge closed");
        dec.push(&buf[..n]);
        if let Some(f) = dec.next_frame().unwrap() {
            break f;
        }
    };
    let resp =
        <agora_protocol::v1::CommandResponse as prost::Message>::decode(frame.payload.as_slice())
            .unwrap();
    assert!(
        matches!(
            resp.result,
            Some(agora_protocol::v1::command_response::Result::Ok(_))
        ),
        "{resp:?}"
    );
    let _ = bridge.kill();
    let _ = bridge.wait();
}

/// `agora agent explain` names a manifests-folder file the node would skip (so the report is of the built-in kind, not the file
/// being fixed), and a reader that goes away early (`| head`) does not make it panic.
#[test]
fn agent_explain_names_a_skipped_manifest_and_survives_a_closed_pipe() {
    let dir = std::env::temp_dir().join(format!("agora-cli-explain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("codex.toml"),
        "kind = \"codex\"\nthis is not toml\n",
    )
    .unwrap();
    let screen = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../manifests/agents/fixtures/codex/permission.screen");
    let run = |stdout: Stdio| {
        Command::new(AGORA)
            .env("AGORA_LANG", "en")
            .args(["agent", "explain", "codex", "--file"])
            .arg(&screen)
            .arg("--manifests")
            .arg(&dir)
            .stdout(stdout)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let out = run(Stdio::piped()).wait_with_output().unwrap();
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(
        stderr.contains("Skipped the manifest file") && stderr.contains("codex.toml"),
        "{stderr}"
    );
    assert!(
        stdout.lines().next().unwrap().contains("built in"),
        "{stdout}"
    );
    // The reading end is closed before the report is written.
    let mut child = run(Stdio::piped());
    drop(child.stdout.take());
    let status = child.wait().unwrap();
    assert!(status.success(), "{status:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A test's folder, removed when the test ends (before, every run left `agora-cli-explain-audit-*` folders in the temp folder). Bind it before what is
/// started or opened in it, so that has ended by then.
struct Tmp(std::path::PathBuf);

impl std::ops::Deref for Tmp {
    type Target = std::path::PathBuf;
    fn deref(&self) -> &std::path::PathBuf {
        &self.0
    }
}

impl AsRef<std::path::Path> for Tmp {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl AsRef<std::ffi::OsStr> for Tmp {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.0.as_os_str()
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn explain_audit_dir(name: &str) -> Tmp {
    let dir = std::env::temp_dir().join(format!(
        "agora-cli-explain-audit-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Tmp(dir)
}

fn explain_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../manifests/agents/fixtures/codex/permission.screen")
}

fn explain_run(dir: &Path, kind: &str, screen: &Path, extra: &[&str]) -> std::process::Output {
    Command::new(AGORA)
        .env("AGORA_LANG", "en")
        .args(["agent", "explain", kind])
        .args(extra)
        .arg("--file")
        .arg(screen)
        .arg("--manifests")
        .arg(dir)
        .output()
        .unwrap()
}

#[test]
fn proof_f440_explain_size_is_unsigned_decimal_syntax() {
    let dir = explain_audit_dir("f440");
    let screen = explain_fixture();
    let control = explain_run(&dir, "codex", &screen, &["--size", "24x20"]);
    assert!(control.status.success());
    println!("CONTROL OK");
    let actual = explain_run(&dir, "codex", &screen, &["--size", "+24x20"]);
    println!("EXPECTED: exit 2 for a signed size component");
    println!("ACTUAL: {:?}", actual.status.code());
    if actual.status.code() == Some(2) {
        println!("PROBLEM NOT REPRODUCED");
    } else {
        println!("PROBLEM CONFIRMED");
    }
    assert_eq!(actual.status.code(), Some(2));
}

#[test]
fn proof_f441_malformed_size_annotation_does_not_fall_back_to_default() {
    let dir = explain_audit_dir("f441");
    let control = explain_run(&dir, "codex", &explain_fixture(), &[]);
    assert!(control.status.success());
    println!("CONTROL OK");
    let screen = dir.join("capture@0x0.screen");
    std::fs::copy(explain_fixture(), &screen).unwrap();
    let actual = explain_run(&dir, "codex", &screen, &[]);
    println!("EXPECTED: exit 2 for a malformed filename size annotation");
    println!("ACTUAL: {:?}", actual.status.code());
    if actual.status.code() == Some(2) {
        println!("PROBLEM NOT REPRODUCED");
    } else {
        println!("PROBLEM CONFIRMED");
    }
    assert_eq!(actual.status.code(), Some(2));
}

#[test]
fn proof_f442_explain_rejects_extra_positional_arguments() {
    let dir = explain_audit_dir("f442");
    let control = explain_run(&dir, "codex", &explain_fixture(), &[]);
    assert!(control.status.success());
    println!("CONTROL OK");
    let actual = explain_run(&dir, "codex", &explain_fixture(), &["extra"]);
    println!("EXPECTED: exit 2 for an extra positional argument");
    println!("ACTUAL: {:?}", actual.status.code());
    if actual.status.code() == Some(2) {
        println!("PROBLEM NOT REPRODUCED");
    } else {
        println!("PROBLEM CONFIRMED");
    }
    assert_eq!(actual.status.code(), Some(2));
}

#[test]
fn proof_f443_explain_escapes_hidden_screen_text() {
    let dir = explain_audit_dir("f443");
    std::fs::write(
        dir.join("audit-explain.toml"),
        "kind = \"audit-explain\"\ndisplay_name = \"Audit\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"audit\"]\n[[rules]]\nid = \"title\"\nstate = \"idle\"\npriority = 1\nregion = \"title\"\ncontains = \"safe\"\n",
    )
    .unwrap();
    let control_screen = dir.join("control.screen");
    std::fs::write(&control_screen, b"\x1b]0;safe title\x07").unwrap();
    let control = explain_run(&dir, "audit-explain", &control_screen, &[]);
    assert!(control.status.success());
    assert!(String::from_utf8_lossy(&control.stdout).contains("safe title"));
    println!("CONTROL OK");

    let screen = dir.join("hidden.screen");
    std::fs::write(&screen, "\x1b]0;safe\u{202e}evil\u{200b}\x07").unwrap();
    let actual = explain_run(&dir, "audit-explain", &screen, &[]);
    let stdout = String::from_utf8_lossy(&actual.stdout);
    let exposed = stdout.contains(['\u{202e}', '\u{200b}']);
    println!("EXPECTED: no raw bidi or zero-width characters in stdout");
    println!("ACTUAL: raw hidden characters exposed = {exposed}");
    if exposed {
        println!("PROBLEM CONFIRMED");
    } else {
        println!("PROBLEM NOT REPRODUCED");
    }
    assert!(!exposed, "{stdout:?}");
}

#[test]
fn proof_f444_explain_escapes_manifest_diagnostic_paths() {
    let dir = explain_audit_dir("f444");
    std::fs::write(dir.join("regular-bad.toml"), "not toml").unwrap();
    let control = explain_run(&dir, "codex", &explain_fixture(), &[]);
    assert!(String::from_utf8_lossy(&control.stderr).contains("regular-bad.toml"));
    println!("CONTROL OK");

    let bad_name = "bad\x1b[2J.toml";
    // Windows refuses a file name with a control character: there is no such path to show.
    if std::fs::write(dir.join(bad_name), "not toml").is_err() {
        return;
    }
    let actual = explain_run(&dir, "codex", &explain_fixture(), &[]);
    let stderr = String::from_utf8_lossy(&actual.stderr);
    let exposed = stderr.contains('\x1b');
    println!("EXPECTED: no raw terminal escape in stderr diagnostics");
    println!("ACTUAL: raw escape exposed = {exposed}");
    if exposed {
        println!("PROBLEM CONFIRMED");
    } else {
        println!("PROBLEM NOT REPRODUCED");
    }
    assert!(!exposed, "{stderr:?}");
}

fn write_explain_audit_manifest(dir: &Path) {
    std::fs::write(
        dir.join("audit-explain.toml"),
        "kind = \"audit-explain\"\ndisplay_name = \"Audit\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"audit\"]\n[[rules]]\nid = \"title\"\nstate = \"idle\"\npriority = 1\nregion = \"title\"\ncontains = \"safe\"\n",
    )
    .unwrap();
}

#[test]
fn verify_f440_size_components_across_sign_case_and_numeric_boundaries() {
    let dir = explain_audit_dir("verify-f440");
    let screen = explain_fixture();
    for bad in ["+2x2", "2x+2", "-24X20"] {
        let out = explain_run(&dir, "codex", &screen, &["--size", bad]);
        assert_eq!(out.status.code(), Some(2), "{bad}");
    }
    for good in ["2x2", "1000X1000", "002x020"] {
        let out = explain_run(&dir, "codex", &screen, &["--size", good]);
        assert!(out.status.success(), "{good}: {:?}", out.status);
    }
    println!("FIX VERIFIED: F440 size components are unsigned decimal and bounded");
}

#[test]
fn verify_f441_filename_annotations_across_range_syntax_and_absence() {
    let dir = explain_audit_dir("verify-f441");
    for name in [
        "capture@1x20.screen",
        "capture@20x1001.screen",
        "capture@20-by-40.screen",
    ] {
        let screen = dir.join(name);
        std::fs::copy(explain_fixture(), &screen).unwrap();
        let out = explain_run(&dir, "codex", &screen, &[]);
        assert_eq!(out.status.code(), Some(2), "{name}");
    }
    for name in ["capture.screen", "capture@24x20.screen"] {
        let screen = dir.join(name);
        std::fs::copy(explain_fixture(), &screen).unwrap();
        let out = explain_run(&dir, "codex", &screen, &[]);
        assert!(out.status.success(), "{name}: {:?}", out.status);
    }
    println!("FIX VERIFIED: F441 malformed filename size annotations never fall back");
}

#[test]
fn verify_f442_positional_arity_across_one_two_and_flag_like_extras() {
    let dir = explain_audit_dir("verify-f442");
    let screen = explain_fixture();
    for extras in [
        vec!["extra"],
        vec!["extra", "again"],
        vec!["-not-an-option"],
    ] {
        let out = explain_run(&dir, "codex", &screen, &extras);
        assert_eq!(out.status.code(), Some(2), "{extras:?}");
    }
    assert!(explain_run(&dir, "codex", &screen, &[]).status.success());
    println!("FIX VERIFIED: F442 explain accepts exactly one positional KIND");
}

#[test]
fn verify_f443_hidden_screen_text_across_bidi_zero_width_and_fillers() {
    let dir = explain_audit_dir("verify-f443");
    write_explain_audit_manifest(&dir);
    let screen = dir.join("hidden.screen");
    let hidden = ['\u{202e}', '\u{2066}', '\u{200b}', '\u{2800}', '\u{fe0f}'];
    let title = format!(
        "\x1b]0;safe{}a{}b{}c{}d{}e\x07",
        hidden[0], hidden[1], hidden[2], hidden[3], hidden[4]
    );
    std::fs::write(&screen, title).unwrap();
    let out = explain_run(&dir, "audit-explain", &screen, &[]);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for c in hidden {
        assert!(!stdout.contains(c), "U+{:04X}: {stdout:?}", u32::from(c));
    }
    assert!(stdout.matches('?').count() >= hidden.len(), "{stdout:?}");
    println!("FIX VERIFIED: F443 hidden captured-screen characters are made visible");
}

#[test]
fn verify_f444_diagnostics_escape_path_content_and_unknown_kind_text() {
    let dir = explain_audit_dir("verify-f444");
    // Windows refuses a file name with a control character; the content case below still runs there.
    let _ = std::fs::write(dir.join("bad\x1b[2J.toml"), "not toml");
    std::fs::write(dir.join("content.toml"), "bad\x1b[2J toml").unwrap();
    let path_and_content = explain_run(&dir, "codex", &explain_fixture(), &[]);
    let stderr = String::from_utf8_lossy(&path_and_content.stderr);
    assert!(!stderr.contains('\x1b'), "{stderr:?}");
    assert!(stderr.contains("\\u{1b}"), "{stderr:?}");

    let kind = "unknown\u{202e}kind";
    let unknown = explain_run(&dir, kind, &explain_fixture(), &[]);
    let stderr = String::from_utf8_lossy(&unknown.stderr);
    assert!(!stderr.contains('\u{202e}'), "{stderr:?}");
    assert!(stderr.contains("\\u{202e}"), "{stderr:?}");
    println!("FIX VERIFIED: F444 terminal-active diagnostic parameters are escaped");
}

#[test]
fn proof_f445_explain_unknown_kind_cannot_inject_diagnostic_lines() {
    let dir = explain_audit_dir("f445");
    let control = explain_run(&dir, "ordinary-unknown", &explain_fixture(), &[]);
    assert_eq!(control.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&control.stderr).contains("ordinary-unknown"));
    println!("CONTROL OK");

    let actual = explain_run(&dir, "unknown\nFORGED DIAGNOSTIC", &explain_fixture(), &[]);
    let stderr = String::from_utf8_lossy(&actual.stderr);
    let injected = stderr
        .lines()
        .any(|line| line.starts_with("FORGED DIAGNOSTIC"));
    println!("EXPECTED: an unknown kind cannot start a forged diagnostic line");
    println!("ACTUAL: forged diagnostic line exposed = {injected}");
    if injected {
        println!("PROBLEM CONFIRMED");
    } else {
        println!("PROBLEM NOT REPRODUCED");
    }
    assert!(!injected, "{stderr:?}");
}

#[test]
fn proof_f446_explain_rule_ids_cannot_emit_terminal_controls() {
    let dir = explain_audit_dir("f446");
    std::fs::write(
        dir.join("audit-explain.toml"),
        "kind = \"audit-explain\"\ndisplay_name = \"Audit\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"audit\"]\n[[rules]]\nid = \"ordinary-id\"\nstate = \"idle\"\npriority = 1\nregion = \"title\"\ncontains = \"safe\"\n",
    )
    .unwrap();
    let control = explain_run(&dir, "audit-explain", &explain_fixture(), &[]);
    assert!(control.status.success());
    assert!(String::from_utf8_lossy(&control.stdout).contains("ordinary-id"));
    println!("CONTROL OK");

    std::fs::write(
        dir.join("audit-explain.toml"),
        "kind = \"audit-explain\"\ndisplay_name = \"Audit\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"audit\"]\n[[rules]]\nid = \"clear\\u001B[2J\"\nstate = \"idle\"\npriority = 1\nregion = \"title\"\ncontains = \"safe\"\n",
    )
    .unwrap();
    let actual = explain_run(&dir, "audit-explain", &explain_fixture(), &[]);
    let stdout = String::from_utf8_lossy(&actual.stdout);
    let exposed = stdout.contains('\x1b');
    println!("EXPECTED: rule ids cannot emit raw terminal controls");
    println!("ACTUAL: raw terminal escape exposed = {exposed}");
    if exposed {
        println!("PROBLEM CONFIRMED");
    } else {
        println!("PROBLEM NOT REPRODUCED");
    }
    assert!(!exposed, "{stdout:?}");
}

#[test]
fn verify_f445_inline_diagnostics_escape_line_column_and_return_controls() {
    let dir = explain_audit_dir("verify-f445");
    for (kind, escaped) in [
        ("bad\nforged", "bad\\u{a}forged"),
        ("bad\tshift", "bad\\u{9}shift"),
        ("bad\rreplace", "bad\\u{d}replace"),
    ] {
        let out = explain_run(&dir, kind, &explain_fixture(), &[]);
        assert_eq!(out.status.code(), Some(1), "{kind:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(escaped), "{stderr:?}");
        assert!(!stderr.contains(kind), "{stderr:?}");
    }
    println!("FIX VERIFIED: F445 inline diagnostics cannot inject lines or columns");
}

#[test]
fn verify_f446_rule_ids_escape_controls_hidden_text_and_line_breaks() {
    let dir = explain_audit_dir("verify-f446");
    std::fs::write(
        dir.join("audit-explain.toml"),
        "kind = \"audit-explain\"\ndisplay_name = \"Audit\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"audit\"]\n[[rules]]\nid = \"esc\\u001B-tab\\t-line\\n-bidi\\u202E\"\nstate = \"idle\"\npriority = 1\nregion = \"title\"\ncontains = \"safe\"\n",
    )
    .unwrap();
    let screen = dir.join("safe.screen");
    std::fs::write(&screen, b"\x1b]0;safe\x07").unwrap();
    let out = explain_run(&dir, "audit-explain", &screen, &[]);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains(['\x1b', '\t', '\u{202e}']), "{stdout:?}");
    assert!(!stdout.contains("\n-bidi"), "{stdout:?}");
    for escaped in ["\\u{1b}", "\\u{9}", "\\u{a}", "\\u{202e}"] {
        assert!(stdout.contains(escaped), "{escaped}: {stdout:?}");
    }
    println!("FIX VERIFIED: F446 rule ids are inert in checks and decisions");
}

/// ADR-0064: `agora workspaces` lists the worktree the node made for an agent, and `agora workspaces clean` removes it once the agent
/// ended, never while it runs and never with work in it.
#[test]
fn workspaces_are_listed_and_cleaned_once_their_agent_ended() {
    if !shell_agents_supported() {
        return;
    }
    let s = setup("workspaces");
    let (code, out, err) = cli(&s, &["workspaces"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains("no workspaces"), "{out}");
    let _node = start_node(&s);
    let (code, out, err) = cli(
        &s,
        &["agent", "start", "shell", "--project", "demo", "--worktree"],
    );
    assert_eq!(code, 0, "stderr: {err}");
    let worktree = PathBuf::from(out.trim().rsplit(" in ").next().unwrap());
    let state = |s: &Setup| {
        let (code, out, err) = cli(s, &["workspaces"]);
        assert_eq!(code, 0, "stderr: {err}");
        out.lines()
            .next()
            .unwrap()
            .split('\t')
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(state(&s)[1], "in-use");
    let (code, out, _) = cli(&s, &["workspaces", "clean"]);
    assert_eq!(code, 0);
    assert!(!out.contains("Removed"), "{out}");
    assert!(worktree.is_dir());

    let (code, _, err) = cli(&s, &["agent", "stop", "agent-1"]);
    assert_eq!(code, 0, "stderr: {err}");
    let end = Instant::now() + Duration::from_secs(30);
    while state(&s)[1] == "in-use" {
        assert!(Instant::now() < end, "the agent never ended in the ledger");
        std::thread::sleep(Duration::from_millis(100));
    }
    // In its grace period for the node; a person removes it at once.
    assert_eq!(state(&s)[1], "waiting");
    std::fs::write(worktree.join("notes.txt"), "mine").unwrap();
    let (code, out, _) = cli(&s, &["workspaces", "clean"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("it has uncommitted changes or files Git may skip when checking for changes"),
        "{out}"
    );
    assert_eq!(state(&s)[2], "changes");
    std::fs::remove_file(worktree.join("notes.txt")).unwrap();
    let (code, out, _) = cli(&s, &["workspaces", "clean", "--dry-run"]);
    assert_eq!(code, 0);
    assert!(out.contains("Would remove workspace"), "{out}");
    assert!(worktree.is_dir());
    let (code, out, _) = cli(&s, &["workspaces", "clean", "--older-than", "7d"]);
    assert_eq!(code, 0);
    assert!(!out.contains("Removed"), "{out}");
    let (code, out, _) = cli(&s, &["workspaces", "clean"]);
    assert_eq!(code, 0);
    assert!(out.contains("Removed workspace"), "{out}");
    assert!(!worktree.exists());
    assert!(s.repo.join("README.md").is_file());
    let (code, _, _) = cli(&s, &["workspaces", "clean", "--older-than", "soon"]);
    assert_eq!(code, 2);
}

/// ADR-0086 Amendment B: `agora hub audit verify` says the audit chain is whole and its last link; with a link seen before, whether it is
/// still on the chain; and finds an edit made without the chain (exit 1). Read only: the file is not brought up to date by it.
#[test]
fn hub_audit_verify_checks_the_chain_and_a_head_seen_before() {
    let root = std::env::temp_dir().join(format!("agora-auditchain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let hub = root.join("hub");
    std::fs::create_dir_all(&hub).unwrap();
    let run = |args: &[&str]| {
        let mut all = vec!["hub", "audit", "verify"];
        all.extend_from_slice(args);
        all.extend_from_slice(&["--hub-dir", hub.to_str().unwrap()]);
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_agora"))
            .args(&all)
            .env("AGORA_HOME", root.join("home"))
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .output()
            .unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned()
                + &String::from_utf8_lossy(&out.stderr),
        )
    };
    assert_eq!(run(&[]).0, Some(3), "no database: nothing could be read");
    {
        let store = agora_hub::store::SqliteStore::open(&hub.join("hub.db")).unwrap();
        let a = agora_hub::audit::Audit::new(&store);
        let id = a.record(1, "owner", "AgentStop", "n1", "sent").unwrap();
        a.finish(id, "ok").unwrap();
    }
    let (code, text) = run(&[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("The audit chain is whole: 2 links"), "{text}");
    let head = text
        .split_whitespace()
        .find(|w| w.starts_with("2:") && w.len() > 60)
        .unwrap()
        .trim_end_matches('.')
        .to_string();
    let (code, text) = run(&[&head]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("still holds"), "{text}");
    assert_eq!(run(&[&format!("2:{}", "0".repeat(64))]).0, Some(1));
    assert_eq!(run(&["2:zz"]).0, Some(2));
    // A row written without a link (an older Agora, or a forgery) fails the check with its id, unless allowed during an update; once
    // the hub adopts it, it is listed as adopted every time.
    {
        let conn = rusqlite::Connection::open(hub.join("hub.db")).unwrap();
        conn.execute_batch("INSERT INTO audit (at_ms, who, session, action, node, outcome) VALUES (5, 'owner', '', 'AgentList', 'n1', 'ok');")
            .unwrap();
    }
    let (code, text) = run(&[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("1 rows at the end have no link: 2."),
        "{text}"
    );
    assert_eq!(run(&["--allow-unlinked"]).0, Some(0));
    {
        let store = agora_hub::store::SqliteStore::open(&hub.join("hub.db")).unwrap();
        assert_eq!(store.link_late_audit().unwrap(), 1);
    }
    let (code, text) = run(&[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains("adopted into the chain late") && text.contains(": 2."),
        "{text}"
    );
    // An edit made without the chain: the guard taken off, a row changed.
    {
        let conn = rusqlite::Connection::open(hub.join("hub.db")).unwrap();
        conn.execute_batch(
            "DROP TRIGGER audit_only_the_outcome; UPDATE audit SET who = 'mallory' WHERE id = 1;",
        )
        .unwrap();
    }
    let (code, text) = run(&[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("broken at link 1"), "{text}");
    // F2413: the trail's table removed is a break (exit 1), not a file that could not be read (exit 3).
    {
        let conn = rusqlite::Connection::open(hub.join("hub.db")).unwrap();
        conn.execute_batch("DROP TRIGGER audit_no_delete; DROP TABLE audit;")
            .unwrap();
    }
    let (code, text) = run(&[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("The audit trail was removed or changed"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// t-2417: `agora hub task-review enable` refuses a folder identity: that board is kept on one machine and its Review is set in that
/// machine's node policy, so the hub's setting would say "enabled" and change nothing. It points to the policy line and leaves the hub's
/// folder alone; a project id that can be shared is still accepted.
#[test]
fn hub_task_review_enable_refuses_a_board_kept_on_one_machine() {
    let root = std::env::temp_dir().join(format!("agora-taskreview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let hub = root.join("hub");
    std::fs::create_dir_all(&hub).unwrap();
    let run = |project: &str| {
        let out = Command::new(AGORA)
            .args(["hub", "task-review", "enable", project, "--hub-dir"])
            .arg(&hub)
            .env("AGORA_HOME", root.join("home"))
            .envs(login_stand_in::env())
            .env("AGORA_LANG", "en")
            .output()
            .unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let folder = "folder:white:C:\\work\\proj";
    let (code, out, err) = run(folder);
    assert_eq!(code, Some(1), "{out}{err}");
    assert!(out.is_empty(), "{out}");
    assert!(
        err.contains("is a board kept on one machine")
            && err.contains(&format!("board.local_review = {folder}")),
        "{err}"
    );
    assert!(
        !hub.join("hub.db").exists(),
        "nothing written for a refusal"
    );
    let (code, out, err) = run("id:0123abcd-0123-4567-89ab-0123456789ab");
    assert_eq!(code, Some(0), "{out}{err}");
    assert!(
        out.contains(
            "Review will be used for the shared board of id:0123abcd-0123-4567-89ab-0123456789ab"
        ),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// ADR-0041 Amendment B, A2 (t-3740): `agora node typing ask|free|status` rewrites only the `signed_commands` line of the node's policy
/// file, and a running node takes the change with no restart (one log line a change). A pattern that covers typing and more, and a
/// machine with a device limited to projects, are refused with the file left as it was.
#[test]
fn typing_asks_or_never_asks_on_this_machine_with_no_restart() {
    let s = setup("typing");
    let data = s.home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let policy = data.join("policy");
    let d = data.to_str().unwrap();
    std::fs::write(
        &policy,
        "# mine\nmesh.remote = true\nsigned_commands = agent.start, terminal.input, agent.prompt\n",
    )
    .unwrap();
    let (code, out, err) = cli(&s, &["node", "typing", "status", "--data", d]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("asks each time"), "{out}");
    // A running node follows the line.
    let stderr = s.home.join("node.stderr");
    let node = supported().then(|| {
        let node = NodeProc(
            Command::new(AGORA)
                .current_dir(&s.home)
                .args(["node", "run", "--project"])
                .arg(&s.repo)
                .env("AGORA_HOME", &s.home)
                .envs(login_stand_in::env())
                .stdout(Stdio::null())
                .stderr(std::fs::File::create(&stderr).unwrap())
                .spawn()
                .expect("start node"),
        );
        let end = Instant::now() + Duration::from_secs(60);
        while agora_platform::local_connect(&s.home.join("node.sock")).is_err() {
            assert!(Instant::now() < end, "node did not create its socket");
            std::thread::sleep(Duration::from_millis(50));
        }
        node
    });
    let (code, out, err) = cli(&s, &["node", "typing", "free", "--data", d]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("never asks") && out.contains("no restart"),
        "{out}"
    );
    assert_eq!(
        std::fs::read_to_string(&policy).unwrap(),
        "# mine\nmesh.remote = true\nsigned_commands = agent.start\n"
    );
    if node.is_some() {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let log = std::fs::read_to_string(&stderr).unwrap_or_default();
            if log.contains("policy: signed_commands changed, gated now: [agent.start]") {
                break;
            }
            assert!(
                Instant::now() < end,
                "the node did not take the change: {log}"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let (code, out, _) = cli(&s, &["node", "typing", "ask", "--data", d]);
    assert_eq!(code, 0);
    assert!(out.contains("asks each time"), "{out}");
    assert_eq!(
        std::fs::read_to_string(&policy).unwrap(),
        "# mine\nmesh.remote = true\nsigned_commands = agent.start, terminal.input\n"
    );
    if node.is_some() {
        let end = Instant::now() + Duration::from_secs(30);
        let gated =
            "gated now: [agent.start, terminal.input, agent.prompt, task.dispatch, agent.attach]";
        loop {
            let log = std::fs::read_to_string(&stderr).unwrap_or_default();
            if log.contains(gated) {
                break;
            }
            assert!(
                Instant::now() < end,
                "the node did not take the change: {log}"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    drop(node);
    // Refused, the file unchanged: a covering pattern, named; a device limited to projects.
    for (text, said) in [
        ("signed_commands = terminal.*, files.write\n", "terminal.*"),
        (
            "device.phone.projects = web\nsigned_commands = files.write\n",
            "limited to some projects",
        ),
    ] {
        std::fs::write(&policy, text).unwrap();
        let (code, _, err) = cli(&s, &["node", "typing", "free", "--data", d]);
        assert_eq!(code, 1, "{text}: {err}");
        assert!(err.contains(said), "{err}");
        assert_eq!(std::fs::read_to_string(&policy).unwrap(), text);
    }
    let (code, _, err) = cli(&s, &["node", "typing", "sometimes", "--data", d]);
    assert_eq!(code, 2, "{err}");
}

/// The step after t-3740: `agora node typing` says why typing asks when the policy's `signed_commands` line cannot be read (the node then
/// gates everything that changes something) and refuses `free` until the line is fixed; a policy file it cannot read is left as it is,
/// saying what the node does meanwhile; and a policy file with a second name is never written through (agora-ac's N3). Each refusal
/// leaves the file byte for byte.
#[test]
fn typing_says_why_it_asks_and_leaves_a_policy_it_must_not_write() {
    let s = setup("typing-unread");
    let data = s.home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let policy = data.join("policy");
    let d = data.to_str().unwrap();

    let broken = "mesh.remote = true\nsigned_commands terminal.input\n";
    std::fs::write(&policy, broken).unwrap();
    let (code, out, err) = cli(&s, &["node", "typing", "status", "--data", d]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("cannot be read"), "{out}");
    assert!(out.contains("everything"), "{out}");
    let (code, _, err) = cli(&s, &["node", "typing", "free", "--data", d]);
    assert_eq!(code, 1);
    assert!(err.contains("cannot be read"), "{err}");
    assert_eq!(std::fs::read_to_string(&policy).unwrap(), broken);
    // A value the node cannot take (agora-ac's F1) is the same: spaces between the commands match nothing.
    let spaced = "signed_commands = terminal.input files.write\n";
    std::fs::write(&policy, spaced).unwrap();
    let (code, out, err) = cli(&s, &["node", "typing", "status", "--data", d]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("cannot be read"), "{out}");
    let (code, _, err) = cli(&s, &["node", "typing", "free", "--data", d]);
    assert_eq!(code, 1);
    assert!(err.contains("cannot be read"), "{err}");
    assert_eq!(std::fs::read_to_string(&policy).unwrap(), spaced);

    // A file the CLI cannot read (a folder in its place): left as it is, and the sentence says what the node does meanwhile.
    std::fs::remove_file(&policy).unwrap();
    std::fs::create_dir(&policy).unwrap();
    let (code, _, err) = cli(&s, &["node", "typing", "status", "--data", d]);
    assert_eq!(code, 1);
    assert!(err.contains("cannot be read"), "{err}");
    assert!(err.contains("every command"), "{err}");
    std::fs::remove_dir(&policy).unwrap();

    // N3: a policy file with a second name is not written through; both names keep their text.
    let kept = "signed_commands = terminal.input\n";
    let other = s.home.join("elsewhere");
    std::fs::write(&other, kept).unwrap();
    std::fs::hard_link(&other, &policy).unwrap();
    let (code, _, err) = cli(&s, &["node", "typing", "free", "--data", d]);
    assert_eq!(code, 1);
    assert!(err.contains("second name"), "{err}");
    assert_eq!(std::fs::read_to_string(&policy).unwrap(), kept);
    assert_eq!(std::fs::read_to_string(&other).unwrap(), kept);
    let _ = std::fs::remove_dir_all(&s.home);
}

/// t-5244 F2572: a program's control strings never reach the person's terminal, whichever client attaches (the rule of t-832 F2250,
/// docs/ux/terminal-fidelity.md). `agora terminal attach` wrote the program's output as it came: a clipboard write (OSC 52), a window
/// title (OSC 0) and a link (OSC 8), here printed by the agent's shell, reached the person's own terminal. Text and CSI still pass.
#[test]
fn attach_keeps_a_programs_control_strings_from_the_users_terminal() {
    if !shell_agents_supported() {
        return;
    }
    let s = setup("attach-strings");
    let _node = start_node(&s);
    let (code, _, err) = cli(&s, &["agent", "start", "shell", "--project", "demo"]);
    assert_eq!(code, 0, "stderr: {err}");
    let seen = attach_session(
        &s,
        concat!(
            "printf '\\033[31mred\\033[0m \\033]52;c;aGk=\\007\\033]0;TITLE-X\\007",
            "\\033]8;;https://evil.test/\\033\\\\LINK\\033]8;;\\033\\\\ ",
            "\\033P+q544e\\033\\\\ \\302\\235 2;C1-TITLE\\302\\234 done-%d\\n' $((6*7))\r"
        )
        .as_bytes(),
        "done-42",
    );
    let has = |needle: &[u8]| seen.windows(needle.len()).any(|w| w == needle);
    // Control: text and CSI still reach the person's terminal. Each is looked for on its own: Windows' ConPTY repaints the line, so the
    // colour and the text may be split by a line break and the reset moved (`\e[31m\r\nred \e[mLINK`).
    let tail = seen.len().saturating_sub(4000);
    assert!(
        has(b"\x1b[31m") && has(b"red") && has(b"LINK"),
        "the last 4,000 bytes: {}",
        shown(&seen[tail..], 4000)
    );
    println!("CONTROL OK");
    let leaked: Vec<&str> = [
        ("OSC 52", &b"\x1b]52;"[..]),
        ("OSC 0", b"\x1b]0;TITLE-X"),
        ("OSC 8", b"\x1b]8;;https://evil.test/"),
        ("DCS", b"\x1bP+q"),
        ("C1 OSC", "\u{9d}2;C1-TITLE".as_bytes()),
    ]
    .iter()
    .filter(|(_, b)| has(b))
    .map(|(n, _)| *n)
    .collect();
    println!("EXPECTED: no control string reaches the user's terminal");
    println!("ACTUAL:   {leaked:?} reached it");
    println!(
        "{}",
        if leaked.is_empty() {
            "PROBLEM NOT REPRODUCED"
        } else {
            "PROBLEM CONFIRMED"
        }
    );
    assert!(leaked.is_empty(), "{leaked:?}: {}", shown(&seen, 4000));
}

#[test]
fn untrust_names_a_trust_file_that_cannot_be_read_in_the_languages_own_words() {
    // t-10555 named the file for the window; the command line still printed the node's English sentence, with the file's whole path,
    // inside "Could not trust that device".
    let home = std::env::temp_dir().join(format!("agora-untrust-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let key = format!("04{}", "ab".repeat(64));
    let run = |lang: &str, args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_agora"))
            .args(args)
            .env("AGORA_HOME", &home)
            .envs(login_stand_in::env())
            .env("AGORA_LANG", lang)
            .output()
            .unwrap()
    };
    assert!(run("en", &["node", "trust", "phone", &key])
        .status
        .success());
    assert!(run("en", &["node", "untrust", "phone"]).status.success());
    let revocations = home.join("data/device-revocations");
    assert!(revocations.exists(), "an untrust is remembered");
    {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .append(true)
            .open(&revocations)
            .unwrap()
            .write_all(b"\xff\xfe\n")
            .unwrap();
    }
    let before = std::fs::read(&revocations).unwrap();

    let out = run("en", &["node", "untrust", "tablet"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(
        err.contains("device-revocations") && err.contains("cannot be read whole"),
        "{err}"
    );
    assert!(
        !err.contains("Could not trust") && !err.contains("nothing was changed;"),
        "not the node's sentence: {err}"
    );
    // The node's log line (stderr too) names the path; the sentence the person is told does not.
    let said = err.lines().last().unwrap_or_default();
    assert!(
        said.contains("device-revocations") && !said.contains(home.to_str().unwrap()),
        "the file's name, never its path: {said}"
    );
    let tr = run("tr", &["node", "untrust", "tablet"]);
    let err = String::from_utf8_lossy(&tr.stderr);
    assert!(
        err.contains("device-revocations") && err.contains("bütün olarak okunamıyor"),
        "{err}"
    );
    // A bad id is said in the language's words too.
    let bad = run("en", &["node", "untrust", "bad id!"]);
    let err = String::from_utf8_lossy(&bad.stderr);
    assert_eq!(bad.status.code(), Some(1), "{err}");
    assert!(err.contains("only letters, digits"), "{err}");
    assert_eq!(
        std::fs::read(&revocations).unwrap(),
        before,
        "nothing was rewritten"
    );
    let _ = std::fs::remove_dir_all(&home);
}

/// A project folder that is not there stops nothing: the node starts, and names it once.
#[test]
fn a_node_starts_without_a_missing_project_folder_and_names_it_once() {
    for (lang, words) in [("en", "The project folder"), ("tr", "proje klasörü")] {
        let s = setup(&format!("missing-project-{lang}"));
        let gone = s.home.join("gone-project");
        let log = s.home.join("node-stderr");
        let mut node = NodeProc(
            Command::new(AGORA)
                .args(["node", "run", "--project"])
                .arg(&gone)
                .env("AGORA_HOME", &s.home)
                .env("AGORA_LANG", lang)
                .envs(login_stand_in::env())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(std::fs::File::create(&log).unwrap())
                .spawn()
                .unwrap(),
        );
        let said = || String::from_utf8_lossy(&std::fs::read(&log).unwrap()).into_owned();
        // The sentence for the person; the log has a line of its own about the folder.
        let named = || {
            said()
                .lines()
                .filter(|l| l.contains("gone-project") && l.contains(words))
                .count()
        };
        let until = Instant::now() + Duration::from_secs(60);
        while named() == 0 {
            assert!(Instant::now() < until, "{}", said());
            assert!(node.0.try_wait().unwrap().is_none(), "{}", said());
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(cli(&s, &["agent", "list"]).0 == 0, "{}", said());
        assert_eq!(named(), 1, "{}", said());
    }
}
