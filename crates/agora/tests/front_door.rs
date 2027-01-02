//! ADR-0062 rung 1: plain `agora` starts this machine's hub and node detached, enrolls the node with its own hub, and opens the
//! interface; killing the interface changes nothing for the hub, the node or the agents. The agent is `agora-fake-agent`, the home
//! a temporary folder, the hub port chosen by the OS (never the real `~/.agora` or a running hub).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/login_stand_in.rs"]
mod login_stand_in;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn agora(home: &Path, args: &[&str]) -> Command {
    if matches!(
        args,
        ["up", ..] | ["node", "run", ..] | ["supervise", "node", ..]
    ) || (args.is_empty() && home.join("machine.toml").exists())
    {
        fake_agent_bin::hide_installed_host(home, &home.join("manifests"));
    }
    let mut c = Command::new(AGORA);
    c.args(args)
        .env("AGORA_HOME", home)
        .envs(login_stand_in::env())
        .env("AGORA_LANG", "en")
        .stdin(Stdio::null());
    c
}

fn run(home: &Path, args: &[&str]) -> (i32, String, String) {
    let out: Output = agora(home, args).output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// What the roles wrote in `logs/`, for a failed start's message: the front door only names the log, which is gone once the test ends
/// (a Windows CI start, run on d9f36145, said only "did not start").
fn logs(home: &Path) -> String {
    let mut text = String::new();
    for role in ["node", "hub"] {
        if let Ok(t) = std::fs::read_to_string(home.join("logs").join(format!("{role}.log"))) {
            text.push_str(&format!("\n--- {role}.log ---\n{t}"));
        }
    }
    text
}

/// A short folder: the node's socket path must stay under ~100 bytes.
/// A test's folder, removed when the test ends (before, every run left `agfd-*` folders in the temp folder). Bind it before what is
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

fn tmp(name: &str) -> Tmp {
    let d = std::env::temp_dir().join(format!("agfd-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Tmp(d)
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
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn fake_agent() -> PathBuf {
    fake_agent_bin::path_buf()
}

/// Parallel copies scanning from the same port can both choose it before either hub starts.
fn loopback_listener() -> std::net::TcpListener {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap()
}

#[path = "support/ports.rs"]
mod ports;
use ports::free_port;

/// The first start only. Once a test has saved or signed its address, its later
/// fixed-address behavior is the feature under test and is not changed on a retry.
fn up_on_free_port(home: &Path, pick: impl FnMut() -> u16, mut prepare: impl FnMut(u16)) -> u16 {
    let ((), port) = ports::start_on_free_port("127.0.0.1", pick, |port| {
        prepare(port);
        let since = ports::StartLogs::new(home);
        let (code, out, err) = run(home, &[]);
        if code == 0 {
            Ok(())
        } else {
            let failure = format!("exit {code}: {out}{err}{}", since.read());
            let _ = run(home, &["down"]);
            Err(failure)
        }
    });
    port
}

fn up_at_saved_address(home: &Path, address: &str) -> (i32, String, String) {
    let address: std::net::SocketAddr = address.parse().unwrap();
    // Only for an address this home has never served. Keep its saved identity
    // fixed; never retry a later start that could hide our own lingering hub.
    ports::start_on_free_port(
        &address.ip().to_string(),
        || address.port(),
        |_| {
            let since = ports::StartLogs::new(home);
            let result = run(home, &[]);
            if result.0 == 0 {
                Ok(result)
            } else {
                let failure = format!(
                    "exit {}: {}{}{}",
                    result.0,
                    result.1,
                    result.2,
                    since.read()
                );
                let _ = run(home, &["down"]);
                Err(failure)
            }
        },
    )
    .0
}

fn client_on_free_port(
    home: &Path,
    pick: impl FnMut() -> u16,
    mut prepare: impl FnMut(u16),
) -> (Client, u16) {
    ports::start_on_free_port("127.0.0.1", pick, |port| {
        prepare(port);
        let since = ports::StartLogs::new(home);
        let output = home.join("client.out");
        let out = std::fs::File::create(&output).unwrap();
        let mut client = Client(
            agora(home, &[])
                .stdout(out.try_clone().unwrap())
                .stderr(out)
                .spawn()
                .unwrap(),
        );
        let address = format!("127.0.0.1:{port}");
        let until = Instant::now() + Duration::from_secs(90);
        loop {
            let failed = client.0.try_wait().unwrap().is_some_and(|s| !s.success());
            if !failed
                && std::fs::read_to_string(home.join("hub/listen"))
                    .is_ok_and(|s| s.trim() == address)
            {
                return Ok(client);
            }
            if failed || Instant::now() >= until {
                drop(client);
                let said = std::fs::read_to_string(&output).unwrap_or_default();
                let failure = format!("front-door client did not start: {said}{}", since.read());
                let _ = run(home, &["down"]);
                return Err(failure);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    })
}

fn manual_hub_on_free_port(
    home: &Path,
    dir: &Path,
    pick: impl FnMut() -> u16,
    mut prepare: impl FnMut(&str),
) -> (Client, String) {
    let (hub, port) = ports::start_on_free_port("127.0.0.1", pick, |port| {
        let addr = format!("127.0.0.1:{port}");
        prepare(&addr);
        let error = home.join("manual-hub.err");
        let mut child = Client(
            agora(
                home,
                &[
                    "hub",
                    "run",
                    "--listen",
                    &addr,
                    "--name",
                    "localhost",
                    "--hub-dir",
                ],
            )
            .arg(dir)
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(&error).unwrap())
            .spawn()
            .unwrap(),
        );
        let mut output = BufReader::new(child.0.stdout.take().unwrap());
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        if line.contains("running on") {
            std::thread::spawn(move || std::io::copy(&mut output, &mut std::io::sink()));
            Ok(child)
        } else {
            drop(output);
            drop(child);
            Err(format!(
                "{line}{}",
                std::fs::read_to_string(&error).unwrap()
            ))
        }
    });
    (hub, format!("127.0.0.1:{port}"))
}

fn toml_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Whatever the test does, the daemons it started are stopped at the end.
struct Down(PathBuf);

/// The interface process, killed when a failing test unwinds too.
struct Client(std::process::Child);

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Down {
    fn drop(&mut self) {
        let _ = agora(&self.0, &["down"]).output();
    }
}

/// Whether one row of `agora status` starts with `start` (#935: "not connected to wss://..." contains "connected to wss://...", so a
/// substring test took a node still dialling for one that is connected).
fn has_row(status: &str, start: &str) -> bool {
    status.lines().any(|l| l.trim_start().starts_with(start))
}

/// Waits until `agora status` says this machine's node is connected to `url`.
fn wait_for_link(home: &Path, url: &str) {
    let row = format!("connected to {url}");
    let mut status = String::new();
    let end = Instant::now() + Duration::from_secs(30);
    while !has_row(&status, &row) {
        assert!(
            Instant::now() < end,
            "timed out waiting for the node's link to {url}:\n{status}"
        );
        std::thread::sleep(Duration::from_millis(200));
        status = run(home, &["status"]).1;
    }
}

#[track_caller]
fn wait_for(what: &str, limit: Duration, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        let elapsed = start.elapsed();
        assert!(
            elapsed < limit,
            "timed out waiting for {what} after {elapsed:?} (limit {limit:?})"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn version_prints_the_version_and_needs_no_setup() {
    let home = tmp("version");
    for flag in ["--version", "-V", "version"] {
        let (code, out, _) = run(&home, &[flag]);
        assert_eq!(code, 0);
        assert!(
            out.contains(&format!("Agora {}", env!("CARGO_PKG_VERSION"))),
            "{out}"
        );
    }
    assert!(!home.join("machine.toml").exists());
}

#[test]
fn an_unknown_command_names_the_word_and_suggests_only_a_close_match() {
    let home = tmp("unknown-command");
    for (lang, unknown, hint) in [
        ("en", "Unknown command", "Did you mean"),
        ("tr", "Bilinmeyen komut", "demek istediniz"),
    ] {
        for word in ["statsu", "statu", "statuus", "statuz", "nothing-like-this"] {
            let out = agora(&home, &[word, "missing"])
                .env("AGORA_LANG", lang)
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(2));
            assert!(out.stdout.is_empty());
            assert!(
                text.contains(unknown) && text.contains(word) && text.contains("agora --help"),
                "{text}"
            );
            assert_eq!(text.contains(hint), word != "nothing-like-this", "{text}");
            assert_eq!(
                text.contains("agora status"),
                word != "nothing-like-this",
                "{text}"
            );
            assert!(!text.contains("missing"));
        }
    }
    let (_, _, bad) = run(&home, &["hub", "nonsense"]);
    assert!(!bad.contains("Unknown command"), "{bad}");
    let (_, _, control) = run(&home, &["bad\nword"]);
    assert!(!control.contains("bad\nword"), "{control}");
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn first_run_without_a_terminal_does_not_promise_just_one_question() {
    let home = tmp("first-prompts");
    for (lang, prompts) in [("en", "setup questions"), ("tr", "kurulum sorularını")] {
        let out = agora(&home, &[]).env("AGORA_LANG", lang).output().unwrap();
        let text = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2));
        assert!(
            text.contains(prompts) && text.contains("machine.toml"),
            "{text}"
        );
    }
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn help_prints_usage_and_a_first_run_without_a_terminal_explains_itself() {
    let home = tmp("first");
    let (code, out, _) = run(&home, &["--help"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("agora [--ui tui|web|desktop|none [--save]]"),
        "{out}"
    );

    let (code, _, err) = run(&home, &[]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("not set up"), "{err}");
    assert!(!home.join("machine.toml").exists());

    let (code, _, err) = run(&home, &["status"]);
    assert_eq!(code, 1);
    assert!(err.contains("Run `agora` first"), "{err}");
    let (code, _, err) = run(&home, &["--ui", "phone"]);
    assert_eq!(code, 2, "{err}");
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn agora_brings_the_machine_up_and_killing_the_interface_leaves_agents_running() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("up");
    let repo = home.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    std::fs::create_dir_all(home.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
    let probe = home.join("probe-{pid}.json");
    std::fs::write(
        home.join("manifests/probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{}, \"--probe-directory\", {}]\n",
            toml_string(&fake_agent().to_string_lossy()),
            toml_string(&probe.to_string_lossy()),
        ),
    )
    .unwrap();
    let _down = Down(home.clone());
    // Keep this first start in the interface process: pre-starting the daemons
    // separately would stop testing the feature this case promises.
    let (mut client, port) = client_on_free_port(&home, free_port, |port| {
        std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"hub\", \"node\"]\nui = \"tui\"\nhub_listen = \"127.0.0.1:{port}\"\nhub_names = [\"localhost\"]\nhub_dir = {}\nnode_projects = [{}]\n",
            toml_string(&home.join("hub").to_string_lossy()),
            toml_string(&repo.to_string_lossy()),
        ),
    )
      .unwrap();
    });
    // The node's row says it is connected, as this machine's node: "connected to <hub> as <id>".
    let linked = format!("connected to wss://localhost:{port} as ");
    let mut s = String::new();
    wait_for("the hub and the node", Duration::from_secs(90), || {
        s = run(&home, &["status"]).1;
        s.contains("The Agora service is running (process")
            && s.contains("The local service is running (process")
            && has_row(&s, &linked)
    });
    // Negative control: the status that says the link is up says nothing of it being down, and the old wording for the configured
    // hub is not used.
    assert!(!s.contains("not connected"), "{s}");
    // The client opened the terminal client once the node showed up at the hub: it connected without any code typed.
    wait_for("the interface", Duration::from_secs(30), || {
        std::fs::read_to_string(home.join("client.out"))
            .is_ok_and(|t| t.contains("Connecting") || t.contains("machine"))
    });

    let (code, out, err) = run(
        &home,
        &["agent", "start", "probe", "--cwd", &repo.to_string_lossy()],
    );
    assert_eq!(code, 0, "{out}{err}");
    let mut agent_pid = 0u32;
    wait_for("the agent", Duration::from_secs(30), || {
        agent_pid = std::fs::read_dir(&home)
            .unwrap()
            .filter_map(|e| {
                let n = e.ok()?.file_name().to_string_lossy().into_owned();
                n.strip_prefix("probe-")?
                    .strip_suffix(".json")?
                    .parse()
                    .ok()
            })
            .next()
            .unwrap_or(0);
        agent_pid != 0
    });
    let locks =
        |role: &str| std::fs::read_to_string(home.join(format!("run/{role}.lock"))).unwrap();
    let (hub_lock, node_lock) = (locks("hub"), locks("node"));

    // Kill the interface outright (SIGKILL on Unix): nothing below it notices.
    client.0.kill().unwrap();
    client.0.wait().unwrap();
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        agora_platform::process_start_time(agent_pid).is_some(),
        "the agent ended with the interface"
    );
    let (code, list, _) = run(&home, &["agent", "list"]);
    assert_eq!(code, 0);
    assert!(list.contains("running"), "{list}");
    let (_, s, _) = run(&home, &["status"]);
    assert!(s.contains("agents running: 1"), "{s}");
    assert!(s.contains("logs"), "{s}");

    // A second `agora` finds them running and starts nothing new.
    let (code, out, err) = run(&home, &["--ui", "none"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Agora is running"), "{out}");
    assert!(!out.contains("Starting"), "{out}");
    assert_eq!((locks("hub"), locks("node")), (hub_lock, node_lock));
    // `--ui` alone applies to this run only; with `--save` it becomes the default.
    let saved = || std::fs::read_to_string(home.join("machine.toml")).unwrap();
    assert!(saved().contains("ui = \"tui\""), "{}", saved());
    let (code, out, err) = run(&home, &["--ui", "none", "--save"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(saved().contains("ui = \"none\""), "{}", saved());

    // ADR-0048 Amendment F: `agora desktop` with no app installed says where to get it and gives the browser's address instead (no
    // browser is opened here). The places the app is looked for are the test's own.
    let places = |c: &mut Command| {
        c.env("HOME", &home)
            .env("XDG_DATA_HOME", home.join("share"))
            .env("XDG_DATA_DIRS", home.join("share"))
            .env("LOCALAPPDATA", &home)
            .env("ProgramFiles", &home)
            .env("AGORA_NO_BROWSER", "1");
    };
    let desktop = |args: &[&str]| {
        let mut c = agora(&home, args);
        places(&mut c);
        let out = c.output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    if std::env::consts::OS != "macos" {
        let (code, out, err) = desktop(&["desktop"]);
        assert_eq!(code, 0, "{out}{err}");
        assert!(out.contains("not installed"), "{out}");
        assert!(out.contains("/releases"), "{out}");
        assert!(
            out.contains("#code="),
            "the browser's address instead: {out}"
        );
        let (code, out, err) = desktop(&["--ui", "desktop", "--save"]);
        assert_eq!(code, 0, "{out}{err}");
        assert!(saved().contains("ui = \"desktop\""), "{}", saved());
        let (_, doctor, _) = desktop(&["doctor"]);
        assert!(
            doctor.contains("not installed, so the browser opens instead"),
            "{doctor}"
        );
        let (code, out, err) = run(&home, &["--ui", "none", "--save"]);
        assert_eq!(code, 0, "{out}{err}");
    }
    // Linux: an installed AppImage is started with the hub's address and the path of its CA, never a sign-in code, and the output says
    // the CA's fingerprint the app shows. Compiled on Linux only: it makes the stand-in app runnable with Unix permissions.
    #[cfg(target_os = "linux")]
    {
        let args_file = home.join("app-args");
        let app = home.join(".local/bin/Agora_0.0.0_amd64.AppImage");
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        std::fs::write(
            &app,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n",
                args_file.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (code, out, err) = desktop(&["desktop"]);
        assert_eq!(code, 0, "{out}{err}");
        assert!(out.contains("Opened the Agora app"), "{out}");
        let print = out
            .split("it must be ")
            .nth(1)
            .and_then(|r| r.split(". ").next())
            .unwrap_or_default()
            .to_string();
        assert_eq!(print.len(), 95, "a SHA-256 in colon-separated pairs: {out}");
        wait_for("the app's arguments", Duration::from_secs(10), || {
            std::fs::read_to_string(&args_file).is_ok_and(|t| t.lines().count() == 4)
        });
        let args = std::fs::read_to_string(&args_file).unwrap();
        let lines: Vec<&str> = args.lines().collect();
        assert_eq!(lines[0], "--hub", "{args}");
        assert!(lines[1].starts_with("localhost:"), "{args}");
        assert_eq!(lines[2], "--ca", "{args}");
        assert!(lines[3].ends_with("ca.pem"), "{args}");
        let ca = std::fs::read_to_string(lines[3]).unwrap();
        assert_eq!(agora_desktop_tunnel::fingerprint(&ca).unwrap(), print);
        assert!(!args.contains("code"), "{args}");
        let (_, doctor, _) = desktop(&["doctor"]);
        assert!(doctor.contains("The Agora app is installed"), "{doctor}");
    }

    // `agora down` stops the node, then the hub.
    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}");
    let (node_at, hub_at) = (
        out.find("Stopped the local service").expect(&out),
        out.find("Stopped the Agora service").expect(&out),
    );
    assert!(node_at < hub_at, "{out}");
    assert!(!home.join("run/hub.lock").exists() && !home.join("run/node.lock").exists());
    let (_, s, _) = run(&home, &["status"]);
    assert!(
        s.contains("The Agora service is not running")
            && s.contains("The local service is not running"),
        "{s}"
    );
    if agora_platform::HOLDER_BUILT {
        // ADR-0079: the agent runs in the terminal holder, so plain `agora down` leaves it running, says so, and `status` still counts it.
        assert!(out.contains("1 agent keeps running"), "{out}");
        assert!(
            agora_platform::process_start_time(agent_pid).is_some(),
            "plain `agora down` ended the agent"
        );
        assert!(
            s.contains("agents still running without the local service: 1"),
            "{s}"
        );
        let (code, out, err) = run(&home, &["down", "--agents"]);
        assert_eq!(code, 0, "{out}{err}");
        assert!(out.contains("Stopped 1 agent"), "{out}");
        assert!(
            agora_platform::process_start_time(agent_pid).is_none(),
            "`agora down --agents` left the agent running"
        );
    }
    let (_, out, _) = run(&home, &["down"]);
    assert!(out.contains("Nothing to stop"), "{out}");
    let _ = std::fs::remove_dir_all(home);
}

fn machine_at(home: &Path, addr: &str) {
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"hub\", \"node\"]\nui = \"none\"\nhub_listen = \"{addr}\"\nhub_names = [\"localhost\"]\nhub_dir = {}\nnode_projects = []\n",
            toml_string(&home.join("hub").to_string_lossy()),
        ),
    )
    .unwrap();
}

#[test]
fn t19018_an_occupied_first_port_is_retried_before_the_front_door_start() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("port-retry");
    let _down = Down(home.clone());
    let held = loopback_listener();
    let taken = held.local_addr().unwrap().port();
    let mut first = Some(taken);
    let port = up_on_free_port(
        &home,
        || first.take().unwrap_or_else(free_port),
        |port| {
            machine_at(&home, &format!("127.0.0.1:{port}"));
        },
    );
    assert!(first.is_none(), "the occupied port must actually be tried");
    assert_ne!(port, taken);
    wait_for_link(&home, &format!("wss://localhost:{port}"));
}

#[test]
fn t19018_an_occupied_first_port_is_retried_for_a_manual_hub() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("manual-port-retry");
    let held = loopback_listener();
    let taken = held.local_addr().unwrap().port();
    let mut first = Some(taken);
    let (hub, address) = manual_hub_on_free_port(
        &home,
        &home.join("hub"),
        || first.take().unwrap_or_else(free_port),
        |_| (),
    );
    assert!(first.is_none());
    assert_ne!(address, held.local_addr().unwrap().to_string());
    assert!(std::net::TcpStream::connect(&address).is_ok());
    drop(hub);
}

#[test]
fn t19018_an_unrelated_start_error_is_not_retried_even_with_an_old_bind_error() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("port-non-bind");
    let held = loopback_listener();
    let port = held.local_addr().unwrap().port();
    let calls = std::cell::Cell::new(0usize);
    std::fs::create_dir_all(home.join("logs")).unwrap();
    std::fs::write(
        home.join("logs/hub.log"),
        "old-bind-error: address already in use\n",
    )
    .unwrap();
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        up_on_free_port(
            &home,
            || {
                calls.set(calls.get() + 1);
                port
            },
            |_| {
                std::fs::write(home.join("machine.toml"), "roles = [").unwrap();
            },
        )
    }))
    .unwrap_err();
    let text = failed
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| failed.downcast_ref::<&str>().copied())
        .unwrap_or_default();
    assert_eq!(
        calls.get(),
        1,
        "a real start failure must stop at its first attempt"
    );
    assert!(text.contains("try 1/"), "{text}");
    assert!(
        !text.contains("old-bind-error"),
        "an old log cannot justify a new retry: {text}"
    );
}

#[test]
fn setup_guidance_confirms_a_saved_address_even_when_the_port_is_taken() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let busy = loopback_listener();
    let addr = busy.local_addr().unwrap().to_string();
    for lang in ["en", "tr"] {
        let home = tmp(&format!("saved-busy-{lang}"));
        machine_at(&home, &format!("127.0.0.1:{}", free_port()));
        let _down = Down(home.clone());
        let reply = agora(&home, &["--listen", &addr])
            .env("AGORA_LANG", lang)
            .output()
            .unwrap();
        assert_eq!(reply.status.code(), Some(1), "{reply:?}");
        let saved = std::fs::read_to_string(home.join("machine.toml")).unwrap();
        assert!(saved.contains(&addr));
        let out = String::from_utf8_lossy(&reply.stdout);
        let err = String::from_utf8_lossy(&reply.stderr);
        assert!(out.contains(&addr) && !out.contains("agora down"), "{out}");
        assert!(err.contains(&addr) && err.contains("--listen"), "{err}");
    }
}

