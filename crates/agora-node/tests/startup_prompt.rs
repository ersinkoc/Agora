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
        // A program that opens a dialog before it reads its input, or after the first character, or never.
        for mode in [
            "late",
            "late-bare",
            "after-first",
            "busy",
            "slow",
            "slower",
            "flush",
            "cut",
            "box",
            "box-bare",
            "box-one",
            "turn-end",
            "turn-end-late",
            "stays-busy",
            "half-draw-200",
            "work-empty",
            "no-box",
        ] {
            let launch = serde_json::to_string(&[
                &fake_agent_bin::path(),
                "--late-dialog",
                mode,
                &root.join(format!("{mode}.keys")).to_string_lossy(),
            ])
            .unwrap();
            let mut rules = rules("BOOT-FOOTER");
            if matches!(
                mode,
                "turn-end" | "turn-end-late" | "stays-busy" | "half-draw-200"
            ) {
                // Its box has more than one line.
                let lines = "([^\\n]*(?:\\n  \\S[^\\n]*)*)[^\\S\\n]*$";
                rules = rules.replacen("([^\\n]*?)[^\\S\\n]*$", lines, 1);
                assert!(rules.contains(lines));
                rules.push_str(
                    "[paste_fold]\nover = 800\nplaceholder = '\\[Pasted text #[0-9]+\\]'\n",
                );
            }
            if mode == "work-empty" {
                // Like Codex's `not = "esc to interrupt"`: `ready` and `typed` are both false while working, even with an empty box.
                rules = rules.replace(
                    "all = [{ contains = \"BOOT-FOOTER\" }]",
                    "all = [{ contains = \"BOOT-FOOTER\" }]\nnot = [{ contains = \"WORKING:\" }]",
                );
            }
            std::fs::write(
                root.join(format!("manifests/{mode}.toml")),
                format!("kind = \"{mode}\"\ndisplay_name = \"{mode}\"\nversion = \"1\"\nmin_engine = 52\none_write = {}\n{rules}\
                    [[rules]]\nid = \"dialog\"\nstate = \"blocked\"\npriority = 9\nregion = \"bottom_non_empty_lines(12)\"\ncontains = \"DIALOG:\"\n\
                    [[rules]]\nid = \"working\"\nstate = \"working\"\npriority = 8\nregion = \"bottom_non_empty_lines(12)\"\ncontains = \"WORKING:\"\n\
                    [process]\nlaunch = {launch}\n", mode == "box-one"),
            )
            .unwrap();
        }
        // t-15451: the shipped WrongStack rules over a box as 1.8.24 draws it, wide and narrow.
        let shipped = include_str!("../../../manifests/agents/wrongstack.toml");
        let part = |from: &str, to: &str| {
            let at = shipped.find(from).unwrap();
            let end = shipped[at..].find(to).unwrap();
            &shipped[at..at + end]
        };
        for mode in ["wrongstack-60", "wrongstack-44"] {
            let launch = serde_json::to_string(&[
                &fake_agent_bin::path(),
                "--late-dialog",
                mode,
                &root.join(format!("{mode}.keys")).to_string_lossy(),
            ])
            .unwrap();
            std::fs::write(
                root.join(format!("manifests/{mode}.toml")),
                format!(
                    "kind = \"{mode}\"\ndisplay_name = \"{mode}\"\nversion = \"1\"\nmin_engine = 48\n{}\n{}\n[process]\nlaunch = {launch}\n",
                    part("input_box = ", "\n"),
                    part("[[rules]]", "\n[update]"),
                ),
            )
            .unwrap();
        }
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

    /// What the program behind kind `mode` took, one line for each key, paste or piece.
    fn keys(&self, mode: &str) -> Vec<String> {
        std::fs::read_to_string(self.root.join(format!("{mode}.keys")))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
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

/// The empty box after a turn ended: `WORKING:` also draws `BOOT-FOOTER` and `>`, so `ready_box` alone passes at the turn's start.
fn turn_ended(s: &str) -> bool {
    ready_box(s) && !s.contains("WORKING:")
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

/// t-15390: a first message that is only ever refused leaves one line in the node's log once the agent is closed: how often, why and
/// what the last look saw, never its text. The node runs in a process of its own here, whose error output is the log.
#[test]
fn a_first_message_that_is_only_ever_refused_leaves_one_line_in_the_log() {
    use std::io::{BufRead, Read};
    const CHILD: &str = "AGORA_TEST_REFUSED_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let env = Env::new("refused");
        let id = env.launch("boot");
        env.wait_screen(&id, "the sign-in screen", |s| s.contains("SIGN IN"));
        for _ in 0..2 {
            let refused = env.prompt(&id, "zebra crossing");
            assert!(not_ready(&refused), "{refused:?}");
        }
        let _ = env
            .node()
            .supervisor
            .lock()
            .unwrap()
            .stop(&AgentId::new(&id));
        // Until the test has read the line (it closes our input then), for half a minute at most.
        let (told, read) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = std::io::stdin().read(&mut [0u8; 1]);
            let _ = told.send(());
        });
        let _ = read.recv_timeout(Duration::from_secs(30));
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_first_message_that_is_only_ever_refused_leaves_one_line_in_the_log",
        ])
        .env(CHILD, "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take();
    let mut log = Vec::new();
    for line in std::io::BufReader::new(child.stderr.take().unwrap()).lines() {
        let line = line.unwrap();
        if line.contains("agent first prompt never entered") {
            drop(input.take());
        }
        log.push(line);
    }
    assert!(child.wait().unwrap().success(), "{log:#?}");
    let told: Vec<_> = log
        .iter()
        .filter(|l| l.contains("agent first prompt never entered"))
        .collect();
    assert_eq!(told.len(), 1, "{log:#?}");
    for part in [
        "window=ended",
        "refused=2",
        "reason=not_ready",
        "ready=false",
    ] {
        assert!(told[0].contains(part), "{part}: {}", told[0]);
    }
    assert!(!log.iter().any(|l| l.contains("zebra")), "{log:#?}");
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

/// The program's keys once `came` holds for them (the program writes down what it read when it reads it, which a loaded machine can
/// make late), and then half a second more in which nothing else may come: the keys as they stand after that.
fn keys_came(env: &Env, mode: &str, came: impl Fn(&[String]) -> bool) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(20);
    while !came(&env.keys(mode)) {
        assert!(Instant::now() < end, "{mode}: {:?}", env.keys(mode));
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(500));
    env.keys(mode)
}

