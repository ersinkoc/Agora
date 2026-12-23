//! Supervisor integration tests with `agora-fake-agent` (never a real agent), on every platform with a pseudo-terminal (ADR-0045).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_adapters::Manifest;
use agora_core::{AgentId, AgentState, NodeId};
use agora_node::daemon::{Announce, EventSink};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, StartRequest, Supervisor, SupervisorConfig, SupervisorError,
    SupervisorEvent,
};
use agora_node::terminal::TerminalOptions;
use agora_protocol::{v1, ErrorCode};

/// Whether `sh` (the test agent) can be found on `PATH`, as in `crates/agora/tests/cli.rs`. Every Unix has it; on Windows it comes
/// with Git's `usr\bin`, which CI runners put on `PATH` and a default Git for Windows install does not (#972).
fn sh_on_path() -> bool {
    let found = std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| d.join("sh").is_file() || d.join("sh.exe").is_file())
    });
    if !found {
        eprintln!("skipped: no `sh` on PATH (on Windows, add Git's usr\\bin to PATH)");
    }
    found
}

fn fake_agent() -> String {
    fake_agent_bin::path()
}

fn script() -> String {
    format!(
        "{}/tests/fixtures/supervised.toml",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn manifest(launch: &str, resume: Option<&str>) -> Manifest {
    let resume = resume
        .map(|r| format!("[resume]\nargv = {r}\n"))
        .unwrap_or_default();
    Manifest::parse(&format!(
        r#"
kind = "fake"
display_name = "Fake"
version = "1"
min_engine = 1
[process]
names = ["fake"]
launch = {launch}
{resume}
[[rules]]
id = "blocked"
state = "blocked"
priority = 900
region = "bottom_non_empty_lines(8)"
contains = "Allow Bash"

[[rules]]
id = "done"
state = "done"
priority = 800
region = "bottom_non_empty_lines(8)"
regex = '^Done\.$'

[[rules]]
id = "working"
state = "working"
priority = 700
region = "bottom_non_empty_lines(8)"
contains = "Thinking"
"#
    ))
    .expect("manifest")
}

fn fake_launch() -> String {
    format!("[{:?}, \"--script\", {:?}]", fake_agent(), script())
}

struct Env {
    dir: PathBuf,
    repo: PathBuf,
}

/// The test's folder goes when the test ends (before, every run left its agora-sup-* folders in the temp folder).
impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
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

fn env(name: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("agora-sup-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    Env { dir, repo }
}

fn supervisor(restart: RestartPolicy) -> Supervisor {
    Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart,
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    })
}

fn request(e: &Env, name: &str) -> StartRequest {
    StartRequest {
        kind: "fake".into(),
        checkout: e.repo.clone(),
        worktree_root: e.dir.join("worktrees"),
        name: name.into(),
        base: None,
    }
}

/// Tick until `done(events)` is true or the timeout passes; returns every event seen.
fn run_until(
    sup: &mut Supervisor,
    timeout: Duration,
    mut done: impl FnMut(&[SupervisorEvent]) -> bool,
) -> Vec<SupervisorEvent> {
    let end = Instant::now() + timeout;
    let mut all = Vec::new();
    while Instant::now() < end {
        all.extend(sup.tick(Instant::now()));
        if done(&all) {
            return all;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out; events so far: {all:#?}");
}

fn states(events: &[SupervisorEvent]) -> Vec<AgentState> {
    events
        .iter()
        .filter_map(|e| match e {
            SupervisorEvent::StateChanged { state, .. } => Some(*state),
            _ => None,
        })
        .collect()
}

fn exited(events: &[SupervisorEvent]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, SupervisorEvent::Exited { .. }))
        .count()
}

#[test]
fn start_in_own_worktree_report_states_stop_and_resume() {
    let e = env("lifecycle");
    let mut sup = supervisor(RestartPolicy::default());
    sup.register(manifest(&fake_launch(), None));

    let id = sup.start(&request(&e, "one"), Instant::now()).unwrap();
    let view = sup.list().remove(0);
    assert_eq!(view.branch, "agent/one");
    assert!(view.running);
    assert!(
        view.worktree.join("a.txt").exists(),
        "own worktree checked out"
    );
    assert!(view.worktree.starts_with(e.dir.join("worktrees")));

    // State changes are reported from the screen: working, then blocked, then done.
    let events = run_until(&mut sup, Duration::from_secs(20), |ev| exited(ev) == 1);
    assert_eq!(
        states(&events),
        vec![AgentState::Working, AgentState::Blocked, AgentState::Done]
    );
    assert!(!sup.list()[0].running);
    assert_eq!(sup.list()[0].restarts, 0, "a clean exit is not restarted");

    // Stop (already exited) and resume without a session id: layout-only fallback, fresh process.
    let events = sup.stop(&id).unwrap();
    assert!(events.contains(&SupervisorEvent::Stopped {
        agent: id.clone(),
        already_ended: true
    }));
    let events = sup.resume(&id, Instant::now()).unwrap();
    assert!(events.contains(&SupervisorEvent::Resumed {
        agent: id.clone(),
        native: false
    }));
    assert!(sup.list()[0].running);
    // Screen detection works again for the new process.
    let events = run_until(&mut sup, Duration::from_secs(20), |ev| exited(ev) == 1);
    assert!(states(&events).contains(&AgentState::Working));

    sup.stop(&id).unwrap();
}

/// t-13437: an agent whose whole screen stays blank is not said to be idle for hours: after a minute its state is unknown, and the next
/// screen a rule knows speaks at once. One that shows text no rule knows (a pager, an editor) keeps its state, however long.
#[test]
fn an_agent_behind_a_blank_screen_is_unknown_after_a_minute_not_idle() {
    let e = env("blank");
    let at = |n: &str| e.dir.join(n).to_string_lossy().into_owned();
    let script = e.dir.join("blank.toml");
    let frame = |wait: &str, text: &str| {
        let wait = if wait.is_empty() {
            String::new()
        } else {
            format!("wait_file = {:?}\n", at(wait))
        };
        format!("[[frame]]\n{wait}text = {text:?}\n")
    };
    std::fs::write(
        &script,
        [
            frame("", "Done."),
            frame("pager", "a page of text"),
            frame("clear", ""),
            frame("back", "Done."),
            frame("end", "over"),
        ]
        .concat(),
    )
    .unwrap();
    let mut sup = supervisor(RestartPolicy::default());
    // "Done." is `idle` for this kind; a second kind reads the same screens as `done`.
    let launch = format!("[{:?}, \"--script\", {:?}]", fake_agent(), script);
    let done = manifest(&launch, None);
    let mut idle = done.clone();
    idle.kind = "idle".into();
    idle.rules[1].state = agora_adapters::manifest::RuleState::Idle;
    sup.register(idle);
    sup.register(done);
    let mut asked = request(&e, "i");
    asked.kind = "idle".into();
    let id = sup.start(&asked, Instant::now()).unwrap();
    let finished = sup.start(&request(&e, "d"), Instant::now()).unwrap();
    run_until(&mut sup, Duration::from_secs(20), |ev| {
        states(ev).len() == 2
    });
    let view = |sup: &Supervisor, id: &AgentId| {
        let v = sup.list().into_iter().find(|v| v.id == *id).unwrap();
        (v.state, v.blank)
    };
    assert_eq!(view(&sup, &id), (AgentState::Idle, false));
    assert_eq!(view(&sup, &finished), (AgentState::Done, false));
    let shows = |sup: &Supervisor, text: &str| {
        let end = Instant::now() + Duration::from_secs(20);
        for id in [&id, &finished] {
            while sup.terminal(id).unwrap().snapshot().lines.join("").trim() != text {
                assert!(Instant::now() < end, "never showed {text:?}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let t0 = Instant::now();
    let s = |n: u64| t0 + Duration::from_secs(n);
    std::fs::write(at("pager"), "").unwrap();
    shows(&sup, "a page of text");
    for n in [100, 200] {
        assert!(states(&sup.tick(s(n))).is_empty(), "text no rule knows");
    }
    std::fs::write(at("clear"), "").unwrap();
    shows(&sup, "");
    for n in [300, 330, 355] {
        assert!(states(&sup.tick(s(n))).is_empty(), "not a minute yet");
        assert!(!view(&sup, &id).1);
    }
    assert_eq!(states(&sup.tick(s(365))), [AgentState::Unknown]);
    assert_eq!(view(&sup, &id), (AgentState::Unknown, true));
    // Work that is finished stays so until a person looks; its sender is told of the blank screen all the same.
    assert_eq!(view(&sup, &finished), (AgentState::Done, true));
    assert!(states(&sup.tick(s(400))).is_empty(), "said once");
    std::fs::write(at("back"), "").unwrap();
    shows(&sup, "Done.");
    assert_eq!(states(&sup.tick(s(410))), [AgentState::Idle]);
    assert_eq!(view(&sup, &id), (AgentState::Idle, false));
    assert_eq!(view(&sup, &finished), (AgentState::Done, false));
    for id in [&id, &finished] {
        sup.stop(id).unwrap();
    }
}

#[test]
fn resume_substitutes_the_session_id_into_the_manifest_command() {
    if !sh_on_path() {
        return;
    }
    let e = env("native");
    let mut sup = supervisor(RestartPolicy::default());
    // The resume command prints its own argv, which proves the placeholder was substituted.
    sup.register(manifest(
        "[\"sh\", \"-c\", \"sleep 30\"]",
        Some("[\"sh\", \"-c\", \"echo resumed-{session_id}; sleep 30\"]"),
    ));
    let id = sup.start(&request(&e, "n"), Instant::now()).unwrap();
    sup.report_session(&id, "abc123").unwrap();
    sup.stop(&id).unwrap();
    sup.resume(&id, Instant::now()).unwrap();
    let t = sup.terminal(&id).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if t.snapshot()
            .lines
            .iter()
            .any(|l| l.ends_with("resumed-abc123"))
        {
            break;
        }
        assert!(Instant::now() < end, "session id never reached the command");
        std::thread::sleep(Duration::from_millis(20));
    }
    sup.stop(&id).unwrap();
}

#[test]
fn a_resume_that_cannot_launch_gives_its_mesh_endpoint_back() {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};
    let e = env("resume-abort");
    let mut sup = supervisor(RestartPolicy::default());
    let missing = e.dir.join(format!(
        "missing-agora-fake-agent{}",
        std::env::consts::EXE_SUFFIX
    ));
    sup.register(manifest(
        &fake_launch(),
        Some(&format!(
            "[{:?}, \"{{session_id}}\"]",
            missing.to_string_lossy()
        )),
    ));
    // The node's hooks: launching registers the agent on the mesh, aborting unregisters it.
    let mesh = Arc::new(Mutex::new(BTreeSet::new()));
    let m = Arc::clone(&mesh);
    sup.set_launch_hook(Box::new(move |l| {
        m.lock().unwrap().insert(l.id.as_str().to_string());
        None
    }));
    let m = Arc::clone(&mesh);
    sup.set_abort_hook(Box::new(move |id| {
        m.lock().unwrap().remove(id.as_str());
    }));
    let id = sup.start(&request(&e, "ra"), Instant::now()).unwrap();
    sup.report_session(&id, "s-1").unwrap();
    sup.stop(&id).unwrap();
    // The node takes a stopped agent off the mesh.
    mesh.lock().unwrap().remove(id.as_str());
    for _ in 0..2 {
        assert!(sup.resume(&id, Instant::now()).is_err());
        assert!(
            mesh.lock().unwrap().is_empty(),
            "a failed resume left the stopped agent on the mesh"
        );
    }
    assert!(!sup.list()[0].running);
}

#[test]
fn reported_state_outranks_the_screen() {
    let e = env("reported");
    let mut sup = supervisor(RestartPolicy::default());
    sup.register(manifest(&fake_launch(), None));
    let id = sup.start(&request(&e, "r"), Instant::now()).unwrap();
    let ev = sup.report_state(&id, AgentState::Idle).unwrap();
    assert_eq!(states(&ev), vec![AgentState::Idle]);
    // The script now shows working/blocked screens; the reported idle state must hold.
    let events = run_until(&mut sup, Duration::from_secs(20), |ev| exited(ev) == 1);
    assert!(states(&events)
        .iter()
        .all(|s| *s != AgentState::Working && *s != AgentState::Blocked));
    sup.stop(&id).unwrap();
}

/// Every `(state, reported)` the event log holds after `mark`.
fn logged_states(sink: &EventSink, mark: u64) -> Vec<(i32, bool)> {
    sink.events_after(mark)
        .into_iter()
        .filter_map(|ev| match ev.body? {
            v1::event::Body::AgentStateChanged(s) => Some((s.state, s.reported)),
            _ => None,
        })
        .collect()
}

/// `AgentStateChanged.reported` is true exactly when the agent itself said the state: not for one read from its screen, nor for the
/// node's own facts about its process (its start, its end, a stop, a resume), and an announcement says it again from the last source.
#[test]
fn reported_is_said_only_for_the_agents_own_state() {
    use v1::AgentState as P;
    let e = env("reported-flag");
    let mut sup = supervisor(RestartPolicy::default());
    sup.register(manifest(&fake_launch(), None));
    let sink = EventSink::open(&e.dir.join("events"), "node-1").unwrap();
    let id = sup.start(&request(&e, "rf"), Instant::now()).unwrap();
    // Started: the node's own `Unknown`.
    assert!(!sup.list()[0].reported);

    // Read from the screen.
    let mark = sink.next_seq() - 1;
    let events = run_until(&mut sup, Duration::from_secs(20), |ev| {
        states(ev).contains(&AgentState::Working)
    });
    sink.supervisor_events(&events, &sup.list());
    assert_eq!(logged_states(&sink, mark), [(P::Working as i32, false)]);
    let mark = sink.next_seq() - 1;
    sink.announce_present(&sup.list(), &[], Announce::Present);
    assert_eq!(logged_states(&sink, mark), [(P::Working as i32, false)]);

    // The agent reports the state its screen already shows: the state is the same, where it came from is news.
    let mark = sink.next_seq() - 1;
    let events = sup.report_state(&id, AgentState::Working).unwrap();
    sink.supervisor_events(&events, &sup.list());
    assert_eq!(logged_states(&sink, mark), [(P::Working as i32, true)]);
    assert!(sup.list()[0].reported);
    assert!(sup
        .report_state(&id, AgentState::Working)
        .unwrap()
        .is_empty());
    let events = sup.report_state(&id, AgentState::Blocked).unwrap();
    sink.supervisor_events(&events, &sup.list());
    // An announcement (a resync) keeps the last source.
    let mark = sink.next_seq() - 1;
    sink.announce_present(&sup.list(), &[], Announce::Present);
    assert_eq!(logged_states(&sink, mark), [(P::Blocked as i32, true)]);

    // The process ends: the node's own `Done`, whatever the agent said before.
    let mark = sink.next_seq() - 1;
    let events = run_until(&mut sup, Duration::from_secs(20), |ev| exited(ev) == 1);
    sink.supervisor_events(&events, &sup.list());
    assert_eq!(logged_states(&sink, mark), [(P::Done as i32, false)]);
    assert!(!sup.list()[0].reported);

    // A stop and a resume: the node's own facts too.
    let mut events = sup.stop(&id).unwrap();
    events.extend(sup.resume(&id, Instant::now()).unwrap());
    let mark = sink.next_seq() - 1;
    sink.supervisor_events(&events, &sup.list());
    let logged = logged_states(&sink, mark);
    assert!(
        logged.contains(&(P::Unspecified as i32, false)) && logged.iter().all(|(_, r)| !r),
        "{logged:?}"
    );
    assert!(!sup.list()[0].reported);
    sup.stop(&id).unwrap();
}

/// A stop of an agent that said it was done leaves its word standing; a resume starts a new process, whose state is the node's again.
#[test]
fn a_stop_keeps_the_agents_own_done_and_a_resume_clears_it() {
    let e = env("reported-resume");
    let mut sup = supervisor(RestartPolicy::default());
    sup.register(manifest(&fake_launch(), None));
    let id = sup.start(&request(&e, "rr"), Instant::now()).unwrap();
    let said = |events: &[SupervisorEvent]| -> Vec<(AgentState, bool)> {
        events
            .iter()
            .filter_map(|e| match e {
                SupervisorEvent::StateChanged {
                    state, reported, ..
                } => Some((*state, *reported)),
                _ => None,
            })
            .collect()
    };
    let events = sup.report_state(&id, AgentState::Done).unwrap();
    assert_eq!(said(&events), [(AgentState::Done, true)]);
    let events = sup.stop(&id).unwrap();
    assert_eq!(
        said(&events),
        [],
        "the stop left the state as the agent said it"
    );
    assert!(sup.list()[0].reported);
    let events = sup.resume(&id, Instant::now()).unwrap();
    assert_eq!(said(&events), [(AgentState::Unknown, false)]);
    assert!(!sup.list()[0].reported);
    sup.stop(&id).unwrap();
}

#[test]
fn crashing_agents_restart_with_backoff_then_give_up() {
    if !sh_on_path() {
        return;
    }
    let e = env("crash");
    let policy = RestartPolicy {
        max_restarts: 2,
        base_delay: Duration::from_millis(30),
        max_delay: Duration::from_millis(60),
    };
    let mut sup = supervisor(policy);
    sup.register(manifest("[\"sh\", \"-c\", \"exit 3\"]", None));
    let id = sup.start(&request(&e, "c"), Instant::now()).unwrap();

    let events = run_until(&mut sup, Duration::from_secs(20), |ev| {
        ev.iter()
            .any(|e| matches!(e, SupervisorEvent::GaveUp { .. }))
    });
    let restarting: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            SupervisorEvent::Restarting { attempt, after, .. } => Some((*attempt, *after)),
            _ => None,
        })
        .collect();
    assert_eq!(
        restarting,
        vec![
            (1, Duration::from_millis(30)),
            (2, Duration::from_millis(60))
        ]
    );
    assert_eq!(exited(&events), 3, "original run plus two restarts");
    let view = sup.list().remove(0);
    assert_eq!(
        (view.restarts, view.running, view.state),
        (2, false, AgentState::Unknown)
    );

    // A given-up agent can be resumed by the user, which resets the counter.
    sup.resume(&id, Instant::now()).unwrap();
    assert_eq!(sup.list()[0].restarts, 0);
    sup.stop(&id).unwrap();
}

#[test]
fn stopping_cancels_a_pending_restart() {
    if !sh_on_path() {
        return;
    }
    let e = env("cancel");
    let policy = RestartPolicy {
        max_restarts: 5,
        base_delay: Duration::from_millis(300),
        max_delay: Duration::from_secs(1),
    };
    let mut sup = supervisor(policy);
    sup.register(manifest("[\"sh\", \"-c\", \"exit 1\"]", None));
    let id = sup.start(&request(&e, "s"), Instant::now()).unwrap();
    run_until(&mut sup, Duration::from_secs(10), |ev| {
        ev.iter()
            .any(|e| matches!(e, SupervisorEvent::Restarting { .. }))
    });
    // Its exit was said already: the stop says it ended no process (no second exit and terminal close are recorded for it).
    let stopped = sup.stop(&id).unwrap();
    assert!(
        stopped.contains(&SupervisorEvent::Stopped {
            agent: id.clone(),
            already_ended: true
        }),
        "{stopped:?}"
    );
    std::thread::sleep(Duration::from_millis(600));
    assert!(sup.tick(Instant::now()).is_empty());
    assert!(!sup.list()[0].running);
}

#[test]
fn errors_map_to_protocol_codes() {
    if !sh_on_path() {
        return;
    }
    let e = env("errors");
    let mut sup = supervisor(RestartPolicy::default());
    sup.register(manifest("[\"sh\", \"-c\", \"sleep 30\"]", None));

    let mut req = request(&e, "x");
    req.kind = "nope".into();
    let err = sup.start(&req, Instant::now()).unwrap_err();
    assert_eq!(err, SupervisorError::UnknownKind("nope".into()));
    assert_eq!(err.to_protocol().code, ErrorCode::AgentKindUnknown);

    let id = sup.start(&request(&e, "x"), Instant::now()).unwrap();
    // Same name again: the branch exists.
    let err = sup.start(&request(&e, "x"), Instant::now()).unwrap_err();
    assert_eq!(err.to_protocol().code, ErrorCode::WorktreeExists);
    // Resuming a running agent is refused.
    let err = sup.resume(&id, Instant::now()).unwrap_err();
    assert_eq!(err, SupervisorError::StillRunning(id.clone()));
    let missing = AgentId::new("agent-999");
    assert_eq!(
        sup.stop(&missing).unwrap_err().to_protocol().code,
        ErrorCode::AgentNotFound
    );
    sup.stop(&id).unwrap();
}

#[test]
fn restart_delay_doubles_and_is_capped() {
    let p = RestartPolicy {
        max_restarts: 10,
        base_delay: Duration::from_secs(1),
        max_delay: Duration::from_secs(10),
    };
    let secs: Vec<u64> = (0..6).map(|a| p.delay(a).as_secs()).collect();
    assert_eq!(secs, vec![1, 2, 4, 8, 10, 10]);
    assert_eq!(p.delay(10_000), Duration::from_secs(10));
}

#[test]
fn agent_limit_returns_resource_limit_and_frees_up_on_stop() {
    if !sh_on_path() {
        return;
    }
    let e = env("limit");
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits {
            max_agents: Some(2),
            ..NodeLimits::default()
        },
    });
    sup.register(manifest("[\"sh\", \"-c\", \"sleep 30\"]", None));
    let a = sup.start(&request(&e, "a"), Instant::now()).unwrap();
    let _b = sup.start(&request(&e, "b"), Instant::now()).unwrap();

    let err = sup.start(&request(&e, "c"), Instant::now()).unwrap_err();
    assert_eq!(
        err,
        SupervisorError::ResourceLimit {
            resource: "agents",
            limit: 2
        }
    );
    let p = err.to_protocol();
    assert_eq!(p.code, ErrorCode::NodeResourceLimit);
    assert_eq!(p.params.len(), 2);
    // A refused start leaves nothing behind.
    assert!(!e.dir.join("worktrees/c").exists());

    // Stopping one frees a slot; the stopped agent can only resume while there is room.
    sup.stop(&a).unwrap();
    let c = sup.start(&request(&e, "c"), Instant::now()).unwrap();
    assert!(matches!(
        sup.resume(&a, Instant::now()),
        Err(SupervisorError::ResourceLimit { .. })
    ));
    sup.stop(&c).unwrap();
    sup.resume(&a, Instant::now()).unwrap();
    sup.stop(&a).unwrap();
}

