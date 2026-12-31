//! Threat model T91 (ADR-0096): a sign-in never reaches Agora. A terminal agent signs in on its own terminal, as a real one does:
//! `agora-fake-agent`'s `signin` frame shows a one-time code on the screen and keeps it in the agent's own credentials file (outside
//! Agora's folders). With a real hub and node on this machine, the bundled Helper preset's first message sent to a chat agent, and a
//! window's worth of state (events, the agent list, status), the code is found nowhere Agora writes: the node's data (event log,
//! transcripts, ledger, session files), the hub's database files, every log, the preset or the first message. A control plants the
//! code in the hub's database and shows the scan finds it, so a clean scan is not a blind one. Never a real agent or account.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "support/login_stand_in.rs"]
mod login_stand_in;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");
/// A made-up one-time code, long and unusual enough that it is found only where it was written.
const CODE: &str = "FAKESIGNIN7q4w9z2x8c1v6b3n5m0k";

fn agora(home: &Path, args: &[&str]) -> Command {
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

fn fake_agent() -> PathBuf {
    fake_agent_bin::path_buf()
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

#[path = "support/ports.rs"]
mod ports;
use ports::free_port;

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

/// Every file under `dir` whose bytes hold `needle` (links not followed; unreadable files, such as a socket, skipped).
fn holding(dir: &Path, needle: &[u8]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for e in entries.flatten() {
        let path = e.path();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            found.extend(holding(&path, needle));
        } else if kind.is_file() {
            if let Ok(bytes) = std::fs::read(&path) {
                if bytes.windows(needle.len()).any(|w| w == needle) {
                    found.push(path);
                }
            }
        }
    }
    found
}

/// Stops the node, its agents (in the holder too) and the hub, whatever the test did.
struct Down(PathBuf);

impl Drop for Down {
    fn drop(&mut self) {
        let _ = agora(&self.0, &["down", "--agents"]).output();
    }
}

#[test]
fn a_sign_in_on_the_agents_terminal_reaches_nothing_agora_keeps() {
    if !agora_platform::PTY_SUPPORTED || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let root = std::env::temp_dir().join(format!("agora-t91-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, agent_home, repo) = (root.join("h"), root.join("agent-home"), root.join("proj"));
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let manifests = home.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    fake_agent_bin::hide_installed_host(&root, &manifests);
    let fake = fake_agent();
    // A terminal agent that signs in on its screen (as `claude` or `codex` does), with a screen rule that reads that line, so the
    // node's detection looks at it too.
    let script = root.join("signin.toml");
    std::fs::write(
        &script,
        format!("[[frame]]\ntext = \"Welcome\\n\"\nsignin = \"{CODE}\"\ndelay_ms = 120000\n"),
    )
    .unwrap();
    std::fs::write(
        manifests.join("signs.toml"),
        format!(
            "kind = \"signs\"\ndisplay_name = \"Signs in\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{}, \"--script\", {}]\n\
             [process.env]\nAGORA_FAKE_AGENT_HOME = {}\n\
             [[rules]]\nid = \"signed\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(4)\"\ncontains = \"Signed in with code\"\n",
            toml_string(&fake.to_string_lossy()),
            toml_string(&script.to_string_lossy()),
            toml_string(&agent_home.to_string_lossy()),
        ),
    )
    .unwrap();
    // A chat agent for the Helper's first message (the bundled preset's instruction, sent as a person's prompt is).
    std::fs::write(
        manifests.join("chat.toml"),
        format!(
            "kind = \"chat\"\ndisplay_name = \"Chat\"\nversion = \"1\"\nmin_engine = 1\n[structured]\nacp = {{ argv = [{}, \"--acp\"] }}\n",
            toml_string(&fake.to_string_lossy())
        ),
    )
    .unwrap();
    let _down = Down(home.clone());
    let ((), port) = ports::start_on_free_port("127.0.0.1", free_port, |port| {
        std::fs::write(
            home.join("machine.toml"),
            format!(
                "roles = [\"hub\", \"node\"]\nui = \"none\"\nhub_listen = \"127.0.0.1:{port}\"\nhub_names = [\"localhost\"]\nhub_dir = {}\nnode_projects = [{}]\n",
                toml_string(&home.join("hub").to_string_lossy()),
                toml_string(&repo.to_string_lossy()),
            ),
        )
        .unwrap();
        let (code, out, err) = run(&home, &[]);
        if code == 0 {
            Ok(())
        } else {
            Err(format!("exit {code}: {out}{err}"))
        }
    });
    let linked = format!("connected to wss://localhost:{port} as ");
    wait_for("the hub and the node", Duration::from_secs(90), || {
        run(&home, &["status"])
            .1
            .lines()
            .any(|l| l.trim_start().starts_with(&linked))
    });

    // The sign-in, on the agent's own terminal.
    let (code, out, err) = run(
        &home,
        &["agent", "start", "signs", "--cwd", &repo.to_string_lossy()],
    );
    assert_eq!(code, 0, "{out}{err}");
    let signer = out
        .split_whitespace()
        .find(|w| w.starts_with("agent-"))
        .expect(&out)
        .to_string();
    wait_for(
        "the agent's own credentials file",
        Duration::from_secs(30),
        || std::fs::read_to_string(agent_home.join("credentials")).is_ok_and(|c| c == CODE),
    );
    // The screen rule read the sign-in line: the node looked at it.
    wait_for(
        "the sign-in read by the screen rules",
        Duration::from_secs(30),
        || {
            run(&home, &["agent", "list"])
                .1
                .lines()
                .any(|l| l.starts_with(&format!("{signer}\t")) && l.contains("\tidle\t"))
        },
    );

    // The Helper's first message, from the bundled preset, to a chat agent: as the window sends it.
    let preset: serde_json::Value = serde_json::from_str(include_str!(
        "../../../manifests/agents/presets/helper.json"
    ))
    .unwrap();
    let instruction = preset["instruction"].as_str().unwrap();
    assert!(!instruction.contains(CODE));
    let (code, out, err) = run(
        &home,
        &["agent", "start", "chat", "--cwd", &repo.to_string_lossy()],
    );
    assert_eq!(code, 0, "{out}{err}");
    let chat = out
        .split_whitespace()
        .find(|w| w.starts_with("agent-"))
        .expect(&out)
        .to_string();
    let (code, out, err) = run(
        &home,
        &[
            "agent",
            "prompt",
            &chat,
            instruction,
            "--wait",
            "--timeout",
            "60",
        ],
    );
    assert_eq!(code, 0, "{out}{err}");
    // What a window would read about them goes through the hub too.
    let (_, status, _) = run(&home, &["status"]);
    assert!(status.contains("agents running"), "{status}");
    // The prompt follows sign-in. Its text goes to the transcript. Wait for the
    // chat to work and return to idle in the hub and see that same final event
    // on disk at the node. Its initial idle event is too early.
    use agora_protocol::v1::{event::Body, AgentState, Event};
    use prost::Message;
    let first_words = &instruction.as_bytes()[..40];
    let hub = agora_hub::store::open_reader(&home.join("hub/hub.db")).unwrap();
    wait_for("the Helper turn on disk", Duration::from_secs(30), || {
        if holding(&home.join("data/transcripts"), first_words).is_empty() {
            return false;
        }
        let mut events = hub
            .prepare("SELECT payload FROM events ORDER BY pos")
            .unwrap();
        let mut rows = events.query([]).unwrap();
        let mut working = false;
        while let Some(row) = rows.next().unwrap() {
            let bytes: Vec<u8> = row.get(0).unwrap();
            let Some(Body::AgentStateChanged(change)) = Event::decode(&*bytes).unwrap().body else {
                continue;
            };
            if change.agent_id == chat {
                working |= change.state() == AgentState::Working;
                if working && change.state() == AgentState::Idle {
                    return !holding(&home.join("data/events"), &bytes).is_empty();
                }
            }
        }
        false
    });
    drop(hub);

    // Nothing Agora writes holds the code: the node's data (event log, transcripts, ledger, session files), the hub's database
    // files (the main file and its write-ahead log), the logs, the worktree and the manifests. Only the agent's own file does.
    let needle = CODE.as_bytes();
    assert_eq!(holding(&home, needle), Vec::<PathBuf>::new());
    assert_eq!(holding(&repo, needle), Vec::<PathBuf>::new());
    assert_eq!(
        holding(&agent_home, needle),
        vec![agent_home.join("credentials")]
    );

    // The scan sees what Agora did write: the first message is in the node's data (the chat transcript and events).
    assert!(
        !holding(&home.join("data"), first_words).is_empty(),
        "the scan found nothing Agora wrote either"
    );
    // The control: a code written on purpose into the hub's database is found by the same scan, so the clean result above is not
    // a scan that cannot see into those files.
    let (code, out, err) = run(
        &home,
        &[
            "hub",
            "user",
            "add",
            CODE,
            "--hub-dir",
            &home.join("hub").to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "{out}{err}");
    let planted = holding(&home.join("hub"), needle);
    assert!(
        !planted.is_empty(),
        "the scan did not find the code planted in the hub's database"
    );
    drop(_down);
    let _ = std::fs::remove_dir_all(&root);
}
