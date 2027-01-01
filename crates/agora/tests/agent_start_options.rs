//! t-10559: `agora agent start KIND --option ID` starts an agent with a launch option its kind declares (ADR-0059), checked by the node
//! exactly as the window's start is: the kind must declare it, and the machine's `skip_permissions` policy decides. `--prompt TEXT`
//! sends the agent its first instruction. A real node (`agora node run`) and its CLI; the agent is a shell that writes its arguments.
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

/// What `file` holds once something wrote a whole line to it (15 s at most).
fn written(file: &Path) -> String {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        if text.ends_with('\n') {
            return text;
        }
        assert!(Instant::now() < end, "{} was never written", file.display());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The screen rules of a kind whose box is `> ` under a `BOOT-FOOTER` line: idle and ready on an empty box, typed when it holds text.
/// Top-level keys and tables of their own, so they go before `[process]`.
const STARTUP_RULES: &str = r#"input_box = '^>[^\S\n]*([^\n]*?)[^\S\n]*$'
[[rules]]
id = "idle"
state = "idle"
priority = 1
region = "bottom_non_empty_lines(12)"
regex = '^>'
all = [{ contains = "BOOT-FOOTER" }]
[[ready]]
id = "empty"
state = "idle"
priority = 1
region = "bottom_non_empty_lines(12)"
regex = '^>[^\S\n]*$'
all = [{ contains = "BOOT-FOOTER" }]
[[typed]]
id = "typed"
state = "idle"
priority = 1
region = "bottom_non_empty_lines(12)"
regex = '^>[^\S\n]+\S'
all = [{ contains = "BOOT-FOOTER" }]
"#;

/// A node in its own home with the kind `opt` (one option that skips permissions, one that does not) and the policy `policy`, and the
/// project folder `demo` beside it.
fn node(name: &str, policy: &str) -> (NodeProc, PathBuf, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("agora-opt-{name}-{}", std::process::id()));
    let dir = short_socket::fixture_root(dir);
    let _ = std::fs::remove_dir_all(&dir);
    let (home, repo) = (dir.join("node"), dir.join("demo"));
    for d in [&home.join("manifests"), &home.join("data"), &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    fake_agent_bin::hide_installed_host(&dir, &home.join("manifests"));
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    // The agent writes its arguments, then the first line it reads (a prompt typed into its terminal), each to a file of its folder.
    std::fs::write(
        home.join("manifests/opt.toml"),
        "kind = \"opt\"\ndisplay_name = \"Opt\"\nversion = \"1\"\nmin_engine = 2\n\
         [process]\nlaunch = [\"/bin/sh\", \"-c\", \"echo \\\"args:$*\\\" > args.log; read line; echo \\\"$line\\\" > prompt.log; sleep 60\", \"opt\"]\n\
         [[launch.option]]\nid = \"skip-permissions\"\nlabel = \"option-skip-permissions\"\nargs = [\"--act-without-asking\"]\nskips_permissions = true\n\
         [[launch.option]]\nid = \"quiet\"\nlabel = \"option-skip-permissions\"\nargs = [\"--quiet\"]\n",
    )
    .unwrap();
    // Two kinds with startup rules (a `> ` box under `BOOT-FOOTER`), so a first instruction is refused until the box shows: `slow`
    // shows it after 1.5 s and reads one line, `late` never shows it and ends after 2 s.
    for (kind, script) in [
        (
            "slow",
            r#"printf 'SIGNING IN\n'; sleep 1.5; printf '\033[2J\033[HBOOT-FOOTER\n> '; read line; echo "$line" > prompt.log; sleep 60"#,
        ),
        ("late", "sleep 2"),
    ] {
        let launch = serde_json::to_string(&["/bin/sh", "-c", script]).unwrap();
        std::fs::write(
            home.join(format!("manifests/{kind}.toml")),
            format!("kind = \"{kind}\"\ndisplay_name = \"{kind}\"\nversion = \"1\"\nmin_engine = 1\n{STARTUP_RULES}[process]\nlaunch = {launch}\n"),
        )
        .unwrap();
    }
    std::fs::write(
        home.join("data/policy"),
        format!("sandbox.hold = off\n{policy}"),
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
    let end = Instant::now() + Duration::from_secs(60);
    while cli(&home, &["agent", "list"]).0 != 0 {
        assert!(Instant::now() < end, "the node did not answer");
        std::thread::sleep(Duration::from_millis(50));
    }
    (node, home, repo)
}

#[test]
fn an_option_named_on_the_command_line_starts_the_agent_with_it_and_the_prompt_reaches_it() {
    let (_node, home, repo) = node("allow", "");
    let (code, said) = cli(
        &home,
        &[
            "agent",
            "start",
            "opt",
            "--cwd",
            repo.to_str().unwrap(),
            "--option",
            "skip-permissions",
            "--option",
            "quiet",
            "--prompt",
            "first task",
        ],
    );
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("Started agent"), "{said}");
    assert!(said.contains("Sent the prompt"), "{said}");
    let args = written(&repo.join("args.log"));
    assert!(args.contains("--act-without-asking"), "{args}");
    assert!(args.contains("--quiet"), "{args}");
    assert_eq!(written(&repo.join("prompt.log")).trim(), "first task");
}

#[test]
fn a_help_word_after_the_agent_id_is_sent_as_prompt_text() {
    for (name, word) in [("long", "--help"), ("short", "-h")] {
        let (_node, home, repo) = node(&format!("prompt-help-word-{name}"), "");
        let (code, said) = cli(
            &home,
            &["agent", "start", "opt", "--cwd", repo.to_str().unwrap()],
        );
        assert_eq!(code, 0, "{said}");
        let (code, said) = cli(&home, &["agent", "prompt", "agent-1", word]);
        assert_eq!(code, 0, "{said}");
        assert_eq!(written(&repo.join("prompt.log")).trim(), word);
    }
}

#[test]
fn the_machine_s_policy_refuses_an_option_that_skips_permissions_and_nothing_starts() {
    let (_node, home, repo) = node("forbid", "skip_permissions = forbid\n");
    let (code, said) = cli(
        &home,
        &[
            "agent",
            "start",
            "opt",
            "--cwd",
            repo.to_str().unwrap(),
            "--option",
            "skip-permissions",
        ],
    );
    assert_ne!(code, 0, "{said}");
    assert!(!said.contains("Started agent"), "{said}");
    assert!(
        said.contains("agent.option_forbidden") && said.contains("skip-permissions"),
        "{said}"
    );
    // Control: the same node starts the kind with an option that does not skip permissions.
    let (code, said) = cli(
        &home,
        &[
            "agent",
            "start",
            "opt",
            "--cwd",
            repo.to_str().unwrap(),
            "--option",
            "quiet",
        ],
    );
    assert_eq!(code, 0, "{said}");
    let args = written(&repo.join("args.log"));
    assert!(
        args.contains("--quiet") && !args.contains("--act-without-asking"),
        "{args}"
    );
}

#[test]
fn an_option_the_kind_does_not_declare_is_refused() {
    let (_node, home, repo) = node("unknown", "");
    let (code, said) = cli(
        &home,
        &[
            "agent",
            "start",
            "opt",
            "--cwd",
            repo.to_str().unwrap(),
            "--option",
            "turbo",
        ],
    );
    assert_ne!(code, 0, "{said}");
    assert!(!said.contains("Started agent"), "{said}");
    assert!(said.contains("agent.option_invalid"), "{said}");
    assert!(!repo.join("args.log").exists());
}

#[test]
fn a_started_agent_whose_first_prompt_was_not_sent_is_named_and_the_start_still_succeeds() {
    let (_node, home, repo) = node("late", "");
    let (code, said) = cli(
        &home,
        &[
            "agent",
            "start",
            "late",
            "--cwd",
            repo.to_str().unwrap(),
            "--prompt",
            "first task",
        ],
    );
    // Exit 0: the agent was started, so a script must not start it again.
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("Started agent agent-1"), "{said}");
    assert!(!said.contains("Sent the prompt"), "{said}");
    assert!(
        said.contains("Agent agent-1 started, but delivery of its first prompt is unconfirmed."),
        "{said}"
    );
    assert!(
        said.contains("Check the input box and recent messages. Only if the prompt is missing and the box empty, run agora agent prompt agent-1 TEXT."),
        "{said}"
    );
}

#[test]
fn a_first_prompt_waits_while_the_agent_is_still_starting() {
    let (_node, home, repo) = node("slow", "");
    let (code, said) = cli(
        &home,
        &[
            "agent",
            "start",
            "slow",
            "--cwd",
            repo.to_str().unwrap(),
            "--prompt",
            "first task",
        ],
    );
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("Sent the prompt to agent agent-1"), "{said}");
    assert_eq!(
        said.matches("Agent agent-1 is still starting").count(),
        1,
        "{said}"
    );
    assert_eq!(written(&repo.join("prompt.log")).trim(), "first task");
}
