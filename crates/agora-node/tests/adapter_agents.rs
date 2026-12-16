//! Agents driven through an L3 adapter (docs/specs/adapter-protocol.md): the supervisor starts the adapter in the
//! agent's own worktree, applies what it reports, and relays prompts and decisions. The adapter is
//! `agora-fake-agent --adapter`; never a real agent. Adapters use pipes, not terminals, so this runs on every OS.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod agent_temps;
#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "private_home/mod.rs"]
mod private_home;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_adapters::host::{AdapterEvent, ChatItem, CutField, ReportedCut};
use agora_adapters::Manifest;
use agora_core::{AgentId, AgentState, NodeId};
use agora_node::chat::ChatBoard;
use agora_node::credentials::{Secret, SecretStore};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, StartRequest, Supervisor, SupervisorConfig, SupervisorEvent,
};
use agora_node::terminal::TerminalOptions;
use agora_node::transcript::{Limits, Store};

fn fake_agent() -> String {
    fake_agent_bin::path()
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

/// The test's folder and its agents' temp folders go when the test ends (before, every run left its agora-adp-* folders and an
/// agora-agent-* folder in the temp folder).
impl Drop for Env {
    fn drop(&mut self) {
        agent_temps::remove_below(&self.dir);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn env(name: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("agora-adp-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    Env { dir, repo }
}

fn supervisor() -> Supervisor {
    // Adapters that die stay dead unless a test asks for restarts.
    supervisor_with(RestartPolicy {
        max_restarts: 0,
        ..RestartPolicy::default()
    })
}

fn supervisor_with(restart: RestartPolicy) -> Supervisor {
    let mut s = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart,
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    s.register(
        Manifest::parse(&format!(
            "kind = \"fake-adapter\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\"]\n",
            fake_agent()
        ))
        .unwrap(),
    );
    s
}

fn start(s: &mut Supervisor, e: &Env, name: &str) -> AgentId {
    s.start(
        &StartRequest {
            kind: "fake-adapter".into(),
            checkout: e.repo.clone(),
            worktree_root: e.dir.join("worktrees"),
            name: name.into(),
            base: None,
        },
        Instant::now(),
    )
    .expect("start")
}

/// Tick until `done` matches an event; returns everything seen.
fn until(
    s: &mut Supervisor,
    mut done: impl FnMut(&SupervisorEvent) -> bool,
) -> Vec<SupervisorEvent> {
    let end = Instant::now() + Duration::from_secs(15);
    let mut all = Vec::new();
    while Instant::now() < end {
        for ev in s.tick(Instant::now()) {
            let stop = done(&ev);
            all.push(ev);
            if stop {
                return all;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out; events so far: {all:#?}");
}

/// Tick until the agent's listed state is `want` (events in the same batch as the one we stopped at are not lost).
fn settle(s: &mut Supervisor, id: &AgentId, want: AgentState) {
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end {
        s.tick(Instant::now());
        if s.list().iter().any(|v| &v.id == id && v.state == want) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("agent never reached {want:?}");
}

fn state_is(want: AgentState) -> impl FnMut(&SupervisorEvent) -> bool {
    move |e| matches!(e, SupervisorEvent::StateChanged { state, .. } if *state == want)
}

#[test]
fn an_adapter_agent_gets_its_own_worktree_and_reports_its_state() {
    let e = env("basic");
    let mut s = supervisor();
    let id = start(&mut s, &e, "adp1");
    let v = s.list().into_iter().find(|v| v.id == id).unwrap();
    assert!(v.running && v.branch == "agent/adp1");
    assert!(v.worktree.join("a.txt").exists(), "own worktree");
    until(&mut s, state_is(AgentState::Idle));

    s.adapter_prompt(&id, "hello", false).unwrap();
    let ev = until(&mut s, |e| {
        matches!(
            e,
            SupervisorEvent::StateChanged {
                state: AgentState::Idle,
                ..
            }
        )
    });
    // The adapter reported it: it is said to be the agent's own state, not something read from a screen.
    assert!(ev.iter().any(|e| matches!(
        e,
        SupervisorEvent::StateChanged {
            state: AgentState::Working,
            reported: true,
            ..
        }
    )));
    assert!(s.list().iter().any(|v| v.id == id && v.reported));
    // Chat and usage are passed on as adapter events, and the native session id is recorded.
    let all = ev;
    assert!(all.iter().any(|e| matches!(e, SupervisorEvent::Adapter { event: AdapterEvent::Chat { item: ChatItem::Text(t), .. }, .. } if t == "hello")), "{all:#?}");
    // ADR-0058: this adapter declared no mode or model switch, so neither is sent to it.
    for (kind, cap) in [
        (agora_adapters::host::OptionKind::Mode, "agent.set_mode"),
        (agora_adapters::host::OptionKind::Model, "agent.set_model"),
    ] {
        assert_eq!(
            s.adapter_set_option(&id, kind, "x"),
            Err(agora_node::supervisor::SupervisorError::OptionUnsupported(
                cap
            ))
        );
    }
    // ADR-0090: nor does it take a config option, and it never reported its turns (`turns`), so a prompt is sent at once and never
    // queued, however many arrive: an adapter that never says `idle` must not hold prompts back for good.
    assert_eq!(
        s.adapter_set_config(&id, "effort", "low"),
        Err(agora_node::supervisor::SupervisorError::OptionUnsupported(
            "agent.set_config"
        ))
    );
    for _ in 0..3 {
        match s.adapter_submit(&id, "hello", |_| panic!("queued")) {
            Ok(agora_node::supervisor::Submit::Send(call)) => call.run().unwrap(),
            _ => panic!("a prompt to an adapter without `turns` is sent at once"),
        }
    }
}

/// ADR-0090: the supervisor's lock is not held while an adapter answers. An adapter that never answers a prompt stalls only the call
/// made to it: the tick, a listing, and another agent's commands go on answering while it hangs.
#[test]
fn a_hung_adapter_stalls_only_its_own_call_not_the_supervisor() {
    use std::sync::{Arc, Mutex};
    let e = env("hung");
    let mut s = supervisor();
    let hung = start(&mut s, &e, "hung");
    let other = start(&mut s, &e, "other");
    until(&mut s, state_is(AgentState::Idle));
    settle(&mut s, &hung, AgentState::Idle);
    settle(&mut s, &other, AgentState::Idle);
    let sup = Arc::new(Mutex::new(s));
    // The call is prepared under the lock and made after it is let go, as the node does it.
    let call = sup
        .lock()
        .unwrap()
        .prepare_prompt(&hung, "hang", false)
        .unwrap();
    let asked = Instant::now();
    let stuck = std::thread::spawn(move || call.run());
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !stuck.is_finished(),
        "the adapter has not answered: the call is still waiting"
    );
    let begun = Instant::now();
    // Everything else answers at once: a listing, a tick, the other agent's prompt, a refused option, a mode switch's check.
    let views = sup.lock().unwrap().list();
    assert_eq!(views.len(), 2);
    sup.lock().unwrap().tick(Instant::now());
    let call = sup
        .lock()
        .unwrap()
        .prepare_prompt(&other, "hello", false)
        .unwrap();
    call.run().unwrap();
    assert!(sup
        .lock()
        .unwrap()
        .prepare_set_config(&other, "effort", "low")
        .is_err());
    assert!(
        begun.elapsed() < Duration::from_secs(3),
        "the lock was held while the adapter hung: {:?}",
        begun.elapsed()
    );
    assert!(!stuck.is_finished());
    // The hung call ends by its own timeout (10 s), with an error, and nothing else was waiting on it. #1150: a prompt that was not
    // answered in time is a failed prompt, never a failed start (`agent start failed`, reference `unassigned`).
    let failed = stuck.join().expect("the call's thread");
    assert!(
        asked.elapsed() >= Duration::from_secs(9),
        "the call ended before its timeout: {:?}",
        asked.elapsed()
    );
    drop(sup);
    let Err(e) = failed else {
        panic!("the hung prompt was answered: {failed:?}")
    };
    // ADR-0110: the caller is told the adapter did not take the prompt in time (`adapter.no_answer`), never `internal`.
    no_answer(&e, "prompt");
}

/// ADR-0110: `e` is the stable answer to a call the adapter did not answer within the node's 10 s wait.
fn no_answer(e: &agora_node::supervisor::SupervisorError, call: &str) {
    use agora_protocol::ParamValue;
    let answer = e.to_protocol();
    assert_eq!(
        answer.code,
        agora_protocol::ErrorCode::AdapterNoAnswer,
        "{e:?}"
    );
    let want = [
        ("call".to_string(), ParamValue::Str(call.into())),
        ("kind".to_string(), ParamValue::Str("fake-adapter".into())),
        ("waited_ms".to_string(), ParamValue::Int(10_000)),
    ];
    assert_eq!(answer.params, want.into_iter().collect(), "{e:?}");
}

/// ADR-0110: `e` passes on the adapter's `adapter.agent_exited` (from `agora-fake-agent --adapter`'s `prompt-exited` and
/// `ask-exited`) with only that code's parameters, as strings cut at 600 bytes, as a failed start does.
fn passed_on_exit(e: &agora_node::supervisor::SupervisorError) {
    use agora_protocol::ParamValue;
    let answer = e.to_protocol();
    assert_eq!(
        answer.code,
        agora_protocol::ErrorCode::AdapterAgentExited,
        "{e:?}"
    );
    let want = [
        ("exit_code".to_string(), ParamValue::Str("3".into())),
        ("stage".to_string(), ParamValue::Str("turn".into())),
        ("stderr_tail".to_string(), ParamValue::Str("x".repeat(600))),
    ];
    assert_eq!(answer.params, want.into_iter().collect(), "{e:?}");
}

/// `e` is still `internal`, with the reference that names the call (#1150).
fn still_internal(e: &agora_node::supervisor::SupervisorError, incident: &str) {
    let answer = e.to_protocol();
    assert_eq!(answer.code, agora_protocol::ErrorCode::Internal, "{e:?}");
    assert_eq!(
        answer.params.get("incident_id"),
        Some(&agora_protocol::ParamValue::Str(incident.into()))
    );
}

#[test]
fn a_prompt_the_adapter_refuses_because_its_agent_exited_is_passed_on() {
    let e = env("prompt-exited");
    let mut s = supervisor();
    let id = start(&mut s, &e, "pe");
    until(&mut s, state_is(AgentState::Idle));
    let err = s
        .adapter_prompt(&id, "prompt-exited", false)
        .expect_err("the adapter refused the prompt");
    passed_on_exit(&err);
}

#[test]
fn a_prompt_the_adapter_refuses_without_a_stable_reason_stays_internal() {
    let e = env("prompt-error");
    let mut s = supervisor();
    let id = start(&mut s, &e, "pr");
    until(&mut s, state_is(AgentState::Idle));
    let err = s
        .adapter_prompt(&id, "prompt-error", false)
        .expect_err("the adapter refused the prompt");
    still_internal(&err, "agent.prompt");
}

/// Starts an adapter agent and sends it `prompt` (one of the fake adapter's `ask` prompts), then waits for its request `ap-1`.
fn asking(name: &str, prompt: &str) -> (Env, Supervisor, AgentId) {
    let e = env(name);
    let mut s = supervisor();
    let id = start(&mut s, &e, name);
    until(&mut s, state_is(AgentState::Idle));
    s.adapter_prompt(&id, prompt, false).unwrap();
    let ev = until(&mut s, |e| {
        matches!(
            e,
            SupervisorEvent::Adapter {
                event: AdapterEvent::ApprovalRequest { .. },
                ..
            }
        )
    });
    assert!(
        matches!(ev.last(), Some(SupervisorEvent::Adapter { event: AdapterEvent::ApprovalRequest { approval_id, .. }, .. }) if approval_id == "ap-1")
    );
    (e, s, id)
}

#[test]
fn an_approval_answer_the_adapter_does_not_take_in_time_is_no_answer() {
    let (_e, s, id) = asking("ask-hang", "ask-hang");
    let asked = Instant::now();
    let err = s
        .adapter_resolve_approval(&id, "ap-1", true)
        .expect_err("the adapter did not take the answer");
    assert!(
        asked.elapsed() >= Duration::from_secs(9),
        "the call ended before its timeout: {:?}",
        asked.elapsed()
    );
    no_answer(&err, "approval");
}

#[test]
fn an_approval_answer_the_adapter_refuses_because_its_agent_exited_is_passed_on() {
    let (_e, s, id) = asking("ask-exited", "ask-exited");
    let err = s
        .adapter_resolve_approval(&id, "ap-1", true)
        .expect_err("the adapter refused the answer");
    passed_on_exit(&err);
}

#[test]
fn an_approval_answer_the_adapter_refuses_without_a_stable_reason_stays_internal() {
    let (_e, s, id) = asking("ask-error", "ask-error");
    let err = s
        .adapter_resolve_approval(&id, "ap-1", true)
        .expect_err("the adapter refused the answer");
    still_internal(&err, "approval.resolve");
}

#[test]
fn approvals_are_relayed_and_the_node_decides() {
    let e = env("approval");
    let mut s = supervisor();
    let id = start(&mut s, &e, "adp2");
    until(&mut s, state_is(AgentState::Idle));
    s.adapter_prompt(&id, "ask", false).unwrap();
    let ev = until(&mut s, |e| {
        matches!(
            e,
            SupervisorEvent::Adapter {
                event: AdapterEvent::ApprovalRequest { .. },
                ..
            }
        )
    });
    assert!(ev.iter().any(|e| matches!(
        e,
        SupervisorEvent::StateChanged {
            state: AgentState::Blocked,
            ..
        }
    )));
    assert!(
        matches!(ev.last(), Some(SupervisorEvent::Adapter { event: AdapterEvent::ApprovalRequest { approval_id, .. }, .. }) if approval_id == "ap-1")
    );
    s.adapter_resolve_approval(&id, "ap-1", true).unwrap();
    until(&mut s, state_is(AgentState::Idle));
}

/// t-6430: an adapter whose process ends by itself with status 0 (the session ended: the person's `/exit`, or the agent's own end)
/// ends its agent as finished, never restarted, even when the node would restart a crash; a crash (status 3) still restarts.
#[test]
fn an_adapter_that_ends_cleanly_finishes_its_agent_and_is_not_restarted() {
    let e = env("clean-exit");
    let mut s = supervisor_with(RestartPolicy {
        max_restarts: 3,
        ..RestartPolicy::default()
    });
    let id = start(&mut s, &e, "adp-clean");
    let crashing = start(&mut s, &e, "adp-crash");
    until(&mut s, state_is(AgentState::Idle));
    settle(&mut s, &crashing, AgentState::Idle);
    let _ = s.adapter_prompt(&id, "exit", false);
    let ev = until(
        &mut s,
        |e| matches!(e, SupervisorEvent::Exited { agent, .. } | SupervisorEvent::Restarting { agent, .. } if *agent == id),
    );
    assert!(
        ev.iter().any(|e| matches!(e, SupervisorEvent::Exited { agent, status } if *agent == id && status.success())),
        "a clean end is a finished agent: {ev:#?}"
    );
    assert!(
        !ev.iter().any(|e| matches!(e, SupervisorEvent::Restarting { agent, .. } | SupervisorEvent::AdapterCrashed { agent } if *agent == id)),
        "never restarted nor taken for a crash: {ev:#?}"
    );
    // Some time on, it is still ended (no restart was scheduled).
    let later = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < later {
        for ev in s.tick(Instant::now()) {
            assert!(
                !matches!(&ev, SupervisorEvent::Restarting { agent, .. } | SupervisorEvent::Started { agent } if *agent == id),
                "{ev:?}"
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let view = s.list().into_iter().find(|v| v.id == id).unwrap();
    assert!(!view.running);
    // A crash still restarts.
    let _ = s.adapter_prompt(&crashing, "crash", false);
    until(
        &mut s,
        |e| matches!(e, SupervisorEvent::Restarting { agent, .. } if *agent == crashing),
    );
}

#[test]
fn a_crashing_adapter_ends_its_agent_as_unknown_without_taking_the_node_down() {
    let e = env("crash");
    let mut s = supervisor();
    let id = start(&mut s, &e, "adp3");
    let other = start(&mut s, &e, "adp3b");
    until(&mut s, state_is(AgentState::Idle));
    let _ = s.adapter_prompt(&id, "crash", false);
    let ev = until(&mut s, |e| {
        matches!(e, SupervisorEvent::AdapterCrashed { .. })
    });
    // The node's own fact, not the adapter's report.
    assert!(ev.iter().any(|e| matches!(
        e,
        SupervisorEvent::StateChanged {
            state: AgentState::Unknown,
            reported: false,
            ..
        }
    )));
    let list = s.list();
    assert!(!list.iter().find(|v| v.id == id).unwrap().reported);
    assert!(!list.iter().find(|v| v.id == id).unwrap().running);
    assert!(
        list.iter().find(|v| v.id == other).unwrap().running,
        "the other agent is unaffected"
    );
    assert!(s.adapter_prompt(&id, "again", false).is_err());
}

/// ADR-0158 step 2: an adapter agent's mesh connections are judged by its adapter process while it runs (the same process the session
/// ledger names), are not judged while it has none (after a crash, before any restart; after a stop), and an id the supervisor does
/// not hold admits any.
#[test]
fn an_adapter_agent_is_rooted_at_its_adapter_process_while_it_runs() {
    use agora_node::supervisor::MeshRoot;
    let e = env("mesh-root");
    let mut s = supervisor();
    let id = start(&mut s, &e, "adp-root");
    until(&mut s, state_is(AgentState::Idle));
    let pid = s
        .agent_pids()
        .into_iter()
        .find_map(|(a, p)| (a == id).then_some(p))
        .expect("the adapter's process");
    assert_eq!(s.mesh_root(&id), MeshRoot::Process(pid));
    assert_eq!(s.mesh_root(&AgentId::new("agent-none")), MeshRoot::Any);
    let _ = s.adapter_prompt(&id, "crash", false);
    until(&mut s, |e| {
        matches!(e, SupervisorEvent::AdapterCrashed { .. })
    });
    assert_eq!(s.mesh_root(&id), MeshRoot::NotNow, "ended: not judged");
    s.stop(&id).unwrap();
    assert_eq!(s.mesh_root(&id), MeshRoot::NotNow, "stopped: not judged");
}

#[test]
fn stopping_an_adapter_agent_ends_its_session() {
    let e = env("stop");
    let mut s = supervisor();
    let id = start(&mut s, &e, "adp4");
    until(&mut s, state_is(AgentState::Idle));
    let ev = s.stop(&id).unwrap();
    assert!(ev.contains(&SupervisorEvent::Stopped {
        agent: id.clone(),
        already_ended: false
    }));
    // #902: a person's stop is a stop, never a give-up with an exit (in the stop's answer or the ticks after it).
    std::thread::sleep(Duration::from_millis(200));
    let after = s.tick(Instant::now());
    assert!(
        !ev.iter().chain(after.iter()).any(|e| matches!(
            e,
            SupervisorEvent::Exited { .. } | SupervisorEvent::GaveUp { .. }
        )),
        "{ev:#?} {after:#?}"
    );
    assert!(!s.list().into_iter().find(|v| v.id == id).unwrap().running);
}

#[test]
fn stopping_an_adapter_agent_ends_its_process() {
    let e = env("stop-process");
    let mut s = supervisor();
    let id = start(&mut s, &e, "adp-stop");
    let pid = s.running_pids()[0];
    assert!(
        agora_platform::process_name(pid).is_ok(),
        "the adapter runs"
    );
    s.stop(&id).unwrap();
    // Like a terminal agent's process, the adapter process ends with the stop instead of running on unobserved.
    assert!(
        agora_platform::process_name(pid).is_err(),
        "the adapter process outlived its stop"
    );
    assert!(s.running_pids().is_empty());
    // A resume starts a fresh adapter, and stopping again ends that one too.
    s.resume(&id, Instant::now()).unwrap();
    let again = s.running_pids()[0];
    assert_ne!(again, pid);
    assert!(s.adapter_prompt(&id, "hello", false).is_ok());
    s.stop(&id).unwrap();
    assert!(agora_platform::process_name(again).is_err());
}

/// F2590 (t-5270): what an adapter agent started (a tool's command, `prompt` makes the fake start one) ends with its stop, as a
/// terminal agent's process group does, instead of running on unobserved after "Stopped"; the stop takes no longer for it.
fn a_stop_ends_what_the_adapter_started(name: &str, prompt: &str) {
    let e = env(name);
    let mut s = supervisor();
    let id = start(&mut s, &e, name);
    until(&mut s, state_is(AgentState::Idle));
    s.adapter_prompt(&id, prompt, false).unwrap();
    let mut child = None;
    until(&mut s, |ev| match ev {
        SupervisorEvent::Adapter {
            event:
                AdapterEvent::Chat {
                    item: ChatItem::Text(t),
                    ..
                },
            ..
        } => {
            child = t.strip_prefix("child:").and_then(|p| p.parse::<u32>().ok());
            child.is_some()
        }
        _ => false,
    });
    let child = child
        .filter(|&p| p != 0)
        .expect("the adapter started a process");
    assert!(agora_platform::process_name(child).is_ok(), "it runs");
    let stopping = Instant::now();
    s.stop(&id).unwrap();
    // The stop's own waits are the adapter's answers (it answers both at once); nothing waits for the child.
    assert!(
        stopping.elapsed() < Duration::from_secs(2),
        "the stop took {:?}",
        stopping.elapsed()
    );
    let end = Instant::now() + Duration::from_secs(5);
    while agora_platform::process_name(child).is_ok() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        agora_platform::process_name(child).is_err(),
        "a process the adapter started outlived its stop"
    );
}

#[test]
fn stopping_an_adapter_agent_ends_what_it_started() {
    a_stop_ends_what_the_adapter_started("adp-stop-child", "child");
}

/// F2590, review: a process that keeps the adapter's output open (a shell tool's command that is not detached) neither holds up the
/// stop nor outlives it.
#[test]
fn stopping_an_adapter_agent_ends_what_it_started_holding_its_output() {
    a_stop_ends_what_the_adapter_started("adp-stop-child-out", "child-output");
}

/// t-5326 (F2590's residual): what an adapter started does not run on after the adapter itself crashed and the node gave it up. The
/// crash reparents the child before the node sees the end, so no walk of the adapter's tree finds it: the adapter leads a process group
/// of its own (Unix), or runs in a job of its own (Windows), which the node ends once the adapter has ended and before it collects it.
fn a_crash_leaves_nothing_the_adapter_started(name: &str, prompt: &str) {
    let e = env(name);
    let mut s = supervisor();
    let id = start(&mut s, &e, name);
    until(&mut s, state_is(AgentState::Idle));
    s.adapter_prompt(&id, prompt, false).unwrap();
    let mut child = None;
    until(&mut s, |ev| match ev {
        SupervisorEvent::Adapter {
            event:
                AdapterEvent::Chat {
                    item: ChatItem::Text(t),
                    ..
                },
            ..
        } => {
            child = t.strip_prefix("child:").and_then(|p| p.parse::<u32>().ok());
            child.is_some()
        }
        _ => false,
    });
    let child = child
        .filter(|&p| p != 0)
        .expect("the adapter started a process");
    assert!(agora_platform::process_name(child).is_ok(), "it runs");
    let _ = s.adapter_prompt(&id, "crash", false);
    until(&mut s, |e| {
        matches!(e, SupervisorEvent::AdapterCrashed { .. })
    });
    let end = Instant::now() + Duration::from_secs(5);
    while agora_platform::process_name(child).is_ok() && Instant::now() < end {
        let _ = s.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(20));
    }
    let alive = agora_platform::process_name(child).is_ok();
    if alive {
        let _ = agora_platform::terminate_process(child);
    }
    assert!(!alive, "a process the adapter started outlived its crash");
}

#[test]
fn a_crashed_adapter_leaves_nothing_it_started_running() {
    a_crash_leaves_nothing_the_adapter_started("adp-crash-child", "child");
}

/// t-5326, review: a process that keeps the crashed adapter's output open (a shell tool's command that is not detached) holds back
/// the end of that output, by which the crash is noticed: the node's own look at the adapter ends the group, and so the crash too.
#[test]
fn a_crashed_adapter_leaves_nothing_it_started_running_holding_its_output() {
    a_crash_leaves_nothing_the_adapter_started("adp-crash-child-out", "child-output");
}

#[test]
fn a_manifest_needs_a_real_adapter_command() {
    let bad = Manifest::parse("kind = \"x\"\ndisplay_name = \"X\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = []\n");
    assert!(bad.is_err());
}

#[test]
fn a_crashed_adapter_is_restarted_with_backoff_and_then_given_up_on() {
    let e = env("restart");
    let mut s = supervisor_with(RestartPolicy {
        max_restarts: 2,
        base_delay: Duration::from_millis(50),
        max_delay: Duration::from_millis(100),
    });
    let id = start(&mut s, &e, "adp5");
    until(&mut s, state_is(AgentState::Idle));

    // First crash: it comes back by itself and can be prompted again.
    let _ = s.adapter_prompt(&id, "crash", false);
    let ev = until(&mut s, |e| matches!(e, SupervisorEvent::Started { .. }));
    assert!(ev
        .iter()
        .any(|e| matches!(e, SupervisorEvent::Restarting { attempt: 1, .. })));
    settle(&mut s, &id, AgentState::Idle);
    assert!(s
        .list()
        .iter()
        .any(|v| v.id == id && v.running && v.restarts == 1));
    assert!(s.adapter_prompt(&id, "hello", false).is_ok());

    // Crashing again and again exhausts the budget; the agent is left stopped.
    let _ = s.adapter_prompt(&id, "crash", false);
    until(&mut s, |e| matches!(e, SupervisorEvent::Started { .. }));
    settle(&mut s, &id, AgentState::Idle);
    let _ = s.adapter_prompt(&id, "crash", false);
    let ev = until(&mut s, |e| matches!(e, SupervisorEvent::GaveUp { .. }));
    assert!(!s.list().iter().find(|v| v.id == id).unwrap().running);
    // #902 (RM-13): giving up ends the agent with the exit code its adapter crashed with (the fake adapter's `crash` exits 3), right
    // before `GaveUp`, so a window shows it ended with an error instead of keeping it unknown.
    let n = ev.len();
    assert!(n >= 2, "{ev:#?}");
    assert_eq!(
        ev[n - 2],
        SupervisorEvent::Exited {
            agent: id.clone(),
            status: agora_platform::ExitStatus {
                code: Some(3),
                signal: None
            },
        },
        "{ev:#?}"
    );
    assert_eq!(
        ev[n - 1],
        SupervisorEvent::GaveUp {
            agent: id.clone(),
            exit_code: Some(3),
        }
    );
    // Only the end is reported as exited: the earlier crashes were restarts.
    assert_eq!(
        ev.iter()
            .filter(|e| matches!(e, SupervisorEvent::Exited { .. }))
            .count(),
        1
    );
}

#[test]
fn a_stop_cancels_a_pending_adapter_restart() {
    let e = env("stoprestart");
    let mut s = supervisor_with(RestartPolicy {
        max_restarts: 3,
        base_delay: Duration::from_millis(300),
        max_delay: Duration::from_millis(300),
    });
    let id = start(&mut s, &e, "adp6");
    until(&mut s, state_is(AgentState::Idle));
    let _ = s.adapter_prompt(&id, "crash", false);
    until(&mut s, |e| matches!(e, SupervisorEvent::Restarting { .. }));
    let stopped = s.stop(&id).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let ev = s.tick(std::time::Instant::now());
    assert!(!ev
        .iter()
        .any(|e| matches!(e, SupervisorEvent::Started { .. })));
    // #902: stopped while a restart waited: no give-up and no exit is reported for it.
    assert!(!ev.iter().chain(stopped.iter()).any(|e| matches!(
        e,
        SupervisorEvent::Exited { .. } | SupervisorEvent::GaveUp { .. }
    )));
    assert!(!s.list().iter().find(|v| v.id == id).unwrap().running);
}

/// ADR-0090 Amendment A: a switch the owner approved names one run of the agent's adapter. After the adapter restarted (a crash), the same
/// approval applies nothing, even though the new run reports the same mode; a request made in the new run applies.
#[test]
fn an_approval_for_one_run_of_an_adapter_is_not_applied_to_the_next() {
    use agora_adapters::host::OptionKind;
    use agora_node::supervisor::SupervisorError;
    let e = env("epoch");
    let mut s = supervisor_with(RestartPolicy {
        max_restarts: 2,
        base_delay: Duration::from_millis(50),
        max_delay: Duration::from_millis(100),
    });
    s.register(
        Manifest::parse(&format!(
            "kind = \"modal\"\ndisplay_name = \"M\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\", \"--modes\"]\n",
            fake_agent()
        ))
        .unwrap(),
    );
    let id = s
        .start(
            &StartRequest {
                kind: "modal".into(),
                checkout: e.repo.clone(),
                worktree_root: e.dir.join("worktrees"),
                name: "modal".into(),
                base: None,
            },
            Instant::now(),
        )
        .expect("start");
    // The modes arrive just after the start.
    let reported = |s: &mut Supervisor| {
        let end = Instant::now() + Duration::from_secs(15);
        while s.adapter_set_option(&id, OptionKind::Mode, "default") != Ok(None) {
            assert!(Instant::now() < end, "the modes were never reported");
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    reported(&mut s);
    let ask = s
        .adapter_set_option(&id, OptionKind::Mode, "bypassPermissions")
        .unwrap()
        .expect("a mode that skips is asked about, not applied");
    assert_eq!(
        (ask.value.as_str(), ask.option_id.as_str()),
        ("bypassPermissions", "mode")
    );
    assert!(
        s.prepare_skip_apply(&ask).is_ok(),
        "the same run applies it"
    );

    let _ = s.adapter_prompt(&id, "crash", false);
    until(&mut s, |e| matches!(e, SupervisorEvent::Started { .. }));
    reported(&mut s);
    assert!(
        matches!(
            s.prepare_skip_apply(&ask),
            Err(SupervisorError::NotFound(_))
        ),
        "an approval for the last run applies nothing in this one"
    );
    let fresh = s
        .adapter_set_option(&id, OptionKind::Mode, "bypassPermissions")
        .unwrap()
        .unwrap();
    assert!(s.prepare_skip_apply(&fresh).is_ok());
}

/// ADR-0082 decision 4 and ADR-0084 (audit F840): an adapter agent whose confinement reaches the control token file, or the folder of
/// stored secrets once it holds one, is refused at the start, as a terminal agent is. The adapter and the agent below it run with that
/// profile, so starting it would hand them the token (and the node's control socket) or every stored secret.
#[test]
fn a_confined_adapter_that_could_read_the_control_token_or_the_secrets_is_refused() {
    use agora_node::credentials::{Credentials, Secret, SecretStore};
    use agora_node::sandbox::{Level, SandboxPolicy};
    use agora_node::supervisor::SupervisorError;
    if !agora_platform::sandbox_supported() {
        return;
    }
    private_home::init();
    // Under the target folder, not the temp folder a confined agent may write on Linux.
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("adp-reach-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (repo, node, data) = (root.join("repo"), root.join("node"), root.join("data"));
    for d in [&repo, &node, &data] {
        std::fs::create_dir_all(d).unwrap();
    }
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let token = node.join("control.token");
    std::fs::write(&token, "t").unwrap();
    let e = Env {
        dir: root.clone(),
        repo,
    };
    let start_with = |read: Vec<PathBuf>, name: &str| {
        let mut s = supervisor();
        s.set_sandbox(SandboxPolicy {
            level: Level::Worktree,
            read,
            control_token: Some(token.clone()),
            protect: vec![node.clone(), data.clone()],
            ..SandboxPolicy::default()
        });
        s.set_credentials(Credentials::new(
            SecretStore::in_data(&data),
            Default::default(),
        ));
        s.start(
            &StartRequest {
                kind: "fake-adapter".into(),
                checkout: e.repo.clone(),
                worktree_root: e.dir.join("worktrees"),
                name: name.into(),
                base: None,
            },
            Instant::now(),
        )
        .map(|_| ())
    };
    let refused = |r: Result<(), SupervisorError>, why: &str| matches!(r, Err(SupervisorError::SandboxRefused(_, _, w)) if w == why);
    // Nothing reaches the token: the adapter starts.
    start_with(vec![], "fine").unwrap();
    // The owner's read grant covers the token's folder: refused, and nothing is left behind.
    assert!(refused(
        start_with(vec![node.clone()], "token"),
        "control_token_reachable"
    ));
    assert!(!root.join("worktrees/token").exists());
    // The data folder once it holds a secret.
    SecretStore::in_data(&data)
        .set("ADP_TOKEN", &Secret::new("v").unwrap())
        .unwrap();
    assert!(refused(
        start_with(vec![data.clone()], "secrets"),
        "secrets_reachable"
    ));
    // `e` removes `root` and its agents' temp folders.
}

/// A supervisor whose fake adapter kind has a launch option that makes it act without asking (its argument is one the fake ignores).
fn supervisor_with_skip_option(restart: RestartPolicy) -> Supervisor {
    let mut s = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart,
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    s.register(
        Manifest::parse(&format!(
            "kind = \"fake-adapter\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 2\n[adapter]\ncommand = [{:?}, \"--adapter\"]\n\
             [[launch.option]]\nid = \"skip\"\nlabel = \"option-skip\"\nargs = [\"--yes\"]\nskips_permissions = true\n",
            fake_agent()
        ))
        .unwrap(),
    );
    s
}

fn launch_of(s: &Supervisor, id: &AgentId) -> (Vec<String>, bool) {
    let v = s.list().into_iter().find(|v| &v.id == id).expect("listed");
    (v.launch_options, v.skips_permissions)
}

/// Independent review of #928, point 3: only an agent taken up from the holder (`set_kept_launch`, whose options' arguments are not
/// known again) loses its launch options at a crash restart, since its next process runs without them. An agent this node started with
/// a skipping option keeps the option and the badge across a crash restart (its arguments are applied again). A manifest option always
/// has arguments, so the old test of "no arguments" could not tell the two apart by itself; the explicit kept set does.
#[test]
fn only_an_adapter_taken_up_from_the_holder_loses_its_launch_options_at_a_crash_restart() {
    let e = env("keptlaunch");
    let policy = RestartPolicy {
        max_restarts: 3,
        base_delay: Duration::from_millis(50),
        max_delay: Duration::from_millis(100),
    };
    let mut s = supervisor_with_skip_option(policy);
    let skip = agora_node::launch_options::Requested {
        ids: vec!["skip".into()],
        confirmed: vec!["skip".into()],
        settings: Vec::new(),
    };
    let req = |name: &str| StartRequest {
        kind: "fake-adapter".into(),
        checkout: e.repo.clone(),
        worktree_root: e.dir.join("worktrees"),
        name: name.into(),
        base: None,
    };

    // Started here with the option: it survives a crash restart.
    let own = s
        .start_with_options(&req("own"), &skip, Instant::now())
        .expect("start");
    settle(&mut s, &own, AgentState::Idle);
    assert_eq!(launch_of(&s, &own), (vec!["skip".to_string()], true));
    let _ = s.adapter_prompt(&own, "crash", false);
    until(
        &mut s,
        |e| matches!(e, SupervisorEvent::Started { agent } if *agent == own),
    );
    settle(&mut s, &own, AgentState::Idle);
    assert_eq!(
        launch_of(&s, &own),
        (vec!["skip".to_string()], true),
        "an agent started here lost its launch options at a crash restart"
    );
    assert!(s.skips_permissions_now(&own));

    // Its options put back from the ledger as at a take-up: the restarted process runs without their arguments, so it is shown without.
    let kept = start(&mut s, &e, "kept");
    settle(&mut s, &kept, AgentState::Idle);
    s.set_kept_launch(&kept, &["skip".to_string()], true, &[], None);
    assert_eq!(launch_of(&s, &kept), (vec!["skip".to_string()], true));
    assert!(s.skips_permissions_now(&kept));
    let _ = s.adapter_prompt(&kept, "crash", false);
    until(
        &mut s,
        |e| matches!(e, SupervisorEvent::Started { agent } if *agent == kept),
    );
    settle(&mut s, &kept, AgentState::Idle);
    assert_eq!(
        launch_of(&s, &kept),
        (Vec::new(), false),
        "a kept agent's next process was shown with options it does not run with"
    );
    assert!(!s.skips_permissions_now(&kept));
    // The agent started here is untouched by the other's restart.
    assert_eq!(launch_of(&s, &own), (vec!["skip".to_string()], true));
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// ADR-0111: a supervisor whose fake adapter declares `chat.cuts` (`--cuts`) or not.
fn supervisor_cuts(declare: bool) -> Supervisor {
    let mut s = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy {
            max_restarts: 0,
            ..RestartPolicy::default()
        },
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    let extra = if declare { ", \"--cuts\"" } else { "" };
    s.register(
        Manifest::parse(&format!(
            "kind = \"fake-adapter\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\"{extra}]\n",
            fake_agent()
        ))
        .unwrap(),
    );
    s
}

/// ADR-0111: a value the adapter cut in the middle (letters only, so nothing else the file holds matches a piece of it).
const CUT_VALUE: &str = "sk-CUTS-qwertyuiopASDFGHJKLzxcvbnmPOIUYT";

/// The pieces of `v` of 4 bytes from each character (finding none finds no longer one).
fn pieces_of(v: &str) -> Vec<&str> {
    (0..v.len().saturating_sub(3))
        .filter(|&i| v.is_char_boundary(i) && v.is_char_boundary(i + 4))
        .map(|i| &v[i..i + 4])
        .collect()
}

/// The adapter's tool call for `prompt` (`cut:` or `cut-unreported:`), with the places the supervisor passed on; and what a window
/// following the agent and the saved transcript hold of [`CUT_VALUE`] once the node keeps it.
fn cut_through_node(name: &str, declare: bool, prompt: &str) -> (Vec<ReportedCut>, Option<String>) {
    let e = env(name);
    let mut s = supervisor_cuts(declare);
    let id = start(&mut s, &e, name);
    settle(&mut s, &id, AgentState::Idle);
    s.adapter_prompt(
        &id,
        &format!("{prompt}the key is {CUT_VALUE} and more words"),
        false,
    )
    .unwrap();
    let mut got = None;
    until(&mut s, |ev| match ev {
        SupervisorEvent::Adapter {
            event:
                AdapterEvent::Chat {
                    item: item @ ChatItem::Tool(_),
                    cuts,
                    ..
                },
            ..
        } => {
            got = Some((item.clone(), cuts.clone()));
            true
        }
        _ => false,
    });
    let (item, cuts) = got.unwrap();
    // The node keeps it as the daemon does (`chat_event`), with the value in its secret store.
    let data = e.dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    SecretStore::in_data(&data)
        .set("TOKEN", &Secret::new(CUT_VALUE).unwrap())
        .unwrap();
    let store = Arc::new(Store::new(
        &data,
        Limits::default(),
        Some(SecretStore::in_data(&data)),
    ));
    let board = ChatBoard::saving(Arc::clone(&store));
    let (_, sub) = board.follow(&id);
    board.push_item_cut(&id, &item, &cuts, 1);
    for batch in board.take_unsaved() {
        store.write(&batch).unwrap();
    }
    let mut seen = Vec::new();
    while let Ok(entry) = sub.recv_timeout(Duration::from_millis(200)) {
        seen.push(entry.output);
    }
    seen.extend(
        store
            .read(id.as_str())
            .entries
            .into_iter()
            .map(|(e, _)| e.output),
    );
    assert!(
        seen.iter().any(|o| o.ends_with("and more words")),
        "{seen:?}"
    );
    let leak = pieces_of(CUT_VALUE)
        .into_iter()
        .find(|p| seen.iter().any(|o| o.contains(p)))
        .map(|p| format!("{p:?} in {seen:?}"));
    let _ = s.stop(&id);
    let _ = std::fs::remove_dir_all(&e.dir);
    (cuts, leak)
}

/// ADR-0111: the fake adapter cuts a held value in the middle of a tool's output and reports the cut: the node keeps the place, and
/// neither what a window is sent nor the saved transcript holds a piece of the value (4 bytes or more).
#[test]
fn a_cut_an_adapter_reports_reaches_the_node_and_no_piece_of_the_value_is_kept() {
    let (cuts, leak) = cut_through_node("cuts-reported", true, "cut:");
    assert_eq!(cuts.len(), 1, "{cuts:?}");
    assert_eq!(cuts[0].field, CutField::Output);
    assert_eq!(leak, None);
}

/// ADR-0111: an adapter that did not declare `chat.cuts` is read as before, whatever it sends: its places are not used, and the
/// value's pieces beside the cut stay (the residual T61 keeps for such adapters). One that declared it but did not report a cut
/// leaves them too: the contract is the adapter's.
#[test]
fn an_adapter_without_the_capability_or_without_the_report_is_read_as_before() {
    let (cuts, leak) = cut_through_node("cuts-undeclared", false, "cut:");
    assert!(cuts.is_empty(), "{cuts:?}");
    assert!(leak.is_some(), "a piece beside an unreported cut");
    let (cuts, leak) = cut_through_node("cuts-unreported", true, "cut-unreported:");
    assert!(cuts.is_empty(), "{cuts:?}");
    assert!(leak.is_some(), "a piece beside an unreported cut");
}

/// ADR-0167 transport proof. It exercises turn reservation through the existing adapter call. Enrollment, wake policy and
/// prompt provenance belong to the standby path above this transport.
#[test]
fn a_structured_inbox_notice_can_open_a_turn_on_the_same_run() {
    use agora_node::supervisor::Submit;

    let e = env("standby-route");
    let mut s = supervisor();
    s.register(
        Manifest::parse(&format!(
            "kind = \"fake-turns\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\", \"--turns\"]\n",
            fake_agent()
        ))
        .unwrap(),
    );
    let id = s
        .start(
            &StartRequest {
                kind: "fake-turns".into(),
                checkout: e.repo.clone(),
                worktree_root: e.dir.join("worktrees"),
                name: "standby-route".into(),
                base: None,
            },
            Instant::now(),
        )
        .unwrap();
    settle(&mut s, &id, AgentState::Idle);
    let run = s.list().iter().find(|view| view.id == id).unwrap().run_id;
    assert!(run.is_some());

    // Reserve the person's turn before the adapter has received it. A notice cannot overtake the reserved turn or queue behind it.
    let Submit::Send(person) = s
        .adapter_submit(&id, "person prompt", |_| panic!("queued"))
        .unwrap()
    else {
        panic!("idle adapter should start the person's turn");
    };
    const REFUSED_NOTICE: &str = "Inbox notice while the person has the turn";
    const NOTICE: &str = "Read the Mesh Inbox";
    assert!(s
        .adapter_submit_between_turns(&id, REFUSED_NOTICE, true)
        .unwrap()
        .is_none());
    person.run().unwrap();
    let replied = |expected: &'static str| move |event: &SupervisorEvent| matches!(event, SupervisorEvent::Adapter { event: AdapterEvent::Chat { item: ChatItem::Text(text), .. }, .. } if text == expected);
    let person_turn = until(&mut s, state_is(AgentState::Idle));
    assert!(person_turn.iter().any(replied("person prompt")));
    assert!(!person_turn.iter().any(replied(REFUSED_NOTICE)));

    let notice = s
        .adapter_submit_between_turns(&id, NOTICE, true)
        .unwrap()
        .unwrap();
    notice.run().unwrap();
    let notice_turn = until(&mut s, replied(NOTICE));
    assert!(!notice_turn.iter().any(replied(REFUSED_NOTICE)));
    assert_eq!(
        s.list().iter().find(|view| view.id == id).unwrap().run_id,
        run
    );
    s.stop(&id).unwrap();
}

/// ADR-0167 provenance: the node's Inbox notice reaches the adapter as `INPUT_SOURCE_MESH`, a person's prompt (queued or signed and
/// sent between turns, ADR-0153) as `INPUT_SOURCE_USER`. The text is the same; only the source tells them apart.
#[test]
fn an_inbox_notice_reaches_the_adapter_as_mesh_input() {
    use agora_node::supervisor::Submit;

    let e = env("standby-source");
    let mut s = supervisor();
    s.register(
        Manifest::parse(&format!(
            "kind = \"fake-turns\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\", \"--turns\"]\n",
            fake_agent()
        ))
        .unwrap(),
    );
    let id = s
        .start(
            &StartRequest {
                kind: "fake-turns".into(),
                checkout: e.repo.clone(),
                worktree_root: e.dir.join("worktrees"),
                name: "standby-source".into(),
                base: None,
            },
            Instant::now(),
        )
        .unwrap();
    settle(&mut s, &id, AgentState::Idle);
    let said = |expected: &'static str| move |event: &SupervisorEvent| matches!(event, SupervisorEvent::Adapter { event: AdapterEvent::Chat { item: ChatItem::Text(text), .. }, .. } if text == expected);
    const USER: &str = "source:INPUT_SOURCE_USER";
    const MESH: &str = "source:INPUT_SOURCE_MESH";

    let Submit::Send(person) = s
        .adapter_submit(&id, "say-source", |_| panic!("queued"))
        .unwrap()
    else {
        panic!("idle adapter should start the person's turn");
    };
    person.run().unwrap();
    let turn = until(&mut s, said(USER));
    assert!(!turn.iter().any(said(MESH)));
    settle(&mut s, &id, AgentState::Idle);

    let notice = s
        .adapter_submit_between_turns(&id, "say-source", true)
        .unwrap()
        .expect("an idle adapter takes the notice");
    notice.run().unwrap();
    let turn = until(&mut s, said(MESH));
    assert!(!turn.iter().any(said(USER)));
    settle(&mut s, &id, AgentState::Idle);

    let signed = s
        .adapter_submit_between_turns(&id, "say-source", false)
        .unwrap()
        .expect("an idle adapter takes the person's prompt");
    signed.run().unwrap();
    let turn = until(&mut s, said(USER));
    assert!(!turn.iter().any(said(MESH)));
    s.stop(&id).unwrap();
}

/// ADR-0090 (audit F2020): a prompt sent at once whose call fails ends the turn it never began, and a prompt queued behind it while
/// that call was made (another client's, while the lock was let go) goes next: the next tick sends it, it is never lost and the agent
/// is not left busy with a turn nothing began. The first call is held un-run until the second prompt is queued.
#[test]
fn a_prompt_queued_behind_a_failed_send_is_sent_not_lost() {
    use agora_node::supervisor::Submit;
    let e = env("sendfail");
    let mut s = supervisor();
    s.register(
        Manifest::parse(&format!(
            "kind = \"fake-turns\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\", \"--turns\"]\n",
            fake_agent()
        ))
        .unwrap(),
    );
    let id = s
        .start(
            &StartRequest {
                kind: "fake-turns".into(),
                checkout: e.repo.clone(),
                worktree_root: e.dir.join("worktrees"),
                name: "sendfail".into(),
                base: None,
            },
            Instant::now(),
        )
        .expect("start");
    settle(&mut s, &id, AgentState::Idle);
    let Ok(Submit::Send(call)) = s.adapter_submit(&id, "prompt-error", |_| panic!("queued")) else {
        panic!("the first prompt to a free agent is sent at once");
    };
    let generation = call.generation();
    assert!(matches!(
        s.adapter_submit(&id, "behind", |_| 7),
        Ok(Submit::Queued { queue_len: 1 })
    ));
    assert!(call.run().is_err(), "the adapter refuses `prompt-error`");
    s.adapter_send_failed(&id, generation);
    // Every event until the queued prompt's send ended, it was answered and its turn ended (several may come in one tick; the send's
    // outcome comes from its own thread, so it may be read after the answer).
    let answered = |ev: &[SupervisorEvent]| {
        ev.iter().any(|e| matches!(e, SupervisorEvent::Adapter { event: AdapterEvent::Chat { item: ChatItem::Text(t), .. }, .. } if t == "behind"))
    };
    let ended = |ev: &[SupervisorEvent]| {
        ev.iter().any(|e| match e {
            SupervisorEvent::PromptDequeued { tag, .. } => *tag == 7,
            SupervisorEvent::PromptsDropped { tags, .. } => tags.contains(&7),
            _ => false,
        })
    };
    let end = Instant::now() + Duration::from_secs(15);
    let mut ev = Vec::new();
    while Instant::now() < end
        && !(ended(&ev)
            && answered(&ev)
            && s.list()
                .iter()
                .any(|v| v.id == id && v.state == AgentState::Idle))
    {
        ev.extend(s.tick(Instant::now()));
        std::thread::sleep(Duration::from_millis(20));
    }
    let about_7: Vec<&SupervisorEvent> = ev
        .iter()
        .filter(|e| match e {
            SupervisorEvent::PromptSending { tag, .. }
            | SupervisorEvent::PromptDequeued { tag, .. } => *tag == 7,
            SupervisorEvent::PromptsDropped { tags, .. } => tags.contains(&7),
            _ => false,
        })
        .collect();
    assert!(
        matches!(
            about_7.as_slice(),
            [
                SupervisorEvent::PromptSending { .. },
                SupervisorEvent::PromptDequeued { sent: true, .. }
            ]
        ),
        "the queued prompt is sent, once: {ev:#?}"
    );
    // It was answered, and the turn it began ended as any turn does: the next prompt is sent at once again.
    assert!(answered(&ev), "{ev:#?}");
    assert!(matches!(
        s.adapter_submit(&id, "after", |_| panic!("queued")),
        Ok(Submit::Send(_))
    ));
    let _ = s.stop(&id);
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// t-6088: a supervisor with an adapter kind whose session stop takes 2 s (`--slow-stop`).
fn slow_stop_supervisor() -> Supervisor {
    let mut s = supervisor();
    s.register(
        Manifest::parse(&format!(
            "kind = \"slow-stop\"\ndisplay_name = \"S\"\nversion = \"1\"\nmin_engine = 1\n[adapter]\ncommand = [{:?}, \"--adapter\", \"--slow-stop\"]\n",
            fake_agent()
        ))
        .unwrap(),
    );
    s
}

fn start_slow(s: &mut Supervisor, e: &Env, name: &str) -> AgentId {
    s.start(
        &StartRequest {
            kind: "slow-stop".into(),
            checkout: e.repo.clone(),
            worktree_root: e.dir.join("worktrees"),
            name: name.into(),
            base: None,
        },
        Instant::now(),
    )
    .expect("start")
}

/// t-6088: an adapter agent's stop takes its process out under the supervisor's lock and ends it (its session stop, 2 s here, and its
/// end) with the lock let go: the supervisor answers others meanwhile, and a second stop of the same agent finds nothing to end and
/// says it had already ended.
#[test]
fn an_adapter_agents_stop_ends_it_without_holding_the_supervisor() {
    let e = env("stop-unlocked");
    let mut s = slow_stop_supervisor();
    let id = start_slow(&mut s, &e, "a1");
    let sup = Arc::new(std::sync::Mutex::new(s));
    let (events, ending) = sup.lock().unwrap().stop_detached(&id).unwrap();
    assert!(!ending.is_empty());
    assert!(events.iter().any(|ev| matches!(
        ev,
        SupervisorEvent::Stopped {
            already_ended: false,
            ..
        }
    )));
    let ender = std::thread::spawn(move || {
        let at = Instant::now();
        ending.finish();
        at.elapsed()
    });
    // While the adapter takes 2 s to stop its session, the supervisor is free: each lock is taken at once.
    std::thread::sleep(Duration::from_millis(200));
    let mut slowest = Duration::ZERO;
    for _ in 0..10 {
        let at = Instant::now();
        let listed = sup.lock().unwrap().list();
        slowest = slowest.max(at.elapsed());
        assert!(listed.iter().any(|v| v.id == id && !v.running));
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        slowest < Duration::from_millis(200),
        "the supervisor was held {slowest:?}"
    );
    // A second stop meanwhile: nothing to end, already ended.
    let (again, nothing) = sup.lock().unwrap().stop_detached(&id).unwrap();
    assert!(nothing.is_empty());
    assert!(again.iter().any(|ev| matches!(
        ev,
        SupervisorEvent::Stopped {
            already_ended: true,
            ..
        }
    )));
    let took = ender.join().unwrap();
    assert!(
        took >= Duration::from_millis(1500),
        "the session stop took {took:?}"
    );
}

/// t-6088: the node's shutdown waits for a stop's ending still running (here a 2 s session stop), so no adapter process is left
/// behind when the node exits.
#[test]
fn a_shutdown_waits_for_a_stop_still_ending_its_adapter() {
    let e = env("stop-shutdown");
    let mut s = slow_stop_supervisor();
    let id = start_slow(&mut s, &e, "a1");
    let pid = s
        .agent_pids()
        .into_iter()
        .find(|(a, _)| *a == id)
        .map(|(_, pid)| pid);
    assert!(pid.is_some(), "the adapter's process");
    let sup = Arc::new(std::sync::Mutex::new(s));
    let (_, ending) = sup.lock().unwrap().stop_detached(&id).unwrap();
    let ender = std::thread::spawn(move || ending.finish());
    std::thread::sleep(Duration::from_millis(100));
    let at = Instant::now();
    sup.lock().unwrap().shutdown();
    assert!(
        at.elapsed() >= Duration::from_millis(1200),
        "the shutdown did not wait: {:?}",
        at.elapsed()
    );
    ender.join().unwrap();
    if let Some(pid) = pid {
        assert!(
            !agora_platform::process_exists(pid),
            "the adapter's process outlived the shutdown"
        );
    }
}

/// t-6088, a measurement (run by hand in a quiet window: `cargo test -p agora-node --test adapter_agents measure_ -- --ignored
/// --nocapture`): how long other commands wait for the supervisor while adapter agents are stopped, with the ending run under the lock
/// (`stop`, as before) and with it let go (`stop_detached`, then `finish`). A probe takes the lock every 2 ms and records its wait.
#[test]
#[ignore = "a measurement, run by hand"]
fn measure_the_supervisors_waits_while_adapters_stop() {
    fn percentile(sorted: &[Duration], p: f64) -> Duration {
        if sorted.is_empty() {
            return Duration::ZERO;
        }
        let at = ((sorted.len() - 1) as f64 * p).round() as usize;
        sorted[at.min(sorted.len() - 1)]
    }
    for (round, detached) in [(1, false), (1, true), (2, false), (2, true)] {
        let e = env(&format!("measure-{round}-{detached}"));
        let mut s = supervisor();
        let ids: Vec<AgentId> = (0..20)
            .map(|i| start(&mut s, &e, &format!("m{i}")))
            .collect();
        let sup = Arc::new(std::sync::Mutex::new(s));
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let probe = {
            let (sup, done) = (Arc::clone(&sup), Arc::clone(&done));
            std::thread::spawn(move || {
                let mut waits = Vec::new();
                while !done.load(std::sync::atomic::Ordering::SeqCst) {
                    let at = Instant::now();
                    drop(sup.lock().unwrap());
                    waits.push(at.elapsed());
                    std::thread::sleep(Duration::from_millis(2));
                }
                waits
            })
        };
        let at = Instant::now();
        for id in &ids {
            if detached {
                let (_, ending) = sup.lock().unwrap().stop_detached(id).unwrap();
                ending.finish();
            } else {
                sup.lock().unwrap().stop(id).unwrap();
            }
            // A command's pace, not a tight loop: the lock is not fair, and a loop that takes it again at once would starve the probe.
            std::thread::sleep(Duration::from_millis(5));
        }
        let total = at.elapsed();
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        let mut waits = probe.join().unwrap();
        waits.sort();
        println!(
            "t-6088 stops: {} round {round}: 20 adapter stops in {total:?}; probe waits n={} p50={:?} p90={:?} p99={:?} max={:?}",
            if detached { "ending without the lock" } else { "ending under the lock" },
            waits.len(),
            percentile(&waits, 0.5),
            percentile(&waits, 0.9),
            percentile(&waits, 0.99),
            waits.last().copied().unwrap_or_default()
        );
    }
}

/// ADR-0091 Amendment B (t-6707): a kind's `[quota.command]` is asked for while an adapter agent of the kind runs (its program is the
/// adapter's, `[adapter] command[0]`), once per kind however many agents run, and no longer once the last one is stopped.
#[test]
fn a_kinds_usage_command_is_read_for_a_running_adapter_agent_once_per_kind() {
    let e = env("adapter-quota");
    let mut s = supervisor();
    s.register(
        Manifest::parse(&format!(
            "kind = \"fake-adapter-quota\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 35\n[adapter]\ncommand = [{p:?}, \"--adapter\"]\n\
             [quota.command]\nargv = [{p:?}, \"usage\", \"--json\"]\nselect = \"w[]\"\nremaining_fraction = \"left\"\nwindow = \"name\"\nresets = \"at\"\n",
            p = fake_agent()
        ))
        .unwrap(),
    );
    assert!(s.quota_commands().is_empty(), "no agent runs");
    let start_quota = |s: &mut Supervisor, name: &str| {
        s.start(
            &StartRequest {
                kind: "fake-adapter-quota".into(),
                checkout: e.repo.clone(),
                worktree_root: e.dir.join("worktrees"),
                name: name.into(),
                base: None,
            },
            Instant::now(),
        )
        .expect("start")
    };
    let first = start_quota(&mut s, "q1");
    until(&mut s, state_is(AgentState::Idle));
    let second = start_quota(&mut s, "q2");
    let commands = s.quota_commands();
    assert_eq!(commands.len(), 1, "once per kind: {commands:?}");
    assert_eq!(commands[0].0, "fake-adapter-quota");
    assert_eq!(commands[0].1.argv[1..], ["usage", "--json"]);
    // A kind without the command, running too, adds nothing.
    let plain = start(&mut s, &e, "plain");
    assert_eq!(s.quota_commands().len(), 1);
    for id in [&first, &second, &plain] {
        s.stop(id).unwrap();
    }
    assert!(s.quota_commands().is_empty(), "every agent stopped");
}
