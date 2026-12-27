//! ADR-0118 Amendment D (option 1): a kind with `[resume] fork_args` is resumed under a new id the node chooses, forked from the
//! one it held, so the id the node holds is the one the program continues under. A session the program never wrote (no turn was
//! taken under it) is resumed from the id it was forked from, never started from nothing. The "tool" is a shell one-liner (never a
//! real agent) that logs its arguments; a "turn" is the conversation file it writes under the id it was given. The one-liner runs in
//! the `sh` on PATH (Git's on Windows); without one the tests say so and pass.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_adapters::Manifest;
use agora_core::{AgentId, NodeId};
use agora_node::accounts::AccountStore;
use agora_node::supervisor::{
    ForkLaunch, HookReport, MovedFact, NodeLimits, RestartPolicy, Restore, StartRequest,
    Supervisor, SupervisorConfig, SupervisorEvent,
};
use agora_node::terminal::TerminalOptions;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HELD: &str = "11111111-2222-4333-8444-555555555555";
const FORK: [&str; 3] = ["--fork-session", "--session-id", "{new_session_id}"];
const CARRY_ON: &str = "carry on";

/// The tool stand-in is a `sh` one-liner: the `sh` on PATH (Git's on Windows). Without one a test says so and passes.
fn sh_on_path() -> bool {
    let found = std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| d.join("sh").is_file() || d.join("sh.exe").is_file())
    });
    if !found {
        eprintln!("skipped: no `sh` on PATH");
    }
    found
}

/// A path as the one-liner writes it: forward slashes, which `sh` reads on every system.
fn sh_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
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

/// What the tool does when it is resumed.
#[derive(Clone, Copy)]
enum Tool {
    /// Keeps running.
    Runs,
    /// Ends at once in failure, having taken no turn.
    FailsUnspoken,
    /// Takes a turn (writes its conversation under the id it was given), then ends in failure.
    FailsAfterATurn,
    /// Runs a moment, takes no turn, then ends in failure.
    FailsLater,
}

