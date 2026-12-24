//! t-13694 (macOS): on a Mac without Apple's command-line tools `/usr/bin/git` opens a dialog on each call. A node with an agent in a
//! checkout, and the doctor, never call it; once the tools are there, git is used without a restart. Apple's files are played below a
//! scratch folder (`AGORA_APPLE_ROOT`, debug builds only) by a git that only counts.
#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct Node(std::process::Child, PathBuf);
impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

fn program(at: &Path, body: &str) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    let _ = std::fs::remove_file(at);
    std::fs::write(at, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn command(root: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(AGORA);
    c.args(args)
        .current_dir(root.join("demo"))
        .env("AGORA_HOME", root.join("agora"))
        .env("HOME", root.join("user"))
        .env("AGORA_LANG", "en")
        .env("AGORA_APPLE_ROOT", root.join("apple"))
        // Only the stand-in is on the PATH: no `/usr/bin`, whose git is the real one of this Mac.
        .env(
            "PATH",
            format!("{}:/bin", root.join("apple/usr/bin").display()),
        );
    c
}

fn agora(root: &Path, args: &[&str]) -> (i32, String) {
    let out = command(root, args).output().expect("run agora");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr),
    )
}

#[test]
fn a_mac_without_the_command_line_tools_is_never_asked_for_them() {
    // Short: the node's socket lies below it.
    let root = PathBuf::from(format!("/tmp/agora-gsi-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, repo, apple) = (root.join("agora"), root.join("demo"), root.join("apple"));
    for dir in [home.join("manifests"), root.join("user"), repo.clone()] {
        std::fs::create_dir_all(dir).unwrap();
    }
    fake_agent_bin::hide_installed_host(&root, &home.join("manifests"));
    for args in [
        &["init", "-q", "-b", "main"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ],
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .status()
            .unwrap()
            .success());
    }
    let calls = root.join("calls");
    let tools = apple.join("Library/Developer/CommandLineTools");
    let stand_in = apple.join("usr/bin/git");
    program(
        &stand_in,
        &format!("echo \"$*\" >> '{}'\nexit 1", calls.display()),
    );
    program(&apple.join("usr/bin/xcode-select"), "exit 2");
    let script = home.join("tool.script.toml");
    std::fs::write(&script, "[[frame]]\ntext = \"ready\"\ndelay_ms = 120000\n").unwrap();
    std::fs::write(
        home.join("manifests/tool.toml"),
        format!(
            "kind = \"tool\"\ndisplay_name = \"Tool\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{:?}, \"--script\", {:?}]\n",
            fake_agent_bin::path(),
            script.to_string_lossy()
        ),
    )
    .unwrap();
    let node = command(&root, &["node", "run"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start node");
    let _node = Node(node, root.clone());
    let end = Instant::now() + Duration::from_secs(60);
    while agora_platform::local_connect(&home.join("node.sock")).is_err() {
        assert!(Instant::now() < end, "node did not create its socket");
        std::thread::sleep(Duration::from_millis(50));
    }

    let here = repo.to_string_lossy().into_owned();
    let (code, text) = agora(&root, &["agent", "start", "tool", "--cwd", &here]);
    assert_eq!(code, 0, "{text}");
    let (code, text) = agora(
        &root,
        &["agent", "start", "tool", "--cwd", &here, "--worktree"],
    );
    assert_ne!(code, 0, "{text}");
    // It sends the person to the doctor, whose own sentence names the command for a Mac (below).
    assert!(
        text.contains("Git is missing") && text.contains("agora doctor"),
        "{text}"
    );
    let (_, text) = agora(&root, &["doctor"]);
    assert!(
        text.lines()
            .any(|l| l.contains("Git is missing") && l.contains("xcode-select --install")),
        "{text}"
    );
    // The background look at the checkout comes a few seconds after the start.
    std::thread::sleep(Duration::from_secs(8));
    let said = std::fs::read_to_string(&calls).unwrap_or_default();
    assert_eq!(said, "", "the stand-in was called");

    // The tools arrive: the same node uses them.
    let real = Command::new("/usr/bin/xcrun")
        .args(["-f", "git"])
        .output()
        .unwrap();
    let real = String::from_utf8(real.stdout).unwrap();
    let run = format!("exec '{}' \"$@\"", real.trim());
    program(&stand_in, &run);
    program(
        &apple.join("usr/bin/xcode-select"),
        &format!("echo '{}'", tools.display()),
    );
    program(&tools.join("usr/bin/git"), &run);
    // What was a plain folder is a checkout now, which is another project's identity: that much is asked.
    let start = ["agent", "start", "tool", "--cwd", &here, "--worktree"];
    let (code, text) = agora(&root, &start);
    assert_ne!(code, 0, "{text}");
    assert!(
        text.contains("Git checkout now") && text.contains("--accept-project-id-change"),
        "{text}"
    );
    let (code, text) = agora(
        &root,
        &[&start[..], &["--accept-project-id-change"]].concat(),
    );
    assert_eq!(code, 0, "{text}");
}