fn typed_only(r: &Result<(), (String, String)>) -> bool {
    matches!(r, Err((code, reason)) if code == "agent.blocked" && reason.contains("typed"))
}

/// "typed" is a true answer only once the wait for the box is over (3 s, or up to 6 s while the watch acts on it, t-19359); one that comes at once is a fault.
fn assert_sent_or_late(r: &Result<(), (String, String)>, elapsed: Duration) {
    assert!(
        r.is_ok() || (typed_only(r) && elapsed >= Duration::from_millis(2900)),
        "{r:?} after {elapsed:?}"
    );
}

fn sent_or_late(env: &Env, id: &str, text: &str) -> bool {
    let began = Instant::now();
    let r = env.prompt(id, text);
    assert_sent_or_late(&r, began.elapsed());
    r.is_ok()
}

/// A dialog that opens behind a box the node already saw empty takes no letter of the prompt where the program takes pastes, and one
/// where it does not; never the whole text, and never an Enter.
#[test]
fn a_dialog_that_opens_before_the_program_reads_takes_no_word_of_the_prompt() {
    let env = Env::new("late");
    for (mode, took) in [("late", "dialog paste 1"), ("late-bare", "dialog k t")] {
        let id = env.launch(mode);
        env.wait_screen(&id, "the empty box", ready_box);
        let refused = env.prompt(&id, "trust the tests, then quit");
        assert!(typed_only(&refused), "{mode}: {refused:?}");
        let keys = keys_came(&env, mode, |k| !k.is_empty());
        assert_eq!(keys, [took], "{mode}: {:?}", env.screen(&id));
    }
}

/// A dialog that opens after the first character reached the box gets nothing of the rest.
#[test]
fn a_dialog_that_opens_after_the_first_character_gets_nothing() {
    let env = Env::new("after");
    let id = env.launch("after-first");
    env.wait_screen(&id, "the empty box", ready_box);
    let refused = env.prompt(&id, "trust the tests, then quit");
    assert!(typed_only(&refused), "{refused:?}");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(env.keys("after-first"), ["box paste t"]);
}

/// The usual case: the first character, the rest once the box shows it, one Enter; the program has exactly the text. A text that starts
/// with a sign sends its first word first, typed. How long one takes is said, not judged.
#[test]
fn a_prompt_arrives_whole_after_its_first_character() {
    let env = Env::new("whole");
    for (mode, text, first) in [
        ("box", "write the tests", "box paste w"),
        ("box", "[Agora] New messages", "box paste ["),
        ("box", "\u{f6}nce testleri yaz", "box paste \u{f6}"),
        ("box", "@src/main.rs explain it", "box typed @src/main.rs "),
        ("box", "x", "box typed x"),
        ("box-bare", "write the tests", "box typed w"),
    ] {
        let _ = std::fs::remove_file(env.root.join(format!("{mode}.keys")));
        let id = env.launch(mode);
        env.wait_screen(&id, "the empty box", ready_box);
        let began = Instant::now();
        let sent = env.prompt(&id, text);
        eprintln!("{mode} {text:?}: {} ms", began.elapsed().as_millis());
        assert_eq!(sent, Ok(()), "{:?}", env.screen(&id));
        let s = env.wait_screen(&id, "the entered prompt", |s| s.contains("SUBMITTED:"));
        assert!(s.contains(&format!("SUBMITTED: {text}")), "{s:?}");
        assert_eq!(env.keys(mode)[0], first, "{mode} {text:?}");
        env.node()
            .supervisor
            .lock()
            .unwrap()
            .stop(&AgentId::new(&id))
            .unwrap();
    }
}

/// t-15390: a new agent shows its empty box while it still loads and reads nothing for some seconds. Its first message is waited for, not
/// given up after a second with one letter left in the box: it arrives whole, with one Enter.
#[test]
fn a_first_message_waits_for_a_program_that_still_loads() {
    let env = Env::new("slow");
    for mode in ["slow", "busy"] {
        let id = env.launch(mode);
        env.wait_screen(&id, "the empty box", ready_box);
        let text = format!("write the {mode} tests");
        assert_eq!(env.prompt(&id, &text), Ok(()), "{:?}", env.screen(&id));
        let s = env.wait_screen(&id, "the entered prompt", |s| s.contains("SUBMITTED:"));
        assert!(s.contains(&format!("SUBMITTED: {text}")), "{s:?}");
        std::thread::sleep(Duration::from_millis(500));
        let took: Vec<String> = env.keys(mode);
        assert_eq!(
            took.last().map(String::as_str),
            Some("box typed "),
            "one Enter, nothing after it: {took:?}"
        );
    }
}

/// t-15451: WrongStack 1.8.24's empty box, in its own words: a first message is typed into it and entered once, also where the box is too
/// narrow for `Enter send`.
#[test]
fn a_first_message_reaches_the_box_wrongstack_draws_now() {
    let env = Env::new("wstack");
    for mode in ["wrongstack-60", "wrongstack-44"] {
        let id = env.launch(mode);
        env.wait_screen(&id, "the empty box", |s| {
            s.contains("Ready ─╮") && s.contains('╯')
        });
        assert_eq!(
            env.prompt(&id, "write the tests"),
            Ok(()),
            "{mode}: {}",
            env.screen(&id)
        );
        let s = env.wait_screen(&id, "the entered prompt", |s| s.contains("SUBMITTED:"));
        assert!(s.contains("SUBMITTED: write the tests"), "{mode}: {s:?}");
        std::thread::sleep(Duration::from_millis(500));
        let took = env.keys(mode);
        assert_eq!(
            took.last().map(String::as_str),
            Some("box typed "),
            "{mode}: one Enter, nothing after it: {took:?}"
        );
    }
}

/// t-15390: it loads for longer than one try waits: the answer is `not_ready`, which the window and `agora agent start --prompt` send
/// again, and the next try takes the first letter back, so the message arrives whole and once.
#[test]
fn a_first_message_that_ran_out_of_time_may_be_sent_again() {
    let env = Env::new("slower");
    let id = env.launch("slower");
    env.wait_screen(&id, "the empty box", ready_box);
    let first = env.prompt(&id, "tell me more");
    assert!(not_ready(&first), "{first:?}");
    let end = Instant::now() + Duration::from_secs(30);
    while env.prompt(&id, "tell me more") != Ok(()) {
        assert!(Instant::now() < end, "never taken: {:?}", env.screen(&id));
        std::thread::sleep(Duration::from_millis(500));
    }
    let s = env.wait_screen(&id, "the entered prompt", |s| s.contains("SUBMITTED:"));
    assert!(s.contains("SUBMITTED: tell me more"), "{s:?}");
}