struct Env {
    root: PathBuf,
    repo: PathBuf,
    store: AccountStore,
    /// The account's folder: `projects/*/<id>.jsonl` are its conversations.
    account: PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Env {
    /// None, having said so, where no `sh` is on PATH.
    fn new(name: &str) -> Option<Self> {
        if !sh_on_path() {
            return None;
        }
        let root = std::env::temp_dir().join(format!("resume-fork-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let repo = std::fs::canonicalize(&repo).unwrap();
        let store = AccountStore::in_data(&root.join("data"));
        let work = store.add("k", "Work").unwrap();
        store.choose("k", Some(&work.id)).unwrap();
        let account = store.ready_root(&work.id).unwrap();
        Some(Self {
            root,
            repo,
            store,
            account,
        })
    }

    fn log(&self) -> PathBuf {
        self.root.join("launches.log")
    }

    /// What was launched so far: each launch's arguments after the program, as one line.
    fn launches(&self) -> Vec<String> {
        std::fs::read_to_string(self.log())
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// A turn taken under `session`: its conversation file, as the program writes it.
    fn conversation(&self, session: &str) {
        let dir = self.account.join("projects").join("x");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{session}.jsonl")), "{}\n").unwrap();
    }

    /// A supervisor with a kind `k` whose resume command logs `R <args>` (`C <args>` for its "carry on" command, `F <args>` for its
    /// start from nothing) and behaves as `tool` says. `fork` gives it `[resume] fork_args`; `sessions` its `[sessions]` (the files a
    /// missing conversation is proved by).
    fn supervisor(&self, tool: Tool, fork: bool, sessions: bool) -> Supervisor {
        self.supervisor_with(tool, fork, sessions, false)
    }

    /// [`Self::supervisor`], with `[hooks]` when `hooks` (its runs report their state, and the session they run, ADR-0118).
    fn supervisor_with(&self, tool: Tool, fork: bool, sessions: bool, hooks: bool) -> Supervisor {
        self.supervisor_extra(tool, fork, sessions, hooks, "")
    }

    /// t-12337: a kind whose session id the node chooses at its first launch (`[session] id_args`), as Claude Code's.
    fn supervisor_choosing(&self, tool: Tool) -> Supervisor {
        self.supervisor_extra(
            tool,
            true,
            true,
            false,
            "[session]\nid_args = [\"--session-id\", \"{session_id}\"]\n",
        )
    }

    fn supervisor_extra(
        &self,
        tool: Tool,
        fork: bool,
        sessions: bool,
        hooks: bool,
        extra: &str,
    ) -> Supervisor {
        let log = sh_path(&self.log());
        let projects = self.account.join("projects").join("x");
        let projects = sh_path(&projects);
        let argv = |tag: &str, tail: &[&str]| {
            let record = format!("echo \"{tag} $*\" >> '{log}'");
            let script = match tool {
                Tool::Runs => format!("{record}; exec sleep 30"),
                Tool::FailsUnspoken => format!("{record}; exit 3"),
                Tool::FailsLater => format!("{record}; sleep 1.5; exit 3"),
                // wait_for reads the log as soon as the last launch appears. Publish it
                // only once the conversation under the last fork argument exists.
                Tool::FailsAfterATurn => format!(
                    "mkdir -p '{projects}' && touch '{projects}/'\"$4\".jsonl && {record}; exit 3"
                ),
            };
            let mut a = vec!["sh".to_string(), "-c".into(), script, "sh".into()];
            a.extend(tail.iter().map(|s| s.to_string()));
            serde_json::to_string(&a).unwrap()
        };
        let fork_args = if fork {
            format!("fork_args = {}\n", serde_json::to_string(&FORK).unwrap())
        } else {
            String::new()
        };
        let launch = serde_json::to_string(&["sh", "-c", "exit 1"]).unwrap();
        let sessions = if sessions {
            "[sessions]\nglob = \"{config_dir}/projects/*/*.jsonl\"\nconfig_dir = \"{home}/.fk\"\n\
             id = \"sessionId\"\ncwd = \"cwd\"\ntime = \"timestamp\"\nid_filename = true\n"
        } else {
            ""
        };
        let hooks = if hooks {
            "[hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{hooks_file}\"]\n\
             [[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n"
        } else {
            ""
        };
        let m = Manifest::parse(&format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 41\n[process]\nlaunch = {launch}\n\
             [resume]\nargv = {}\ncontinue_argv = {}\ncontinue = \"{CARRY_ON}\"\nfresh_argv = {}\n{fork_args}\
             [accounts]\nconfig_dir_env = \"FK_HOME\"\n{sessions}{hooks}{extra}",
            argv("R", &["{session_id}"]),
            argv("C", &["{session_id}", "{continue}"]),
            argv("F", &["{session_id}"]),
        ))
        .unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("node-fork"),
            restart: RestartPolicy {
                max_restarts: 3,
                base_delay: Duration::from_millis(10),
                max_delay: Duration::from_millis(10),
            },
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(m);
        sup.set_accounts(self.store.clone());
        // The node's own 50 ms run out when a busy machine stalls (ci.yml run 51854103315); what they are for has its own test.
        sup.set_fork_look(Duration::from_secs(10));
        sup
    }

    /// An agent as the node restores it from the session ledger after a restart (holding `session`, forked from `fork_of`), then
    /// resumed (with the "carry on" message when `carry_on`).
    fn resumed(
        &self,
        sup: &mut Supervisor,
        session: &str,
        fork_of: Option<&str>,
        carry_on: bool,
    ) -> AgentId {
        self.resumed_moved(sup, session, fork_of, None, carry_on)
    }

    /// [`Self::resumed`] of an agent whose held conversation the session ledger says moved to `moved` (t-12337).
    fn resumed_moved(
        &self,
        sup: &mut Supervisor,
        session: &str,
        fork_of: Option<&str>,
        moved: Option<&str>,
        carry_on: bool,
    ) -> AgentId {
        self.resumed_named(sup, "a1", session, fork_of, moved, carry_on)
    }

    fn resumed_named(
        &self,
        sup: &mut Supervisor,
        name: &str,
        session: &str,
        fork_of: Option<&str>,
        moved: Option<&str>,
        carry_on: bool,
    ) -> AgentId {
        let id = self.restore_named(sup, name, session, fork_of, moved, carry_on);
        let _ = std::fs::remove_file(self.log());
        sup.resume(&id, Instant::now()).unwrap();
        id
    }

    /// An agent as the node restores it from the session ledger after a restart, not resumed (t-12337).
    fn restore_named(
        &self,
        sup: &mut Supervisor,
        name: &str,
        session: &str,
        fork_of: Option<&str>,
        moved: Option<&str>,
        carry_on: bool,
    ) -> AgentId {
        let at = Instant::now();
        let id = sup
            .start(
                &StartRequest {
                    kind: "k".into(),
                    checkout: self.repo.clone(),
                    worktree_root: self.root.join("worktrees"),
                    name: name.into(),
                    base: None,
                },
                at,
            )
            .unwrap();
        sup.stop(&id).unwrap();
        let project = agora_node::git::discover_checkout(&self.repo)
            .unwrap()
            .project;
        sup.unrestore(&id);
        sup.restore(Restore {
            account: None,
            picked: false,
            id: id.clone(),
            kind: "k".into(),
            project,
            folder: self.root.join("worktrees").join(name),
            directory: false,
            branch: format!("agent/{name}"),
            session: Some(session.into()),
            carry_on,
            private_config: None,
            fork_of: fork_of.map(str::to_string),
            moved: moved.map(str::to_string),
        })
        .unwrap();
        id
    }

    /// The launches after a second of ticks.
    fn wait_for_quiet(&self, sup: &mut Supervisor) -> Vec<String> {
        let end = Instant::now() + Duration::from_secs(1);
        while Instant::now() < end {
            sup.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(15));
        }
        self.launches()
    }

    /// Process launch and conversation-file discovery are preparation; give four restarts patience on a loaded machine.
    /// The separate 300 ms check for an extra launch below stays unchanged.
    fn wait_for(&self, sup: &mut Supervisor, n: usize) -> Vec<String> {
        let start = Instant::now();
        let end = start + Duration::from_secs(30);
        let mut ticks = 0;
        let mut ticking = Duration::ZERO;
        let seen = loop {
            let count = self.launches().len();
            if count >= n || Instant::now() >= end {
                break count;
            }
            let at = Instant::now();
            sup.tick(at);
            ticking += at.elapsed();
            ticks += 1;
            std::thread::sleep(Duration::from_millis(15));
        };
        let waited = start.elapsed();
        if seen < n {
            eprintln!("saw {seen}/{n} launches after {waited:?} (limit 30 s), {ticks} ticks took {ticking:?}");
        }
        // A little longer, so a launch that should not come would be seen.
        let settle = Instant::now() + Duration::from_millis(300);
        while Instant::now() < settle {
            sup.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(15));
        }
        self.launches()
    }
}

/// `R <from> --fork-session --session-id <new>`: the resumed id and the new one.
fn forked(line: &str, tag: &str) -> (String, String) {
    let parts: Vec<&str> = line.split(' ').collect();
    assert_eq!(parts.len(), 5, "{line}");
    assert_eq!(parts[0], tag, "{line}");
    assert_eq!(&parts[2..4], &FORK[..2], "{line}");
    assert!(agora_node::session_files::is_uuid(parts[4]), "{line}");
    (parts[1].to_string(), parts[4].to_string())
}

fn fork_of(sup: &Supervisor, id: &AgentId) -> Option<(String, String)> {
    sup.list().into_iter().find(|v| &v.id == id).unwrap().fork
}

#[test]
fn a_resume_continues_under_a_new_id_the_node_chose_forked_from_the_held_one() {
    let Some(e) = Env::new("resume") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::Runs, true, true);
    let id = e.resumed(&mut sup, HELD, None, false);
    let launches = e.wait_for(&mut sup, 1);
    assert_eq!(launches.len(), 1, "{launches:?}");
    let (from, new) = forked(&launches[0], "R");
    assert_eq!(from, HELD);
    assert_ne!(new, HELD);
    // The id it continues under is the agent's session from its start, with the one it was forked from beside it.
    assert_eq!(sup.session_of(&id).as_deref(), Some(new.as_str()));
    assert_eq!(fork_of(&sup, &id), Some((new, HELD.to_string())));
    sup.stop(&id).unwrap();
}