#[test]
fn setup_guidance_only_suggests_a_restart_for_an_address_not_in_use_yet() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    for lang in ["en", "tr"] {
        let home = tmp(&format!("listen-hint-{lang}"));
        let reserved = loopback_listener();
        let other = reserved.local_addr().unwrap().to_string();
        std::fs::write(
            home.join("machine.toml"),
            format!(
                "roles = [\"hub\"]\nui = \"none\"\nhub_listen = \"{other}\"\nhub_names = [\"localhost\"]\nhub_dir = {}\nnode_projects = []\n",
                toml_string(&home.join("hub").to_string_lossy()),
            ),
        ).unwrap();
        let _down = Down(home.clone());
        let change = |address: &str| {
            let result = agora(&home, &["--listen", address])
                .env("AGORA_LANG", lang)
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}{}", logs(&home));
            let out = String::from_utf8(result.stdout).unwrap();
            assert!(out.contains(address), "{out}");
            out.lines()
                .filter(|line| line.contains(address))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let ((started, addr), _) = ports::start_on_free_port("127.0.0.1", free_port, |port| {
            let addr = format!("127.0.0.1:{port}");
            let since = ports::StartLogs::new(&home);
            let result = agora(&home, &["--listen", &addr])
                .env("AGORA_LANG", lang)
                .output()
                .unwrap();
            let out = String::from_utf8_lossy(&result.stdout);
            if result.status.success() {
                let rows = out
                    .lines()
                    .filter(|line| line.contains(&addr))
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok((rows, addr))
            } else {
                let failure = format!(
                    "{out}{}{}",
                    String::from_utf8_lossy(&result.stderr),
                    since.read()
                );
                let _ = run(&home, &["down"]);
                Err(failure)
            }
        });
        assert!(started.contains(&addr), "{started}");
        assert!(!started.contains("agora down"), "{started}");
        drop(reserved);
        let pending = change(&other);
        assert!(pending.contains("agora down"), "{pending}");
    }
}

#[test]
fn status_distinguishes_a_hub_that_stepped_down_from_a_running_process() {
    use agora_hub::store::{EventStore, SqliteStore};
    let home = tmp("stepped-down");
    machine_at(&home, &format!("127.0.0.1:{}", free_port()));
    let dir = home.join("hub");
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("hub.db");
    assert!(!run(&home, &["status"]).1.contains("stepped down"));
    assert!(!db.exists());
    let store = SqliteStore::open(&db).unwrap();
    store
        .set_setting(agora_hub::hub_record::NEWER_EPOCH_CLAIM_KEY, b"2 other")
        .unwrap();
    assert!(!run(&home, &["status"]).1.contains("stepped down"));
    let record = agora_protocol::v1::HubRecord {
        epoch: 2,
        hub_name: "laptop\u{202e}".into(),
        ..Default::default()
    };
    let bytes = agora_hub::hub_record::encode(&record).unwrap();
    store
        .set_setting(agora_hub::hub_record::SUPERSEDED_KEY, &bytes)
        .unwrap();
    let (code, out, err) = run(&home, &["status"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("stepped down") && out.contains("laptop") && out.contains("epoch 2"),
        "{out}"
    );
    assert!(!out.contains('\u{202e}'));
    assert!(
        out.find("stepped down").unwrap() < out.find("configured to listen").unwrap(),
        "{out}"
    );
}

#[test]
fn an_occupied_port_is_not_a_running_hub() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("busy");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    machine_at(&home, &addr.to_string());
    let _down = Down(home.clone());
    for _ in 0..2 {
        let (code, out, err) = run(&home, &[]);
        assert_eq!(code, 1, "{out}{err}");
        assert!(
            err.contains(&addr.to_string()) && err.contains("agora --listen"),
            "{err}"
        );
        assert!(!err.contains("ca.pem"), "{err}");
    }
    let (code, status, err) = run(&home, &["status"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        status.contains("Agora service is not running") && status.contains("in use"),
        "{status}"
    );
    assert!(!status.contains("Agora service is running"), "{status}");
    drop(listener);
    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    let (_, status, _) = run(&home, &["status"]);
    assert!(status.contains("Agora service is running"), "{status}");
}

/// A first `agora` in a terminal of its own: started, and what it has printed so far.
struct FirstStart {
    pty: Box<dyn agora_platform::Pty>,
    seen: String,
}

impl FirstStart {
    fn new(home: &Path) -> FirstStart {
        fake_agent_bin::hide_installed_host(home, &home.join("manifests"));
        // `--ui none`: no browser. The questions are answered below; the last one (start at login) always with a no.
        let mut cfg = agora_platform::PtyConfig::new(
            [AGORA, "--ui", "none", "--resume", "ask"]
                .map(String::from)
                .to_vec(),
        );
        cfg.cwd = Some(home.to_path_buf());
        cfg.env = login_stand_in::pty_env(vec![
            ("AGORA_HOME".into(), home.to_string_lossy().into_owned()),
            ("AGORA_LANG".into(), "en".into()),
        ]);
        FirstStart {
            pty: agora_platform::spawn(&cfg).unwrap(),
            seen: String::new(),
        }
    }

    fn read(&mut self) {
        while let Ok(b) = self.pty.output().recv_timeout(Duration::from_millis(50)) {
            self.seen.push_str(&String::from_utf8_lossy(&b));
        }
    }

    /// Reads until one of `words` was printed or the program ended.
    fn until(&mut self, words: &[&str]) {
        let end = Instant::now() + Duration::from_secs(90);
        loop {
            self.read();
            if words.iter().any(|w| self.seen.contains(w))
                || matches!(self.pty.try_wait(), Ok(Some(_)))
            {
                self.read();
                return;
            }
            assert!(Instant::now() < end, "{words:?} never came:\n{}", self.seen);
        }
    }
}

impl Drop for FirstStart {
    fn drop(&mut self) {
        let _ = self.pty.kill();
    }
}

/// [`wait_for`] without its 200 ms steps, for a moment that passes quickly.
fn wait_soon(mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !f() {
        assert!(Instant::now() < end, "timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn saved_address(home: &Path) -> String {
    let text = std::fs::read_to_string(home.join("machine.toml")).unwrap();
    let line = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("hub_listen = "))
        .unwrap();
    line.trim_matches('"').to_string()
}

/// These tests race ports, not a cold certificate/database migration. Prepare storage without starting a role or saving settings.
fn prepare_hub(home: &Path) {
    let settings = home.join("machine.toml");
    let existed = settings.exists();
    let before = existed.then(|| std::fs::read(&settings).unwrap());
    let dir = home.join("hub");
    let (code, _, err) = run(home, &["hub", "code", "--hub-dir", dir.to_str().unwrap()]);
    assert_eq!(code, 0, "hub fixture preparation failed: {err}");
    assert!(dir.join("ca.pem").is_file() && dir.join("hub.db").is_file());
    assert_eq!(
        settings.exists(),
        existed,
        "preparation saved machine settings"
    );
    assert_eq!(
        std::fs::read(&settings).ok(),
        before,
        "preparation changed machine settings"
    );
    for role in ["hub", "node"] {
        assert!(
            !home.join("run").join(format!("{role}.lock")).exists(),
            "preparation started {role}"
        );
    }
}

/// Two homes set up in the same second look for a free port before either hub listens, so both find the same one. The one that does not
/// get it goes on to the next; it never takes the other's hub for its own.
#[test]
fn two_first_starts_at_once_get_a_port_each() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let homes = [tmp("first-a"), tmp("first-b")];
    let _down = homes.each_ref().map(|h| Down(h.to_path_buf()));
    let mut starts = homes.each_ref().map(|h| FirstStart::new(h));
    for s in &mut starts {
        s.until(&["press Enter:"]);
        assert!(s.seen.contains("press Enter:"), "{}", s.seen);
    }
    // Both programs entered fresh setup. A pre-existing hub.db before that would deliberately refuse first setup.
    for home in &homes {
        prepare_hub(home);
    }
    // The second one looks when the first has chosen and saved its port, and its hub, just being started, does not listen yet. (Looking in
    // the very same moment, each could see the other's try and go round it.)
    starts[0].pty.write_input(b"2\r").unwrap();
    wait_soon(|| homes[0].join("machine.toml").exists());
    starts[1].pty.write_input(b"2\r").unwrap();
    for s in &mut starts {
        s.until(&["when you log in? [Y/n]", "is running on this machine"]);
        if s.seen.contains("when you log in? [Y/n]") {
            s.pty.write_input(b"n\r").unwrap();
            s.until(&["is running on this machine"]);
        }
    }
    let [a, b] = homes.each_ref().map(|h| saved_address(h));
    let said = format!(
        "{a}:\n{}\n{b}:\n{}\n{}{}",
        starts[0].seen,
        starts[1].seen,
        logs(&homes[0]),
        logs(&homes[1])
    );
    assert_ne!(a, b, "{said}");
    for (home, addr) in homes.iter().zip([&a, &b]) {
        let port = addr.rsplit_once(':').unwrap().1;
        assert!(!said.contains("BadSignature"), "{said}");
        wait_for_link(home, &format!("wss://localhost:{port}"));
    }
}

/// A saved address is never changed by itself. Two homes that saved the same one and start in the same moment: one gets it, the other
/// says in Agora's words that it is in use, and stays as it was.
#[test]
fn a_saved_port_that_another_home_takes_meanwhile_is_named_and_kept() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let ((homes, _down, ran), port) = ports::start_on_free_port("127.0.0.1", free_port, |port| {
        let homes = [tmp("same-a"), tmp("same-b")];
        let addr = format!("127.0.0.1:{port}");
        let down = homes.each_ref().map(|h| {
            machine_at(h, &addr);
            Down(h.to_path_buf())
        });
        for home in &homes {
            prepare_hub(home);
        }
        let since = homes.each_ref().map(|h| ports::StartLogs::new(h));
        let ran = std::thread::scope(|s| {
            homes
                .each_ref()
                .map(|h| s.spawn(|| run(h, &[])))
                .map(|t| t.join().unwrap())
        });
        // The intended loser never retries. Only an external occupant that prevents
        // BOTH homes from starting makes the whole fresh collision fixture retry.
        if ran.iter().all(|r| r.0 != 0) {
            let failures: Vec<String> = ran
                .iter()
                .zip(&since)
                .map(|(r, log)| format!("exit {}: {}{}{}", r.0, r.1, r.2, log.read()))
                .collect();
            let failure = failures
                .iter()
                .find(|f| !ports::addr_in_use(f))
                .cloned()
                .unwrap_or_else(|| failures.join("\n"));
            drop(down);
            drop(homes);
            Err(failure)
        } else {
            Ok((homes, down, ran))
        }
    });
    let addr = format!("127.0.0.1:{port}");
    let said = format!("{ran:?}{}{}", logs(&homes[0]), logs(&homes[1]));
    let lost = usize::from(ran[0].0 == 0);
    assert_eq!((ran[1 - lost].0, ran[lost].0), (0, 1), "{said}");
    let (home, err) = (&homes[lost], &ran[lost].2);
    assert!(
        err.contains(&addr) && err.contains("agora --listen"),
        "{said}"
    );
    assert!(!err.contains("BadSignature"), "{said}");
    assert_eq!(saved_address(home), addr);
    assert!(!home.join("link/node-id").exists());
    assert!(!home.join("run/hub.lock").exists(), "{said}");
}