/// t-15390: a program that throws away what it is sent while it starts: the box stays empty, so the letter is taken for lost after two
/// tries and the message is typed anew, whole and once.
#[test]
fn a_first_letter_the_program_threw_away_is_typed_again() {
    let env = Env::new("flush");
    let id = env.launch("flush");
    env.wait_screen(&id, "the empty box", ready_box);
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        match env.prompt(&id, "tell me more") {
            Ok(()) => break,
            refused => assert!(not_ready(&refused), "{refused:?}"),
        }
        assert!(Instant::now() < end, "never taken: {:?}", env.screen(&id));
        std::thread::sleep(Duration::from_millis(500));
    }
    let s = env.wait_screen(&id, "the entered prompt", |s| s.contains("SUBMITTED:"));
    assert!(s.contains("SUBMITTED: tell me more"), "{s:?}");
}

/// t-15390: a program that loses the opening mark of the pasted first letter, as one may under a console that hands the paste over in
/// parts: the letter is in the box all the same, and the message goes on from it, whole and once.
#[test]
fn a_first_letter_whose_paste_was_cut_is_gone_on_from() {
    let env = Env::new("cut");
    let id = env.launch("cut");
    env.wait_screen(&id, "the empty box", ready_box);
    assert_eq!(env.prompt(&id, "tell me more"), Ok(()));
    let s = env.wait_screen(&id, "the entered prompt", |s| s.contains("SUBMITTED:"));
    assert!(s.contains("SUBMITTED: tell me more"), "{s:?}");
}

/// t-15390: a person types while the first message is still waited for: no further key of ours, no Enter, and nothing of theirs deleted.
#[test]
fn a_person_who_types_while_the_first_message_waits_keeps_their_text() {
    let env = Env::new("person");
    let id = env.launch("slow");
    env.wait_screen(&id, "the empty box", ready_box);
    let refused = std::thread::scope(|s| {
        let sent = s.spawn(|| env.prompt(&id, "write the tests"));
        std::thread::sleep(Duration::from_millis(1500));
        env.node()
            .supervisor
            .lock()
            .unwrap()
            .terminal(&AgentId::new(&id))
            .unwrap()
            .send_input(b"xyz".to_vec())
            .unwrap();
        sent.join().unwrap()
    });
    assert!(typed_only(&refused), "{refused:?}");
    let again = env.prompt(&id, "write the tests");
    assert!(again.is_err(), "{again:?}");
    let s = env.screen(&id);
    assert!(s.contains("> wxyz") && !s.contains("SUBMITTED:"), "{s:?}");
}

/// The agent works for longer than the rule waits, right after a text's first character: the rest is given up and the character stays in
/// the box. It is the node's own, so the next text takes it back and arrives whole; the agent is not deaf for good.
#[test]
fn a_first_character_left_in_the_box_is_taken_back_by_the_next_text() {
    use agora_node::spawn::{deliver_by_rule, StartupRefusal};
    let env = Env::new("left");
    let id = env.launch("busy");
    let agent = AgentId::new(&id);
    env.wait_screen(&id, "the empty box", ready_box);
    let notice = "[Agora] New messages are waiting";
    let send = |text: &str| deliver_by_rule(&env.node().supervisor, &agent, text, true, || {});
    assert_eq!(send(notice), Err(StartupRefusal::Typed));
    env.wait_screen(&id, "the box after the work", |s| {
        s.contains("> [") && !s.contains("WORKING:")
    });
    // A window that gains or loses the focus tells the program so; that is no input to the box.
    let key = |bytes: &[u8]| {
        let sup = env.node().supervisor.lock().unwrap();
        sup.terminal(&agent)
            .unwrap()
            .send_input(bytes.to_vec())
            .unwrap();
    };
    key(b"\x1b[O");
    assert_eq!(send("tell me more"), Ok(()), "{:?}", env.screen(&id));
    let s = env.wait_screen(&id, "the entered prompt", |s| s.contains("SUBMITTED:"));
    assert!(s.contains("SUBMITTED: tell me more"), "{s:?}");
}

/// Once a window wrote anything else, the character may be part of a person's text: nothing is taken back and nothing is typed. That
/// holds for a key that was deleted again, and for a click where the program takes mouse reports.
#[test]
fn a_first_character_is_left_alone_once_a_window_wrote_something() {
    use agora_node::spawn::{deliver_by_rule, StartupRefusal};
    let env = Env::new("behind");
    for wrote in [&b"x\x7f"[..], b"\x1b[<0;3;2M\x1b[<0;3;2m"] {
        let _ = std::fs::remove_file(env.root.join("busy.keys"));
        let id = env.launch("busy");
        let agent = AgentId::new(&id);
        env.wait_screen(&id, "the empty box", ready_box);
        let send = |text: &str| deliver_by_rule(&env.node().supervisor, &agent, text, true, || {});
        assert_eq!(send("[Agora] New messages"), Err(StartupRefusal::Typed));
        env.wait_screen(&id, "the box after the work", |s| {
            s.contains("> [") && !s.contains("WORKING:")
        });
        {
            let sup = env.node().supervisor.lock().unwrap();
            let terminal = sup.terminal(&agent).unwrap();
            terminal.send_input(wrote.to_vec()).unwrap();
        }
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(send("tell me more"), Err(StartupRefusal::NotReady));
        assert!(env.screen(&id).contains("> ["), "{:?}", env.screen(&id));
        assert!(!env.keys("busy").iter().any(|k| k.contains("tell")));
    }
}

/// A kind that asks for one write (`one_write`) gets the whole text at once, and nothing at all when its box is not empty.
#[test]
fn a_kind_that_asks_for_one_write_gets_the_text_whole_or_not_at_all() {
    use agora_node::spawn::{deliver_by_rule, StartupRefusal};
    let env = Env::new("one");
    let id = env.launch("box-one");
    let agent = AgentId::new(&id);
    env.wait_screen(&id, "the empty box", ready_box);
    let send = |text: &str| deliver_by_rule(&env.node().supervisor, &agent, text, true, || {});
    {
        let sup = env.node().supervisor.lock().unwrap();
        let terminal = sup.terminal(&agent).unwrap();
        terminal.send_input(b"mine".to_vec()).unwrap();
    }
    env.wait_screen(&id, "a person's draft", |s| s.contains("> mine"));
    assert_eq!(send("write the tests"), Err(StartupRefusal::NotReady));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(env.keys("box-one").concat(), "box typed mine");
    let id = env.launch("box-one");
    env.wait_screen(&id, "the empty box", ready_box);
    assert_eq!(env.prompt(&id, "write the tests"), Ok(()));
    env.wait_screen(&id, "the entered prompt", |s| {
        s.contains("SUBMITTED: write the tests")
    });
    assert_eq!(env.keys("box-one")[1], "box typed write the tests");
}