#[test]
fn the_carry_on_message_stays_the_last_argument_of_a_forked_resume() {
    let Some(e) = Env::new("carry") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::Runs, true, true);
    let id = e.resumed(&mut sup, HELD, None, true);
    let launches = e.wait_for(&mut sup, 1);
    assert_eq!(launches.len(), 1, "{launches:?}");
    let line = launches[0]
        .strip_suffix(&format!(" {CARRY_ON}"))
        .expect("the message last");
    let (from, new) = forked(line, "C");
    assert_eq!(from, HELD);
    assert_eq!(sup.session_of(&id).as_deref(), Some(new.as_str()));
    sup.stop(&id).unwrap();
}

#[test]
fn a_restart_before_the_first_turn_resumes_the_id_it_was_forked_from_never_an_empty_one() {
    let Some(e) = Env::new("unspoken") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::FailsUnspoken, true, true);
    let id = e.resumed(&mut sup, HELD, None, false);
    // The resume and its 3 restarts. No turn was taken under any new id, so each restart resumes the held conversation again, with
    // a new id each time, and never starts one from nothing (`fresh_argv`), which a resume that fails at once would do otherwise.
    let launches = e.wait_for(&mut sup, 4);
    assert_eq!(launches.len(), 4, "{launches:?}");
    let mut ids = Vec::new();
    for line in &launches {
        let (from, new) = forked(line, "R");
        assert_eq!(from, HELD, "{launches:?}");
        assert!(!ids.contains(&new), "{launches:?}");
        ids.push(new);
    }
    // The last id it was given stays its session, still forked from the held one, so a later resume finds the conversation.
    let last = ids.last().cloned().unwrap();
    assert_eq!(sup.session_of(&id).as_deref(), Some(last.as_str()));
    assert_eq!(fork_of(&sup, &id), Some((last, HELD.to_string())));
}

#[test]
fn restarts_after_turns_resume_the_newest_id_so_the_chain_stays_readable() {
    let Some(e) = Env::new("chain") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::FailsAfterATurn, true, true);
    let id = e.resumed(&mut sup, HELD, None, false);
    // A → B, then B (which took a turn) → C, then C → D: each restart resumes the id the last run continued under.
    let launches = e.wait_for(&mut sup, 4);
    assert_eq!(launches.len(), 4, "{launches:?}");
    let mut held = HELD.to_string();
    for line in &launches {
        let (from, new) = forked(line, "R");
        assert_eq!(from, held, "{launches:?}");
        assert!(e
            .account
            .join("projects/x")
            .join(format!("{new}.jsonl"))
            .is_file());
        held = new;
    }
    assert_eq!(sup.session_of(&id).as_deref(), Some(held.as_str()));
}

#[test]
fn a_restored_fork_whose_held_id_has_a_conversation_resumes_that_one() {
    let Some(e) = Env::new("restored") else {
        return;
    };
    let parent = "22222222-2222-4333-8444-555555555555";
    e.conversation(parent);
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::FailsUnspoken, true, true);
    let id = e.resumed(&mut sup, HELD, Some(parent), false);
    let launches = e.wait_for(&mut sup, 4);
    assert_eq!(launches.len(), 4, "{launches:?}");
    for line in &launches {
        // Its own conversation exists: never the one it was forked from.
        assert_eq!(forked(line, "R").0, HELD, "{launches:?}");
    }
    assert_eq!(
        fork_of(&sup, &id).map(|(_, from)| from).as_deref(),
        Some(HELD)
    );
}

#[test]
fn a_kind_without_fork_arguments_is_resumed_under_its_own_id_as_before() {
    let Some(e) = Env::new("plain") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::Runs, false, true);
    let id = e.resumed(&mut sup, HELD, None, false);
    assert_eq!(e.wait_for(&mut sup, 1), vec![format!("R {HELD}")]);
    assert_eq!(sup.session_of(&id).as_deref(), Some(HELD));
    assert_eq!(fork_of(&sup, &id), None);
    sup.stop(&id).unwrap();
}

#[test]
fn a_forked_resume_that_fails_at_once_is_never_started_from_nothing() {
    let Some(e) = Env::new("no-fresh") else {
        return;
    };
    let mut sup = e.supervisor(Tool::FailsUnspoken, true, false);
    let id = e.resumed(&mut sup, HELD, None, false);
    // Without `[sessions]` nothing proves the new id was never written, so each restart resumes the id the last run was given. A
    // resume that fails at once would start that id from nothing (`fresh_argv`, `F`) were it not a fork: the conversation it was
    // forked from would then be lost.
    let launches = e.wait_for(&mut sup, 4);
    assert_eq!(launches.len(), 4, "{launches:?}");
    let mut held = HELD.to_string();
    for line in &launches {
        let (from, new) = forked(line, "R");
        assert_eq!(from, held, "{launches:?}");
        held = new;
    }
    assert_eq!(sup.session_of(&id).as_deref(), Some(held.as_str()));
}