/// A hub that runs already and is slow to answer (a loaded machine) is up: `agora` does not say that it did not start.
#[test]
fn a_running_hub_that_is_slow_to_answer_is_not_a_failed_start() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("slow");
    // It takes connections (the system does, for a listener) and never says a word.
    let listener = loopback_listener();
    let addr = listener.local_addr().unwrap().to_string();
    // The hub's lock names a live process, this test's own; never `agora down` here, which would end it.
    let me = std::process::id();
    let start = agora_platform::process_start_time(me).unwrap();
    std::fs::create_dir_all(home.join("run")).unwrap();
    std::fs::write(home.join("run/hub.lock"), format!("{me} {start} test\n")).unwrap();
    previous_hub(&home, &addr);
    let machine = std::fs::read_to_string(home.join("machine.toml")).unwrap();
    std::fs::write(
        home.join("machine.toml"),
        machine.replace("[\"hub\", \"node\"]", "[\"hub\"]"),
    )
    .unwrap();
    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Agora is running on this machine"), "{out}");
    assert!(!err.contains("did not start"), "{err}");
}

#[test]
fn a_hub_started_by_hand_in_this_home_can_still_take_its_node() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("hand");
    let hub = home.join("hub");
    let (_hub, addr) =
        manual_hub_on_free_port(&home, &hub, free_port, |addr| machine_at(&home, addr));
    let _down = Down(home.clone());
    wait_for("the manual hub", Duration::from_secs(30), || {
        std::fs::read_to_string(hub.join("listen")).is_ok_and(|s| s.trim() == addr)
    });
    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    assert!(home.join("link/node-id").exists());
    assert!(!home.join("run/hub.lock").exists());
    // The signing CA can be second in a bundle during rotation.
    let path = hub.join("ca.pem");
    let signing = std::fs::read_to_string(&path).unwrap();
    let other = agora_hub::ca::Ca::generate("other").unwrap();
    std::fs::write(&path, format!("{}\n{signing}", other.cert_pem())).unwrap();
    let (_, status, _) = run(&home, &["status"]);
    assert!(status.contains("started by hand is running"), "{status}");
}

fn previous_hub(home: &Path, addr: &str) -> agora_hub::ca::Ca {
    machine_at(home, addr);
    let hub = home.join("hub");
    std::fs::create_dir_all(&hub).unwrap();
    let ca = agora_hub::ca::Ca::generate("this home").unwrap();
    std::fs::write(hub.join("listen"), addr).unwrap();
    std::fs::write(hub.join("ca.pem"), ca.cert_pem()).unwrap();
    ca
}

fn assert_busy(home: &Path) {
    let _down = Down(home.to_owned());
    let (_, status, _) = run(home, &["status"]);
    assert!(
        status.contains("Agora service is not running") && status.contains("in use"),
        "{status}"
    );
    let (code, out, err) = run(home, &[]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(err.contains("agora --listen"), "{err}");
    assert!(!home.join("link/node-id").exists());
    assert!(!home.join("run/node.lock").exists());
}

#[test]
fn a_stale_listener_that_closes_or_stays_silent_is_busy() {
    for close in [true, false] {
        let home = tmp(if close { "closed" } else { "silent" });
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        previous_hub(&home, &listener.local_addr().unwrap().to_string());
        listener.set_nonblocking(true).unwrap();
        let (stop, ending) = std::sync::mpsc::channel::<()>();
        let worker = std::thread::spawn(move || {
            let mut held = Vec::new();
            while ending.recv_timeout(Duration::from_millis(10))
                == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            {
                if let Ok((stream, _)) = listener.accept() {
                    if !close {
                        held.push(stream);
                    }
                }
            }
        });
        assert_busy(&home);
        drop(stop);
        worker.join().unwrap();
    }
}

#[test]
fn a_stale_listener_with_an_unreadable_ca_is_unverified() {
    let home = tmp("unknown");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    previous_hub(&home, &listener.local_addr().unwrap().to_string());
    let ca = home.join("hub/ca.pem");
    std::fs::remove_file(&ca).unwrap();
    for _ in 0..2 {
        let (_, status, _) = run(&home, &["status"]);
        assert!(status.contains("could be"), "{status}");
        std::fs::write(&ca, "not a certificate").unwrap();
    }
}

#[test]
fn a_stale_listener_used_by_another_hub_is_busy() {
    let home = tmp("ours");
    let other = tmp("theirs");
    let hub = other.join("hub");
    let (_hub, addr) = manual_hub_on_free_port(&other, &hub, free_port, |addr| {
        previous_hub(&home, addr);
    });
    wait_for("the second hub", Duration::from_secs(30), || {
        std::fs::read_to_string(hub.join("listen")).is_ok_and(|s| s.trim() == addr)
    });
    assert_busy(&home);
}

#[test]
fn a_stale_listener_with_a_certificate_for_a_different_name_is_busy() {
    let home = tmp("wrong-name");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let ca = previous_hub(&home, &listener.local_addr().unwrap().to_string());
    let (cert, key) = ca.issue_server(&["other.invalid".into()]).unwrap();
    let acceptor = agora_hub::tls::acceptor_with(&cert, &key, ca.cert_pem(), true).unwrap();
    listener.set_nonblocking(true).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _server = rt.spawn(async move {
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        while let Ok((tcp, _)) = listener.accept().await {
            let _ = acceptor.accept(tcp).await;
        }
    });
    assert_busy(&home);
}

#[test]
fn the_local_node_follows_the_hubs_listener_after_a_restart() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("relisten");
    // Keep the first port bound until the fallback has a different one.
    let first = loopback_listener();
    let port = first.local_addr().unwrap().port();
    let original = format!("127.0.0.1:{port}");
    let other_loopback = format!("127.0.0.2:{port}");
    // Linux supports the whole 127/8 block by default. Where the second address is unavailable, exercise a port change.
    let next = if std::net::TcpListener::bind(&other_loopback).is_ok() {
        other_loopback
    } else {
        format!("127.0.0.1:{}", free_port())
    };
    drop(first);
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"hub\", \"node\"]\nui = \"none\"\nhub_listen = \"{original}\"\nhub_names = [\"localhost\"]\nhub_dir = {}\nnode_projects = []\n",
            toml_string(&home.join("hub").to_string_lossy()),
        ),
    )
    .unwrap();
    let _down = Down(home.clone());
    let (code, out, err) = up_at_saved_address(&home, &original);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    let link = home.join("link");
    let old_url = std::fs::read_to_string(link.join("url")).unwrap();
    let cert = std::fs::read(link.join("cert.pem")).unwrap();

    let (code, out, err) = run(&home, &["--listen", &next]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    assert_eq!(std::fs::read_to_string(link.join("url")).unwrap(), old_url);
    let status = run(&home, &["status"]).1;
    assert!(
        has_row(
            &status,
            &format!("listens on {original} now. From the next start: {next}.")
        ),
        "{status}"
    );
    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    let (code, out, err) = up_at_saved_address(&home, &next);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    let url = std::fs::read_to_string(link.join("url")).unwrap();
    let status = run(&home, &["status"]).1;
    assert!(has_row(&status, &format!("listens on {next}")), "{status}");
    assert!(!status.contains("From the next start:"), "{status}");
    assert_ne!(url, old_url);
    // The front door returns once both run; the node may still be dialling, so wait for its link as the other tests do.
    wait_for_link(&home, &url);
    assert_eq!(std::fs::read(link.join("cert.pem")).unwrap(), cert);
    // t-5316: `agora web` gives the address the hub answers on. A specific address is named in the leaf (the node above dialled it),
    // and `localhost` reaches nothing there; a port change on the default loopback stays `localhost`.
    let web = agora(&home, &["web"])
        .env("AGORA_NO_BROWSER", "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&web.stdout);
    assert!(
        web.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&web.stderr)
    );
    let (ip, port) = next.rsplit_once(':').unwrap();
    let host = if ip == "127.0.0.1" {
        format!("localhost:{port}")
    } else {
        next.clone()
    };
    assert!(said.contains(&format!("https://{host}/#code=")), "{said}");
    // The person is told of the browser's certificate warning, for this address only.
    assert!(
        said.contains("warn about the certificate")
            && said.contains(&format!("only for https://{host}/")),
        "{said}"
    );

    // Login services have separate supervisors, so the node can still be running when the hub restarts.
    let node = lock_pid(&home, "node").unwrap();
    let hub = lock_pid(&home, "hub").unwrap();
    let (code, out, err) = run(&home, &["--listen", &original]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    agora_platform::terminate_process(hub).unwrap();
    wait_for(
        "the hub supervisor to stop",
        Duration::from_secs(10),
        || !alive(hub),
    );
    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    assert_eq!(lock_pid(&home, "node"), Some(node));
    wait_for_link(&home, &old_url);
    assert_eq!(std::fs::read_to_string(link.join("url")).unwrap(), old_url);
    assert_eq!(std::fs::read(link.join("cert.pem")).unwrap(), cert);

    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    let _ = std::fs::remove_dir_all(home);
}

/// ADR-0019 Amendment C: a newer program beside a hub of an older version that still runs. The window opens with a code that works, and
/// the database keeps the form that hub knows; a command that needs the new form says what to do.
#[test]
fn the_window_of_a_running_older_hub_opens_and_its_database_is_not_touched() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("older-hub");
    let _down = Down(home.clone());
    let port = up_on_free_port(&home, free_port, |port| {
        let listen = format!("127.0.0.1:{port}");
        std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"hub\"]\nui = \"none\"\nhub_listen = \"{listen}\"\nhub_names = [\"localhost\"]\nhub_dir = {}\nnode_projects = []\n",
            toml_string(&home.join("hub").to_string_lossy()),
        ),
    )
      .unwrap();
    });
    let listen = format!("127.0.0.1:{port}");
    // The hub that runs goes on with the form of version 28; this program knows one more.
    let db = home.join("hub").join("hub.db");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch(
            "ALTER TABLE plugin_grants DROP COLUMN package_sha256; PRAGMA user_version = 28;",
        )
        .unwrap();

    let web = agora(&home, &["web"])
        .env("AGORA_NO_BROWSER", "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&web.stdout);
    assert!(
        web.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&web.stderr)
    );
    let code: String = said
        .split("#code=")
        .nth(1)
        .unwrap_or_default()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let hub = agora_tui::client::Hub {
        addr: listen.clone(),
        ca_pem: std::fs::read_to_string(home.join("hub").join("ca.pem")).unwrap(),
    };
    assert!(
        agora_tui::client::sign_in(&hub, &code).is_ok(),
        "{code:?} did not open the window: {said}"
    );
    let (code, out, err) = run(
        &home,
        &[
            "hub",
            "user",
            "list",
            "--hub-dir",
            &home.join("hub").to_string_lossy(),
        ],
    );
    assert_ne!(code, 0, "{out}");
    assert!(err.contains("`agora down`, then `agora`"), "{out}{err}");
    // What a person looks with does not trip over it, and a backup can be made before the restart.
    let hub_dir = home.join("hub").to_string_lossy().into_owned();
    for args in [&["status"][..], &["doctor", "--hub-dir", &hub_dir]] {
        let begun = Instant::now();
        let (_, out, err) = run(&home, args);
        assert!(
            !format!("{out}{err}").contains("older version"),
            "{args:?}: {out}{err}"
        );
        assert!(
            begun.elapsed() < Duration::from_secs(5),
            "{args:?}: {:?}",
            begun.elapsed()
        );
    }
    let (code, out, err) = run(&home, &["hub", "backup", "--hub-dir", &hub_dir]);
    assert_eq!(code, 0, "{out}{err}");
    let version: i64 = rusqlite::Connection::open(&db)
        .unwrap()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 28);
    assert!(!home.join("hub").join("hub.db.raised").exists());

    // Restarted as it was told, it is brought up to date.
    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    assert!(home.join("hub").join("hub.db.before-raise").exists());
    let status = run(&home, &["status"]).1;
    assert!(status.contains("hub.db.before-raise"), "{status}");
    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
}

/// `agora status` said "connected to <hub>" for the hub a machine was configured for while every dial failed (found on a Mac whose
/// local network permission was gone). The node here is enrolled with a hub address that refuses connections: status must say it is
/// not connected, with the reason, and never use the "connected to" wording.
#[test]
fn status_says_not_connected_while_the_hub_refuses_the_node() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("closed-hub");
    let port = free_port();
    std::fs::write(
        home.join("machine.toml"),
        "roles = [\"node\"]\nui = \"none\"\nnode_projects = []\n",
    )
    .unwrap();
    std::fs::create_dir_all(home.join("link")).unwrap();
    for (name, text) in [
        ("url", format!("wss://127.0.0.1:{port}")),
        ("node-id", "mac".to_string()),
        ("ca.pem", String::new()),
        ("cert.pem", String::new()),
        ("key.pem", String::new()),
    ] {
        std::fs::write(home.join("link").join(name), text).unwrap();
    }
    let _down = Down(home.clone());
    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    let mut last = String::new();
    let hub = format!("not connected to wss://127.0.0.1:{port}");
    wait_for(
        "status to say not connected",
        Duration::from_secs(60),
        || {
            last = run(&home, &["status"]).1;
            last.contains("The local service is running (process") && has_row(&last, &hub)
        },
    );
    // The reason is shown once a dial has failed; Windows words a refusal differently from Unix, so only there it is not pinned.
    if !cfg!(windows) {
        wait_for(
            "status to name the refusal",
            Duration::from_secs(30),
            || {
                last = run(&home, &["status"]).1;
                has_row(&last, &format!("{hub}: nothing is listening"))
            },
        );
    }
    assert!(!has_row(&last, "connected to wss://"), "{last}");
    assert!(has_row(&last, &hub), "{last}");
    assert!(!last.contains(" as mac"), "{last}");
    let _ = run(&home, &["down"]);
    let _ = std::fs::remove_dir_all(home);
}

/// A caller that captures `agora`'s output (a script, `$(agora)`, CI) reads to the end of the pipe: the daemons `agora` starts must
/// not hold it, or the caller waits until they end.
#[test]
fn a_caller_capturing_the_output_is_not_kept_waiting_by_the_daemons() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("pipe");
    let _down = Down(home.clone());
    let (out, _) = ports::start_on_free_port("127.0.0.1", free_port, |port| {
        std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"hub\", \"node\"]\nui = \"none\"\nhub_listen = \"127.0.0.1:{port}\"\nhub_names = [\"localhost\"]\nhub_dir = {}\nnode_projects = []\n",
            toml_string(&home.join("hub").to_string_lossy()),
        ),
    )
      .unwrap();
        let since = ports::StartLogs::new(&home);
        let (tx, rx) = std::sync::mpsc::channel();
        let h = home.clone();
        // `output()` returns only when the pipes reach their end: with a daemon holding them it would wait for `agora down`.
        std::thread::spawn(move || {
            let _ = tx.send(agora(&h, &[]).output());
        });
        let out = rx
            .recv_timeout(Duration::from_secs(60))
            .expect("`agora` with captured output did not return while its daemons run")
            .unwrap();
        if out.status.success() {
            Ok(out)
        } else {
            let failure = format!(
                "{}{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr),
                since.read()
            );
            let _ = run(&home, &["down"]);
            Err(failure)
        }
    });
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("Agora is running"), "{text}");
    let (_, s, _) = run(&home, &["status"]);
    assert!(s.contains("The Agora service is running (process"), "{s}");
    let (code, _, _) = run(&home, &["down"]);
    assert_eq!(code, 0);
    let _ = std::fs::remove_dir_all(home);
}

