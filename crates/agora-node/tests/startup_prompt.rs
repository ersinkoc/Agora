//! ADR-0145: a prompt for a terminal agent in its startup window waits for its ready screen. A real node and the fake agent playing a
//! sign-in screen, then an input box that reads one line (`input = true`, which shows `SUBMITTED: <line>` once Enter came); no
//! accounts or real agents.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

/// The screen rules of a kind whose box is `> ` under a `BOOT-FOOTER` line: idle and ready on an empty box, typed when the box holds
/// text and `footer` is on screen (a footer that never shows stands for a dialog that came up after typing).
fn rules(footer: &str) -> String {
    format!(
        "input_box = '^>[^\\S\\n]*([^\\n]*?)[^\\S\\n]*$'\n\
         [[rules]]\nid = \"idle\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>'\nall = [{{ contains = \"BOOT-FOOTER\" }}]\n\
         [[ready]]\nid = \"empty\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>[^\\S\\n]*$'\nall = [{{ contains = \"BOOT-FOOTER\" }}]\n\
         [[typed]]\nid = \"typed\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>[^\\S\\n]+\\S'\nall = [{{ contains = \"{footer}\" }}]\n"
    )
}

struct Env {
    root: PathBuf,
    folder: PathBuf,
    node: Option<Node>,
}

impl Env {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("startup-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("manifests")).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        let folder = root.join("work");
        std::fs::create_dir_all(&folder).unwrap();
        // A sign-in screen first, then the box, read once; then the box stays drawn, no longer reading.
        std::fs::write(
            root.join("boot.toml"),
            "[[frame]]\ntext = \"SIGN IN TO CONTINUE\"\ndelay_ms = 2500\n\
             [[frame]]\ntext = \"BOOT-FOOTER\\n> \"\ninput = true\n\
             [[frame]]\ntext = \"\"\nclear = false\ndelay_ms = 120000\n",
        )
        .unwrap();
        let launch = serde_json::to_string(&vec![
            fake_agent_bin::path(),
            "--script".into(),
            root.join("boot.toml").to_string_lossy().into_owned(),
        ])
        .unwrap();
        let kind = |name: &str, extra: &str| {
            std::fs::write(
                root.join(format!("manifests/{name}.toml")),
                format!("kind = \"{name}\"\ndisplay_name = \"{name}\"\nversion = \"1\"\nmin_engine = 1\n{extra}[process]\nlaunch = {launch}\n"),
            )
            .unwrap();
        };
        // Rules before `[process]`: top-level keys and tables of their own.
        kind("boot", &rules("BOOT-FOOTER"));
        kind("boot-dialog", &rules("NEVER-ON-SCREEN"));
        kind("plain", "");
        let node = Node::start(&NodeConfig {
            resume_all: false,
            node_id: "node-startup".into(),
            socket: root.join("n.sock"),
            data_dir: root.join("data"),
            worktree_root: root.join("worktrees"),
            manifests_dir: fake_agent_bin::guarded_manifests(root.join("manifests")),
            projects: vec![],
            limits: NodeLimits::default(),
        })
        .unwrap();
        Self {
            root,
            folder,
            node: Some(node),
        }
    }

    fn node(&self) -> &Node {
        self.node.as_ref().unwrap()
    }

    fn client(&self) -> Client {
        Client::connect(self.node().socket().unwrap()).unwrap()
    }