/// How long one prompt takes from the call to its Enter, 20 agents one after the other: run by hand, alone on a still machine.
#[test]
#[ignore = "a measurement"]
fn measure_a_prompts_time() {
    let env = Env::new("cost");
    let mut took: Vec<u128> = (0..20)
        .map(|_| {
            let id = env.launch("box");
            env.wait_screen(&id, "the empty box", ready_box);
            let began = Instant::now();
            assert_eq!(env.prompt(&id, "write the tests, then stop"), Ok(()));
            let ms = began.elapsed().as_millis();
            let sup = &env.node().supervisor;
            sup.lock().unwrap().stop(&AgentId::new(&id)).unwrap();
            ms
        })
        .collect();
    took.sort_unstable();
    eprintln!("median {} ms, worst {} ms: {took:?}", took[10], took[19]);
}

/// An agent whose first turn just began, past its startup window.
fn in_a_turn(name: &str) -> (Env, String) {
    let env = Env::new(name);
    let id = env.launch("turn-end");
    env.wait_screen(&id, "the box", ready_box);
    assert_eq!(env.prompt(&id, "first"), Ok(()), "{:?}", env.screen(&id));
    env.wait_screen(&id, "the turn", |s| s.contains("WORKING:"));
    (env, id)
}

/// How many writes of input reached the agent's program (the node's and the person's alike).
fn inputs_of(env: &Env, id: &str) -> u64 {
    let sup = env.node().supervisor.lock().unwrap();
    sup.terminal(&AgentId::new(id)).unwrap().inputs()
}

fn input_of(env: &Env, id: &str) -> agora_node::terminal::InputHandle {
    let sup = env.node().supervisor.lock().unwrap();
    let terminal = sup.terminal(&AgentId::new(id)).unwrap();
    terminal.input_handle().unwrap()
}

fn submitted(env: &Env) -> Vec<String> {
    let mut keys = env.keys("turn-end");
    keys.retain(|k| k.starts_with("submitted"));
    keys
}

fn wait_submitted(env: &Env, want: &[&str]) {
    let end = Instant::now() + Duration::from_secs(10);
    while submitted(env).len() < want.len() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    // And nothing more.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(submitted(env), want, "{:?}", env.keys("turn-end"));
}

/// t-17908: the program ends its turn and reads nothing for a moment, so it takes a prompt and the Enter behind it for one paste. The
/// text does not stay in the box: it is entered once the screen is calm, once, and only then said to be sent.
#[test]
fn a_prompt_sent_as_a_turn_ends_does_not_stay_in_the_box() {
    let (env, id) = in_a_turn("turn-end");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    let sent = sent_or_late(&env, &id, "second");
    if sent {
        assert_eq!(submitted(&env).len(), 2, "said to be sent, and it was");
    }
    wait_submitted(&env, &["submitted first", "submitted second|"]);
}

/// What comes behind a prompt on its connection is answered while the prompt still waits for its box.
#[test]
fn a_command_behind_a_waiting_prompt_is_answered_at_once() {
    let (env, id) = in_a_turn("turn-end-beside");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    let mut client = env.client();
    client
        .writer()
        .unwrap()
        .send(Cmd::AgentPrompt(v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: id.clone(),
            text: "second".into(),
        }))
        .unwrap();
    client
        .call(Cmd::ProjectList(v1::ProjectList::default()))
        .unwrap()
        .unwrap();
    assert_eq!(submitted(&env), ["submitted first"], "the prompt waits");
    wait_submitted(&env, &["submitted first", "submitted second|"]);
}

/// Prompts sent on one connection without waiting for an answer keep their order.
#[test]
fn prompts_of_one_connection_keep_their_order() {
    let env = Env::new("order");
    let id = env.launch("box");
    env.wait_screen(&id, "the box", ready_box);
    assert_eq!(env.prompt(&id, "first"), Ok(()));
    let client = env.client();
    let writer = client.writer().unwrap();
    for text in ["one", "two", "three"] {
        let prompt = v1::AgentPrompt {
            attachment_ids: Vec::new(),
            agent_id: id.clone(),
            text: text.into(),
        };
        writer.send(Cmd::AgentPrompt(prompt)).unwrap();
    }
    let end = Instant::now() + Duration::from_secs(10);
    // `late_dialog.rs` trims a trailing `\r` from each recorded read, so the record cannot count every Enter; this test's promise is
    // the order of the prompts. Join the recorded pieces without `\r` so PTY read boundaries cannot hide the order.
    let joined = |keys: &[String]| {
        keys.iter()
            .filter_map(|k| {
                k.strip_prefix("box typed ")
                    .or_else(|| k.strip_prefix("box paste "))
            })
            .flat_map(str::chars)
            .filter(|c| *c != '\r')
            .collect::<String>()
    };
    assert_eq!(
        joined(&["box typed one".into(), "box typed two".into()]),
        "onetwo"
    );
    assert_eq!(
        joined(&["box typed one".into(), "box typed \rtwo".into()]),
        "onetwo"
    );
    assert_ne!(
        joined(&["box typed two".into(), "box typed one".into()]),
        "onetwo"
    );
    assert_ne!(joined(&["box typed one".into()]), "onetwo");
    let wanted = "firstonetwothree";
    while joined(&env.keys("box")) != wanted && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(joined(&env.keys("box")), wanted, "{:?}", env.keys("box"));
}

/// Someone who opens the agent's terminal to see why it sits idle only tells the program that it has the focus: the text still goes.
#[test]
fn a_prompt_left_in_the_box_goes_though_the_terminal_got_the_focus() {
    let (env, id) = in_a_turn("turn-end-focus");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    std::thread::scope(|s| {
        let asked = s.spawn(|| sent_or_late(&env, &id, "second"));
        env.wait_screen(&id, "the text in the box", |s| s.contains("> second"));
        let control = input_of(&env, &id);
        control.write_input(b"\x1b[I").unwrap();
        control.write_input(b"\x1b[O").unwrap();
        asked.join().unwrap();
    });
    wait_submitted(&env, &["submitted first", "submitted second|"]);
}