#[test]
fn a_picked_conversation_is_continued_under_a_new_id_forked_from_it() {
    let Some(e) = Env::new("picked") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::Runs, true, true);
    let project = agora_node::git::discover_checkout(&e.repo).unwrap().project;
    sup.session_for_next_start(HELD.into());
    let id = sup.start_in_directory(
        &StartRequest {
            kind: "k".into(),
            checkout: e.repo.clone(),
            worktree_root: e.root.join("worktrees"),
            name: "p".into(),
            base: None,
        },
        project,
        Instant::now(),
    );
    sup.forget_next_session();
    let id = id.unwrap();
    let launches = e.wait_for(&mut sup, 1);
    assert_eq!(launches.len(), 1, "{launches:?}");
    let (from, new) = forked(&launches[0], "R");
    assert_eq!(from, HELD);
    assert_eq!(sup.session_of(&id).as_deref(), Some(new.as_str()));
    assert_eq!(fork_of(&sup, &id), Some((new, HELD.to_string())));
    sup.stop(&id).unwrap();
}

#[test]
fn a_session_is_never_its_own_fork() {
    let Some(e) = Env::new("own") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::FailsLater, false, true);
    // Restored with a pair naming the held id twice (a ledger from elsewhere): no pair, so nothing ever resumes "from" it.
    let id = e.resumed(&mut sup, HELD, Some(HELD), false);
    assert_eq!(fork_of(&sup, &id), None);
    sup.stop(&id).unwrap();
}

#[test]
fn a_program_that_reports_another_id_leaves_the_fork_behind() {
    let Some(e) = Env::new("other") else {
        return;
    };
    e.conversation(HELD);
    let other = "33333333-2222-4333-8444-555555555555";
    let mut sup = e.supervisor(Tool::FailsLater, true, true);
    let id = e.resumed(&mut sup, HELD, None, false);
    let first = e.wait_for(&mut sup, 1);
    assert_eq!(forked(&first[0], "R").0, HELD, "{first:?}");
    // The program says it continues under another id (a verified switch, ADR-0118 Amendment B): that one is its session now, and
    // the pair of the fork no longer holds, so the restart resumes it, never the id the fork came from.
    sup.report_session(&id, other).unwrap();
    assert_eq!(sup.session_of(&id).as_deref(), Some(other));
    assert_eq!(fork_of(&sup, &id), None);
    let launches = e.wait_for(&mut sup, 2);
    assert_eq!(launches.len(), 2, "{launches:?}");
    let (from, new) = forked(&launches[1], "R");
    assert_eq!(from, other, "{launches:?}");
    assert_eq!(fork_of(&sup, &id), Some((new, other.to_string())));
}

/// The leader's take-up case when the next node does not know the id the run was launched under (a ledger from before t-10311, or
/// another id): the node forked the held id into another and went before it recorded that, so the next node holds the old id while
/// the process runs under the new one. Its reports naming the new id are refused (`session`, the doctor's mismatch), the held id stays
/// and nothing forks while it runs; the next resume forks the held id again.
#[test]
fn a_run_under_an_id_the_node_never_recorded_is_refused_and_the_next_resume_forks_the_held_one() {
    let Some(e) = Env::new("unrecorded") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor_with(Tool::Runs, true, true, true);
    // Its runs reach the mesh, so they are given a token for their reports.
    let socket = e.root.join("mesh.sock");
    sup.set_launch_hook(Box::new(move |launch| {
        Some(agora_adapters::inject::Endpoint {
            command: launch.worktree.join("agora"),
            socket: socket.clone(),
        })
    }));
    let id = e.resumed(&mut sup, HELD, None, false);
    let launches = e.wait_for(&mut sup, 1);
    let (_, unrecorded) = forked(launches[0].split(" --settings").next().unwrap(), "R");
    // What the next node knows: the held id from before the fork, and no pair.
    sup.report_session(&id, HELD).unwrap();
    assert_eq!(fork_of(&sup, &id), None);
    let token = sup.report_token(&id).expect("a token for its reports");
    let report = HookReport {
        token: &token,
        state: "idle",
        seq: 1,
        session: Some(&unrecorded),
    };
    assert_eq!(
        sup.report_hook(&id, &report, Instant::now()),
        Err("session")
    );
    assert_eq!(sup.session_of(&id).as_deref(), Some(HELD));
    assert_eq!(fork_of(&sup, &id), None, "nothing forks while it runs");
    // The next resume continues the held id under a new one.
    sup.stop(&id).unwrap();
    let _ = std::fs::remove_file(e.log());
    sup.resume(&id, Instant::now()).unwrap();
    let launches = e.wait_for(&mut sup, 1);
    let (from, new) = forked(launches[0].split(" --settings").next().unwrap(), "R");
    assert_eq!(from, HELD);
    assert_ne!(new, unrecorded);
    sup.stop(&id).unwrap();
}

/// Ticks until `id`'s first process has ended and its restart is due.
fn until_restart_is_due(sup: &mut Supervisor, id: &AgentId) {
    let end = Instant::now() + Duration::from_secs(20);
    while !sup
        .tick(Instant::now())
        .iter()
        .any(|e| matches!(e, SupervisorEvent::Exited { agent, .. } if agent == id))
    {
        assert!(Instant::now() < end, "the program did not end");
        std::thread::sleep(Duration::from_millis(15));
    }
    std::thread::sleep(Duration::from_millis(30));
}

/// ADR-0118 Amendment D: a look that ran out of time is no answer. The restart waits for the next tick's and then resumes the held
/// conversation, never the empty session of a run that was not spoken to.
#[test]
fn a_restart_whose_look_ran_out_waits_and_resumes_the_held_conversation() {
    let Some(e) = Env::new("lookwaits") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::FailsLater, true, true);
    sup.set_fork_look(Duration::ZERO);
    let id = e.resumed(&mut sup, HELD, None, false);
    until_restart_is_due(&mut sup, &id);
    for _ in 0..3 {
        sup.tick(Instant::now());
    }
    sup.set_fork_look(Duration::from_secs(10));
    let launches = e.wait_for(&mut sup, 2);
    assert_eq!(launches.len(), 2, "{launches:?}");
    assert_eq!(forked(&launches[1], "R").0, HELD, "{launches:?}");
    sup.stop(&id).unwrap();
}

