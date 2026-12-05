//! ADR-0118 step 2: a terminal agent's own state reports, judged by the supervisor (token, order, rate, session, policy) and
//! corrected by the screen. Quiet `sh` agents stand in for real ones (never a real agent).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_adapters::Manifest;
use agora_core::{AgentState, NodeId};
use agora_node::supervisor::{
    HookReport, NodeLimits, RestartPolicy, StartRequest, Supervisor, SupervisorConfig,
    SupervisorEvent,
};
use agora_node::terminal::TerminalOptions;

fn sh_on_path() -> bool {
    let found = std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| d.join("sh").is_file() || d.join("sh.exe").is_file())
    });
    if !found {
        eprintln!("skipped: no `sh` on PATH");
    }
    found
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
    assert!(ok, "git {args:?} failed");
}

struct Env {
    dir: PathBuf,
    repo: PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn env(name: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("agora-rep-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    Env { dir, repo }
}

/// A kind whose agent prints `script` (after a second) and then stays quiet; with `[hooks]` unless `hooks` is false.
fn manifest(kind: &str, script: &str, hooks: bool) -> Manifest {
    let hooks = if hooks {
        "[hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\ntrust_ms = 1000\n\
         [[hooks.event]]\nname = \"UserPromptSubmit\"\nstate = \"working\"\n"
    } else {
        ""
    };
    Manifest::parse(&format!(
        "kind = \"{kind}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-c\", \"{script}; sleep 60\"]\n\
         {hooks}\
         [[rules]]\nid = \"ask\"\nstate = \"blocked\"\npriority = 900\nregion = \"bottom_non_empty_lines(4)\"\ncontains = \"Allow Bash\"\n\
         [[rules]]\nid = \"rest\"\nstate = \"idle\"\npriority = 800\nregion = \"bottom_non_empty_lines(4)\"\ncontains = \"READY\"\n"
    ))
    .expect("manifest")
}

fn supervisor(e: &Env) -> Supervisor {
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    let socket = e.dir.join("mesh.sock");
    sup.set_launch_hook(Box::new(move |launch| {
        Some(agora_adapters::inject::Endpoint {
            command: launch.worktree.join("agora"),
            socket: socket.clone(),
        })
    }));
    sup
}

fn request(e: &Env, kind: &str, name: &str) -> StartRequest {
    StartRequest {
        kind: kind.into(),
        checkout: e.repo.clone(),
        worktree_root: e.dir.join("worktrees"),
        name: name.into(),
        base: None,
    }
}

fn report<'a>(
    token: &'a str,
    state: &'a str,
    seq: u64,
    session: Option<&'a str>,
) -> HookReport<'a> {
    HookReport {
        token,
        state,
        seq,
        session,
    }
}