    fn launch(&self, kind: &str) -> String {
        let mut c = self.client();
        let info = match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: self.folder.to_string_lossy().into_owned(),
                create_project_id: false,
                authorization: None,
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        };
        match c
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path,
                project_id: info.project_id,
                kind: kind.into(),
                ..Default::default()
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::AgentLaunch(r)) => r.agent_id,
            other => panic!("{other:?}"),
        }
    }

    /// `Ok(())`, or the refusal's code and `reason`.
    fn prompt(&self, agent: &str, text: &str) -> Result<(), (String, String)> {
        match self
            .client()
            .call(Cmd::AgentPrompt(v1::AgentPrompt {
                attachment_ids: Vec::new(),
                agent_id: agent.into(),
                text: text.into(),
            }))
            .unwrap()
        {
            Ok(_) => Ok(()),
            Err(e) => {
                let reason = e
                    .params
                    .get("reason")
                    .and_then(|p| p.value.as_ref())
                    .map(|v| format!("{v:?}"))
                    .unwrap_or_default();
                Err((e.code, reason))
            }
        }
    }

    fn screen(&self, agent: &str) -> String {
        self.node()
            .supervisor
            .lock()
            .unwrap()
            .terminal(&AgentId::new(agent))
            .map(|t| t.snapshot().lines.join("\n"))
            .unwrap_or_default()
    }

    fn wait_screen(&self, agent: &str, what: &str, f: impl Fn(&str) -> bool) -> String {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let s = self.screen(agent);
            if f(&s) {
                return s;
            }
            assert!(Instant::now() < end, "timed out waiting for {what}: {s:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        drop(self.node.take());
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The box under its footer, both drawn (the terminal may show the footer a moment before the line under it).
fn ready_box(s: &str) -> bool {
    s.contains("BOOT-FOOTER") && s.lines().any(|l| l.trim_end() == ">")
}

fn not_ready(r: &Result<(), (String, String)>) -> bool {
    matches!(r, Err((code, reason)) if code == "agent.blocked" && reason.contains("not_ready"))
}

/// During the sign-in screen a prompt is refused and nothing reaches the terminal; at the ready screen it is typed and entered once;
/// after that the window is closed and a prompt is typed at once, whatever the screen shows.
#[test]
fn a_first_prompt_waits_for_the_ready_screen() {
    let env = Env::new("ready");
    let id = env.launch("boot");
    env.wait_screen(&id, "the sign-in screen", |s| s.contains("SIGN IN"));
    let early = env.prompt(&id, "too early");
    assert!(not_ready(&early), "{early:?}");
    env.wait_screen(&id, "the ready box", ready_box);
    let sent = env.prompt(&id, "hello there");
    assert_eq!(sent, Ok(()), "{:?}", env.screen(&id));
    let s = env.wait_screen(&id, "the entered prompt", |s| s.contains("SUBMITTED:"));
    assert!(s.contains("SUBMITTED: hello there"), "{s:?}");
    assert_eq!(s.matches("SUBMITTED:").count(), 1, "{s:?}");
    assert!(!s.contains("too early"), "{s:?}");
    // Past its window: typed at once (the screen no longer shows a ready box).
    assert_eq!(env.prompt(&id, "later"), Ok(()));
}

/// Text that does not show in the box as asked (here: the footer the typed rule needs never shows, as when a dialog comes up) gets no
/// Enter and is refused with `typed`; a second try is refused with `not_ready`, as the box still holds the first text.
#[test]
fn a_prompt_not_confirmed_in_the_box_gets_no_enter() {
    let env = Env::new("dialog");
    let id = env.launch("boot-dialog");
    env.wait_screen(&id, "the ready box", ready_box);
    let typed = env.prompt(&id, "first words");
    let shown = env.screen(&id);
    assert!(
        matches!(&typed, Err((code, reason)) if code == "agent.blocked" && reason.contains("typed")),
        "{typed:?} {shown:?}"
    );
    let again = env.prompt(&id, "first words");
    assert!(not_ready(&again), "{again:?}");
    std::thread::sleep(Duration::from_secs(1));
    let s = env.screen(&id);
    assert!(!s.contains("SUBMITTED:"), "Enter was sent: {s:?}");
}

/// t-6447: a box that already holds text a person typed (no Enter) refuses a prompt with `box_not_empty`, not "still starting": nothing
/// is typed or entered, and the person's text stays as it was. During the sign-in screen it is still `not_ready`.
#[test]
fn a_prompt_into_a_box_someone_is_typing_in_says_so() {
    let env = Env::new("occupied");
    let id = env.launch("boot");
    env.wait_screen(&id, "the sign-in screen", |s| s.contains("SIGN IN"));
    let early = env.prompt(&id, "too early");
    assert!(not_ready(&early), "{early:?}");
    env.wait_screen(&id, "the ready box", ready_box);
    env.node()
        .supervisor
        .lock()
        .unwrap()
        .terminal(&AgentId::new(&id))
        .unwrap()
        .input_handle()
        .unwrap()
        .write_input(b"half a thought")
        .unwrap();
    env.wait_screen(&id, "the person's text in the box", |s| {
        s.lines().any(|l| l.trim_end() == "> half a thought")
    });
    let refused = env.prompt(&id, "from the cli");
    assert!(
        matches!(&refused, Err((code, reason)) if code == "agent.blocked" && reason.contains("box_not_empty")),
        "{refused:?} {:?}",
        env.screen(&id)
    );
    std::thread::sleep(Duration::from_secs(1));
    let s = env.screen(&id);
    assert!(!s.contains("SUBMITTED:"), "Enter was sent: {s:?}");
    assert!(!s.contains("from the cli"), "{s:?}");
}

/// A kind without `[[ready]]` and `[[typed]]` rules: typed at once, as before, even during its sign-in screen.
#[test]
fn a_kind_without_ready_rules_is_typed_at_once() {
    let env = Env::new("plain");
    let id = env.launch("plain");
    env.wait_screen(&id, "the sign-in screen", |s| s.contains("SIGN IN"));
    assert_eq!(env.prompt(&id, "straight in"), Ok(()));
}
