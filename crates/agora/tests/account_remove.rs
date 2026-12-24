//! ADR-0134 decision 5 (t-574): removing an account is refused only while an agent that started with that account runs or waits to be
//! resumed, not for every agent of its kind. The node records the account each run started with in its session ledger, and
//! `agora node account remove` reads it. With a real node (and hub) on this machine and a terminal kind that keeps accounts apart; no
//! real agent or account.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/login_stand_in.rs"]
mod login_stand_in;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

fn run(home: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(AGORA)
        .args(args)
        .env("AGORA_HOME", home)
        .envs(login_stand_in::env())
        .env("AGORA_LANG", "en")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn free_port(from: u16) -> u16 {
    (from..from + 500)
        .find(|p| {
            std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok()
                && std::net::TcpStream::connect(("127.0.0.1", *p)).is_err()
        })
        .expect("a free port")
}

fn toml_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn wait_for(what: &str, limit: Duration, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + limit;
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The id `agora node account add` printed.
fn added(out: &str) -> String {
    out.split_whitespace()
        .find(|w| w.starts_with("acct-"))
        .map(|w| {
            w.trim_end_matches(|c: char| !c.is_ascii_alphanumeric())
                .to_string()
        })
        .expect(out)
}

/// Stops the node, its agents and the hub, whatever the test did.
struct Down(PathBuf);

impl Drop for Down {
    fn drop(&mut self) {
        let _ = run(&self.0, &["down", "--agents"]);
    }
}

#[test]
fn an_account_is_held_only_by_the_agents_that_started_with_it() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let root = std::env::temp_dir().join(format!("agora-acct-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, repo) = (root.join("h"), root.join("proj"));
    std::fs::create_dir_all(&repo).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["commit", "-q", "--allow-empty", "-m", "init"],
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .unwrap()
            .success());
    }
    let manifests = home.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    fake_agent_bin::hide_installed_host(&root, &manifests);
    // A terminal kind that keeps its configuration in the folder `ACCT_HOME` names: what an account needs.
    std::fs::write(
        manifests.join("acct.toml"),
        "kind = \"acct\"\ndisplay_name = \"Accounts\"\nversion = \"1\"\nmin_engine = 1\n\
         [process]\nlaunch = [\"sh\", \"-c\", \"sleep 600\"]\n[accounts]\nconfig_dir_env = \"ACCT_HOME\"\n",
    )
    .unwrap();
    let port = free_port(18900);
    std::fs::write(
        home.join("machine.toml"),
        format!(
            "roles = [\"hub\", \"node\"]\nui = \"none\"\nhub_listen = \"127.0.0.1:{port}\"\nhub_names = [\"localhost\"]\nhub_dir = {}\nnode_projects = [{}]\n",
            toml_string(&home.join("hub").to_string_lossy()),
            toml_string(&repo.to_string_lossy()),
        ),
    )
    .unwrap();
    let _down = Down(home.clone());
    let (code, out, err) = run(&home, &[]);
    assert_eq!(code, 0, "{out}{err}");
    let linked = format!("connected to wss://localhost:{port} as ");
    wait_for("the hub and the node", Duration::from_secs(90), || {
        run(&home, &["status"])
            .1
            .lines()
            .any(|l| l.trim_start().starts_with(&linked))
    });

    // Two accounts for the kind; the agent starts with the first.
    let (code, out, err) = run(&home, &["node", "account", "add", "acct", "first"]);
    assert_eq!(code, 0, "{out}{err}");
    let first = added(&out);
    let (code, out, err) = run(&home, &["node", "account", "add", "acct", "second"]);
    assert_eq!(code, 0, "{out}{err}");
    let second = added(&out);
    let (code, out, err) = run(&home, &["node", "account", "use", "acct", &first]);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, err) = run(
        &home,
        &["agent", "start", "acct", "--cwd", &repo.to_string_lossy()],
    );
    assert_eq!(code, 0, "{out}{err}");
    let agent = out
        .split_whitespace()
        .find(|w| w.starts_with("agent-"))
        .expect(&out)
        .to_string();
    wait_for("the agent running", Duration::from_secs(30), || {
        run(&home, &["agent", "list"])
            .1
            .lines()
            .any(|l| l.starts_with(&format!("{agent}\t")))
    });
    // The kind now launches with no account; the running agent keeps the one it started with.
    let (code, out, err) = run(&home, &["node", "account", "use", "acct", "default"]);
    assert_eq!(code, 0, "{out}{err}");

    // The account no run started with goes, although an agent of its kind runs.
    wait_for(
        "the account the run started with in the ledger",
        Duration::from_secs(20),
        || {
            std::fs::read_to_string(home.join("data/sessions/ledger.json"))
                .is_ok_and(|l| l.contains(&first))
        },
    );
    let (code, out, err) = run(&home, &["node", "account", "remove", &second]);
    assert_eq!(
        code, 0,
        "an account no agent started with is removed: {out}{err}"
    );

    // The one the running agent started with stays, though it is no longer chosen.
    let (code, out, err) = run(&home, &["node", "account", "remove", &first]);
    assert_ne!(
        code, 0,
        "the account a running agent started with stays: {out}{err}"
    );
    assert!(err.contains(&agent), "the refusal names the agent: {err}");

    // Once the agent is stopped and closed, it goes too.
    let (code, out, err) = run(&home, &["agent", "stop", &agent]);
    assert_eq!(code, 0, "{out}{err}");
    wait_for("the agent ended", Duration::from_secs(20), || {
        !run(&home, &["agent", "list"])
            .1
            .lines()
            .any(|l| l.starts_with(&format!("{agent}\t")) && l.contains("running"))
    });
    let (code, out, err) = run(&home, &["node", "account", "remove", &first]);
    assert_eq!(code, 0, "{out}{err}");

    drop(_down);
    let _ = std::fs::remove_dir_all(&root);
}