/// A stop while a restart waits for its look ends the wait: nothing starts again.
#[test]
fn a_stop_ends_the_wait_for_a_look() {
    let Some(e) = Env::new("lookstop") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::FailsLater, true, true);
    sup.set_fork_look(Duration::ZERO);
    let id = e.resumed(&mut sup, HELD, None, false);
    until_restart_is_due(&mut sup, &id);
    sup.tick(Instant::now());
    sup.stop(&id).unwrap();
    assert_eq!(e.wait_for_quiet(&mut sup).len(), 1);
}

/// With no answer after its bounded waits the restart goes on, in the agent's own session, and no attempt was used up meanwhile.
#[test]
fn a_restart_never_told_whether_the_session_exists_resumes_the_agents_own() {
    let Some(e) = Env::new("nolook") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::FailsUnspoken, true, true);
    sup.set_fork_look(Duration::ZERO);
    let id = e.resumed(&mut sup, HELD, None, false);
    let launches = e.wait_for(&mut sup, 4);
    // The resume and all its 3 restarts.
    assert_eq!(launches.len(), 4, "{launches:?}");
    let (from, first) = forked(&launches[0], "R");
    assert_eq!(from, HELD);
    assert_eq!(forked(&launches[1], "R").0, first);
    sup.stop(&id).unwrap();
}

/// A supervisor of [`Env::supervisor_with`] with `[hooks]`, whose runs reach the mesh and so are given a token for their reports.
fn reporting(e: &Env, tool: Tool) -> Supervisor {
    let mut sup = e.supervisor_with(tool, true, true, true);
    let socket = e.root.join("mesh.sock");
    sup.set_launch_hook(Box::new(move |launch| {
        Some(agora_adapters::inject::Endpoint {
            command: launch.worktree.join("agora"),
            socket: socket.clone(),
        })
    }));
    sup
}

fn idle_report<'a>(token: &'a str, seq: u64, session: &'a str) -> HookReport<'a> {
    HookReport {
        token,
        state: "idle",
        seq,
        session: Some(session),
    }
}

/// t-10311: a forked resume and a forked restart tell the node the id they run under before their process exists (so it is written
/// down first); a resume of a kind without fork arguments tells nothing.
#[test]
fn a_forked_launch_names_its_id_before_its_process_exists() {
    let Some(e) = Env::new("told") else {
        return;
    };
    e.conversation(HELD);
    let told = Arc::new(Mutex::new(Vec::new()));
    let hook = |sup: &mut Supervisor, log: PathBuf| {
        let told = Arc::clone(&told);
        sup.set_fork_hook(Arc::new(move |id, launch| {
            let ForkLaunch::Starting { session, from } = launch else {
                panic!("a spawn failed: {launch:?}");
            };
            // The process logs its launch first thing: nothing is logged yet when the hook runs.
            let launched = std::fs::read_to_string(&log)
                .unwrap_or_default()
                .lines()
                .count();
            told.lock().unwrap().push((
                id.as_str().to_string(),
                session.to_string(),
                from.to_string(),
                launched,
            ));
        }));
    };
    let mut sup = e.supervisor(Tool::FailsLater, true, true);
    hook(&mut sup, e.log());
    let id = e.resumed(&mut sup, HELD, None, false);
    let launches = e.wait_for(&mut sup, 2);
    assert_eq!(launches.len(), 2, "{launches:?}");
    let (from, first) = forked(&launches[0], "R");
    let (again, second) = forked(&launches[1], "R");
    // The restart's run never took a turn: it forks the held id again (ADR-0118 Amendment D).
    assert_eq!((from.as_str(), again.as_str()), (HELD, HELD));
    let id = id.as_str().to_string();
    assert_eq!(
        *told.lock().unwrap(),
        vec![
            (id.clone(), first, HELD.to_string(), 0),
            (id.clone(), second, HELD.to_string(), 1),
        ]
    );
    sup.stop(&AgentId::new(id)).unwrap();
    // A kind without fork arguments is resumed under its own id: nothing to tell.
    told.lock().unwrap().clear();
    let Some(e) = Env::new("told-plain") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::Runs, false, true);
    hook(&mut sup, e.log());
    let id = e.resumed(&mut sup, HELD, None, false);
    assert_eq!(e.wait_for(&mut sup, 1).len(), 1);
    assert!(told.lock().unwrap().is_empty());
    sup.stop(&id).unwrap();
}

/// t-10311: the leader's take-up case, recovered. The node before launched the run forked, under an id it wrote down before the spawn,
/// and went before it recorded the run: the next node takes the run up holding the old id and that launch's id. The run's own report
/// naming that id moves the held id there with the pair (as the earlier node's tick would have); a report naming any other id is
/// still refused, and the next resume continues the run's conversation.
#[test]
fn a_taken_up_run_under_the_id_its_launch_wrote_down_is_followed_with_its_pair() {
    let Some(e) = Env::new("recovered") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = reporting(&e, Tool::Runs);
    let id = e.resumed(&mut sup, HELD, None, false);
    let launches = e.wait_for(&mut sup, 1);
    let (_, launched) = forked(launches[0].split(" --settings").next().unwrap(), "R");
    // What the next node knows: the held id from before the fork, no pair, and the launch's id (the ledger's, written before the spawn).
    sup.report_session(&id, HELD).unwrap();
    assert_eq!(fork_of(&sup, &id), None);
    sup.take_launch_fork(&id, &launched);
    let token = sup.report_token(&id).expect("a token for its reports");
    let other = "33333333-2222-4333-8444-555555555555";
    assert_eq!(
        sup.report_hook(&id, &idle_report(&token, 1, other), Instant::now()),
        Err("session")
    );
    assert_eq!(sup.session_of(&id).as_deref(), Some(HELD));
    let wrong = "0".repeat(token.len());
    assert_eq!(
        sup.report_hook(&id, &idle_report(&wrong, 2, &launched), Instant::now()),
        Err("token")
    );
    assert_eq!(sup.session_of(&id).as_deref(), Some(HELD));
    assert!(sup
        .report_hook(&id, &idle_report(&token, 3, &launched), Instant::now())
        .is_ok());
    assert_eq!(sup.session_of(&id).as_deref(), Some(launched.as_str()));
    assert_eq!(
        fork_of(&sup, &id),
        Some((launched.clone(), HELD.to_string()))
    );
    // Its turns are its conversation now: the next resume continues it.
    e.conversation(&launched);
    sup.stop(&id).unwrap();
    let _ = std::fs::remove_file(e.log());
    sup.resume(&id, Instant::now()).unwrap();
    let launches = e.wait_for(&mut sup, 1);
    let (from, _) = forked(launches[0].split(" --settings").next().unwrap(), "R");
    assert_eq!(from, launched);
    sup.stop(&id).unwrap();
}