fn said(events: &[SupervisorEvent]) -> Vec<(AgentState, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            SupervisorEvent::StateChanged {
                state, reported, ..
            } => Some((*state, *reported)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_report_needs_its_runs_token_a_rising_seq_a_real_state_and_the_rate() {
    if !sh_on_path() {
        return;
    }
    let e = env("checks");
    let mut sup = supervisor(&e);
    sup.register(manifest("hooky", "true", true));
    let id = sup
        .start(&request(&e, "hooky", "a"), Instant::now())
        .unwrap();
    let token = sup
        .report_token(&id)
        .expect("a kind with hooks gets a token");
    assert_eq!(token.len(), 64);
    let now = Instant::now();
    assert_eq!(
        sup.report_hook(&id, &report("wrong", "working", 1, None), now)
            .unwrap_err(),
        "token"
    );
    // ADR-0091 step 4: the hooks' token reports no plan limits for a kind without `[status_line]`.
    let w = agora_adapters::usage::QuotaRaw {
        percent: 1.0,
        minutes: 300,
        resets_ms: 1,
        line_ms: None,
    };
    assert_eq!(
        sup.report_quota(&id, &token, &[w], now).unwrap_err(),
        "disabled"
    );
    let first = sup
        .report_hook(&id, &report(&token, "working", 5, None), now)
        .unwrap();
    assert_eq!(said(&first), [(AgentState::Working, true)]);
    // Decision 5: the same state again says nothing.
    assert!(sup
        .report_hook(&id, &report(&token, "working", 6, None), now)
        .unwrap()
        .is_empty());
    assert_eq!(
        sup.report_hook(&id, &report(&token, "idle", 6, None), now)
            .unwrap_err(),
        "stale"
    );
    assert_eq!(
        sup.report_hook(&id, &report(&token, "unknown", 7, None), now)
            .unwrap_err(),
        "state"
    );
    // Four counted so far in this second (refused ones too, but not the wrong token); sixteen more make twenty, the next is refused.
    for seq in 10..26 {
        let _ = sup.report_hook(&id, &report(&token, "working", seq, None), now);
    }
    assert_eq!(
        sup.report_hook(&id, &report(&token, "idle", 100, None), now)
            .unwrap_err(),
        "rate"
    );
    let later = now + Duration::from_millis(1100);
    let idle = sup
        .report_hook(&id, &report(&token, "idle", 101, None), later)
        .unwrap();
    assert_eq!(said(&idle), [(AgentState::Idle, true)]);
    // The owner's policy off refuses at once, whatever the token.
    sup.set_self_report(false);
    assert_eq!(
        sup.report_hook(&id, &report(&token, "working", 200, None), later)
            .unwrap_err(),
        "disabled"
    );
    sup.stop(&id).unwrap();
}

#[test]
fn only_the_agents_own_conversation_and_only_kinds_with_hooks_report() {
    if !sh_on_path() {
        return;
    }
    let e = env("session");
    let mut sup = supervisor(&e);
    sup.register(manifest("hooky", "true", true));
    sup.register(manifest("plain", "true", false));
    let a = sup
        .start(&request(&e, "hooky", "a"), Instant::now())
        .unwrap();
    let token = sup.report_token(&a).unwrap();
    let now = Instant::now();
    // A kind that learns its id: the first one is taken, another is a different conversation.
    let took = sup
        .report_hook(&a, &report(&token, "working", 1, Some("s-1")), now)
        .unwrap();
    assert!(
        took.iter()
            .any(|e| matches!(e, SupervisorEvent::SessionReported { .. })),
        "{took:?}"
    );
    assert_eq!(
        sup.report_hook(&a, &report(&token, "idle", 2, Some("s-2")), now)
            .unwrap_err(),
        "session"
    );
    assert_eq!(
        sup.report_hook(&a, &report(&token, "idle", 3, Some("bad id; rm")), now)
            .unwrap_err(),
        "session"
    );
    assert!(sup
        .report_hook(&a, &report(&token, "idle", 4, Some("s-1")), now)
        .is_ok());
    // A kind without hooks is given no token, so nothing it says is taken.
    let b = sup
        .start(&request(&e, "plain", "b"), Instant::now())
        .unwrap();
    assert_eq!(sup.report_token(&b), None);
    assert_eq!(
        sup.report_hook(&b, &report(&token, "working", 1, None), now)
            .unwrap_err(),
        "disabled"
    );
    // The policy off at launch gives no token either.
    sup.set_self_report(false);
    let c = sup
        .start(&request(&e, "hooky", "c"), Instant::now())
        .unwrap();
    assert_eq!(sup.report_token(&c), None);
    for id in [a, b, c] {
        sup.stop(&id).unwrap();
    }
}

#[test]
fn a_question_on_screen_replaces_a_hook_working_at_once() {
    if !sh_on_path() {
        return;
    }
    let e = env("screen");
    let mut sup = supervisor(&e);
    sup.register(manifest("hooky", "sleep 1; echo Allow Bash", true));
    let id = sup
        .start(&request(&e, "hooky", "a"), Instant::now())
        .unwrap();
    let token = sup.report_token(&id).unwrap();
    let ev = sup
        .report_hook(&id, &report(&token, "working", 1, None), Instant::now())
        .unwrap();
    assert_eq!(said(&ev), [(AgentState::Working, true)]);
    let end = Instant::now() + Duration::from_secs(15);
    let mut seen = Vec::new();
    // Every event, for the failure: a screen with no opinion leaves the hook's working as it is and sends nothing, so an
    // `(Unknown, false)` before the question (seen once, 2026-11-30) can only be a node fact such as the program's exit and restart.
    let mut all = Vec::new();
    while Instant::now() < end {
        let ev = sup.tick(Instant::now());
        seen.extend(said(&ev));
        all.extend(ev);
        if seen.contains(&(AgentState::Blocked, false)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        seen.first(),
        Some(&(AgentState::Blocked, false)),
        "{seen:?}; every event: {all:?}"
    );
    sup.stop(&id).unwrap();
}

/// ADR-0091 step 4: a kind with `[status_line]` (and no hooks) is given a token; its plan-limit reports need it, have their own rate
/// (apart from state reports), wait for the node's tick with the agent's kind as the tool, and are refused when reports are off.
#[test]
fn a_status_line_report_needs_its_runs_token_and_its_own_rate_and_names_the_kind() {
    if !sh_on_path() {
        return;
    }
    let e = env("quota");
    let mut sup = supervisor(&e);
    sup.register(
        Manifest::parse(
            "kind = \"statusy\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 10\n[process]\nlaunch = [\"sh\", \"-c\", \"sleep 60\", \"k\"]\n\
             [status_line]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{settings_file}\"]\n\
             [[status_line.window]]\npercent = \"a.p\"\nresets = \"a.r\"\nminutes = 300\n",
        )
        .unwrap(),
    );
    let id = sup
        .start(&request(&e, "statusy", "a"), Instant::now())
        .unwrap();
    let token = sup
        .report_token(&id)
        .expect("a kind with a status line gets a token");
    let w = agora_adapters::usage::QuotaRaw {
        percent: 10.0,
        minutes: 300,
        resets_ms: 1,
        line_ms: None,
    };
    let now = Instant::now();
    assert_eq!(
        sup.report_quota(&id, "wrong", &[w], now).unwrap_err(),
        "token"
    );
    for _ in 0..agora_node::supervisor::QUOTA_REPORT_RATE {
        sup.report_quota(&id, &token, &[w], now).unwrap();
    }
    assert_eq!(
        sup.report_quota(&id, &token, &[w], now).unwrap_err(),
        "rate"
    );
    // The token is the status line's: a kind without hooks says no state with it.
    assert_eq!(
        sup.report_hook(&id, &report(&token, "working", 1, None), now)
            .unwrap_err(),
        "disabled"
    );
    let later = now + Duration::from_secs(2);
    sup.report_quota(&id, &token, &[w], later).unwrap();
    let taken = sup.take_quota_reports();
    assert_eq!(
        taken.len(),
        agora_node::supervisor::QUOTA_REPORT_RATE as usize + 1
    );
    assert!(taken.iter().all(|r| r.kind == "statusy"));
    // ADR-0156 note 9: started with no account, so each report is pinned to the default login.
    assert!(taken.iter().all(|r| r.account.as_deref() == Some("")));
    assert!(sup.take_quota_reports().is_empty());
    // A kind with both: its state reports keep a count of their own, apart from the plan limits'.
    sup.register(
        Manifest::parse(
            "kind = \"both\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 10\n[process]\nlaunch = [\"sh\", \"-c\", \"sleep 60\", \"k\"]\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\n[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n\
             [status_line]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{settings_file}\"]\n\
             [[status_line.window]]\npercent = \"a.p\"\nresets = \"a.r\"\nminutes = 300\n",
        )
        .unwrap(),
    );
    let both = sup
        .start(&request(&e, "both", "b"), Instant::now())
        .unwrap();
    let t2 = sup.report_token(&both).unwrap();
    // State reports first, as many as the plan limits may have: those still go in.
    for seq in 1..=u64::from(agora_node::supervisor::QUOTA_REPORT_RATE) {
        sup.report_hook(&both, &report(&t2, "working", seq, None), now)
            .unwrap();
    }
    for _ in 0..agora_node::supervisor::QUOTA_REPORT_RATE {
        sup.report_quota(&both, &t2, &[w], now).unwrap();
    }
    assert_eq!(sup.report_quota(&both, &t2, &[w], now).unwrap_err(), "rate");
    assert!(sup
        .report_hook(&both, &report(&t2, "working", 100, None), now)
        .is_ok());
    sup.stop(&both).unwrap();
    sup.set_self_report(false);
    assert_eq!(
        sup.report_quota(&id, &token, &[w], later).unwrap_err(),
        "disabled"
    );
    sup.stop(&id).unwrap();
}

/// t-2321 (ADR-0118 step 4): a kind whose hooks are arguments (`codex_config_flags`) is started with one `-c hooks.<Event>=[…]` per
/// event, each running the node's program with the same words for every agent, and no hooks file is written for it. A kind with a
/// file format still gets its file (the control).
#[test]
fn hooks_given_as_arguments_reach_the_launch_and_write_no_file() {
    if !sh_on_path() || !agora_platform::HOOK_COMMANDS_POSIX {
        return;
    }
    let e = env("argshooks");
    let mut sup = supervisor(&e);
    let root = e.dir.join("hooks");
    sup.set_hooks_root(root.clone());
    let out = e.dir.join("args");
    sup.register(
        Manifest::parse(&format!(
            "kind = \"codexy\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 19\n[process]\n\
             launch = [\"sh\", \"-c\", \"printf '%s\\\\n' \\\"$@\\\" > \\\"$0.$$.tmp\\\" && mv \\\"$0.$$.tmp\\\" \\\"$0\\\"; sleep 60\", \"{}\"]\n\
             [hooks]\nformat = \"codex_config_flags\"\nsession = \"session_id\"\n\
             [[hooks.event]]\nname = \"UserPromptSubmit\"\nstate = \"working\"\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n",
            out.display()
        ))
        .unwrap(),
    );
    sup.register(manifest("hooky", "true", true));
    let a = sup
        .start(&request(&e, "codexy", "a"), Instant::now())
        .unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while !out.is_file() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    let args = std::fs::read_to_string(&out).expect("the agent wrote its arguments");
    let lines: Vec<&str> = args.lines().collect();
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert_eq!((lines[0], lines[2]), ("-c", "-c"));
    // The node's program, as the launch hook names it (the agent's worktree, then `agora`), and the same words otherwise.
    let worktree = sup
        .list()
        .into_iter()
        .find(|v| v.id == a)
        .map(|v| v.worktree)
        .unwrap();
    let program = worktree.join("agora");
    for (line, event, state) in [
        (lines[1], "UserPromptSubmit", "working"),
        (lines[3], "Stop", "idle"),
    ] {
        assert_eq!(
            line,
            format!(
                "hooks.{event}=[{{hooks=[{{type=\"command\",command=\"'{}' agent report --state {state} --event '{event}' --session-from 'session_id'\",timeout=5}}]}}]",
                program.display()
            )
        );
    }
    assert!(sup.report_token(&a).is_some(), "its reports have a token");
    assert!(
        !root.join(format!("{}.json", a.as_str())).exists(),
        "no hooks file for an argument format"
    );
    // The control: a file format still writes its file.
    let b = sup
        .start(&request(&e, "hooky", "b"), Instant::now())
        .unwrap();
    assert!(root.join(format!("{}.json", b.as_str())).is_file());
    sup.stop(&a).unwrap();
    sup.stop(&b).unwrap();
}