/// The same for a long text, which the box shows as one placeholder.
#[test]
fn a_folded_prompt_sent_as_a_turn_ends_goes_too() {
    let (env, id) = in_a_turn("turn-end-fold");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    let long = "x".repeat(1000);
    sent_or_late(&env, &id, &long);
    wait_submitted(&env, &["submitted first", &format!("submitted {long}|")]);
}

/// How long a prompt past the startup window takes to be answered, short and folded, and ten at once with the wait of another caller for
/// the supervisor meanwhile: run by hand, alone on a still machine.
#[test]
#[ignore = "a measurement"]
fn measure_a_later_prompts_time() {
    let folded = "x".repeat(1000);
    for (name, text) in [("short", "write the tests"), ("folded", folded.as_str())] {
        let env = Env::new(&format!("later-{name}"));
        let ids: Vec<String> = (0..10).map(|_| env.launch("turn-end")).collect();
        let ask = |id: &str, text: &str| {
            let began = Instant::now();
            assert_eq!(env.prompt(id, text), Ok(()));
            began.elapsed().as_millis()
        };
        let calm = || std::thread::sleep(Duration::from_millis(2500));
        for id in &ids {
            env.wait_screen(id, "the empty box", ready_box);
            ask(id, "first");
        }
        calm();
        let mut alone: Vec<u128> = ids.iter().map(|id| ask(id, text)).collect();
        alone.sort_unstable();
        calm();
        let done = std::sync::atomic::AtomicBool::new(false);
        let (mut together, waits) = std::thread::scope(|s| {
            let asked: Vec<_> = ids.iter().map(|id| s.spawn(|| ask(id, text))).collect();
            let waits = s.spawn(|| {
                let mut waits = Vec::new();
                while !done.load(std::sync::atomic::Ordering::Acquire) {
                    let began = Instant::now();
                    drop(env.node().supervisor.lock().unwrap());
                    waits.push(began.elapsed().as_micros());
                    std::thread::sleep(Duration::from_millis(1));
                }
                waits.sort_unstable();
                waits
            });
            let took: Vec<u128> = asked.into_iter().map(|a| a.join().unwrap()).collect();
            done.store(true, std::sync::atomic::Ordering::Release);
            (took, waits.join().unwrap())
        });
        together.sort_unstable();
        eprintln!(
            "{name}: alone {alone:?} ms; ten at once {together:?} ms; the lock then: median {} us, 99% {} us, worst {} us",
            waits[waits.len() / 2],
            waits[waits.len() * 99 / 100],
            waits[waits.len() - 1]
        );
    }
}

/// Prompts that ended up one below the other go together, with one Enter.
#[test]
fn prompts_one_below_the_other_go_with_one_enter() {
    let (env, id) = in_a_turn("turn-end-two");
    std::thread::scope(|s| {
        for (text, after) in [("second", 0), ("third", 400)] {
            let (env, id) = (&env, &id);
            s.spawn(move || {
                std::thread::sleep(Duration::from_millis(after));
                env.prompt(id, text)
            });
        }
    });
    wait_submitted(&env, &["submitted first", "submitted second|third|"]);
}

/// A person wrote into the box meanwhile: no key from the node, and the sender hears that the text was not sent.
#[test]
fn a_prompt_in_a_box_a_person_types_in_gets_no_enter() {
    let (env, id) = in_a_turn("turn-end-person");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    let answer = std::thread::scope(|s| {
        let asked = s.spawn(|| env.prompt(&id, "second"));
        env.wait_screen(&id, "the text in the box", |s| s.contains("> second"));
        input_of(&env, &id).write_input(b"x").unwrap();
        asked.join().unwrap()
    });
    assert!(typed_only(&answer), "{answer:?}");
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(submitted(&env), ["submitted first"]);
}