/// t-15974: roles started from a terminal whose job lets nothing out end with that terminal, and a second `agora` typed anywhere else says
/// so too, instead of promising that they keep running. Once the terminal is gone the next start is judged for itself.
#[cfg(windows)]
#[test]
fn a_second_start_says_that_the_first_ones_terminal_ends_agora() {
    let home = tmp("in-job");
    machine_at(&home, &format!("127.0.0.1:{}", free_port()));
    let _down = Down(home.clone());
    let read = |c: &mut std::process::Child| {
        use std::io::Read;
        let (mut out, mut err) = (String::new(), String::new());
        let mut e = c.stderr.take().unwrap();
        let errors = std::thread::spawn(move || e.read_to_string(&mut err).map(|_| err).unwrap());
        c.stdout.take().unwrap().read_to_string(&mut out).unwrap();
        (out, errors.join().unwrap())
    };
    let first = |home: &Path| {
        let address: std::net::SocketAddr = saved_address(home).parse().unwrap();
        ports::start_on_free_port(
            &address.ip().to_string(),
            || address.port(),
            |_| {
                let since = ports::StartLogs::new(home);
                let mut c = agora(home, &[]);
                c.stdout(Stdio::piped()).stderr(Stdio::piped());
                // A job that ends all it holds when it is closed and lets nothing leave: what such a terminal does.
                let (mut child, job) = agora_platform::spawn_bounded_child(&mut c).unwrap();
                let (out, err) = read(&mut child);
                let ok = child.wait().unwrap().success();
                if ok {
                    Ok((job, out, err))
                } else {
                    let failure = format!("{out}{err}{}", since.read());
                    drop(job);
                    let _ = run(home, &["down"]);
                    Err(failure)
                }
            },
        )
        .0
    };
    let (terminal, out, err) = first(&home);
    let held = "it ends when the terminal that started it closes";
    let role = "could not leave the job of the terminal that started it";
    assert!(out.contains(held), "{out}{err}");
    assert_eq!(err.matches(role).count(), 2, "{err}");
    let pids = ["hub", "node"].map(|r| lock_pid(&home, r).unwrap());

    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains(held), "{out}{err}");
    assert!(!out.contains("keeps running when you close"), "{out}");
    assert_eq!(err.matches(role).count(), 2, "{err}");
    assert_eq!(pids, ["hub", "node"].map(|r| lock_pid(&home, r).unwrap()));

    // The terminal closes, and Agora with it. Its locks stay behind: they say nothing about who starts next.
    drop(terminal);
    wait_for("the roles ending", Duration::from_secs(20), || {
        pids.iter().all(|p| !alive(*p))
    });
    assert!(std::fs::read_to_string(home.join("run/hub.lock"))
        .unwrap()
        .contains("in-job"));
    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    // The test's own terminal may hold what it starts, too: what was said while starting and the last line agree.
    assert_eq!(out.contains(held), err.contains(role), "{out}{err}");
    let noted = std::fs::read_to_string(home.join("run/hub.lock")).unwrap();
    assert_eq!(noted.contains("in-job"), err.contains(role), "{noted}{err}");
}

/// `agora down` right after the hub's supervisor died (its pane closed with it, a crash), then `agora` at once: the hub that is still
/// going away must not be taken for another program on the hub's address (Windows, AERO, 2026-12-25). The ending hub is played by a
/// listener that takes connections and drops them, as a hub that closes does, for three seconds.
#[test]
fn agora_down_right_after_the_hubs_supervisor_died_lets_the_next_start_take_its_address() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("down-after-death");
    let _down = Down(home.to_path_buf());
    let ((), port) = ports::start_on_free_port("127.0.0.1", free_port, |port| {
        let addr = format!("127.0.0.1:{port}");
        machine_at(&home, &addr);
        let (code, out, err) = run(&home, &[]);
        if code == 0 {
            Ok(())
        } else {
            Err(format!("exit {code}: {out}{err}{}", logs(&home)))
        }
    });
    let addr = format!("127.0.0.1:{port}");
    let supervisor = lock_pid(&home, "hub").unwrap();
    let hub = supervised_child(supervisor).unwrap();
    kill_outright(supervisor);
    wait_for(
        "the hub to end with its supervisor",
        Duration::from_secs(20),
        || !alive(supervisor) && !alive(hub),
    );
    // What the ended hub had open still takes connections for a moment.
    // Windows refuses the bind for about a second while the dead hub's connections are in TIME_WAIT (seen on WHITE).
    let mut ending = None;
    wait_for("the dead hub's port", Duration::from_secs(20), || {
        ending = std::net::TcpListener::bind(&addr).ok();
        ending.is_some()
    });
    let ending = ending.unwrap();
    ending.set_nonblocking(true).unwrap();
    let lingering = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            if let Ok((c, _)) = ending.accept() {
                drop(c);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, err) = run(&home, &[]);
    lingering.join().unwrap();
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    assert!(!err.contains("agora --listen"), "{err}");
    assert!(lock_pid(&home, "hub").is_some_and(alive));
}

/// The process holding a role's lock (its supervisor), if the lock is there.
fn lock_pid(home: &Path, role: &str) -> Option<u32> {
    std::fs::read_to_string(home.join(format!("run/{role}.lock")))
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// The role process its supervisor runs: the supervisor's `agora` child.
fn supervised_child(supervisor: u32) -> Option<u32> {
    agora_platform::process_children(supervisor)
        .ok()?
        .into_iter()
        .find(|c| {
            agora_platform::process_name(*c).is_ok_and(|n| n.to_lowercase().starts_with("agora"))
        })
}

fn alive(pid: u32) -> bool {
    agora_platform::process_start_time(pid).is_some()
}

/// Kills `pid` outright, so it runs no code of its own on the way out: `SIGKILL` on Unix, `TerminateProcess` on Windows.
#[track_caller]
fn kill_outright(pid: u32) {
    kill_all_outright(&[pid]);
}

/// Kills every process of `pids` outright in ONE call (one `kill`, one `taskkill` with a `/PID` each), so no process start lies
/// between their ends (t-15533: two calls a second apart let the node restart the first before it recorded the second's crash).
fn kill_all_outright(pids: &[u32]) {
    let ids: Vec<String> = pids.iter().map(u32::to_string).collect();
    if cfg!(unix) {
        assert!(Command::new("kill")
            .arg("-KILL")
            .args(&ids)
            .status()
            .unwrap()
            .success());
    } else {
        // Not `terminate_process`: that asks a process with a stop event to stop (M2.6). `taskkill /F` is `TerminateProcess`.
        let start = Instant::now();
        let mut args = vec!["/F".to_string()];
        for id in &ids {
            args.extend(["/PID".to_string(), id.clone()]);
        }
        let out = Command::new("taskkill")
            .args(&args)
            .output()
            .unwrap_or_else(|e| panic!("taskkill {args:?} after {:?}: {e}", start.elapsed()));
        assert!(
            out.status.success(),
            "taskkill {args:?} failed after {:?} ({})\nstdout: {}\nstderr: {}",
            start.elapsed(),
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
    }
}

/// ADR-0062 item 8: the front door starts the node under a supervisor holding its lock. A node that crashes is started again after
/// 30 s (and `agora status` says so); a second supervisor on the same folder refuses; a supervisor killed outright takes its node
/// with it (no orphan); `agora down` stops the supervisor and the node in one command.
#[test]
fn the_supervisor_restarts_a_crashed_node_and_never_leaves_it_behind() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("sup");
    let repo = home.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"node\"]\nui = \"none\"\nnode_projects = [{}]\n",
            toml_string(&repo.to_string_lossy()),
        ),
    )
    .unwrap();
    let _down = Down(home.clone());
    let up = |what: &str| {
        let (code, out, err) = run(&home, &[]);
        assert_eq!(code, 0, "{what}: {out}{err}{}", logs(&home));
        let supervisor = lock_pid(&home, "node").expect("a node lock");
        let mut node = None;
        wait_for(
            "the node under its supervisor",
            Duration::from_secs(20),
            || {
                node = supervised_child(supervisor);
                node.is_some()
            },
        );
        (supervisor, node.unwrap())
    };

    let (supervisor, node) = up("first start");
    let (_, s, _) = run(&home, &["status"]);
    assert!(
        s.contains(&format!(
            "The local service is running (process {node}, version"
        )) && s.contains(&format!("its supervisor is process {supervisor})")),
        "{s}"
    );

    // A second supervisor on this folder finds the lock held and ends without starting anything.
    let (code, _, err) = run(&home, &["supervise", "node"]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("already looks after the local service"),
        "{err}"
    );
    assert_eq!(supervised_child(supervisor), Some(node));

    // A crash (after the 10 s that would make it a refusal) is followed by a restart 30 s later.
    std::thread::sleep(Duration::from_secs(11));
    agora_platform::terminate_process(node).unwrap();
    wait_for("the restart notice", Duration::from_secs(10), || {
        let s = run(&home, &["status"]).1;
        s.contains("The local service is not running: it crashed")
            && s.contains(&format!(
                "its supervisor (process {supervisor}) starts it again"
            ))
    });
    let mut again = None;
    wait_for("the restarted node", Duration::from_secs(60), || {
        again = supervised_child(supervisor).filter(|p| *p != node);
        again.is_some() && run(&home, &["agent", "list"]).0 == 0
    });
    let again = again.unwrap();
    let (_, s, _) = run(&home, &["status"]);
    assert!(s.contains("restarted once in the last 10 minutes"), "{s}");
    let log = std::fs::read_to_string(home.join("logs/node.log")).unwrap();
    assert!(
        log.contains("starting it again in 30 s (restart 1 of 5"),
        "{log}"
    );

    // `agora down` while the supervisor waits to restart a second crash: both end at once and nothing starts again.
    std::thread::sleep(Duration::from_secs(11));
    agora_platform::terminate_process(again).unwrap();
    // The second crash's own notice: until the supervisor has seen this crash, the record still ends with the first one's restart,
    // so "it crashed" alone can be the first crash's line, and `agora down` then comes before the crash is logged (#935, macOS).
    wait_for("the second restart notice", Duration::from_secs(10), || {
        let s = run(&home, &["status"]).1;
        s.contains("The local service is not running: it crashed") && s.contains("(restart 2 of 5)")
    });
    let stopping = Instant::now();
    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(!alive(supervisor), "the supervisor outlived `agora down`");
    assert!(stopping.elapsed() < Duration::from_secs(10));
    assert!(!home.join("run/node.lock").exists());

    // The supervisor killed outright: its node does not outlive it.
    let (supervisor, again) = up("start after the stop during the wait");
    kill_outright(supervisor);
    wait_for(
        "the node to end with its supervisor",
        Duration::from_secs(10),
        || !alive(again),
    );

    // `agora` starts both again; `agora down` stops them in one command.
    let (supervisor, node) = up("start after the kill");
    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains(&format!(
            "Stopped the local service and its supervisor (process {supervisor})"
        )),
        "{out}"
    );
    wait_for(
        "the node to end with `agora down`",
        Duration::from_secs(10),
        || !alive(node) && !alive(supervisor),
    );

    // Linux's M1 on #543: a supervisor still waiting for its front door when `agora down` freed the lock never takes the freed lock and
    // starts the role again (the front door that started it is gone here, as is the lock).
    let (code, _, err) = run(&home, &["supervise", "node", "--handoff", "1:1"]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("was stopped while its supervisor was starting"),
        "{err}"
    );
    assert!(!home.join("run/node.lock").exists());
    let (_, s, _) = run(&home, &["status"]);
    assert!(s.contains("The local service is not running"), "{s}");
    let log = std::fs::read_to_string(home.join("logs/node.log")).unwrap();
    assert_eq!(
        log.matches("Supervisor: the local service ended after")
            .count(),
        2,
        "the kill and `agora down` are not crashes: {log}"
    );
    // Each line of the node and of its supervisor says when it was written (UTC); the start's sentence for a person follows one.
    let timed = |l: &str| {
        let b = l.as_bytes();
        b.len() > 21 && b[4] == b'-' && b[10] == b'T' && &b[19..21] == b"Z "
    };
    for wanted in [
        "node starts: release ",
        "Supervisor: the local service ended after",
    ] {
        let lines: Vec<&str> = log.lines().filter(|l| l.contains(wanted)).collect();
        assert!(
            !lines.is_empty() && lines.iter().all(|l| timed(l)),
            "{wanted}: {log}"
        );
    }
    let _ = std::fs::remove_dir_all(home);
}