#[test]
fn terminal_limit_and_disk_usage() {
    if !sh_on_path() {
        return;
    }
    let e = env("terminals");
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-1"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits {
            max_terminals: Some(1),
            ..NodeLimits::default()
        },
    });
    sup.register(manifest("[\"sh\", \"-c\", \"sleep 30\"]", None));
    let a = sup.start(&request(&e, "a"), Instant::now()).unwrap();
    let err = sup.start(&request(&e, "b"), Instant::now()).unwrap_err();
    assert_eq!(
        err,
        SupervisorError::ResourceLimit {
            resource: "terminals",
            limit: 1
        }
    );

    let usage = sup.disk_usage(&a).unwrap();
    assert!(usage.files >= 1 && usage.bytes >= 1, "{usage:?}");
    sup.stop(&a).unwrap();
}

/// Waits until `program`, just copied, can be started: while a child forked elsewhere in this process during the copy still holds its
/// write descriptor (until that child execs), starting it fails with ETXTBSY. A new fork cannot inherit the closed descriptor, so once
/// a start succeeds, every later one does.
fn runnable(program: &Path) {
    for _ in 0..400 {
        match std::process::Command::new(program)
            .arg("--print-env")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(mut child) => {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => panic!("{} does not start: {e}", program.display()),
        }
    }
    panic!("{} stayed busy for 10 s", program.display());
}