/// t-10311: the launch's id is bound to the run taken up. A later run of the agent (its own resume) never takes it, and an id that is
/// another agent's is never taken.
#[test]
fn a_launch_id_binds_only_the_run_taken_up() {
    let Some(e) = Env::new("bound") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = reporting(&e, Tool::Runs);
    let id = e.resumed(&mut sup, HELD, None, false);
    let launches = e.wait_for(&mut sup, 1);
    let (_, launched) = forked(launches[0].split(" --settings").next().unwrap(), "R");
    sup.report_session(&id, HELD).unwrap();
    sup.take_launch_fork(&id, &launched);
    // Its next run is another: it runs under a new id, and the earlier launch's id is not its own.
    sup.stop(&id).unwrap();
    let _ = std::fs::remove_file(e.log());
    sup.resume(&id, Instant::now()).unwrap();
    let launches = e.wait_for(&mut sup, 1);
    let (from, next) = forked(launches[0].split(" --settings").next().unwrap(), "R");
    assert_eq!(from, HELD);
    let token = sup.report_token(&id).expect("a token for its reports");
    assert_eq!(
        sup.report_hook(&id, &idle_report(&token, 1, &launched), Instant::now()),
        Err("session")
    );
    assert_eq!(sup.session_of(&id).as_deref(), Some(next.as_str()));
    sup.stop(&id).unwrap();
}

/// t-12337: Claude Code 2.1.352 forked every running session into a new file in place (at a login change), its rows still naming the
/// launch id; `--resume <launch id>` then loads only up to the fork (measured on 2.1.353). A resume of an agent whose session ledger
/// records that move continues the moved conversation, forked under a new id as any resume.
const MOVED: &str = "99999999-8888-4777-8666-555555555555";

#[test]
fn a_resume_of_a_held_conversation_that_moved_continues_the_moved_one() {
    let Some(e) = Env::new("moved-resume") else {
        return;
    };
    e.conversation(HELD);
    e.conversation(MOVED);
    let mut sup = e.supervisor_choosing(Tool::Runs);
    let id = e.resumed_moved(&mut sup, HELD, None, Some(MOVED), false);
    let launches = e.wait_for(&mut sup, 1);
    assert_eq!(launches.len(), 1, "{launches:?}");
    let (from, new) = forked(&launches[0], "R");
    assert_eq!(
        from, MOVED,
        "the moved conversation, not the launch id's file"
    );
    assert_eq!(sup.session_of(&id).as_deref(), Some(new.as_str()));
    // The new held id leaves the move behind it.
    assert_eq!(moved_of(&sup, &id), None);
    sup.stop(&id).unwrap();
}

fn moved_of(sup: &Supervisor, id: &AgentId) -> Option<(String, String)> {
    sup.list().into_iter().find(|v| &v.id == id).unwrap().moved
}

fn fact(id: &AgentId, held: &str, moved: &str, at: u64) -> MovedFact {
    MovedFact {
        agent: id.clone(),
        held: held.into(),
        moved: moved.into(),
        modified_ms: at,
    }
}

#[test]
fn a_restart_after_the_reader_found_the_move_continues_the_moved_conversation() {
    let Some(e) = Env::new("moved-restart") else {
        return;
    };
    e.conversation(HELD);
    e.conversation(MOVED);
    // Runs a while, then ends: the node restarts it.
    let mut sup = e.supervisor_choosing(Tool::FailsLater);
    let id = e.resumed(&mut sup, HELD, None, false);
    let first = e.wait_for(&mut sup, 1);
    let (_, held) = forked(&first[0], "R");
    // The reader's facts that do not hold are never recorded: another run's id, the same id, an id that is no UUID.
    let other = "77777777-6666-4555-8444-333333333333";
    for wrong in [
        fact(&id, other, MOVED, 5),
        fact(&id, &held, &held, 5),
        fact(&id, &held, "not-a-uuid", 5),
    ] {
        assert!(
            sup.note_moved_sessions(std::slice::from_ref(&id), std::slice::from_ref(&wrong), &[])
                .is_empty(),
            "{wrong:?}"
        );
        assert_eq!(moved_of(&sup, &id), None, "{wrong:?}");
    }
    // Two moves (a second login change): the newest wins.
    let first_move = "88888888-7777-4666-8555-444444444444";
    let found = [
        fact(&id, &held, first_move, 10),
        fact(&id, &held, MOVED, 20),
    ];
    let noted = sup.note_moved_sessions(std::slice::from_ref(&id), &found, &[]);
    assert_eq!(noted, vec![(id.clone(), MOVED.to_string(), held.clone())]);
    assert!(
        sup.note_moved_sessions(std::slice::from_ref(&id), &found, &[])
            .is_empty(),
        "noted once"
    );
    assert_eq!(moved_of(&sup, &id), Some((MOVED.to_string(), held.clone())));
    let _ = std::fs::remove_file(e.log());
    let restarts = e.wait_for(&mut sup, 1);
    let (from, _) = forked(&restarts[0], "R");
    assert_eq!(from, MOVED, "{restarts:?}");
    sup.stop(&id).unwrap();
}