/// Linux's follow-up to #543: `agora down` racing supervisors started by hand (a service manager starts them without a front door).
/// Whatever the timing, nothing may keep running unseen: every supervisor left after `agora down` holds the lock (so `agora status`
/// shows it and the next `agora down` stops it), and `agora down` never deletes a lock another supervisor took meanwhile.
#[test]
fn agora_down_racing_supervisors_never_leaves_one_running_unseen() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("race");
    let repo = home.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"node\"]\nui = \"none\"\nnode_projects = [{}]\n",
            toml_string(&repo.to_string_lossy()),
        ),
    )
    .unwrap();
    let _down = Down(home.clone());
    for round in 0..6 {
        let mut supervisors: Vec<std::process::Child> = (0..2)
            .map(|_| {
                agora(&home, &["supervise", "node"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap()
            })
            .collect();
        // Vary the moment `agora down` comes in: before, during and after the supervisors take the lock.
        std::thread::sleep(Duration::from_millis(30 * round));
        let (code, out, err) = run(&home, &["down"]);
        assert_eq!(code, 0, "round {round}: {out}{err}");
        // Let the late ones settle (refuse, or start their node).
        std::thread::sleep(Duration::from_secs(3));
        for c in &mut supervisors {
            if c.try_wait().unwrap().is_none() {
                assert_eq!(
                    lock_pid(&home, "node"),
                    Some(c.id()),
                    "round {round}: supervisor {} runs without holding the lock ({out})",
                    c.id()
                );
            }
        }
        // The next `agora down` stops whatever is left, node included.
        let (code, out, err) = run(&home, &["down"]);
        assert_eq!(code, 0, "round {round}: {out}{err}");
        for c in &mut supervisors {
            let end = Instant::now() + Duration::from_secs(10);
            while c.try_wait().unwrap().is_none() {
                assert!(
                    Instant::now() < end,
                    "round {round}: supervisor {} outlived two `agora down`",
                    c.id()
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        assert!(
            !home.join("run/node.lock").exists(),
            "round {round}: a lock is left"
        );
        let (_, s, _) = run(&home, &["status"]);
        assert!(
            s.contains("The local service is not running"),
            "round {round}: {s}"
        );
    }
    let _ = std::fs::remove_dir_all(home);
}

/// ADR-0062 item 6: a service manager starts `agora supervise <role> --home <folder> --log` with nothing else set (a Windows task cannot
/// set `AGORA_HOME` and redirects nothing). `--home` beats the environment, `--log` sends the supervisor's notes and the role's own
/// output to the role's log, and `agora down` stops it like any supervisor.
#[test]
fn a_service_started_supervisor_finds_its_folder_and_writes_its_log() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("svc");
    let repo = home.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"node\"]\nui = \"none\"\nnode_projects = [{}]\n",
            toml_string(&repo.to_string_lossy()),
        ),
    )
    .unwrap();
    let _down = Down(home.clone());
    // The environment names another folder: `--home` must win. Output goes nowhere: `--log` must write the log itself.
    let elsewhere = tmp("svc-elsewhere");
    fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
    let mut supervisor = agora(&elsewhere, &[])
        .args(["supervise", "node", "--home"])
        .arg(&home)
        .arg("--log")
        .current_dir(&elsewhere)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for(
        "the node under the service's supervisor",
        Duration::from_secs(20),
        || {
            lock_pid(&home, "node") == Some(supervisor.id())
                && supervised_child(supervisor.id()).is_some()
                && run(&home, &["agent", "list"]).0 == 0
        },
    );
    assert!(
        !elsewhere.join("run").exists(),
        "it used the environment's folder"
    );
    // The node answers on its socket before it says it is running: between the two it writes its start record, with two fsyncs that a
    // slow disk makes last (an empty log here on a busy Linux machine and on Windows CI). Waited for, not read once.
    let mut log = String::new();
    let end = Instant::now() + Duration::from_secs(20);
    while !log.contains("The local service is running") {
        assert!(
            Instant::now() < end,
            "the node never said it runs in its log:\n{log}"
        );
        std::thread::sleep(Duration::from_millis(50));
        log = std::fs::read_to_string(home.join("logs/node.log")).unwrap_or_default();
    }
    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}");
    let end = Instant::now() + Duration::from_secs(10);
    while supervisor.try_wait().unwrap().is_none() {
        assert!(Instant::now() < end, "the supervisor outlived `agora down`");
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_dir_all(elsewhere);
    let _ = std::fs::remove_dir_all(home);
}

/// Linux's decision on #563: under a service (`--log`) every end the supervisor decides itself exits 0, so the service manager restarts
/// only a crash of the supervisor; without `--log` (the front door's supervisor) the code says the role did not start.
#[test]
fn a_service_supervisor_exits_0_for_its_own_decisions() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("exit0");
    // A data folder that is a file: the node refuses at once. (A project folder that does not exist no longer does: the node runs
    // without it since c330942d4.)
    std::fs::write(
        home.join("machine.toml"),
        "roles = [\"node\"]\nui = \"none\"\nnode_projects = []\n",
    )
    .unwrap();
    std::fs::write(home.join("data"), "not a folder").unwrap();
    let _down = Down(home.clone());
    let home_arg = home.to_string_lossy().into_owned();
    // A refusal: 0 under a service, non-zero for the front door's supervisor.
    let (code, out, err) = run(&home, &["supervise", "node", "--home", &home_arg, "--log"]);
    assert_eq!(code, 0, "{out}{err}");
    let log = std::fs::read_to_string(home.join("logs/node.log")).unwrap();
    assert!(log.contains("too soon to be a crash"), "{log}");
    let (code, _, err) = run(&home, &["supervise", "node"]);
    assert_ne!(code, 0, "{err}");
    std::fs::remove_file(home.join("data")).unwrap();

    // A lock another live process holds: 0 under a service, 1 otherwise.
    let mut holder = agora(&home, &["supervise", "node", "--home", &home_arg, "--log"]);
    std::fs::write(
        home.join("machine.toml"),
        "roles = [\"node\"]\nui = \"none\"\nnode_projects = []\n",
    )
    .unwrap();
    let mut holder = holder
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for(
        "the first supervisor's lock",
        Duration::from_secs(20),
        || lock_pid(&home, "node") == Some(holder.id()),
    );
    let (code, _, err) = run(&home, &["supervise", "node", "--home", &home_arg, "--log"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        err.contains("already looks after the local service"),
        "{err}"
    );
    let (code, _, err) = run(&home, &["supervise", "node"]);
    assert_eq!(code, 1, "{err}");
    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}");
    let end = Instant::now() + Duration::from_secs(10);
    while holder.try_wait().unwrap().is_none() {
        assert!(Instant::now() < end, "the supervisor outlived `agora down`");
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_dir_all(home);
}

/// #556: the front door's own log is opened as the supervisor's is. A `logs` folder that is a link to another folder is refused with
/// the log named: nothing is written there and nothing in it is rotated, and nothing starts.
#[test]
fn a_linked_logs_folder_is_refused_by_the_front_door() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let home = tmp("loglink");
    let repo = home.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"node\"]\nui = \"none\"\nnode_projects = [{}]\n",
            toml_string(&repo.to_string_lossy()),
        ),
    )
    .unwrap();
    let _down = Down(home.clone());
    let elsewhere = home.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    // Over the rotation limit, so a rotation through the link would rename it.
    let big = "x".repeat(6 * 1024 * 1024);
    std::fs::write(elsewhere.join("node.log"), &big).unwrap();
    agora_platform::link_dir(&elsewhere, &home.join("logs")).unwrap();
    let (code, out, err) = run(&home, &[]);
    assert_ne!(code, 0, "{out}{err}");
    assert!(err.contains("node.log"), "{err}");
    assert!(err.contains("is a link"), "{err}");
    assert_eq!(
        std::fs::metadata(elsewhere.join("node.log")).unwrap().len(),
        big.len() as u64,
        "the log in the link's target was written to or rotated"
    );
    assert!(!elsewhere.join("node.log.1").exists());
    assert!(lock_pid(&home, "node").is_none_or(|p| !alive(p)));
    let _ = std::fs::remove_dir_all(home);
}

/// ADR-0104: the turn `agent` said `word` in, as written in its node's transcript file (the agent's own entry, not the person's).
fn written_answer(home: &Path, agent: &str, word: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(home.join(format!("data/transcripts/{agent}.jsonl")))
    else {
        return false;
    };
    text.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .any(|v| {
            v["entry"]["text"] == word
                && v["entry"]["role"] == agora_protocol::v1::ChatRole::Agent as i32
        })
}

/// The usage a stopped node logged for `agent`: (input, output) summed over its `AgentUsageReported` events.
fn logged_usage(home: &Path, agent: &str) -> (u64, u64) {
    let events =
        agora_node::daemon::EventSink::open_with_cap(&home.join("data/events"), "local", 1 << 30)
            .expect("the node's event log");
    events
        .events_after(0)
        .iter()
        .filter_map(|e| match &e.body {
            Some(agora_protocol::v1::event::Body::AgentUsageReported(u)) if u.agent_id == agent => {
                Some((u.input_tokens, u.output_tokens))
            }
            _ => None,
        })
        .fold((0, 0), |(i, o), (a, b)| (i + a, o + b))
}

/// A home whose machine runs a node only, for the project `proj` (a Git repository), with the agent kind `k`: the fake adapter.
fn node_home_with_an_adapter_kind(tag: &str) -> (Tmp, PathBuf) {
    let home = tmp(tag);
    let repo = home.join("proj");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    std::fs::create_dir_all(home.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
    std::fs::write(
        home.join("manifests/k.toml"),
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{}, \"--adapter\"]\n",
            toml_string(&fake_agent().to_string_lossy()),
        ),
    )
    .unwrap();
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"node\"]\nui = \"none\"\nnode_projects = [{}]\n",
            toml_string(&repo.to_string_lossy()),
        ),
    )
    .unwrap();
    (home, repo)
}

/// However a test ends, the agents the holder keeps are stopped too (`agora down` stops only the node).
struct DownAgents(PathBuf);

impl Drop for DownAgents {
    fn drop(&mut self) {
        let _ = agora(&self.0, &["down", "--agents"]).output();
    }
}

/// The agent kind `slow`, an adapter that never answers (it would wait 60 s), in `home`. Dropped, it ends the adapter that was started
/// (the holder runs it in a session of its own, so it outlives the node and the holder): it writes its pid where this finds it.
#[cfg(unix)]
struct SlowKind(PathBuf);

#[cfg(unix)]
impl SlowKind {
    fn add(home: &Path) -> SlowKind {
        let pid_file = home.join("slow.pid");
        std::fs::write(
            home.join("manifests/slow.toml"),
            format!(
                "kind = \"slow\"\ndisplay_name = \"Slow\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [\"/bin/sh\", \"-c\", {}]\n",
                toml_string(&format!("echo $$ > '{}'; exec sleep 60", pid_file.display())),
            ),
        )
        .unwrap();
        SlowKind(pid_file)
    }
}

#[cfg(unix)]
impl Drop for SlowKind {
    fn drop(&mut self) {
        if let Some(pid) = std::fs::read_to_string(&self.0)
            .ok()
            .and_then(|t| t.trim().parse::<u32>().ok())
        {
            let _ = agora_platform::terminate_process(pid);
        }
    }
}

/// The agent id `agora agent start` printed.
fn agent_id_in(out: &str) -> String {
    out.split_whitespace()
        .find(|w| w.starts_with("agent-"))
        .expect("an agent id")
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
        .to_string()
}

/// ADR-0104 O2: `agora down` stops the node cleanly. Its structured agent, which the terminal holder runs, keeps running, and what the
/// node still held of the turn it just finished is on disk after the stop: the answer in the conversation's file and the usage the
/// node gathers for 5 s before it logs it (lost on every planned stop before, which ended the node like a kill). Then the same with a
/// holder that does not answer (stopped by the test): the node still stops within its deadline and `agora down` succeeds.
#[test]
fn agora_down_stops_the_node_cleanly_and_its_kept_agent_loses_nothing() {
    if !agora_platform::HOLDER_BUILT || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (home, repo) = node_home_with_an_adapter_kind("o2");
    let _down = DownAgents(home.clone());
    let up = || {
        let (code, out, err) = run(&home, &[]);
        assert_eq!(code, 0, "{out}{err}{}", logs(&home));
        wait_for("the node", Duration::from_secs(30), || {
            run(&home, &["agent", "list"]).0 == 0
        });
    };
    // Stops the node with `agora down`, which must succeed within its own wait, and say the agent keeps running.
    let down = || {
        let stopping = Instant::now();
        let (code, out, err) = run(&home, &["down"]);
        assert_eq!(code, 0, "{out}{err}");
        assert!(out.contains("1 agent keeps running"), "{out}");
        assert!(stopping.elapsed() < Duration::from_secs(10));
        assert!(!home.join("run/node.lock").exists());
    };
    // A turn, waited for until its answer is in the transcript file (the writer runs once a second); its usage is still being gathered.
    let turn = |id: &str, word: &str| {
        let (code, out, err) = run(&home, &["agent", "prompt", id, word]);
        assert_eq!(code, 0, "{out}{err}");
        wait_for("the answer on disk", Duration::from_secs(20), || {
            written_answer(&home, id, word)
        });
    };

    up();
    let (code, out, err) = run(
        &home,
        &["agent", "start", "k", "--cwd", &repo.to_string_lossy()],
    );
    assert_eq!(code, 0, "{out}{err}");
    let id = agent_id_in(&out);
    turn(&id, "first");
    down();
    // A clean stop on every system (ADR-0104 O2; Windows: the node's stop event, M2.6): the usage still being gathered is logged.
    assert_eq!(
        logged_usage(&home, &id),
        (10, 5),
        "the usage the node was still gathering when it stopped"
    );

    // The next node takes the agent up; this time its holder does not answer when the node stops (Unix: paused with `SIGSTOP`; on
    // Windows the node is stopped the same way with a holder that answers).
    up();
    turn(&id, "second");
    if cfg!(unix) {
        let holder: u32 = std::fs::read_to_string(home.join("run/hold.pid"))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let pause = |signal: &str| {
            assert!(Command::new("kill")
                .args([signal, &holder.to_string()])
                .status()
                .unwrap()
                .success());
        };
        pause("-STOP");
        struct Resume(u32);
        impl Drop for Resume {
            fn drop(&mut self) {
                let _ = Command::new("kill")
                    .args(["-CONT", &self.0.to_string()])
                    .status();
            }
        }
        let resume = Resume(holder);
        std::thread::sleep(Duration::from_millis(300));
        down();
        drop(resume);
    } else {
        down();
    }
    assert_eq!(logged_usage(&home, &id), (20, 11));
    let (code, out, err) = run(&home, &["down", "--agents"]);
    assert_eq!(code, 0, "{out}{err}");
    let _ = std::fs::remove_dir_all(home);
}

