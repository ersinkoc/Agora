//! ADR-0118 step 2: a terminal agent's own state reports, judged by the supervisor (token, order, rate, session, policy) and
//! corrected by the screen. Quiet `sh` agents stand in for real ones (never a real agent).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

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

/// t-13437: a hook's `idle` does not outlive a blank screen for hours (after a minute the state is unknown), and the next hook speaks at
/// once. A hook's `working` stays the agent's own word: a turn may clear the screen for as long as it takes.
#[test]
fn a_hooks_idle_gives_way_to_a_blank_screen_and_its_working_does_not() {
    if !sh_on_path() {
        return;
    }
    let e = env("blank");
    let mut sup = supervisor(&e);
    sup.register(manifest("hooky", "true", true));
    let id = sup
        .start(&request(&e, "hooky", "a"), Instant::now())
        .unwrap();
    let token = sup.report_token(&id).unwrap();
    let t0 = Instant::now();
    let s = |n: u64| t0 + Duration::from_secs(n);
    for (n, state) in [(0, AgentState::Working), (500, AgentState::Idle)] {
        let word = if n == 0 { "working" } else { "idle" };
        let said_now = sup
            .report_hook(&id, &report(&token, word, n + 1, None), t0)
            .unwrap();
        assert_eq!(said(&said_now), [(state, true)]);
        assert!(said(&sup.tick(s(n + 1))).is_empty());
        // While it stands by in its `Stop` hook, mail reaches it there: its idle stays.
        sup.stand_changed(&id, true);
        assert!(said(&sup.tick(s(n + 100))).is_empty());
        sup.stand_changed(&id, false);
        let later = said(&sup.tick(s(n + 110)));
        if state == AgentState::Working {
            assert!(later.is_empty(), "{later:?}");
        } else {
            assert_eq!(later, [(AgentState::Unknown, false)]);
        }
    }
    let again = sup
        .report_hook(&id, &report(&token, "working", 900, None), t0)
        .unwrap();
    assert_eq!(said(&again), [(AgentState::Working, true)]);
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

/// t-2569 (ADR-0118 step 5): on Windows, a kind whose hooks are arguments and whose tool runs them in PowerShell
/// (`windows_shell = "powershell"`) is started with the PowerShell form, and each argument reaches the program byte for byte through
/// the terminal: started directly, and through a `.cmd` shim as npm installs Codex (`cmd.exe` reads that command line, and the commands
/// hold `&`). The node's program is in a folder whose name has a space, an apostrophe and a curly quote. Elsewhere, nothing to check.
#[test]
fn powershell_hooks_reach_a_program_and_a_cmd_shim_unchanged() {
    use agora_platform::HookShell;
    if agora_platform::HOOK_COMMANDS_POSIX
        || agora_platform::hook_shell(true) != Some(HookShell::PowerShell)
    {
        return;
    }
    let e = env("pshooks");
    let program = e.dir.join("Program O'Brien\u{2019}s").join("agora.exe");
    let socket = e.dir.join("mesh.sock");
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    let endpoint_program = program.clone();
    sup.set_launch_hook(Box::new(move |_| {
        Some(agora_adapters::inject::Endpoint {
            command: endpoint_program.clone(),
            socket: socket.clone(),
        })
    }));
    sup.set_hooks_root(e.dir.join("hooks"));
    let fake = fake_agent_bin::path();
    let shim = e.dir.join("shim").join("codexz.cmd");
    std::fs::create_dir_all(shim.parent().unwrap()).unwrap();
    std::fs::write(&shim, format!("@\"{fake}\" %*\r\n")).unwrap();
    let toml = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\"));
    let kind = |name: &str, launch: &str, out: &Path| {
        Manifest::parse(&format!(
            "kind = \"{name}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {}\n[process]\n\
             launch = [{}, \"--write-args\", {}]\n\
             [hooks]\nformat = \"codex_config_flags\"\nwindows_shell = \"powershell\"\nsession = \"session_id\"\n\
             [[hooks.event]]\nname = \"UserPromptSubmit\"\nstate = \"working\"\n\
             [[hooks.event]]\nname = \"PermissionRequest\"\nstate = \"blocked\"\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n",
            agora_adapters::manifest::ENGINE_VERSION,
            toml(launch),
            toml(&out.to_string_lossy()),
        ))
        .unwrap()
    };
    let direct_out = e.dir.join("direct.args");
    let shim_out = e.dir.join("shim.args");
    let direct = kind("codexy", &fake, &direct_out);
    let want = agora_adapters::inject::codex_config_flags_for(
        direct.hooks.as_ref().unwrap(),
        &program,
        HookShell::PowerShell,
    );
    sup.register(direct);
    sup.register(kind("codexz", &shim.to_string_lossy(), &shim_out));
    // The very line agent-84's probe ran (docs/reviews/2026-12-05-codex-hooks-windows.md), as a TOML string.
    let quoted = program
        .to_string_lossy()
        .replace('\'', "''")
        .replace('\u{2019}', "\u{2019}\u{2019}")
        .replace('\\', "\\\\");
    assert_eq!(want.len(), 6);
    assert!(
        want[1].contains(&format!(
            "command=\"& '{quoted}' agent report --state working --event 'UserPromptSubmit' --session-from 'session_id'\""
        )),
        "{}",
        want[1]
    );
    let a = sup
        .start(&request(&e, "codexy", "a"), Instant::now())
        .unwrap();
    let b = sup
        .start(&request(&e, "codexz", "b"), Instant::now())
        .unwrap();
    for out in [&direct_out, &shim_out] {
        let until = Instant::now() + Duration::from_secs(20);
        while !out.is_file() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let got = std::fs::read_to_string(out).expect("the agent wrote its arguments");
        assert_eq!(got.lines().collect::<Vec<_>>(), want, "{}", out.display());
    }
    sup.stop(&a).unwrap();
    sup.stop(&b).unwrap();
}

/// t-5183: on Windows, a kind whose tool runs its hooks file in Git Bash (`windows_shell = "git_bash"`, as Claude Code 2.1.340 does)
/// gets its hooks file when the node finds Git Bash for the status line, each command in POSIX quoting with the node's program written
/// with `/`. Run through that Git Bash as the tool runs it (`bash -c`, the event's JSON on standard input), the command reaches the
/// node's program, here a stand-in script in a folder whose name has a space, an apostrophe and a `ü`, with every word unchanged. A
/// kind without the key still gets its status line in the file, and no hooks. Elsewhere, nothing to check.
#[test]
fn git_bash_hooks_file_reaches_the_program_through_git_bash_unchanged() {
    let bash = match agora_platform::status_line_shell(true, None) {
        Some(agora_platform::StatusLineShell::GitBash(bash))
            if !agora_platform::HOOK_COMMANDS_POSIX =>
        {
            bash
        }
        _ => return,
    };
    let e = env("gitbashhooks");
    let program = e.dir.join("Program O'Brien \u{fc}").join("agora");
    let out = e.dir.join("program.args");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    let slashed = |p: &Path| p.to_string_lossy().replace('\\', "/");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\ncat > '{}.stdin'\n",
            slashed(&out),
            slashed(&out)
        ),
    )
    .unwrap();
    let socket = e.dir.join("mesh.sock");
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    let endpoint_program = program.clone();
    sup.set_launch_hook(Box::new(move |_| {
        Some(agora_adapters::inject::Endpoint {
            command: endpoint_program.clone(),
            socket: socket.clone(),
        })
    }));
    let root = e.dir.join("hooks");
    sup.set_hooks_root(root.clone());
    let fake = fake_agent_bin::path();
    let toml = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\"));
    let kind = |name: &str, shell: &str| {
        Manifest::parse(&format!(
            "kind = \"{name}\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = {}\n[process]\n\
             launch = [{}, \"--write-args\", {}]\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\n{shell}session = \"session_id\"\n\
             [[hooks.event]]\nname = \"UserPromptSubmit\"\nstate = \"working\"\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n\
             [status_line]\nwindows_bash_env = \"T5183_NO_SUCH_BASH\"\nformat = \"claude_settings_json\"\n\
             flag = [\"--settings\", \"{{settings_file}}\"]\n\
             [[status_line.window]]\npercent = \"a\"\nresets = \"b\"\nminutes = 300\n",
            agora_adapters::manifest::ENGINE_VERSION,
            toml(&fake),
            toml(&e.dir.join(format!("{name}.launch")).to_string_lossy()),
        ))
        .unwrap()
    };
    sup.register(kind("claudey", "windows_shell = \"git_bash\"\n"));
    sup.register(kind("claudex", ""));
    let a = sup
        .start(&request(&e, "claudey", "a"), Instant::now())
        .unwrap();
    let b = sup
        .start(&request(&e, "claudex", "b"), Instant::now())
        .unwrap();
    let read = |id: &agora_core::AgentId| -> serde_json::Value {
        let file = root.join(format!("{}.json", id.as_str()));
        serde_json::from_str(&std::fs::read_to_string(&file).expect("a settings file")).unwrap()
    };
    let with = read(&a);
    let without = read(&b);
    assert!(
        without.get("hooks").is_none(),
        "no hooks without the key: {without}"
    );
    assert!(without.get("statusLine").is_some(), "its status line stays");
    let command = with["hooks"]["UserPromptSubmit"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap_or_else(|| panic!("hooks in the file: {with}"));
    assert_eq!(
        command,
        format!(
            "'{}' agent report --state working --event 'UserPromptSubmit' --session-from 'session_id'",
            slashed(&program).replace('\'', "'\\''")
        )
    );
    // As the tool runs it: Git Bash, the command as one argument, the event's JSON on standard input.
    let mut child = Command::new(&bash)
        .args(["-c", command])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(br#"{"session_id":"s-1"}"#).unwrap();
    }
    assert!(child.wait().unwrap().success());
    let got = std::fs::read_to_string(&out).expect("the program ran");
    assert_eq!(
        got.lines().collect::<Vec<_>>(),
        [
            "agent",
            "report",
            "--state",
            "working",
            "--event",
            "UserPromptSubmit",
            "--session-from",
            "session_id"
        ]
    );
    assert_eq!(
        std::fs::read_to_string(format!("{}.stdin", out.display())).unwrap(),
        r#"{"session_id":"s-1"}"#
    );
    sup.stop(&a).unwrap();
    sup.stop(&b).unwrap();
}