#[test]
fn a_move_is_dropped_only_when_its_file_is_gone_and_another_agents_id_is_never_taken() {
    let Some(e) = Env::new("moved-gone") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor_choosing(Tool::Runs);
    let id = e.resumed(&mut sup, HELD, None, false);
    let first = e.wait_for(&mut sup, 1);
    let (_, held) = forked(&first[0], "R");
    let me = std::slice::from_ref(&id);
    sup.note_moved_sessions(me, &[fact(&id, &held, MOVED, 1)], &[]);
    assert!(moved_of(&sup, &id).is_some());
    // agent-249's M1: no fact this time (a reader new after a node restart reads no older file) keeps the move.
    sup.note_moved_sessions(me, &[], &[]);
    assert!(moved_of(&sup, &id).is_some());
    // A gone report for another id leaves it; for its own id it drops it.
    let elsewhere = "88888888-7777-4666-8555-444444444444";
    sup.note_moved_sessions(&[], &[], &[(id.clone(), elsewhere.into())]);
    assert!(moved_of(&sup, &id).is_some());
    sup.note_moved_sessions(&[], &[], &[(id.clone(), MOVED.into())]);
    assert_eq!(moved_of(&sup, &id), None);
    // agent-249's S2: a fact and a gone report for the same id in one call: not recorded.
    assert!(sup
        .note_moved_sessions(
            me,
            &[fact(&id, &held, MOVED, 3)],
            &[(id.clone(), MOVED.into())]
        )
        .is_empty());
    assert_eq!(moved_of(&sup, &id), None);
    // Another agent holding the moved id: never taken.
    let other = e.resumed_named(&mut sup, "a2", MOVED, None, None, false);
    let _ = e.wait_for(&mut sup, 1);
    let other_held = sup.session_of(&other).unwrap();
    assert!(sup
        .note_moved_sessions(me, &[fact(&id, &held, &other_held, 2)], &[])
        .is_empty());
    sup.stop(&id).unwrap();
    sup.stop(&other).unwrap();
}

/// t-12337: the usage reader's target for the agent `agent` holding `held` in `worktree`, reading Claude Code's keys in the account.
fn moved_target(agent: &AgentId, held: &str, worktree: &Path) -> agora_node::usage_files::Target {
    agora_node::usage_files::Target {
        agent: agent.clone(),
        worktree: worktree.to_path_buf(),
        spec: agora_adapters::manifest::UsageFile {
            glob: "{home}/projects/*/*.jsonl".into(),
            format: Some("jsonl".into()),
            select: Some(agora_adapters::manifest::UsageSelect {
                path: "type".into(),
                equals: "assistant".into(),
            }),
            cwd: "cwd".into(),
            model: "model".into(),
            input: "in".into(),
            output: "out".into(),
            cache_read: None,
            cache_write: None,
            dedupe: Some("id".into()),
            mode: agora_adapters::manifest::UsageMode::Delta,
            session: Some("session_id".into()),
            copy: Some("forkedFrom".into()),
        },
        tool: "k".into(),
        quota: None,
        session: Some(held.to_string()),
        model_map: std::collections::BTreeMap::new(),
        started: None,
        taken_up: false,
    }
}

/// The moved file of `held` in the account: a copy of an earlier line, then the run's own line naming its held id, in `worktree`.
fn write_moved(e: &Env, held: &str, worktree: &Path) -> PathBuf {
    let cwd = worktree.to_string_lossy().into_owned();
    let line = |copy: bool, n: u64| {
        let mut v = serde_json::json!({"type": "assistant", "cwd": cwd, "model": "m", "id": format!("m{n}"),
            "in": 1, "out": 1, "session_id": held, "sessionId": MOVED});
        if copy {
            v["forkedFrom"] = serde_json::json!({"sessionId": held, "messageUuid": "u"});
        }
        format!("{v}\n")
    };
    let dir = e.account.join("projects").join("x");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{MOVED}.jsonl"));
    std::fs::write(&file, format!("{}{}", line(true, 1), line(false, 2))).unwrap();
    file
}

/// A session ledger in `dir` that holds `id` under `held`.
fn ledger_holding(dir: &Path, id: &AgentId, held: &str) -> agora_node::ledger::Ledger {
    use agora_protocol::v1::{self, event::Body};
    let ledger = agora_node::ledger::Ledger::open(dir, 1).unwrap();
    ledger.observe(
        &Body::AgentStarted(v1::AgentStarted {
            agent_id: id.as_str().into(),
            project_id: "p".into(),
            node_id: "n".into(),
            kind: "k".into(),
            level: 2,
            ..Default::default()
        }),
        1,
    );
    ledger.observe(
        &Body::AgentSessionReported(v1::AgentSessionReported {
            agent_id: id.as_str().into(),
            session_id: held.into(),
        }),
        2,
    );
    ledger
}

fn audit_lines(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("session-switches.log"))
        .unwrap_or_default()
        .lines()
        .count()
}

/// Polls `w` for `t` as many times, far enough apart in (fake) time that every step is due.
fn poll(
    w: &mut agora_node::usage_files::UsageWatcher,
    t: &agora_node::usage_files::Target,
    from: u64,
    to: u64,
) {
    for n in from..to {
        w.poll(
            Instant::now() + Duration::from_secs(10 * n),
            std::slice::from_ref(t),
        );
    }
}