/// ADR-0050 with ADR-0104 O2 (t-557), and ADR-0160 Amendment C since t-11636 step D: a plain `agora down` keeps both agents, the
/// unconfined one and the confined one, which the holder now keeps too; the confined agent keeps its permissions on its folder while it
/// runs. Once the holder ended it (`agora down --agents`), the next node's start takes them back (decision 4: the holder's end is the
/// job's end). Windows only: confinement there labels the folder and adds the agent's own SID to it.
#[test]
fn agora_down_keeps_a_kept_confined_agent_and_the_next_start_takes_back_its_permissions() {
    if !agora_platform::HOLDER_BUILT || !agora_platform::NARROW_GIT_WRITES {
        return;
    }
    let home = tmp("conf-down");
    // Outside the node's home, which a confined agent is never given (`directory.protected`).
    let repo = tmp("conf-down-proj");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    // What sandbox-recipes.md asks of a folder an agent may write: no inherited `Users` entry, the user with Full control.
    let who = Command::new("whoami").output().unwrap();
    let who = String::from_utf8_lossy(&who.stdout).trim().to_string();
    let out = Command::new("icacls")
        .arg(&repo)
        .args(["/inheritance:r", "/grant:r"])
        .arg(format!("{who}:(OI)(CI)F"))
        .args(["/grant:r", "*S-1-5-18:(OI)(CI)F", "/Q"])
        .output()
        .unwrap();
    assert!(out.status.success(), "icacls: {out:?}");
    // Two kinds that run until they are ended; only `boxed` is confined (a kind line raises the default, which is off).
    std::fs::create_dir_all(home.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
    for kind in ["held", "boxed"] {
        std::fs::write(
            home.join(format!("manifests/{kind}.toml")),
            format!("kind = \"{kind}\"\ndisplay_name = \"{kind}\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"cmd.exe\", \"/c\", \"ping -n 300 127.0.0.1 > nul\"]\n"),
        )
        .unwrap();
    }
    std::fs::create_dir_all(home.join("data")).unwrap();
    std::fs::write(home.join("data/policy"), "sandbox.kind.boxed = worktree\n").unwrap();
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"node\"]\nui = \"none\"\nnode_projects = [{}]\n",
            toml_string(&repo.to_string_lossy()),
        ),
    )
    .unwrap();
    let _down = DownAgents(home.clone());
    // The switch for this node only (off by default until the maintainer turns it on); the tests here share one process.
    let out = agora(&home, &[])
        .env("AGORA_WINDOWS_CONFINEMENT", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}{}", logs(&home));
    wait_for("the node", Duration::from_secs(30), || {
        run(&home, &["agent", "list"]).0 == 0
    });
    let folder_acl = || {
        let out = Command::new("icacls").arg(&repo).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    for kind in ["held", "boxed"] {
        let (code, out, err) = run(
            &home,
            &["agent", "start", kind, "--cwd", &repo.to_string_lossy()],
        );
        assert_eq!(code, 0, "{kind}: {out}{err}{}", logs(&home));
    }
    // The confined agent runs: its folder carries the Low label and an entry for the agent's own SID.
    wait_for(
        "the confined agent's grants",
        Duration::from_secs(30),
        || {
            let acl = folder_acl();
            acl.contains("Mandatory Label") && acl.contains("S-1-5-21-")
        },
    );
    wait_for(
        "the holder to keep both agents",
        Duration::from_secs(30),
        || {
            std::fs::read_to_string(home.join("run/hold.pid"))
                .is_ok_and(|t| t.trim_end().ends_with(" 2"))
        },
    );

    let (code, out, err) = run(&home, &["down"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("2 agents keep running"), "{out}");
    assert!(!home.join("run/node.lock").exists());
    // No node runs now: the kept confined agent runs on with its permissions.
    let acl = folder_acl();
    assert!(
        acl.contains("Mandatory Label") && acl.contains("S-1-5-21-"),
        "the kept confined agent lost its permissions with the node: {acl}"
    );
    assert!(
        std::fs::read_to_string(home.join("run/hold.pid"))
            .is_ok_and(|t| t.trim_end().ends_with(" 2")),
        "the agents did not survive the stop"
    );
    // The holder ends them; the next node's start takes the permissions back.
    let (code, out, err) = run(&home, &["down", "--agents"]);
    assert_eq!(code, 0, "{out}{err}");
    let out = agora(&home, &[])
        .env("AGORA_WINDOWS_CONFINEMENT", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}{}", logs(&home));
    wait_for("the node again", Duration::from_secs(30), || {
        run(&home, &["agent", "list"]).0 == 0
    });
    wait_for(
        "the next start to take the permissions back",
        Duration::from_secs(30),
        || {
            let acl = folder_acl();
            !acl.contains("Mandatory Label") && !acl.contains("S-1-5-21-")
        },
    );
    drop(_down);
    let _ = std::fs::remove_dir_all(home);
    let _ = std::fs::remove_dir_all(repo);
}

/// Sends `signal` (a `kill` name such as `TERM`) to a process this test started.
#[cfg(unix)]
fn signal(pid: u32, signal: &str) {
    assert!(Command::new("kill")
        .args([&format!("-{signal}"), &pid.to_string()])
        .status()
        .unwrap()
        .success());
}

/// Waits up to `limit` for `child` to end; how it ended and how long that took.
#[cfg(unix)]
fn ended_within(
    child: &mut std::process::Child,
    limit: Duration,
) -> Option<(std::process::ExitStatus, Duration)> {
    let began = Instant::now();
    while began.elapsed() < limit {
        if let Some(status) = child.try_wait().unwrap() {
            return Some((status, began.elapsed()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// ADR-0104 O2 (review of #1108): a stop request while the node is still starting (here it waits for a link folder it cannot read
/// yet, which it tries again for 15 s) ends it at once, as before the clean stop: there is nothing to keep yet.
#[cfg(unix)]
#[test]
fn a_node_stopped_while_it_starts_ends_at_once() {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::ExitStatusExt;
    let home = tmp("o2-start");
    let link = home.join("link");
    std::fs::create_dir_all(&link).unwrap();
    std::fs::set_permissions(&link, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&link).is_ok() {
        // A user who can read it anyway (root): there is no slow start to stop here.
        let _ = std::fs::set_permissions(&link, std::fs::Permissions::from_mode(0o700));
        return;
    }
    let mut node = agora(&home, &["node", "run"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(node.try_wait().unwrap().is_none(), "the node did not wait");
    signal(node.id(), "TERM");
    let ended = ended_within(&mut node, Duration::from_secs(10));
    let _ = node.kill();
    let _ = std::fs::set_permissions(&link, std::fs::Permissions::from_mode(0o700));
    let (status, took) = ended.expect("the node did not end");
    assert_eq!(status.signal(), Some(15), "{status:?}");
    assert!(took < Duration::from_secs(2), "it took {took:?}");
    let _ = std::fs::remove_dir_all(home);
}

/// ADR-0104 O2 (review of #1108): a stop request the node was started ignoring (`nohup`, a background job) stays ignored, as before
/// the clean stop; the others still stop it cleanly, and it ends as that signal ends it.
#[cfg(unix)]
#[test]
fn a_node_started_ignoring_hangups_keeps_ignoring_them() {
    use std::os::unix::process::ExitStatusExt;
    let home = tmp("o2-nohup");
    fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
    let mut node = Command::new("sh")
        .args(["-c", "trap '' HUP; exec \"$0\" node run", AGORA])
        .env("AGORA_HOME", &home)
        .envs(login_stand_in::env())
        .env("AGORA_LANG", "en")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the node's socket", Duration::from_secs(60), || {
        home.join("node.sock").exists()
    });
    signal(node.id(), "HUP");
    std::thread::sleep(Duration::from_secs(1));
    let still = node.try_wait().unwrap();
    if still.is_none() {
        signal(node.id(), "TERM");
    }
    let ended = ended_within(&mut node, Duration::from_secs(10));
    let _ = node.kill();
    assert!(still.is_none(), "a hangup it ignored stopped it: {still:?}");
    let (status, _) = ended.expect("the node did not end");
    assert_eq!(status.signal(), Some(15), "{status:?}");
    let _ = std::fs::remove_dir_all(home);
}

/// #1119 item 4: one stop that reaches the node twice at once (Ctrl-C on a foreground `agora supervise node` signals the node and its
/// supervisor, which passes its own on as `SIGTERM`) is one request: the node stops cleanly and ends as the first signal ends it. Before,
/// the second ended it at once, as a second request does, and the clean stop was skipped.
///
/// The stop is made to take a while (an agent is being started: its adapter never answers `initialize`, and the stop waits up to 2 s
/// for the supervisor), so the second signal comes while it runs.
#[cfg(unix)]
#[test]
fn a_stop_that_reaches_the_node_twice_at_once_still_stops_it_cleanly() {
    use std::os::unix::process::ExitStatusExt;
    if !agora_platform::HOLDER_BUILT || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (home, repo) = node_home_with_an_adapter_kind("o2-echo");
    let _slow = SlowKind::add(&home);
    let _down = DownAgents(home.clone());
    let mut node = agora(&home, &["node", "run"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the node", Duration::from_secs(60), || {
        run(&home, &["agent", "list"]).0 == 0
    });
    let mut starting = agora(
        &home,
        &["agent", "start", "slow", "--cwd", &repo.to_string_lossy()],
    )
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    // The start is waiting for the adapter's answer, under the supervisor's lock.
    std::thread::sleep(Duration::from_millis(1500));
    let pid = node.id().to_string();
    // A moment between them, so the first is taken first: two standard signals pending together are delivered lowest number first
    // (`SIGINT` before `SIGTERM` on Linux). Well under the second that makes them one stop, and the stop takes longer.
    assert!(Command::new("sh")
        .args(["-c", "kill -TERM \"$0\"; sleep 0.2; kill -INT \"$0\"", &pid])
        .status()
        .unwrap()
        .success());
    let ended = ended_within(&mut node, Duration::from_secs(10));
    let _ = node.kill();
    let _ = starting.kill();
    let _ = starting.wait();
    let (status, took) = ended.expect("the node did not end");
    assert_eq!(
        status.signal(),
        Some(15),
        "the second signal ended the node at once: {status:?} after {took:?}"
    );
    drop(_down);
    drop(_slow);
    let _ = std::fs::remove_dir_all(home);
}

/// The agent's entry in the node's session ledger, read from its file.
fn ledger_entry(home: &Path, id: &str) -> Option<serde_json::Value> {
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(home.join("data/sessions/ledger.json")).ok()?)
            .ok()?;
    v["entries"]
        .as_array()?
        .iter()
        .find(|e| e["agent_id"] == id)
        .cloned()
}

/// The first number of a `pid start ...` file under `run/` (a role's lock, the holder's note).
fn pid_in(home: &Path, file: &str) -> u32 {
    std::fs::read_to_string(home.join("run").join(file))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

/// Shutdown safety: an OS shutdown or reboot. A login session's end (or launchd's, or systemd's for a node started outside its unit)
/// signals every process of the session at once: the node's supervisor (which passes it on to the node), the agents and the terminal
/// holder. An agent's end could then reach the node before it acted on its own stop (it polls for the request), and was recorded as the
/// agent having ended: after the reboot it was not offered to Resume. The rule itself is pinned by the ledger's unit test (this order
/// rarely hit the window before); this is the whole path. An end the node sees once a stop request has come is not an end: both
/// agents (a terminal one and a structured one) are interrupted at the next start, Resume brings each back in its own session, and what
/// the node wrote before (the conversation, the ledger) is all there.
#[cfg(unix)]
#[test]
fn an_os_shutdown_that_stops_the_node_and_its_agents_at_once_leaves_them_to_resume() {
    if !agora_platform::HOLDER_BUILT || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (home, repo) = node_home_with_an_adapter_kind("g11");
    // A terminal agent that resumes its own session, and says how it was started (`--resume <session>` when resumed).
    let probe = |file: &str| {
        vec![
            fake_agent().to_string_lossy().into_owned(),
            "--probe-directory".into(),
            home.join(file).to_string_lossy().into_owned(),
        ]
    };
    let mut resume = probe("resume-{pid}.json");
    resume.extend(["--resume".to_string(), "{session_id}".to_string()]);
    let q = |v: Vec<String>| serde_json::to_string(&v).unwrap();
    std::fs::write(
        home.join("manifests/probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"probe\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {}\n[resume]\nargv = {}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n",
            q(probe("start-{pid}.json")),
            q(resume)
        ),
    )
    .unwrap();
    let _down = DownAgents(home.clone());
    let up = || {
        let (code, out, err) = run(&home, &[]);
        assert_eq!(code, 0, "{out}{err}{}", logs(&home));
        wait_for("the node", Duration::from_secs(30), || {
            run(&home, &["agent", "list"]).0 == 0
        });
    };
    let start = |kind: &str| {
        let (code, out, err) = run(
            &home,
            &["agent", "start", kind, "--cwd", &repo.to_string_lossy()],
        );
        assert_eq!(code, 0, "{out}{err}");
        agent_id_in(&out)
    };
    let pid_of = |id: &str| {
        let mut pid = 0;
        wait_for(
            "the agent's process in the ledger",
            Duration::from_secs(20),
            || {
                pid = ledger_entry(&home, id)
                    .and_then(|e| e["pid"].as_u64())
                    .unwrap_or(0);
                pid > 0 && ledger_entry(&home, id).is_some_and(|e| e["session_id"] != "")
            },
        );
        pid
    };
    up();
    let structured = start("k");
    let terminal = start("probe");
    let (code, out, err) = run(&home, &["agent", "prompt", &structured, "first"]);
    assert_eq!(code, 0, "{out}{err}");
    wait_for("the answer on disk", Duration::from_secs(20), || {
        written_answer(&home, &structured, "first")
    });
    let agents = [pid_of(&structured), pid_of(&terminal)];
    let supervisor = pid_in(&home, "node.lock");
    let holder = pid_in(&home, "hold.pid");
    // The shutdown, in the order that let the agents' ends reach the node before it acted on its own stop: the node's supervisor (which
    // passes it on to the node), a moment later the agents, then the holder (processes this test started, never any other).
    assert!(Command::new("sh")
        .args([
            "-c",
            "kill -TERM \"$0\"; sleep 0.02; kill -TERM \"$1\" \"$2\"; sleep 0.3; kill -TERM \"$3\"",
            &supervisor.to_string(),
            &agents[0].to_string(),
            &agents[1].to_string(),
            &holder.to_string(),
        ])
        .status()
        .unwrap()
        .success());
    wait_for("the node's end", Duration::from_secs(20), || {
        agora_platform::process_start_time(supervisor).is_none()
    });
    wait_for("the holder's end", Duration::from_secs(20), || {
        agora_platform::process_start_time(holder).is_none()
    });
    for id in [&structured, &terminal] {
        let entry = ledger_entry(&home, id).unwrap();
        assert_eq!(entry["ended"], false, "the shutdown ended {id}: {entry}");
    }

    // After the reboot: both are offered to Resume, the conversation is there, and Resume brings each back in its own session.
    up();
    let (_, list, _) = run(&home, &["agent", "list"]);
    for id in [&structured, &terminal] {
        let entry = ledger_entry(&home, id).unwrap();
        assert_eq!(entry["ended"], false, "{entry}");
        assert!(entry["interrupted_at_ms"].as_u64().unwrap() > 0, "{entry}");
        assert!(
            list.lines()
                .any(|l| l.starts_with(&format!("{id}\t")) && l.ends_with("\tinterrupted\tresume")),
            "{list}"
        );
        let (code, out, err) = run(&home, &["agent", "resume", id]);
        assert_eq!(code, 0, "{out}{err}");
    }
    assert!(written_answer(&home, &structured, "first"));
    let (code, out, err) = run(&home, &["agent", "prompt", &structured, "again"]);
    assert_eq!(code, 0, "{out}{err}");
    wait_for(
        "the resumed agent's answer",
        Duration::from_secs(20),
        || written_answer(&home, &structured, "again"),
    );
    let session = ledger_entry(&home, &terminal).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    wait_for(
        "the terminal agent resumed in its session",
        Duration::from_secs(20),
        || {
            std::fs::read_dir(&home).unwrap().flatten().any(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.starts_with("resume-")
                    && name.ends_with(".json")
                    && std::fs::read_to_string(e.path()).is_ok_and(|t| t.contains(&session))
            })
        },
    );
    drop(_down);
    let _ = std::fs::remove_dir_all(home);
}

/// #1119 item 2: `agora down` while an agent is being started. The start holds the node's supervisor while its adapter answers
/// `initialize` (up to 30 s; here a program that never answers). The node's stop cannot have that lock in time, and still writes what
/// does not need it: the usage it was still gathering for another agent's turn. `agora down` succeeds within its wait. Before, the stop
/// waited for the lock until its 5 s deadline ended the process, and the usage was lost.
#[cfg(unix)]
#[test]
fn agora_down_while_an_agent_starts_still_keeps_the_usage_being_gathered() {
    if !agora_platform::HOLDER_BUILT || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (home, repo) = node_home_with_an_adapter_kind("o2-busy");
    let _slow = SlowKind::add(&home);
    let _down = DownAgents(home.clone());
    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    wait_for("the node", Duration::from_secs(30), || {
        run(&home, &["agent", "list"]).0 == 0
    });
    let cwd = repo.to_string_lossy().into_owned();
    let (code, out, err) = run(&home, &["agent", "start", "k", "--cwd", &cwd]);
    assert_eq!(code, 0, "{out}{err}");
    let id = agent_id_in(&out);
    let (code, out, err) = run(&home, &["agent", "prompt", &id, "first"]);
    assert_eq!(code, 0, "{out}{err}");
    wait_for("the answer on disk", Duration::from_secs(20), || {
        written_answer(&home, &id, "first")
    });
    let mut starting = agora(&home, &["agent", "start", "slow", "--cwd", &cwd])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // The start is waiting for the adapter's answer, under the supervisor's lock.
    std::thread::sleep(Duration::from_millis(1500));
    let stopping = Instant::now();
    let (code, out, err) = run(&home, &["down"]);
    let took = stopping.elapsed();
    let _ = starting.kill();
    let _ = starting.wait();
    assert_eq!(code, 0, "{out}{err}");
    assert!(took < Duration::from_secs(10), "{took:?}");
    assert_eq!(
        logged_usage(&home, &id),
        (10, 5),
        "the usage the node was still gathering when it stopped"
    );
    drop(_down);
    drop(_slow);
    let _ = std::fs::remove_dir_all(home);
}

/// The process ids `agora status` names for a displayed role: its own process and its supervisor.
#[cfg(unix)]
fn role_pids(status: &str, role: &str) -> Vec<u32> {
    let line = status
        .lines()
        .find(|l| l.starts_with(&format!("The {role} is running (process ")))
        .unwrap_or_default();
    // Only the numbers that follow "process " (the line also names a version, whose digits are no process).
    line.split("process ")
        .skip(1)
        .filter_map(|rest| {
            rest.split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse()
                .ok()
        })
        .collect()
}

/// The maintainer's question (2026-11-27): a whole machine that dies, hub and node together, comes back with its agents. A power loss
/// is every process of the machine killed at once (SIGKILL: nothing gets to write a last word): the hub, the node, their supervisors,
/// the terminal holder and the agents. When the machine starts again with `resume = "auto"`, with nobody doing anything: the hub and
/// the node are back and linked, both agents (a terminal one and a structured one) continue in their own sessions under their own ids,
/// and the structured agent's conversation is there and goes on.
#[cfg(unix)]
#[test]
fn a_power_loss_takes_hub_node_and_agents_at_once_and_all_come_back_by_themselves() {
    if !agora_platform::HOLDER_BUILT || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (home, repo) = node_home_with_an_adapter_kind("power-loss");
    let probe = |file: &str| {
        vec![
            fake_agent().to_string_lossy().into_owned(),
            "--probe-directory".into(),
            home.join(file).to_string_lossy().into_owned(),
        ]
    };
    let mut resume = probe("resume-{pid}.json");
    resume.extend(["--resume".to_string(), "{session_id}".to_string()]);
    let q = |v: Vec<String>| serde_json::to_string(&v).unwrap();
    std::fs::write(
        home.join("manifests/probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"probe\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {}\n[resume]\nargv = {}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n",
            q(probe("start-{pid}.json")),
            q(resume)
        ),
    )
    .unwrap();
    // This machine is the hub and a node, and resumes what it ran (as blackview is set up).
    let _down = DownAgents(home.clone());
    let port = up_on_free_port(&home, free_port, |port| {
        std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"hub\", \"node\"]\nui = \"none\"\nhub_listen = \"127.0.0.1:{port}\"\nhub_names = [\"localhost\"]\nhub_dir = {}\nnode_projects = [{}]\nresume = \"auto\"\n",
            toml_string(&home.join("hub").to_string_lossy()),
            toml_string(&repo.to_string_lossy()),
        ),
    )
      .unwrap();
    });
    let linked = format!("connected to wss://localhost:{port} as ");
    let up = || {
        let (code, out, err) = run(&home, &[]);
        assert_eq!(code, 0, "{out}{err}{}", logs(&home));
        let mut s = String::new();
        wait_for(
            "the hub and the node, linked",
            Duration::from_secs(90),
            || {
                s = run(&home, &["status"]).1;
                s.contains("The Agora service is running (process")
                    && s.contains("The local service is running (process")
                    && has_row(&s, &linked)
            },
        );
        s
    };
    let start = |kind: &str| {
        let (code, out, err) = run(
            &home,
            &["agent", "start", kind, "--cwd", &repo.to_string_lossy()],
        );
        assert_eq!(code, 0, "{out}{err}");
        agent_id_in(&out)
    };
    let pid_of = |id: &str| {
        let mut pid = 0;
        wait_for(
            "the agent's process in the ledger",
            Duration::from_secs(20),
            || {
                pid = ledger_entry(&home, id)
                    .and_then(|e| e["pid"].as_u64())
                    .unwrap_or(0);
                pid > 0 && ledger_entry(&home, id).is_some_and(|e| e["session_id"] != "")
            },
        );
        u32::try_from(pid).unwrap()
    };

    let status = up();
    let structured = start("k");
    let terminal = start("probe");
    let (code, out, err) = run(&home, &["agent", "prompt", &structured, "first"]);
    assert_eq!(code, 0, "{out}{err}");
    wait_for("the answer on disk", Duration::from_secs(20), || {
        written_answer(&home, &structured, "first")
    });
    let session = ledger_entry(&home, &terminal).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let old_terminal = pid_of(&terminal);
    let mut everything: Vec<u32> = role_pids(&status, "Agora service");
    everything.extend(role_pids(&status, "local service"));
    everything.push(pid_in(&home, "hold.pid"));
    everything.extend([pid_of(&structured), old_terminal]);
    assert!(
        everything.len() >= 6,
        "hub, node, two supervisors, the holder and two agents: {everything:?}\n{status}"
    );

    // The power goes: every one of these processes (all started by this test) is killed at once.
    let mut kill = Command::new("kill");
    kill.arg("-KILL");
    for p in &everything {
        kill.arg(p.to_string());
    }
    let _ = kill.status().unwrap();
    wait_for("every process gone", Duration::from_secs(20), || {
        everything
            .iter()
            .all(|p| agora_platform::process_start_time(*p).is_none())
    });

    // The machine starts again. Nobody resumes anything by hand.
    up();
    wait_for(
        "the terminal agent back in its own session",
        Duration::from_secs(60),
        || {
            std::fs::read_dir(&home).unwrap().flatten().any(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.starts_with("resume-")
                    && std::fs::read_to_string(e.path()).is_ok_and(|t| t.contains(&session))
            })
        },
    );
    wait_for(
        "both agents running again under their own ids",
        Duration::from_secs(60),
        || {
            let (_, list, _) = run(&home, &["agent", "list"]);
            [&structured, &terminal].iter().all(|id| {
                list.lines()
                    .any(|l| l.starts_with(&format!("{id}\t")) && l.contains("\trunning"))
            })
        },
    );
    // The ledger names the new process once the node wrote it (an entry can still hold the old one for a moment after "running").
    wait_for(
        "a new process, the same agent",
        Duration::from_secs(30),
        || {
            ledger_entry(&home, &terminal)
                .and_then(|e| e["pid"].as_u64())
                .is_some_and(|p| p > 0 && p != u64::from(old_terminal))
        },
    );
    assert!(
        written_answer(&home, &structured, "first"),
        "the conversation is kept"
    );
    let (code, out, err) = run(&home, &["agent", "prompt", &structured, "again"]);
    assert_eq!(code, 0, "{out}{err}");
    wait_for(
        "the resumed structured agent's answer",
        Duration::from_secs(30),
        || written_answer(&home, &structured, "again"),
    );
    drop(_down);
    let _ = agora(&home, &["down"]).output();
    let _ = std::fs::remove_dir_all(home);
}

/// t-13524: agents that crashed wait for the node to start them again, 1 s after the first crash, then 2, then 4. The node stops inside
/// that wait (`how`), which the test makes certain by crashing each agent three times and seeing both ends on disk first. Neither agent
/// had finished and nobody stopped it: the next start offers both to Resume. (Terminal agents: a structured one that crashed never read as ended.)
fn a_node_that_goes_while_crashed_agents_wait(tag: &str, how: fn(&Path)) {
    if !agora_platform::HOLDER_BUILT || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (home, repo) = node_home_with_an_adapter_kind(tag);
    let probe = |file: &str| {
        vec![
            fake_agent().to_string_lossy().into_owned(),
            "--probe-directory".into(),
            home.join(file).to_string_lossy().into_owned(),
        ]
    };
    let mut resume = probe("resume-{pid}.json");
    resume.extend(["--resume".to_string(), "{session_id}".to_string()]);
    let q = |v: Vec<String>| serde_json::to_string(&v).unwrap();
    std::fs::write(
        home.join("manifests/probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"probe\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {}\n[resume]\nargv = {}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n",
            q(probe("start-{pid}.json")),
            q(resume)
        ),
    )
    .unwrap();
    let _down = DownAgents(home.clone());
    let up = || {
        let (code, out, err) = run(&home, &[]);
        assert_eq!(code, 0, "{out}{err}{}", logs(&home));
        // What it answered and logged goes into the failure: the home is gone afterwards.
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let (code, out, err) = run(&home, &["agent", "list"]);
            if code == 0 {
                break;
            }
            assert!(
                Instant::now() < end,
                "the node did not answer in 30 s: {out}{err}{}",
                logs(&home)
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    };
    let pid = |id: &str| {
        ledger_entry(&home, id)
            .and_then(|e| e["pid"].as_u64())
            .and_then(|p| u32::try_from(p).ok())
            .unwrap_or(0)
    };
    up();
    let agents = [1, 2].map(|_| {
        let (code, out, err) = run(
            &home,
            &["agent", "start", "probe", "--cwd", &repo.to_string_lossy()],
        );
        assert_eq!(code, 0, "{out}{err}");
        agent_id_in(&out)
    });
    for crash in 1..=3 {
        wait_for("both agents' processes", Duration::from_secs(30), || {
            agents.iter().all(|id| {
                pid(id) > 0 && ledger_entry(&home, id).is_some_and(|e| e["session_id"] != "")
            })
        });
        // Both at once: the node restarts a crashed agent after 1 s, and the wait below needs both crashes on disk together, so the
        // agents are still waiting for their restart when the node ends (t-15533).
        kill_all_outright(&agents.each_ref().map(|id| pid(id)));
        wait_for(
            &format!("crash {crash} of both on disk"),
            Duration::from_secs(20),
            || agents.iter().all(|id| pid(id) == 0),
        );
    }
    how(&home);
    let at_the_stop = agents.each_ref().map(|id| {
        let e = ledger_entry(&home, id).unwrap();
        assert_eq!(e["pid"], 0, "{id} was started again before the node went");
        format!("{id} ended {} end {}", e["ended"], e["end"])
    });
    up();
    let (_, list, _) = run(&home, &["agent", "list"]);
    for id in &agents {
        assert!(
            list.lines()
                .any(|l| l.starts_with(&format!("{id}\t")) && l.ends_with("\tinterrupted\tresume")),
            "{id} is not offered to Resume; at the stop {at_the_stop:?}; now:\n{list}"
        );
    }
    drop(_down);
    let _ = std::fs::remove_dir_all(&*home);
}

#[test]
fn an_agent_that_waits_for_its_restart_when_the_node_stops_is_offered_to_resume() {
    a_node_that_goes_while_crashed_agents_wait("wait-stop", |home| {
        let (code, out, err) = run(home, &["down"]);
        assert_eq!(code, 0, "{out}{err}");
    });
}

#[test]
fn an_agent_that_waits_for_its_restart_when_the_node_is_killed_is_offered_to_resume() {
    a_node_that_goes_while_crashed_agents_wait("wait-kill", |home| {
        let supervisor = lock_pid(home, "node").unwrap();
        let node = supervised_child(supervisor).unwrap();
        kill_outright(supervisor);
        // On some systems the supervisor's end takes the node with it.
        if alive(node) {
            let _ = std::panic::catch_unwind(|| kill_outright(node));
        }
        wait_for("the node's end", Duration::from_secs(20), || !alive(node));
    });
}

/// t-13637's follow-up: `agora` right after the node's supervisor was killed, while the node it leaves still answers (here it is stopped
/// before it can end, elsewhere its last threads close its socket a moment later). It used to say all was well and start nothing. A node
/// started by hand, which holds no lock, is still taken as running beside an ended supervisor's lock.
#[cfg(unix)]
#[test]
fn a_node_that_ends_after_its_killed_supervisor_is_started_again() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (home, _) = node_home_with_an_adapter_kind("orphan");
    let _down = Down(home.to_path_buf());
    // The lock's process is still there when `agora` looks and ends while it waits: that is no failed start either.
    let lock = home.join("run/node.lock");
    std::fs::create_dir_all(home.join("run")).unwrap();
    let mut ending = Command::new("sleep").arg("2").spawn().unwrap();
    let start = agora_platform::process_start_time(ending.id()).unwrap();
    std::fs::write(&lock, format!("{} {start}\n", ending.id())).unwrap();
    let (code, out, err) = std::thread::scope(|s| {
        s.spawn(|| ending.wait().unwrap());
        run(&home, &[])
    });
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));

    let supervisor = lock_pid(&home, "node").unwrap();
    let node = supervised_child(supervisor).unwrap();
    signal(node, "STOP");
    kill_outright(supervisor);
    wait_for("the supervisor's end", Duration::from_secs(20), || {
        !alive(supervisor)
    });
    let (code, out, err) = std::thread::scope(|s| {
        let up = s.spawn(|| run(&home, &[]));
        std::thread::sleep(Duration::from_secs(1));
        signal(node, "CONT");
        up.join().unwrap()
    });
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    wait_for("the first node's end", Duration::from_secs(20), || {
        !alive(node)
    });
    let (code, out, err) = run(&home, &["agent", "list"]);
    assert_eq!(code, 0, "nothing runs: {out}{err}{}", logs(&home));
    let by = lock_pid(&home, "node").unwrap();
    assert!(by != supervisor && alive(by), "supervised by {by}");
    assert_eq!(run(&home, &["down"]).0, 0);

    // By hand, beside the lock of a supervisor that ended.
    let mut hand = Client(agora(&home, &["node", "run"]).spawn().unwrap());
    wait_for("the node run by hand", Duration::from_secs(30), || {
        run(&home, &["agent", "list"]).0 == 0
    });
    std::fs::write(&lock, format!("{supervisor} 1\n")).unwrap();
    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    assert!(hand.0.try_wait().unwrap().is_none(), "it still runs");
    assert!(!lock.exists(), "no second node, and the old lock is gone");
}