/// ADR-0094: a program a person starts by hand in a plain terminal is recognised by its foreground program's name (a manifest's
/// `[process] names`), never by its screen; while it runs its kind's screen rules read the terminal, and when it ends the mark ends.
/// A renamed program is not recognised. On Windows the shell is `cmd.exe` and the program in front is its newest direct child
/// (Amendment A).
#[test]
fn a_program_started_by_hand_in_a_plain_terminal_is_read_with_its_kinds_rules() {
    let windows = std::env::consts::OS == "windows";
    if !windows && !sh_on_path() {
        return;
    }
    let e = env("inside");
    let bin = e.dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    // The fake agent under a name of its own: the system reports a process by its executable's file name.
    let exe = std::env::consts::EXE_SUFFIX;
    let named = bin.join(format!("probeagent{exe}"));
    std::fs::copy(fake_agent(), &named).unwrap();
    let renamed = bin.join(format!("otherprog{exe}"));
    std::fs::copy(fake_agent(), &renamed).unwrap();
    // The shell would print "Text file busy" and never run it (Ubuntu CI, run on 60ff6f5e: "never finished"): a child another test
    // thread forked during the copy holds its write descriptor until it execs. One start that succeeds means none holds it any more.
    for p in [&named, &renamed] {
        runnable(p);
    }
    let slow = e.dir.join("slow.toml");
    std::fs::write(
        &slow,
        "name = \"slow\"\n[[frame]]\ntext = \"Fake Agent\\n\\n* Thinking... (esc to interrupt)\"\ndelay_ms = 3000\n\
         [[frame]]\ntext = \"Fake Agent\\n\\nAllow Bash(rm -rf build)?\\n  1. Yes\\n  2. No\"\ndelay_ms = 4000\n\
         [[frame]]\ntext = \"Fake Agent\\n\\nDone.\\n\\n> \"\ndelay_ms = 400\n",
    )
    .unwrap();
    let mut sup = supervisor(RestartPolicy::default());
    let mut fake = manifest(&fake_launch(), None);
    fake.process.names = vec!["probeagent".into()];
    sup.register(fake);
    sup.register(
        Manifest::parse(&format!(
            "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {}\n",
            if windows {
                r#"["cmd.exe"]"#
            } else {
                r#"["sh", "-i"]"#
            }
        ))
        .unwrap(),
    );
    let mut req = request(&e, "plain");
    req.kind = "shell".into();
    let id = sup.start(&req, Instant::now()).unwrap();
    let enter = if windows { "\r" } else { "\n" };
    let type_line = |sup: &Supervisor, prog: &Path| {
        sup.terminal(&id)
            .unwrap()
            .send_input(
                format!("{} --script {}{enter}", prog.display(), slow.display()).into_bytes(),
            )
            .unwrap();
    };

    // A renamed copy is not recognised: no mark, and the shell's own (empty) rules say nothing.
    type_line(&sup, &renamed);
    let end = Instant::now() + Duration::from_secs(6);
    let mut seen = Vec::new();
    while Instant::now() < end {
        seen.extend(sup.tick(Instant::now()));
        assert_eq!(sup.runs_inside(&id), None, "a renamed program was marked");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!states(&seen).contains(&AgentState::Blocked), "{seen:?}");
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, SupervisorEvent::RunsInside { .. })),
        "{seen:?}"
    );
    // Let it finish before the next one.
    let end = Instant::now() + Duration::from_secs(20);
    while !sup
        .terminal(&id)
        .unwrap()
        .snapshot()
        .lines
        .iter()
        .any(|l| l.contains("Done."))
    {
        assert!(
            Instant::now() < end,
            "the renamed program never finished: {:?}",
            sup.terminal(&id).unwrap().snapshot().lines
        );
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(700));

    type_line(&sup, &named);
    let events = run_until(&mut sup, Duration::from_secs(20), |ev| {
        states(ev).contains(&AgentState::Blocked)
    });
    assert_eq!(sup.runs_inside(&id).as_deref(), Some("fake"));
    assert!(states(&events).contains(&AgentState::Blocked), "{events:?}");
    // ADR-0094 step 2: the change is an event for the hub (`AgentRunsInside`), and the node's list says it for its announcements.
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SupervisorEvent::RunsInside { agent, kind }
            if *agent == id && kind.as_deref() == Some("fake"))),
        "{events:?}"
    );
    let listed = sup.list().into_iter().find(|v| v.id == id).unwrap();
    assert_eq!(listed.runs_inside.as_deref(), Some("fake"));
    // It ends, the shell is in front again: the mark ends, and so does what its rules said.
    let end = Instant::now() + Duration::from_secs(20);
    let mut after = Vec::new();
    while sup.runs_inside(&id).is_some() {
        assert!(Instant::now() < end, "the mark never ended: {after:?}");
        after.extend(sup.tick(Instant::now()));
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        states(&after).last(),
        Some(&AgentState::Unknown),
        "{after:?}"
    );
    assert!(
        after
            .iter()
            .any(|e| matches!(e, SupervisorEvent::RunsInside { agent, kind }
            if *agent == id && kind.is_none())),
        "{after:?}"
    );
    // The next program run by hand is read too (M8.7 on Linux: the mark's end left the state the node's own, which no screen reading
    // replaced, so a second claude or codex in the same Shell never showed a state).
    std::thread::sleep(Duration::from_millis(700));
    type_line(&sup, &named);
    let again = run_until(&mut sup, Duration::from_secs(20), |ev| {
        states(ev).contains(&AgentState::Blocked)
    });
    assert_eq!(sup.runs_inside(&id).as_deref(), Some("fake"), "{again:?}");
    assert!(states(&again).contains(&AgentState::Blocked), "{again:?}");
    sup.stop(&id).unwrap();
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// ADR-0094 (the macOS check of 0.3.41): a plain terminal nobody watches and that is idle is still looked at, less often, so an agent
/// started in it without a window open (typed by `agora agent prompt`, the mesh, a tab in the background) is listed as itself.
#[test]
fn an_agent_started_in_an_idle_terminal_nobody_watches_is_still_found() {
    if std::env::consts::FAMILY != "unix" || !sh_on_path() {
        return;
    }
    let e = env("inside-unwatched");
    let bin = e.dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let named = bin.join("probeagent");
    std::fs::copy(fake_agent(), &named).unwrap();
    let slow = e.dir.join("slow.toml");
    std::fs::write(
        &slow,
        "name = \"slow\"\n[[frame]]\ntext = \"Fake Agent\\n\\n> \"\ndelay_ms = 30000\n",
    )
    .unwrap();
    let mut sup = supervisor(RestartPolicy::default());
    let mut fake = manifest(&fake_launch(), None);
    fake.process.names = vec!["probeagent".into()];
    sup.register(fake);
    sup.register(
        Manifest::parse(
            "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\", \"-i\"]\n",
        )
        .unwrap(),
    );
    let mut req = request(&e, "plain");
    req.kind = "shell".into();
    let id = sup.start(&req, Instant::now()).unwrap();
    // Nobody watches it, and it is idle.
    sup.set_visible(&id, false);
    sup.report_state(&id, AgentState::Idle).unwrap();
    sup.tick(Instant::now());
    sup.terminal(&id)
        .unwrap()
        .send_input(format!("{} --script {}\n", named.display(), slow.display()).into_bytes())
        .unwrap();
    let end = Instant::now() + Duration::from_secs(25);
    while sup.runs_inside(&id).is_none() {
        assert!(
            Instant::now() < end,
            "an idle terminal nobody watches was never looked at"
        );
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(sup.runs_inside(&id).as_deref(), Some("fake"));
    sup.stop(&id).unwrap();
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// ADR-0134 (node-local step): two accounts and the ordinary launch see separate configuration, a key in the node's own environment
/// never takes the place of the chosen account's login, and a chosen account that cannot be used refuses the start instead of
/// falling back. A plain shell program stands for the agent: it prints the variable the manifest names and the credential name.
#[test]
fn a_chosen_account_is_launched_in_its_own_folder_or_not_at_all() {
    if !sh_on_path() || std::env::consts::OS == "windows" {
        return;
    }
    let e = env("accounts");
    let store = agora_node::accounts::AccountStore::in_data(&e.dir.join("data"));
    let work = store.add("fake", "Work").unwrap();
    let home = store.add("fake", "Home").unwrap();
    // The node itself was started with a key in its environment.
    std::env::set_var("RM_FAKE_TOKEN", "node-key");
    let mut sup = supervisor(RestartPolicy::default());
    sup.register(
        Manifest::parse(
            "kind = \"fake\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 4\n[process]\n\
             launch = [\"sh\", \"-c\", \"echo \\\"cfg=[$RM_FAKE_HOME] key=[$RM_FAKE_TOKEN]\\\"; sleep 30\"]\n\
             [accounts]\nconfig_dir_env = \"RM_FAKE_HOME\"\ncredential_env = [\"RM_FAKE_TOKEN\"]\n",
        )
        .unwrap(),
    );
    // The owner's policy lists that key for the kind (ADR-0084): the ordinary launch gets it, a chosen account must not.
    sup.set_credentials(agora_node::credentials::Credentials::new(
        agora_node::credentials::SecretStore::in_data(&e.dir.join("data")),
        [("fake".to_string(), vec!["RM_FAKE_TOKEN".to_string()])].into(),
    ));
    sup.set_accounts(store.clone());
    let screen_of = |sup: &mut Supervisor, name: &str| -> String {
        let id = sup.start(&request(&e, name), Instant::now()).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            sup.tick(Instant::now());
            // Joined as they are: the terminal wraps a long line, and the folder's path makes it long.
            let text = sup.terminal(&id).unwrap().snapshot().lines.concat();
            if text.contains("cfg=[") || Instant::now() > end {
                sup.stop(&id).unwrap();
                return text;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    // No account chosen: the ordinary launch, as before, with the listed key.
    let plain = screen_of(&mut sup, "plain");
    assert!(plain.contains("cfg=[] key=[node-key]"), "{plain}");
    store.choose("fake", Some(&work.id)).unwrap();
    let w = screen_of(&mut sup, "work");
    let work_root = store.ready_root(&work.id).unwrap();
    assert!(w.contains(&format!("cfg=[{}]", work_root.display())), "{w}");
    assert!(
        w.contains("key=[]"),
        "the node's key reached the account: {w}"
    );
    store.choose("fake", Some(&home.id)).unwrap();
    let h = screen_of(&mut sup, "home");
    assert!(
        h.contains(&format!(
            "cfg=[{}]",
            store.ready_root(&home.id).unwrap().display()
        )),
        "{h}"
    );
    assert_ne!(work_root, store.ready_root(&home.id).unwrap());
    // Its folder gone: refused, with a stable reason, and nothing started (no fallback to another account or to none).
    std::fs::remove_dir_all(store.root(&home.id)).unwrap();
    let before = sup.list().len();
    let refused = sup
        .start(&request(&e, "gone"), Instant::now())
        .unwrap_err()
        .to_protocol();
    assert_eq!(refused.code, ErrorCode::AgentAccountUnavailable);
    assert_eq!(refused.params.get("reason"), Some(&"missing".into()));
    assert_eq!(sup.list().len(), before, "nothing was started");
    std::env::remove_var("RM_FAKE_TOKEN");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// ADR-0134 (t-6641): a run started in an account folder has its session and usage files read there, and an ordinary run of the same
/// kind in its own folder (`[sessions] config_dir`), so neither is ever taken for the other's. Unix only: it puts a link in the folder's
/// place.
#[cfg(unix)]
#[test]
fn a_run_in_an_account_folder_has_its_files_read_there() {
    if !sh_on_path() || std::env::consts::OS == "windows" {
        return;
    }
    let e = env("account-files");
    let store = agora_node::accounts::AccountStore::in_data(&e.dir.join("data"));
    let work = store.add("fake", "Work").unwrap();
    let mut sup = supervisor(RestartPolicy::default());
    sup.register(
        Manifest::parse(
            "kind = \"fake\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 43\n[process]\n\
             launch = [\"sh\", \"-c\", \"sleep 30\"]\n\
             [accounts]\nconfig_dir_env = \"RM_FAKE_HOME\"\n\
             [resume]\nargv = [\"sh\", \"-c\", \"sleep 30\", \"{session_id}\"]\n\
             [sessions]\nglob = \"{config_dir}/s/*/*.jsonl\"\nconfig_dir = \"{home}/.fake\"\nid = \"id\"\ncwd = \"cwd\"\n\
             [session.file]\nglob = \"{config_dir}/s/*/*.jsonl\"\nid = \"id\"\ncwd = \"cwd\"\n\
             [usage]\nsource = \"file\"\n[usage.file]\nglob = \"{config_dir}/u/*.jsonl\"\ncwd = \"cwd\"\nmodel = \"m\"\ninput = \"i\"\noutput = \"o\"\nmode = \"delta\"\n",
        )
        .unwrap(),
    );
    sup.set_accounts(store.clone());
    let plain = sup.start(&request(&e, "plain"), Instant::now()).unwrap();
    store.choose("fake", Some(&work.id)).unwrap();
    let in_work = sup.start(&request(&e, "work"), Instant::now()).unwrap();
    let root = store
        .ready_root(&work.id)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let session_glob = |id: &AgentId| {
        sup.session_file_targets()
            .into_iter()
            .find(|t| &t.agent == id)
            .map(|t| t.spec.glob)
    };
    let usage_glob = |id: &AgentId| {
        sup.usage_targets()
            .into_iter()
            .find(|t| &t.agent == id)
            .map(|t| t.spec.glob)
    };
    assert_eq!(
        session_glob(&plain).as_deref(),
        Some("{home}/.fake/s/*/*.jsonl")
    );
    assert_eq!(
        usage_glob(&plain).as_deref(),
        Some("{home}/.fake/u/*.jsonl")
    );
    assert_eq!(session_glob(&in_work), Some(format!("{root}/s/*/*.jsonl")));
    assert_eq!(usage_glob(&in_work), Some(format!("{root}/u/*.jsonl")));
    // The account's folder replaced by a link: none of the run's files is read, never the ordinary folder's in its stead.
    let real = store.ready_root(&work.id).unwrap();
    let aside = real.with_extension("aside");
    std::fs::rename(&real, &aside).unwrap();
    std::os::unix::fs::symlink(&aside, &real).unwrap();
    assert_eq!(session_glob(&in_work), None);
    assert_eq!(usage_glob(&in_work), None);
    assert_eq!(
        session_glob(&plain).as_deref(),
        Some("{home}/.fake/s/*/*.jsonl")
    );
    sup.stop(&plain).unwrap();
    sup.stop(&in_work).unwrap();
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// ADR-0134: an account cannot be chosen into a kind that cannot keep it apart (no `config_dir_env`), nor into a confined launch of a
/// node without a home of its own (Amendment A keeps the folder inside its data folder there; `sandboxed_agent.rs` has the grant).
#[test]
fn an_account_needs_a_kind_that_isolates_it_and_an_unconfined_launch() {
    let e = env("accounts-refused");
    let store = agora_node::accounts::AccountStore::in_data(&e.dir.join("data"));
    let a = store.add("fake", "A").unwrap();
    store.choose("fake", Some(&a.id)).unwrap();
    let mut sup = supervisor(RestartPolicy::default());
    sup.register(
        Manifest::parse(
            "kind = \"fake\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
        )
        .unwrap(),
    );
    sup.set_accounts(store.clone());
    let refused = sup
        .start(&request(&e, "x"), Instant::now())
        .unwrap_err()
        .to_protocol();
    assert_eq!(refused.code, ErrorCode::AgentAccountUnavailable);
    assert_eq!(refused.params.get("reason"), Some(&"no_isolation".into()));
    sup.register(
        Manifest::parse(
            "kind = \"fake\"\ndisplay_name = \"F\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n\
             [accounts]\nconfig_dir_env = \"RM_FAKE_HOME\"\n",
        )
        .unwrap(),
    );
    let mut confined = agora_node::sandbox::Sandboxes::default();
    confined.set_kind("fake", agora_node::sandbox::Level::Worktree);
    sup.set_sandbox(confined);
    let refused = sup
        .start(&request(&e, "y"), Instant::now())
        .unwrap_err()
        .to_protocol();
    // Refused for the account, or (on a machine that cannot confine) for confinement before it: never started without it.
    assert!(
        refused.params.get("reason") == Some(&"confined".into())
            || refused.code == ErrorCode::AgentSandboxUnavailable,
        "{refused:?}"
    );
    let _ = std::fs::remove_dir_all(&e.dir);
}