/// t-12337 (agent-249's M1, M2): the node loop's step through the real reader, supervisor and session ledger. The reader's fact is
/// recorded, written to the ledger and audited once; a node restarted from that ledger entry keeps the move although its new reader
/// reads no file that old, and resumes the moved conversation; a move whose file is gone is dropped from both.
#[test]
fn the_loop_records_a_move_keeps_it_across_a_node_restart_and_drops_it_once_its_file_is_gone() {
    use agora_node::moved_sessions::{moved_tick, MoveAudit};
    use agora_node::usage_files::UsageWatcher;
    let Some(e) = Env::new("moved-loop") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor_choosing(Tool::Runs);
    let id = e.resumed(&mut sup, HELD, None, false);
    let first = e.wait_for(&mut sup, 1);
    let (_, held) = forked(&first[0], "R");
    let worktree = e.root.join("worktrees").join("a1");
    let data = e.root.join("node-data");
    let ledger = ledger_holding(&data, &id, &held);
    let moved_file = write_moved(&e, &held, &worktree);
    let audit = MoveAudit::new(data.clone(), Arc::new(Mutex::new(())));
    let mut watcher = UsageWatcher::new(Some(e.account.clone()));
    poll(&mut watcher, &moved_target(&id, &held, &worktree), 0, 4);
    let sup = Mutex::new(sup);
    let noted = moved_tick(&watcher, &sup, &ledger, &audit, 10_000);
    assert_eq!(noted, vec![(id.clone(), MOVED.to_string(), held.clone())]);
    assert!(
        moved_tick(&watcher, &sup, &ledger, &audit, 20_000).is_empty(),
        "noted once"
    );
    assert_eq!(
        ledger.get(id.as_str()).unwrap().moved_of_held(),
        Some(MOVED)
    );
    let log = std::fs::read_to_string(data.join("session-switches.log")).unwrap();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(
        log.contains("\"moved\"") && log.contains(&held) && !log.contains(MOVED),
        "{log}"
    );
    let mut old = sup.into_inner().unwrap();
    old.stop(&id).unwrap();
    drop(old);
    // A node restarted from that ledger: its reader is new and the file is older than its first look.
    let an_hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(&moved_file)
        .unwrap()
        .set_modified(an_hour_ago)
        .unwrap();
    let mut again = e.supervisor_choosing(Tool::Runs);
    let entry = ledger.get(id.as_str()).unwrap();
    let id2 = e.restore_named(&mut again, "b1", &held, None, entry.moved_of_held(), false);
    let target = moved_target(&id2, &held, &worktree);
    let mut fresh = UsageWatcher::new(Some(e.account.clone()));
    let again = Mutex::new(again);
    for n in 5..8 {
        // It looks at the agent, and finds no file that old: no fact, which must not drop the move.
        poll(&mut fresh, &target, n, n + 1);
        assert!(fresh.moved_files().0.contains(&id2), "looked at");
        assert!(fresh.moved_files().1.is_empty(), "no fact");
        assert!(moved_tick(&fresh, &again, &ledger, &audit, n * 10_000).is_empty());
    }
    let mut again = again.into_inner().unwrap();
    assert_eq!(
        moved_of(&again, &id2),
        Some((MOVED.to_string(), held.clone())),
        "kept across the restart"
    );
    assert_eq!(
        ledger.get(id.as_str()).unwrap().moved_of_held(),
        Some(MOVED)
    );
    let _ = std::fs::remove_file(e.log());
    again.resume(&id2, Instant::now()).unwrap();
    let launches = e.wait_for(&mut again, 1);
    let (from, _) = forked(&launches[0], "R");
    assert_eq!(from, MOVED, "{launches:?}");
    again.stop(&id2).unwrap();
    // Gone: a file the program pruned is dropped from the node and the ledger, never resumed.
    let mut third = e.supervisor_choosing(Tool::Runs);
    let id3 = e.restore_named(&mut third, "c1", &held, None, Some(MOVED), false);
    ledger.observe(
        &agora_protocol::v1::event::Body::AgentSessionReported(
            agora_protocol::v1::AgentSessionReported {
                agent_id: id.as_str().into(),
                session_id: held.clone(),
            },
        ),
        9,
    );
    ledger.set_moved(id.as_str(), Some((MOVED, &held)), 9);
    std::fs::remove_file(&moved_file).unwrap();
    let third = Mutex::new(third);
    moved_tick(&fresh, &third, &ledger, &audit, 100_000);
    assert_eq!(moved_of(&third.into_inner().unwrap(), &id3), None);
    assert_eq!(ledger.get(id.as_str()).unwrap().moved_of_held(), None);
}

/// t-12337 (agent-249's M1'): the reader that saw a moved file and the tool then removing it. The move is dropped once, from the node
/// and the ledger, with no audit line again and nothing that flips back on the next steps.
#[test]
fn a_moved_file_the_tool_removes_is_let_go_once_by_the_reader_that_saw_it() {
    use agora_node::moved_sessions::{moved_tick, MoveAudit};
    use agora_node::usage_files::UsageWatcher;
    let Some(e) = Env::new("moved-pruned") else {
        return;
    };
    e.conversation(HELD);
    let mut sup = e.supervisor_choosing(Tool::Runs);
    let id = e.resumed(&mut sup, HELD, None, false);
    let first = e.wait_for(&mut sup, 1);
    let (_, held) = forked(&first[0], "R");
    let worktree = e.root.join("worktrees").join("a1");
    let data = e.root.join("node-data");
    let ledger = ledger_holding(&data, &id, &held);
    let moved_file = write_moved(&e, &held, &worktree);
    let audit = MoveAudit::new(data.clone(), Arc::new(Mutex::new(())));
    let target = moved_target(&id, &held, &worktree);
    let mut watcher = UsageWatcher::new(Some(e.account.clone()));
    poll(&mut watcher, &target, 0, 4);
    let sup = Mutex::new(sup);
    assert_eq!(moved_tick(&watcher, &sup, &ledger, &audit, 10_000).len(), 1);
    std::fs::remove_file(&moved_file).unwrap();
    for n in 4..9 {
        poll(&mut watcher, &target, n, n + 1);
        assert!(
            moved_tick(&watcher, &sup, &ledger, &audit, n * 10_000).is_empty(),
            "step {n}"
        );
        assert_eq!(moved_of(&sup.lock().unwrap(), &id), None, "step {n}");
        assert_eq!(
            ledger.get(id.as_str()).unwrap().moved_of_held(),
            None,
            "step {n}"
        );
    }
    assert_eq!(audit_lines(&data), 1, "one audit line, never one per step");
    sup.into_inner().unwrap().stop(&id).unwrap();
}