/// When a dying node after a killed supervisor already closed `node.sock` but still
/// holds `data.lock` longer than `HOME_LOCK_WAIT` (1 s), `agora` must wait in
/// `ends_after_its_supervisor` until the lock is released instead of starting a second node that
/// fails with `AddrInUse`.
#[test]
fn a_node_holding_data_lock_after_its_killed_supervisor_is_waited_for() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (home, _) = node_home_with_an_adapter_kind("orphan-datalock");
    let _down = Down(home.to_path_buf());
    let data = home.join("data");
    let run_dir = home.join("run");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&run_dir).unwrap();

    // Dead supervisor lock (a process that already exited).
    let mut dead = agora(&home, &["--version"]).spawn().unwrap();
    let _ = dead.wait().unwrap();
    std::fs::write(run_dir.join("node.lock"), format!("{} 1\n", dead.id())).unwrap();

    // Hold `data.lock` exclusively with no `node.sock` for 2.5 s (> HOME_LOCK_WAIT = 1 s).
    let lock_file =
        agora_platform::open_lock_private(&data.join(agora_node::daemon::HOME_LOCK_FILE)).unwrap();
    lock_file.try_lock().unwrap();
    let (code, out, err) = std::thread::scope(|s| {
        let up = s.spawn(|| run(&home, &[]));
        std::thread::sleep(Duration::from_millis(2500));
        drop(lock_file);
        up.join().unwrap()
    });
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    assert_eq!(run(&home, &["agent", "list"]).0, 0, "{}", logs(&home));
    assert_eq!(run(&home, &["down"]).0, 0);
}

/// With no `run/node.lock` at all and `data.lock` held briefly (0.5 s <
/// `HOME_LOCK_WAIT`), `agora` must still start the node and wait its normal lock wait instead of
/// mistaking the brief holder for a running node and waiting 20 s for "not ready".
#[test]
fn a_node_without_a_supervisor_lock_and_briefly_held_data_lock_starts() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let (home, _) = node_home_with_an_adapter_kind("brief-datalock");
    let _down = Down(home.to_path_buf());
    let data = home.join("data");
    std::fs::create_dir_all(&data).unwrap();

    let lock_file =
        agora_platform::open_lock_private(&data.join(agora_node::daemon::HOME_LOCK_FILE)).unwrap();
    lock_file.try_lock().unwrap();
    let (code, out, err) = std::thread::scope(|s| {
        let up = s.spawn(|| run(&home, &[]));
        std::thread::sleep(Duration::from_millis(500));
        drop(lock_file);
        up.join().unwrap()
    });
    assert_eq!(code, 0, "{out}{err}{}", logs(&home));
    assert_eq!(run(&home, &["agent", "list"]).0, 0, "{}", logs(&home));
    assert_eq!(run(&home, &["down"]).0, 0);
}