/// What `ask` gives while a person types letters into the agent's terminal all the time.
fn with_letters<T: Send>(env: &Env, id: &str, text: &str, ask: impl FnOnce() -> T + Send) -> T {
    let hands = input_of(env, id);
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        let asked = s.spawn(ask);
        env.wait_screen(id, "the text in the box", |scr| {
            scr.lines().any(|l| l.starts_with('>') && l.contains(text))
        });
        std::thread::scope(|inner| {
            inner.spawn(|| {
                while !done.load(std::sync::atomic::Ordering::Acquire) {
                    hands.write_input(b"x").unwrap();
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            let answer = asked.join().unwrap();
            done.store(true, std::sync::atomic::Ordering::Release);
            answer
        })
    })
}

/// A person who types while the node types a prompt: no Enter comes behind their letters, though the program would take one now, and the
/// sender hears that the text was not sent. The rule holds whatever the order on a slow machine: the prompt is refused and never sent, or
/// it is sent as exactly its text; never a line that holds the text and a letter of the person's.
#[test]
fn letters_typed_with_a_prompt_are_never_sent_by_the_node() {
    let (env, id) = in_a_turn("turn-end-letters");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    // Past the moment in which the program reads nothing: a prompt goes at once now.
    std::thread::sleep(Duration::from_millis(2500));
    let before = inputs_of(&env, &id);
    let answer = std::thread::scope(|s| {
        let asked = s.spawn(|| env.prompt(&id, "second"));
        // The person types as soon as the node's text is written, not once the screen shows it: that look can come after the Enter.
        let end = Instant::now() + Duration::from_secs(30);
        while inputs_of(&env, &id) == before {
            assert!(Instant::now() < end, "the node never typed the text");
            std::thread::sleep(Duration::from_millis(1));
        }
        let done = std::sync::atomic::AtomicBool::new(false);
        let hands = input_of(&env, &id);
        std::thread::scope(|inner| {
            inner.spawn(|| {
                while !done.load(std::sync::atomic::Ordering::Acquire) {
                    hands.write_input(b"x").unwrap();
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            let answer = asked.join().unwrap();
            done.store(true, std::sync::atomic::Ordering::Release);
            answer
        })
    });
    std::thread::sleep(Duration::from_secs(3));
    let got = submitted(&env);
    let keys = env.keys("turn-end");
    if answer.is_ok() {
        // The Enter came before any letter of the person's: the line is the text alone.
        assert_eq!(got, ["submitted first", "submitted second|"], "{keys:?}");
    } else {
        assert!(typed_only(&answer), "{answer:?}");
        assert_eq!(got, ["submitted first"], "{keys:?}");
    }
}

/// The person who typed behind "second" takes `letters` of it back. Its sender hears that it was not sent, and nothing was, also once the
/// box holds `left`.
fn taken_back(tag: &str, letters: usize, left: &str) {
    let (env, id) = in_a_turn(tag);
    env.wait_screen(&id, "the end of the turn", turn_ended);
    // Past the moment in which the program reads nothing: a prompt goes at once now.
    std::thread::sleep(Duration::from_millis(2500));
    let hands = input_of(&env, &id);
    let answer = std::thread::scope(|s| {
        let asked = s.spawn(|| env.prompt(&id, "second"));
        // Letters while the text stands in the box and behind it, until the moment of its Enter is over (t-18075: letters already in
        // the box before the prompt are refused with box_not_empty).
        env.wait_screen(&id, "the text in the box", |s| s.contains("> second"));
        let until = Instant::now() + Duration::from_millis(250);
        while Instant::now() < until {
            hands.write_input(b"x").unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(100));
        let screen = env.screen(&id);
        let behind = screen.split_once("second").unwrap().1;
        let behind = behind.chars().filter(|c| *c == 'x').count();
        hands.write_input(&vec![0x7f; behind + letters]).unwrap();
        asked.join().unwrap()
    });
    assert!(typed_only(&answer), "{answer:?} {:?}", env.screen(&id));
    // The answer does not wait for the program to draw what the person did.
    env.wait_screen(&id, "the letters taken back", |s| {
        let line = s.lines().find(|l| l.starts_with('>')).unwrap_or_default();
        line.trim_start_matches(['>', ' ', 'x']).trim_end() == left
    });
    assert_eq!(submitted(&env), ["submitted first"]);
}

/// The box holds the text no longer, but nothing was sent, and the sender hears so.
#[test]
fn a_letter_taken_back_from_a_prompt_does_not_make_it_sent() {
    taken_back("turn-end-taken-back", 1, "secon");
}

/// An empty box looks the same after a clearing as after a sending.
#[test]
fn a_prompt_cleared_out_of_the_box_was_not_sent() {
    taken_back("turn-end-cleared", "second".len(), "");
}

/// The path of an image stands in the box with the text, so the image is the agent's: it is not given back for another prompt.
#[test]
fn an_image_of_a_prompt_left_in_the_box_stays_the_agents() {
    let (env, id) = in_a_turn("turn-end-image");
    let image = vec![7u8; 16];
    env.client()
        .call(Cmd::AgentAttach(v1::AgentAttach {
            agent_id: id.clone(),
            attachment_id: image.clone(),
            mime: "image/gif".into(),
            index: 0,
            total: 1,
            size: 6,
            data: b"GIF89a".to_vec(),
        }))
        .unwrap()
        .unwrap();
    env.wait_screen(&id, "the end of the turn", turn_ended);
    // Past the moment in which the program reads nothing: a prompt goes at once now.
    std::thread::sleep(Duration::from_millis(2500));
    let ask = || {
        env.client()
            .call(Cmd::AgentPrompt(v1::AgentPrompt {
                attachment_ids: vec![image.clone()],
                agent_id: id.clone(),
                text: "look".into(),
            }))
            .unwrap()
            .map(|_| ())
            .map_err(|e| e.code)
    };
    let answer = with_letters(&env, &id, "look", ask);
    assert_eq!(answer, Err("agent.blocked".into()));
    assert_eq!(ask(), Err("attach.unknown".into()));
}

fn box_not_empty(r: &Result<(), (String, String)>) -> bool {
    matches!(r, Err((code, reason)) if code == "agent.blocked" && reason.contains("box_not_empty"))
}

/// t-18075: once past startup, a prompt into a box that already holds a person's unsent text is refused with `box_not_empty` and nothing
/// is typed into the terminal.
#[test]
fn a_prompt_behind_a_persons_words_is_refused_with_box_not_empty() {
    let (env, id) = in_a_turn("after-person-draft");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    input_of(&env, &id).write_input(b"my draft").unwrap();
    env.wait_screen(&id, "the person's draft", |s| s.contains("> my draft"));
    let answer = env.prompt(&id, "from window");
    assert!(box_not_empty(&answer), "{answer:?}");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(submitted(&env), ["submitted first"]);
    assert!(!env.screen(&id).contains("from window"));
}

/// t-18075: an attached image stays with the sender when the prompt is refused for `box_not_empty`, and can be sent once the box is clear.
#[test]
fn a_prompt_with_an_image_behind_a_persons_words_keeps_its_image() {
    let (env, id) = in_a_turn("after-image-draft");
    let image = vec![9u8; 16];
    env.client()
        .call(Cmd::AgentAttach(v1::AgentAttach {
            agent_id: id.clone(),
            attachment_id: image.clone(),
            mime: "image/gif".into(),
            index: 0,
            total: 1,
            size: 6,
            data: b"GIF89a".to_vec(),
        }))
        .unwrap()
        .unwrap();
    env.wait_screen(&id, "the end of the turn", turn_ended);
    input_of(&env, &id).write_input(b"draft").unwrap();
    env.wait_screen(&id, "the person's draft", |s| s.contains("> draft"));
    let send = || {
        env.client()
            .call(Cmd::AgentPrompt(v1::AgentPrompt {
                attachment_ids: vec![image.clone()],
                agent_id: id.clone(),
                text: "look".into(),
            }))
            .unwrap()
            .map(|_| ())
            .map_err(|e| {
                let reason = e
                    .params
                    .get("reason")
                    .and_then(|p| p.value.as_ref())
                    .map(|v| format!("{v:?}"))
                    .unwrap_or_default();
                (e.code, reason)
            })
    };
    let refused = send();
    assert!(box_not_empty(&refused), "{refused:?}");
    input_of(&env, &id)
        .write_input(b"\x7f\x7f\x7f\x7f\x7f")
        .unwrap();
    env.wait_screen(&id, "the cleared box", turn_ended);
    let began = Instant::now();
    let sent = send();
    assert_sent_or_late(&sent, began.elapsed());
}

/// t-18075: an empty box after startup still takes the prompt normally.
#[test]
fn a_prompt_into_an_empty_box_after_startup_goes_through() {
    let (env, id) = in_a_turn("after-empty-box");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    sent_or_late(&env, &id, "second");
    wait_submitted(&env, &["submitted first", "submitted second|"]);
}

/// t-18075: a standing prompt of the node's own does not block the next prompt with `box_not_empty`.
#[test]
fn a_prompt_behind_the_nodes_own_standing_prompt_goes_through() {
    let (env, id) = in_a_turn("after-own-standing");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    let first = env.prompt(&id, "second");
    assert!(first.is_ok() || typed_only(&first), "{first:?}");
    let next = env.prompt(&id, "third");
    assert!(!box_not_empty(&next), "{next:?}");
}

/// t-18075: letters typed and deleted, then a prompt sent (node's Enter clears the mark), then a second prompt: both go through.
#[test]
fn letters_typed_and_deleted_do_not_block_the_prompt_after_the_nodes_enter() {
    let (env, id) = in_a_turn("after-deleted-draft");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    input_of(&env, &id).write_input(b"ab").unwrap();
    env.wait_screen(&id, "the letters", |s| s.contains("> ab"));
    input_of(&env, &id).write_input(b"\x7f\x7f").unwrap();
    env.wait_screen(&id, "the cleared box", turn_ended);
    sent_or_late(&env, &id, "second");
    wait_submitted(&env, &["submitted first", "submitted second"]);
    sent_or_late(&env, &id, "third");
}

/// t-18075: when a person typed and sent their own words with Enter, the next prompt goes through normally.
#[test]
fn a_prompt_after_a_person_sent_their_own_words_goes_through() {
    let (env, id) = in_a_turn("after-person-sent");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    input_of(&env, &id).write_input(b"hi").unwrap();
    env.wait_screen(&id, "the person's text", |s| s.contains("> hi"));
    input_of(&env, &id).write_input(b"\r").unwrap();
    wait_submitted(&env, &["submitted first", "submitted hi"]);
    sent_or_late(&env, &id, "second");
}

/// t-18075: A + x + B on a real terminal: A is typed, the person types `x` as soon as `> alpha` is visible, and B arrives.
/// Both orders are strict:
/// - If `x` beat A's Enter (`typed_only(&ra)`): A stays kept, nothing past `"submitted first"` is submitted, and B is refused.
/// - If A's Enter beat `x` (`ra.is_ok()`): `"submitted alpha"` went alone, never `"alphax"`, and B is refused while `x` stands.
///
/// In neither order is `"beta"` or `A + x + B` ever submitted together.
#[test]
fn a_plus_x_plus_b_never_submits_all_three_together() {
    let (env, id) = in_a_turn("after-a-x-b");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    let (ra, rb) = std::thread::scope(|s| {
        let a = s.spawn(|| env.prompt(&id, "alpha"));
        env.wait_screen(&id, "alpha in box", |sc| sc.contains("> alpha"));
        input_of(&env, &id).write_input(b"x").unwrap();
        let b = s.spawn(|| env.prompt(&id, "beta"));
        (a.join().unwrap(), b.join().unwrap())
    });
    assert!(
        box_not_empty(&rb),
        "B should be refused with box_not_empty: {rb:?}"
    );
    let sub = submitted(&env);
    // The node's own second Enter in `turn-end` sends `"alpha"` with its line break, which `late_dialog.rs` writes as `|`.
    let norm: Vec<&str> = sub.iter().map(|l| l.trim_end_matches('|')).collect();
    assert!(
        !norm.iter().any(|l| l.contains("beta")),
        "beta must never be submitted: {sub:?}"
    );
    assert!(
        !norm.iter().any(|l| l.contains("alphax")),
        "a person's letter went out with A's Enter: the known window, see follow-ups: {sub:?}"
    );
    if typed_only(&ra) {
        assert_eq!(
            norm,
            vec!["submitted first"],
            "kept A must not be submitted: {sub:?}"
        );
    } else if ra.is_ok() {
        assert_eq!(
            norm,
            vec!["submitted first", "submitted alpha"],
            "A submitted before x must be alpha alone: {sub:?}"
        );
    } else {
        panic!("unexpected A outcome: {ra:?}");
    }
}

/// t-18075: fixed-order counterpart of `a_plus_x_plus_b_never_submits_all_three_together`: A is submitted and confirmed alone before
/// the person types `x`, then B arrives while `x` stands in the box and is refused with `box_not_empty`.
#[test]
fn a_submitted_before_x_still_refuses_b_with_x_in_the_box() {
    let (env, id) = in_a_turn("after-a-then-x-b");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    sent_or_late(&env, &id, "alpha");
    env.wait_screen(&id, "the box ready after alpha", turn_ended);
    let before = submitted(&env);
    let before_norm: Vec<&str> = before.iter().map(|l| l.trim_end_matches('|')).collect();
    assert_eq!(
        before_norm,
        vec!["submitted first", "submitted alpha"],
        "alpha must be submitted alone: {before:?}"
    );
    input_of(&env, &id).write_input(b"x").unwrap();
    env.wait_screen(&id, "x in box", |sc| sc.contains("> x"));
    let rb = env.prompt(&id, "beta");
    assert!(
        box_not_empty(&rb),
        "B should be refused with box_not_empty while x stands: {rb:?}"
    );
    let sub = submitted(&env);
    // The node's own second Enter in `turn-end` sends `"alpha"` with its line break, which `late_dialog.rs` writes as `|`.
    let norm: Vec<&str> = sub.iter().map(|l| l.trim_end_matches('|')).collect();
    assert_eq!(
        norm,
        vec!["submitted first", "submitted alpha"],
        "only alpha must be submitted: {sub:?}"
    );
}

/// t-18075 R1 (empirical check): when the box holds `"alpha\nx"` drawn whole (`> alpha\r\n  x`), B must be refused with
/// `box_not_empty` and `"beta"` must never be submitted.
#[test]
fn r1_two_line_box_drawn_whole_refuses_b() {
    let (env, id) = in_a_turn("r1-two-line");
    env.wait_screen(&id, "the end of the turn", turn_ended);
    // Coalesce Enter and `x` into one write so `turn-end` stores `"alpha\nx"` and draws `> alpha\r\n  x`.
    input_of(&env, &id).write_input(b"alpha\rx").unwrap();
    env.wait_screen(&id, "two-line box drawn whole", |sc| {
        sc.contains("> alpha") && sc.contains("  x")
    });
    let rb = env.prompt(&id, "beta");
    let sub = submitted(&env);
    eprintln!("R1: rb={rb:?} sub={sub:?}");
    assert!(
        box_not_empty(&rb),
        "R1: B must be refused on two-line box drawn whole: {rb:?}"
    );
    assert!(
        !sub.iter().any(|l| l.contains("beta")),
        "R1: beta must never be submitted: {sub:?}"
    );
}

/// t-18075 (a): `half-draw-200` clears the screen, flushes, waits 200 ms, then draws `BOOT-FOOTER\r\n> ...`.
/// With a known draft key (`x`) written, B arrives during the 200 ms clear gap: B must wait for the redraw and be refused with
/// `box_not_empty`, never typed into the cleared screen.
#[test]
fn r2a_half_drawn_screen_waits_and_refuses_b_with_draft() {
    let env = Env::new("r2a-half-draw");
    let id = env.launch("half-draw-200");
    env.wait_screen(&id, "empty box", ready_box);
    assert_eq!(env.prompt(&id, "first"), Ok(()));
    env.wait_screen(&id, "empty box after first", ready_box);
    input_of(&env, &id).write_input(b"x").unwrap();
    env.wait_screen(&id, "cleared screen", |sc| !sc.contains("BOOT-FOOTER"));
    let rb = env.prompt(&id, "beta");
    let keys = env.keys("half-draw-200");
    eprintln!("R2a: rb={rb:?} keys={keys:?}");
    assert!(
        box_not_empty(&rb),
        "R2a: B must be refused after waiting for half-drawn screen: {rb:?}"
    );
    assert!(
        !keys.iter().any(|l| l.contains("beta")),
        "R2a: beta must never be typed: {keys:?}"
    );
}

/// t-18075 (b): a program that hides its box while it works (`no-box`). After the first prompt's Enter is pressed, the sender must
/// hear `Ok(())` in about `NO_BOX` (~500 ms), not wait the full 3 s `ANSWER_WITHIN` and get `typed`.
#[test]
fn r2b_no_box_while_working_returns_ok_near_no_box() {
    let env = Env::new("r2b-no-box");
    let id = env.launch("no-box");
    env.wait_screen(&id, "empty box", ready_box);
    let t0 = std::time::Instant::now();
    let r = env.prompt(&id, "first");
    let elapsed = t0.elapsed();
    eprintln!("R2b: r={r:?} elapsed={elapsed:?}");
    assert_eq!(r, Ok(()), "no-box prompt must succeed: {r:?}");
    assert!(
        elapsed < std::time::Duration::from_millis(2000),
        "no-box prompt must return near NO_BOX (~500 ms), not 3 s: {elapsed:?}"
    );
}

/// t-18075 (c): like Codex working with its placeholder drawn (`ready` false, `typed` false, `input_box` readable with placeholder).
/// After a person types a letter and clears it with backspace (setting `snap.at = Some`), B must still go through (`Ok(())`).
#[test]
fn r2c_working_empty_box_after_arrow_key_lets_b_through() {
    let env = Env::new("r2c-work-empty");
    let id = env.launch("work-empty");
    env.wait_screen(&id, "empty box", ready_box);
    assert_eq!(env.prompt(&id, "first"), Ok(()));
    // Working screen with Codex's placeholder drawn (`ready` and `typed` are false because `not = [{ contains = "WORKING:" }]`).
    env.wait_screen(&id, "working box with placeholder", |sc| {
        sc.contains("WORKING:") && sc.contains("Ask Codex to do anything")
    });
    // A letter and its backspace set `DraftState.at = Some(...)` while leaving the placeholder drawn.
    input_of(&env, &id).write_input(b"a\x7f").unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    // The two bytes may reach the program in one read or in two (seen on Windows), each a line of its own.
    let typed = || -> String {
        let lines = env.keys("work-empty");
        lines
            .iter()
            .filter_map(|l| l.strip_prefix("box typed "))
            .collect()
    };
    while !typed().contains("a\u{7f}") {
        assert!(
            std::time::Instant::now() < until,
            "timed out waiting for a+backspace: {:?}",
            env.keys("work-empty")
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    env.wait_screen(&id, "working placeholder after backspace", |sc| {
        sc.contains("WORKING:") && sc.contains("Ask Codex to do anything")
    });
    let rb = env.prompt(&id, "beta");
    eprintln!("R2c: rb={rb:?} keys={:?}", env.keys("work-empty"));
    assert_eq!(
        rb,
        Ok(()),
        "R2c: B must go through when box is readable with placeholder while working: {rb:?}"
    );
}

/// t-19394: kept on purpose after `turn_ended` replaced `ready_box`: a prompt sent while the program is still in `WORKING:`
/// (when the empty box is drawn underneath) still reaches the agent once.
#[test]
fn a_prompt_sent_while_the_turn_still_works_does_not_stay_in_the_box() {
    let (env, id) = in_a_turn("turn-end-working");
    env.wait_screen(&id, "the box while working", ready_box);
    sent_or_late(&env, &id, "second");
    wait_submitted(&env, &["submitted first", "submitted second|"]);
}

/// t-19359: a retry Enter that the program takes only at about 4 s returns Ok and submits once.
#[test]
fn a_prompt_whose_retry_enter_lands_at_four_seconds_succeeds() {
    let env = Env::new("turn-end-late");
    let id = env.launch("turn-end-late");
    env.wait_screen(&id, "the box", ready_box);
    assert_eq!(env.prompt(&id, "first"), Ok(()), "{:?}", env.screen(&id));
    env.wait_screen(&id, "the turn", |s| s.contains("WORKING:"));
    env.wait_screen(&id, "the end of the turn", |s| {
        ready_box(s) && !s.contains("WORKING:")
    });
    let began = Instant::now();
    let r = env.prompt(&id, "second");
    let elapsed = began.elapsed();
    assert_eq!(
        r,
        Ok(()),
        "expected Ok after late retry Enter, got {r:?} in {elapsed:?}"
    );
    assert!(
        elapsed >= Duration::from_secs(3),
        "expected wait past 3 s ANSWER_WITHIN, got {elapsed:?}"
    );
    let mut keys = env.keys("turn-end-late");
    keys.retain(|k| k.starts_with("submitted"));
    assert_eq!(keys, vec!["submitted first", "submitted second|"]);
}

/// t-19359: a program that stays busy with the text standing returns "typed" near 3 s, not 6 s.
#[test]
fn a_prompt_that_stays_busy_returns_typed_near_answer_within() {
    let env = Env::new("stays-busy");
    let id = env.launch("stays-busy");
    env.wait_screen(&id, "the box", ready_box);
    assert_eq!(env.prompt(&id, "first"), Ok(()), "{:?}", env.screen(&id));
    env.wait_screen(&id, "the turn", |s| s.contains("WORKING:"));
    env.wait_screen(&id, "the end of the turn", turn_ended);
    let began = Instant::now();
    let r = env.prompt(&id, "second");
    let elapsed = began.elapsed();
    assert!(
        typed_only(&r),
        "expected typed while busy with text standing, got {r:?} in {elapsed:?}"
    );
    assert!(
        elapsed >= Duration::from_millis(2900) && elapsed < Duration::from_millis(4500),
        "expected return near 3 s ANSWER_WITHIN (not 6 s), got {elapsed:?}"
    );
}
