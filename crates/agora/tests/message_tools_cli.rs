//! ADR-0213: `agora node message-tools ask|allow|status`. The choice is a person's own yes in a terminal; without one, and when an agent
//! runs the command, nothing changes.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");
/// What the node gives an agent; emptied, so the tests also pass when an agent runs them.
const AGENT_ENV: [&str; 2] = ["AGORA_AGENT_SOCKET", "AGORA_REPORT_TOKEN"];

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("agora-msgt-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir(&home).unwrap();
        Self(home)
    }

    fn command(&self, word: &str) -> Command {
        let mut c = Command::new(AGORA);
        c.args(["node", "message-tools", word])
            .env("AGORA_HOME", &self.0)
            .env("AGORA_LANG", "en")
            .stdin(std::process::Stdio::null());
        for name in AGENT_ENV {
            c.env_remove(name);
        }
        c
    }

    fn policy(&self) -> Option<String> {
        std::fs::read_to_string(self.0.join("data/policy")).ok()
    }

    /// `allow` in a terminal, answered with `answer`: what it showed.
    fn allow_in_a_terminal(&self, answer: &str) -> String {
        let mut cfg = agora_platform::PtyConfig::new(vec![
            AGORA.into(),
            "node".into(),
            "message-tools".into(),
            "allow".into(),
        ]);
        cfg.env
            .push(("AGORA_HOME".into(), self.0.display().to_string()));
        cfg.env.push(("AGORA_LANG".into(), "en".into()));
        for name in AGENT_ENV {
            cfg.env.push((name.into(), String::new()));
        }
        let mut pty = agora_platform::spawn(&cfg).unwrap();
        let (mut said, mut answered) = (String::new(), false);
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end {
            if let Ok(chunk) = pty.output().recv_timeout(Duration::from_millis(100)) {
                said.push_str(&String::from_utf8_lossy(&chunk));
            }
            if !answered && said.contains("[y/N]") {
                answered = true;
                pty.write_input(format!("{answer}\r").as_bytes()).unwrap();
            }
            if said.contains("Nothing was changed") || said.contains("without asking.") {
                return said;
            }
        }
        panic!("no answer from the command: {said:?}");
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn without_a_terminal_and_from_an_agent_nothing_changes() {
    let home = Home::new("refused");
    let status = home.command("status").output().unwrap();
    assert!(status.status.success(), "{}", text(&status));
    assert!(text(&status).contains("ask before"), "{}", text(&status));

    let blind = home.command("allow").output().unwrap();
    assert_eq!(blind.status.code(), Some(1), "{}", text(&blind));
    let shown = String::from_utf8_lossy(&blind.stderr);
    assert!(shown.contains("terminal"), "{shown}");
    // The risk stands where the question does, also when the other output goes elsewhere.
    assert!(shown.contains("If a text misleads an agent"), "{shown}");

    for name in AGENT_ENV {
        let agent = home.command("allow").env(name, "x").output().unwrap();
        assert_eq!(agent.status.code(), Some(1), "{}", text(&agent));
        assert!(
            text(&agent).contains("An agent cannot choose this"),
            "{}",
            text(&agent)
        );
    }
    // No word gets around the question.
    let yes = home.command("allow").arg("--yes").output().unwrap();
    assert!(!yes.status.success(), "{}", text(&yes));
    assert_eq!(home.policy(), None);
}

#[test]
fn a_yes_in_a_terminal_allows_it_and_ask_takes_it_back() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let home = Home::new("yes");
    let no = home.allow_in_a_terminal("n");
    assert!(no.contains("If a text misleads an agent"), "{no}");
    assert_eq!(home.policy(), None);

    home.allow_in_a_terminal("y");
    let end = Instant::now() + Duration::from_secs(10);
    while home.policy().is_none() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        home.policy().as_deref(),
        Some("mesh.unasked_tools = messages\n")
    );
    let status = home.command("status").output().unwrap();
    assert!(
        text(&status).contains("without asking."),
        "{}",
        text(&status)
    );

    // Taking it back needs no terminal.
    let ask = home.command("ask").output().unwrap();
    assert!(ask.status.success(), "{}", text(&ask));
    assert_eq!(home.policy().as_deref(), Some("mesh.unasked_tools = off\n"));
}