/// t-13371: the Windows half of the test above. The end of a session reaches each process in the order of its shutdown level, the
/// node's hidden window as WM_ENDSESSION and an agent's console as its end. Here the order is chosen: `agents_first` ends two agents
/// 20 ms before the node's and its supervisor's windows hear the end, otherwise 20 ms after; a third agent is slow and is ended only
/// once the node has gone, then the holder. Returns the ledger's `ended` for each agent and whether each was offered to Resume after.
#[cfg(windows)]
fn windows_session_end(
    tag: &str,
    lead_ms: Option<u32>,
    clean: bool,
    cut: bool,
    then: Then,
) -> Vec<(String, bool, bool)> {
    let (home, repo) = node_home_with_an_adapter_kind(tag);
    let probe = |file: &str| {
        vec![
            fake_agent().to_string_lossy().into_owned(),
            "--probe-directory".into(),
            home.join(file).to_string_lossy().into_owned(),
        ]
    };
    let mut resume = probe("resume-{pid}.json");
    resume.extend(["--resume".to_string(), "{session_id}".to_string()]);
    let q = |v: Vec<String>| serde_json::to_string(&v).unwrap();
    std::fs::write(
        home.join("manifests/probe.toml"),
        format!(
            "kind = \"probe\"\ndisplay_name = \"probe\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {}\n[resume]\nargv = {}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n",
            q(probe("start-{pid}.json")),
            q(resume)
        ),
    )
    .unwrap();
    // An agent that ends cleanly (code 0) once told, as one that handles the console's closing by exiting: the trigger file.
    let trigger = home.join("clean-exit");
    std::fs::write(
        home.join("clean.ps1"),
        format!(
            "while (-not (Test-Path '{}')) {{ Start-Sleep -Milliseconds 50 }}\nexit 0\n",
            trigger.display()
        ),
    )
    .unwrap();
    let clean_launch = vec![
        "powershell.exe".to_string(),
        "-NoProfile".into(),
        "-ExecutionPolicy".into(),
        "Bypass".into(),
        "-File".into(),
        home.join("clean.ps1").to_string_lossy().into_owned(),
    ];
    std::fs::write(
        home.join("manifests/clean.toml"),
        format!(
            "kind = \"clean\"\ndisplay_name = \"clean\"\nversion = \"1\"\nmin_engine = 2\n[process]\nlaunch = {}\n[resume]\nargv = {}\n[session]\nid_args = [\"--session-id\", \"{{session_id}}\"]\n",
            q(clean_launch.clone()),
            q([clean_launch, vec!["--resume".into(), "{session_id}".into()]].concat())
        ),
    )
    .unwrap();
    // Posts WM_ENDSESSION (wParam 1, the session ends) to the AgoraSessionEnd windows of the processes named, as Windows does.
    let helper = home.join("end.ps1");
    std::fs::write(
        &helper,
        r#"param([string]$Order, [int]$Sup, [string]$Agents, [int]$LeadMs = 20, [string]$Trigger = "")
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class SE {
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32")] public static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static int PostEnd(uint want, int ends) {
    int n = 0;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p == want) {
        var sb = new StringBuilder(64); GetClassName(h, sb, 64);
        if (sb.ToString() == "AgoraSessionEnd") { PostMessage(h, 0x16, (IntPtr)ends, IntPtr.Zero); n++; }
      }
      return true;
    }, IntPtr.Zero);
    return n;
  }
}
"@
$node = (Get-CimInstance Win32_Process -Filter "ParentProcessId=$Sup" | Where-Object { $_.Name -eq 'agora.exe' } | Select-Object -First 1).ProcessId
$ids = $Agents.Split(',') | ForEach-Object { [int]$_ }
function Kill-Agents { if ($Trigger) { New-Item -ItemType File -Path $Trigger -Force | Out-Null; "trigger $Trigger" }; foreach ($a in $ids) { $pr = Get-Process -Id $a -ErrorAction SilentlyContinue; "kill $a $($pr.ProcessName) alive=$([bool]$pr)"; Stop-Process -Id $a -Force -ErrorAction Continue; "after $a alive=$([bool](Get-Process -Id $a -ErrorAction SilentlyContinue))" } }
if ($Order -eq 'cut') { Stop-Process -Id $Sup -Force; Stop-Process -Id $node -Force; Kill-Agents; "supervisor-windows 0 node-windows 0 node $node cut"; exit }
if ($Order -eq 'off') { if ($Trigger) { New-Item -ItemType File -Path $Trigger -Force | Out-Null; "trigger $Trigger" }; Start-Sleep -Milliseconds $LeadMs; $nNode = [SE]::PostEnd([uint32]$node, 0); "supervisor-windows 0 node-windows $nNode node $node called off"; exit }
if ($Order -eq 'agents') { Kill-Agents; Start-Sleep -Milliseconds $LeadMs }
$nSup = [SE]::PostEnd([uint32]$Sup, 1)
$nNode = [SE]::PostEnd([uint32]$node, 1)
if ($Order -ne 'agents') { Start-Sleep -Milliseconds 20; Kill-Agents }
"supervisor-windows $nSup node-windows $nNode node $node"
"#,
    )
    .unwrap();
    let _down = DownAgents(home.clone());
    let up = || {
        let (code, out, err) = run(&home, &[]);
        assert_eq!(code, 0, "{out}{err}{}", logs(&home));
        wait_for("the node", Duration::from_secs(30), || {
            run(&home, &["agent", "list"]).0 == 0
        });
    };
    let start = |kind: &str| {
        let (code, out, err) = run(
            &home,
            &["agent", "start", kind, "--cwd", &repo.to_string_lossy()],
        );
        assert_eq!(code, 0, "{out}{err}");
        agent_id_in(&out)
    };
    let pid_of = |id: &str| {
        let mut pid = 0;
        wait_for(
            "the agent's process in the ledger",
            Duration::from_secs(20),
            || {
                pid = ledger_entry(&home, id)
                    .and_then(|e| e["pid"].as_u64())
                    .unwrap_or(0);
                pid > 0 && ledger_entry(&home, id).is_some_and(|e| e["session_id"] != "")
            },
        );
        pid
    };
    up();
    let structured = start("k");
    let terminal = start(if clean { "clean" } else { "probe" });
    let slow = start("probe");
    let (code, out, err) = run(&home, &["agent", "prompt", &structured, "first"]);
    assert_eq!(code, 0, "{out}{err}");
    wait_for("the answer on disk", Duration::from_secs(20), || {
        written_answer(&home, &structured, "first")
    });
    let quick = [pid_of(&structured), pid_of(&terminal)];
    let late = pid_of(&slow);
    if then == Then::StoppedFirst {
        // t-15523: a person stops the terminal agent a second before the session's end.
        let (code, out, err) = run(&home, &["agent", "stop", &terminal]);
        assert_eq!(code, 0, "{out}{err}");
        std::thread::sleep(Duration::from_secs(1));
    }
    let supervisor = pid_in(&home, "node.lock");
    let holder = pid_in(&home, "hold.pid");
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&helper)
        .args([
            "-Order",
            if cut {
                "cut"
            } else if then == Then::CalledOff {
                "off"
            } else if lead_ms.is_some() {
                "agents"
            } else {
                "node"
            },
            "-Sup",
            &supervisor.to_string(),
            "-Agents",
            // The clean agent is not killed: told by the trigger, it ends by itself with code 0.
            &if clean {
                quick[0].to_string()
            } else {
                format!("{},{}", quick[0], quick[1])
            },
            "-LeadMs",
            &lead_ms.unwrap_or(20).to_string(),
            "-Trigger",
            &if clean {
                trigger.to_string_lossy().into_owned()
            } else {
                String::new()
            },
        ])
        .output()
        .unwrap();
    eprintln!(
        "{tag}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    // The supervisor hears nothing of the session's end (no window of its own); only the node does.
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        said.contains(if cut {
            "supervisor-windows 0 node-windows 0"
        } else {
            "supervisor-windows 0 node-windows 1"
        }),
        "{said}"
    );
    if then == Then::CalledOff {
        // The session goes on: the node does too, and is then stopped as a person stops it, with its agents.
        std::thread::sleep(Duration::from_secs(2));
        assert!(
            agora_platform::process_start_time(supervisor).is_some(),
            "the node ended at a session end that was called off:{}",
            logs(&home)
        );
        let (code, out, err) = run(&home, &["down", "--agents"]);
        assert_eq!(code, 0, "{out}{err}");
    }
    wait_for("the node's end", Duration::from_secs(20), || {
        agora_platform::process_start_time(supervisor).is_none()
    });
    // The slow agent outlives the node, as one Windows ends later; then the holder.
    let _ = agora_platform::terminate_process(late as u32);
    std::thread::sleep(Duration::from_millis(300));
    let _ = agora_platform::terminate_process(holder);
    wait_for("the holder's end", Duration::from_secs(20), || {
        agora_platform::process_start_time(holder).is_none()
    });
    // The supervisor did not start a second node after the session's end: the node said it was listening once.
    let log = logs(&home);
    assert_eq!(
        log.matches("Control socket:").count(),
        1,
        "a node started again after the session's end:{log}"
    );
    assert!(
        !log.contains("starting it again"),
        "the supervisor started the node again after the session's end:{log}"
    );
    for id in [&structured, &terminal, &slow] {
        let e = ledger_entry(&home, id).unwrap();
        eprintln!(
            "{tag}: {id} pid {} ended {} end {}",
            e["pid"], e["ended"], e["end"]
        );
    }
    let ended: Vec<bool> = [&structured, &terminal, &slow]
        .iter()
        .map(|id| ledger_entry(&home, id).unwrap()["ended"] == true)
        .collect();
    up();
    let (_, list, _) = run(&home, &["agent", "list"]);
    eprintln!("{tag}: after the restart:\n{list}");
    let result = [&structured, &terminal, &slow]
        .iter()
        .zip(ended)
        .map(|(id, ended)| {
            let offered = list
                .lines()
                .any(|l| l.starts_with(&format!("{id}\t")) && l.ends_with("\tinterrupted\tresume"));
            (id.to_string(), ended, offered)
        })
        .collect();
    drop(_down);
    let _ = std::fs::remove_dir_all(&*home);
    result
}

/// t-13371: the node hears the session's end before the agents end: none is recorded ended, all three are offered to Resume.
#[cfg(windows)]
#[test]
fn a_windows_session_end_heard_first_leaves_every_agent_to_resume() {
    for (id, ended, offered) in windows_session_end("se-node-first", None, false, false, Then::Ends)
    {
        assert!(!ended && offered, "{id}: ended {ended}, offered {offered}");
    }
}

/// t-13371: two agents end 20 ms before the node hears the session's end. They are not ended by a person: they must be offered too.
#[cfg(windows)]
#[test]
fn a_windows_session_end_that_reaches_agents_first_leaves_them_to_resume() {
    for (id, ended, offered) in
        windows_session_end("se-agents-first", Some(20), false, false, Then::Ends)
    {
        assert!(!ended && offered, "{id}: ended {ended}, offered {offered}");
    }
}

/// t-13524 (F518835): the agents ended 400 ms before the node hears the session's end: the killed terminal agent is then inside its
/// restart's wait, and was written down as finished (ended by itself) there, so it was not offered to Resume. CI run 51153704727 caught
/// the same at 20 ms when the node saw the exit first.
#[cfg(windows)]
#[test]
fn a_windows_session_end_inside_a_killed_agents_restart_wait_leaves_it_to_resume() {
    for (id, ended, offered) in
        windows_session_end("se-agents-400", Some(400), false, false, Then::Ends)
    {
        assert!(!ended && offered, "{id}: ended {ended}, offered {offered}");
    }
}

/// t-13371: as above, with the agents ended 3 s before the node hears the end: a node that hears late (the order Windows does not fix
/// between processes of one shutdown level). Shows what the ledger then says.
#[cfg(windows)]
#[test]
fn a_windows_session_end_heard_3_s_after_the_agents_ended() {
    for (id, ended, offered) in
        windows_session_end("se-agents-3s", Some(3000), false, false, Then::Ends)
    {
        assert!(!ended && offered, "{id}: ended {ended}, offered {offered}");
    }
}

/// t-13371, t-15523: an agent that ends cleanly (code 0) by itself 3 s before the node hears the session end, as one that exits when
/// Windows closes its console and the node hears late. The node asks to be told first, so this order should not come at a real log
/// off; the test sets it by hand. Its clean end is taken back at the session's end: offered to Resume like the others.
#[cfg(windows)]
#[test]
fn a_windows_session_end_heard_after_an_agent_ended_cleanly() {
    for (id, ended, offered) in
        windows_session_end("se-clean-3s", Some(3000), true, false, Then::Ends)
    {
        assert!(!ended && offered, "{id}: ended {ended}, offered {offered}");
    }
}

/// t-15523: a clean end 30 s before the session's end is the agent's own: it stays finished and is not offered. The others are.
#[cfg(windows)]
#[test]
fn a_clean_end_long_before_the_session_end_stays_finished() {
    let ends = windows_session_end("se-clean-30s", Some(30_000), true, false, Then::Ends);
    let terminal = ends[1].0.clone();
    for (id, ended, offered) in ends {
        let own = id == terminal;
        assert_eq!(
            (ended, offered),
            (own, !own),
            "{id}: ended {ended}, offered {offered}"
        );
    }
}

/// t-15523: an agent a person stopped a second before the session's end is never offered again.
#[cfg(windows)]
#[test]
fn an_agent_stopped_just_before_the_session_end_is_not_offered() {
    let ends = windows_session_end("se-stopped", None, false, false, Then::StoppedFirst);
    let terminal = ends[1].0.clone();
    for (id, ended, offered) in ends {
        let own = id == terminal;
        assert_eq!(
            (ended, offered),
            (own, !own),
            "{id}: ended {ended}, offered {offered}"
        );
    }
}

/// t-15523: a session end that is called off (`WM_ENDSESSION` saying it does not end) changes nothing: the node goes on, and an agent
/// that ended cleanly 3 s before stays finished and is not offered. `agora down --agents` then ends the others with the node, which
/// leaves them interrupted and offered, as always.
#[cfg(windows)]
#[test]
fn a_session_end_called_off_takes_no_clean_end_back() {
    let ends = windows_session_end("se-off", Some(3000), true, false, Then::CalledOff);
    let terminal = ends[1].0.clone();
    for (id, ended, offered) in ends {
        let own = id == terminal;
        assert_eq!(
            (ended, offered),
            (own, !own),
            "{id}: ended {ended}, offered {offered}"
        );
    }
}

/// t-15523: what [`windows_session_end`] does right before the session's end, or instead of it.
#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Then {
    /// The session ends.
    Ends,
    /// A person stops the terminal agent a second before it ends.
    StoppedFirst,
    /// The end is called off: the node goes on and is stopped with its agents afterwards.
    CalledOff,
}

/// t-13371: a power cut. The supervisor, the node and two agents end at once with no notice, then the slow one and the holder: the
/// ledger keeps no end for any, so after the start all three are interrupted and offered to Resume (or brought back by themselves).
#[cfg(windows)]
#[test]
fn after_a_power_cut_every_agent_is_offered_to_resume() {
    for (id, ended, offered) in windows_session_end("se-cut", None, false, true, Then::Ends) {
        assert!(!ended && offered, "{id}: ended {ended}, offered {offered}");
    }
}

/// t-19541: what a supervisor tells its node (that it restarts it into an update, and the program an update replaces) is the node's
/// alone. Given on to the agents, an Agora started in an agent's shell took it for its own, offered the update, and would have put it
/// over the outer program.
#[test]
fn what_a_supervisor_tells_its_node_reaches_no_agent_and_no_inner_node() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    const NAMES: [&str; 3] = ["AGORA_SUPERVISOR", "AGORA_PROGRAM", "AGORA_SUPERVISOR_PID"];
    let home = tmp("words");
    let (repo, seen) = (home.join("proj"), home.join("seen"));
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    // `update.auto` has the node write down whether it can take an update from here ([`agora_node::updates::AUTO_STATE_FILE`]).
    let prepare = |home: &Path| {
        for d in ["manifests", "data"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join("data/policy"), "update.auto = stable\n").unwrap();
    };
    prepare(&home);
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"node\"]\nui = \"none\"\nnode_projects = [{}]\n",
            toml_string(&repo.to_string_lossy()),
        ),
    )
    .unwrap();
    let launch = [
        &fake_agent().to_string_lossy(),
        "--write-env",
        &*seen.to_string_lossy(),
        NAMES[0],
        NAMES[1],
        NAMES[2],
        "AGORA_LANG",
    ]
    .map(toml_string)
    .join(", ");
    std::fs::write(
        home.join("manifests/probe.toml"),
        format!("kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{launch}]\n"),
    )
    .unwrap();
    let _down = DownAgents(home.to_path_buf());
    let mut outer = agora(&home, &["supervise", "node"]);
    for name in NAMES {
        outer.env_remove(name);
    }
    let outer = Client(
        outer
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait_for("the supervised node", Duration::from_secs(20), || {
        run(&home, &["agent", "list"]).0 == 0
    });
    let (code, out, err) = run(
        &home,
        &["agent", "start", "probe", "--cwd", &repo.to_string_lossy()],
    );
    assert_eq!(code, 0, "{out}{err}");
    wait_for("what the agent sees", Duration::from_secs(20), || {
        seen.exists()
    });
    assert_eq!(
        std::fs::read_to_string(&seen).unwrap(),
        "en\n",
        "the agent sees what the supervisor told the node"
    );
    let offered = |home: &Path| agora_node::updates::read_auto_state(&home.join("data"));
    let words = |auto: &str, off: &str| Some((auto.to_string(), off.to_string()));
    assert_eq!(offered(&home), words("stable", ""), "the node itself");
    drop(outer);

    // An agent that an earlier node started has the names already. On Unix a supervisor also names itself to what it starts, so the
    // two names alone say nothing; on Windows nothing tells them apart.
    if cfg!(windows) {
        return;
    }
    let inner = tmp("words-in");
    prepare(&inner);
    std::fs::write(inner.join("outer-program"), "the outer program").unwrap();
    let node = Client(
        agora(&inner, &["node", "run", "--project"])
            .arg(&repo)
            .env(NAMES[0], "update-v1")
            .env(NAMES[1], inner.join("outer-program"))
            .env_remove(NAMES[2])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait_for("the inner node", Duration::from_secs(20), || {
        run(&inner, &["agent", "list"]).0 == 0
    });
    assert_eq!(offered(&inner), words("stable", "supervisor"));
    drop(node);
}