/// ADR-0118 verification: a token is good for its own run only. After the program ends and the node starts it again, the token of the
/// run before is refused (`token`) and the new one taken; another agent's token is refused on this agent's endpoint, and this one's on
/// another's.
#[test]
fn a_previous_runs_token_and_another_agents_token_are_refused() {
    if !sh_on_path() {
        return;
    }
    let e = env("restart");
    let mut sup = supervisor(&e);
    sup.register(manifest("hooky", "sleep 1; exit 3", true));
    sup.register(manifest("steady", "true", true));
    let a = sup
        .start(&request(&e, "hooky", "a"), Instant::now())
        .unwrap();
    let b = sup
        .start(&request(&e, "steady", "b"), Instant::now())
        .unwrap();
    let first = sup.report_token(&a).expect("the first run's token");
    let other = sup.report_token(&b).expect("b's token");
    let now = Instant::now();
    assert_eq!(
        sup.report_hook(&b, &report(&first, "working", 1, None), now)
            .unwrap_err(),
        "token",
        "a's token on b's endpoint"
    );
    assert_eq!(
        sup.report_hook(&a, &report(&other, "working", 1, None), now)
            .unwrap_err(),
        "token",
        "b's token on a's endpoint"
    );
    // The program ends after a second; the node starts it again after its restart delay.
    let end = Instant::now() + Duration::from_secs(30);
    let (mut restarting, mut started) = (false, false);
    while !started {
        assert!(
            Instant::now() < end,
            "never restarted (restarting: {restarting})"
        );
        for ev in sup.tick(Instant::now()) {
            match ev {
                SupervisorEvent::Restarting { agent, .. } if agent == a => restarting = true,
                SupervisorEvent::Started { agent } if agent == a && restarting => started = true,
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let second = sup.report_token(&a).expect("the second run's token");
    let now = Instant::now();
    assert_eq!(
        sup.report_hook(&a, &report(&first, "working", 2, None), now)
            .unwrap_err(),
        "token",
        "the run before's token was taken"
    );
    assert_eq!(
        said(
            &sup.report_hook(&a, &report(&second, "working", 3, None), now)
                .unwrap()
        ),
        [(AgentState::Working, true)]
    );
    sup.stop(&a).unwrap();
    sup.stop(&b).unwrap();
}

/// ADR-0118 decision 5: one dialog is one `Blocked`. The hook says blocked twice (as Claude Code's `PermissionRequest` and its later
/// `Notification` do) and then the screen shows the question: the node says `Blocked` once, from the first report, and nothing after.
#[test]
fn two_blocked_reports_and_the_screens_blocked_say_blocked_once() {
    if !sh_on_path() {
        return;
    }
    let e = env("once");
    let mut sup = supervisor(&e);
    sup.register(manifest("hooky", "sleep 1; echo Allow Bash", true));
    let id = sup
        .start(&request(&e, "hooky", "a"), Instant::now())
        .unwrap();
    let token = sup.report_token(&id).unwrap();
    let mut seen = said(
        &sup.report_hook(&id, &report(&token, "blocked", 1, None), Instant::now())
            .unwrap(),
    );
    seen.extend(said(
        &sup.report_hook(&id, &report(&token, "blocked", 2, None), Instant::now())
            .unwrap(),
    ));
    // The screen's question, read by the node's own checks: wait until the screen shows it, then a second more of checks.
    let screen = |sup: &Supervisor| {
        sup.terminal(&id)
            .unwrap()
            .inspect(|t| t.bottom_non_empty_lines(4).join("\n"))
    };
    let end = Instant::now() + Duration::from_secs(15);
    while !screen(&sup).contains("Allow Bash") {
        assert!(Instant::now() < end, "the question never showed: {seen:?}");
        seen.extend(said(&sup.tick(Instant::now())));
        std::thread::sleep(Duration::from_millis(20));
    }
    let more = Instant::now() + Duration::from_secs(1);
    while Instant::now() < more {
        seen.extend(said(&sup.tick(Instant::now())));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(seen, [(AgentState::Blocked, true)]);
    sup.stop(&id).unwrap();
}

/// ADR-0118 decision 7: a reported `idle` does not let the node type a helper's first prompt. The node's rule (ADR-0057, the one
/// `deliver_by_rule` follows) takes a fresh look at the live screen, which shows a question above an empty input box: blocked, so
/// nothing is typed, though the agent's own word is idle and the box alone would read ready.
#[test]
fn a_reported_idle_types_no_prompt_while_the_screen_shows_a_question() {
    if !sh_on_path() {
        return;
    }
    let e = env("noprompt");
    let mut sup = supervisor(&e);
    sup.register(
        Manifest::parse(
            "kind = \"hooky\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n\
             input_box = '^>[^\\S\\n]*([^\\n]*?)[^\\S\\n]*$'\n\
             [process]\nlaunch = [\"sh\", \"-c\", \"printf 'Allow Bash?\\\\n> '; sleep 60\"]\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n\
             [[rules]]\nid = \"ask\"\nstate = \"blocked\"\npriority = 900\nregion = \"bottom_non_empty_lines(4)\"\ncontains = \"Allow Bash\"\n\
             [[rules]]\nid = \"box\"\nstate = \"idle\"\npriority = 100\nregion = \"bottom_non_empty_lines(4)\"\nregex = '^>'\n\
             [[ready]]\nid = \"empty\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(4)\"\nregex = '^>[^\\S\\n]*$'\n",
        )
        .expect("manifest"),
    );
    let id = sup
        .start(&request(&e, "hooky", "a"), Instant::now())
        .unwrap();
    let end = Instant::now() + Duration::from_secs(15);
    let mut seen = Vec::new();
    while !seen.contains(&(AgentState::Blocked, false)) {
        assert!(
            Instant::now() < end,
            "the question never read blocked: {seen:?}"
        );
        seen.extend(said(&sup.tick(Instant::now())));
        std::thread::sleep(Duration::from_millis(20));
    }
    let token = sup.report_token(&id).unwrap();
    assert_eq!(
        said(
            &sup.report_hook(&id, &report(&token, "idle", 1, None), Instant::now())
                .unwrap()
        ),
        [(AgentState::Idle, true)]
    );
    let check = sup.screen_check(&id, "").expect("a terminal agent");
    assert!(check.ready, "the empty box reads ready: {check:?}");
    assert_eq!(check.state, Some(AgentState::Blocked), "{check:?}");
    let sup = std::sync::Mutex::new(sup);
    let typed = std::cell::Cell::new(false);
    let outcome =
        agora_node::spawn::deliver_by_rule(&sup, &id, "HELPER-FIRST-PROMPT", false, || {
            typed.set(true)
        });
    let mut sup = sup.into_inner().unwrap();
    assert!(
        matches!(outcome, Err(agora_node::spawn::StartupRefusal::NotReady)),
        "{outcome:?}"
    );
    assert!(!typed.get(), "the prompt's write began");
    std::thread::sleep(Duration::from_millis(300));
    let screen = sup
        .terminal(&id)
        .unwrap()
        .inspect(|t| t.bottom_non_empty_lines(4).join("\n"));
    assert!(!screen.contains("HELPER-FIRST-PROMPT"), "{screen}");
    sup.stop(&id).unwrap();
}

/// t-6331: a stand in the `Stop` hook is checked as a report is (the run's token, the agent's own session), only for an event whose
/// mail part is a stop, and follows the run's last hook report; a block it keeps reports the agent working.
#[test]
fn a_stand_needs_the_runs_token_its_own_session_and_a_stop_and_follows_the_last_report() {
    if !sh_on_path() {
        return;
    }
    let e = env("stand");
    let mut sup = supervisor(&e);
    let kind = Manifest::parse(
        "kind = \"standy\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 33\n[process]\nlaunch = [\"sh\", \"-c\", \"sleep 60\"]\n\
         [mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nflag = [\"--mcp-config\", \"{config_file}\"]\n\
         [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\ntrust_ms = 1000\n\
         [[hooks.event]]\nname = \"UserPromptSubmit\"\nstate = \"working\"\nmail = \"context\"\n\
         [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\nmail = \"stop\"\n",
    )
    .expect("manifest");
    sup.register(kind);
    let id = sup
        .start(&request(&e, "standy", "a"), Instant::now())
        .unwrap();
    let token = sup
        .report_token(&id)
        .expect("a kind with hooks gets a token");
    let now = Instant::now();
    assert_eq!(
        sup.stand_facts(&id, Some(("wrong", None)), "Stop")
            .unwrap_err(),
        "token"
    );
    assert_eq!(
        sup.stand_facts(&id, Some((&token, None)), "UserPromptSubmit")
            .unwrap_err(),
        "event",
        "only a stop stands"
    );
    assert_eq!(
        sup.stand_facts(&id, Some((&token, None)), "Nope")
            .unwrap_err(),
        "event"
    );
    assert_eq!(
        sup.stand_facts(&id, Some((&token, Some("s-1"))), "Stop")
            .unwrap_err(),
        "session",
        "a session the agent does not hold"
    );
    let first = sup.stand_facts(&id, Some((&token, None)), "Stop").unwrap();
    assert_eq!(first.mail.role, agora_node::hook_mail::Role::Stop);
    assert_eq!((first.seq, first.hook_working), (0, false));
    sup.report_hook(&id, &report(&token, "working", 5, Some("s-1")), now)
        .unwrap();
    let working = sup
        .stand_facts(&id, Some((&token, Some("s-1"))), "Stop")
        .unwrap();
    assert_eq!(
        (working.seq, working.hook_working),
        (5, true),
        "its own session now"
    );
    sup.report_hook(&id, &report(&token, "idle", 6, None), now)
        .unwrap();
    // A later look is not checked again.
    let idle = sup.stand_facts(&id, None, "Stop").unwrap();
    assert_eq!((idle.seq, idle.hook_working), (6, false));
    assert_eq!(said(&sup.stand_blocked(&id)), [(AgentState::Working, true)]);
    let blocked = sup.stand_facts(&id, None, "Stop").unwrap();
    assert_eq!((blocked.seq, blocked.hook_working), (6, true));
    sup.set_self_report(false);
    assert_eq!(sup.stand_facts(&id, None, "Stop").unwrap_err(), "disabled");
    sup.stop(&id).unwrap();
}
