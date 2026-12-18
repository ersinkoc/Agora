//! ADR-0118 Amendment D (option 1): a kind with `[resume] fork_args` is resumed under a new id the node chooses, forked from the
//! one it held, so the id the node holds is the one the program continues under. A session the program never wrote (no turn was
//! taken under it) is resumed from the id it was forked from, never started from nothing. The "tool" is a shell one-liner (never a
//! real agent) that logs its arguments; a "turn" is the conversation file it writes under the id it was given.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_adapters::Manifest;
use agora_core::{AgentId, NodeId};
use agora_node::accounts::AccountStore;
use agora_node::supervisor::{
    ForkLaunch, HookReport, NodeLimits, RestartPolicy, Restore, StartRequest, Supervisor,
    SupervisorConfig,
};
use agora_node::terminal::TerminalOptions;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HELD: &str = "11111111-2222-4333-8444-555555555555";
const FORK: [&str; 3] = ["--fork-session", "--session-id", "{new_session_id}"];
const CARRY_ON: &str = "carry on";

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
    fn new(name: &str) -> Self {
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
        Self {
            root,
            repo,
            store,
            account,
        }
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
        let log = self.log().to_string_lossy().into_owned();
        let projects = self.account.join("projects").join("x");
        let projects = projects.to_string_lossy();
        let then = match tool {
            Tool::Runs => "exec sleep 30".to_string(),
            Tool::FailsUnspoken => "exit 3".to_string(),
            Tool::FailsLater => "sleep 1.5; exit 3".to_string(),
            // The id it continues under is the last of its fork arguments.
            Tool::FailsAfterATurn => {
                format!("mkdir -p '{projects}'; touch '{projects}/'\"$4\".jsonl; exit 3")
            }
        };
        let argv = |tag: &str, tail: &[&str]| {
            let mut a = vec![
                "/bin/sh".to_string(),
                "-c".into(),
                format!("echo \"{tag} $*\" >> '{log}'; {then}"),
                "sh".into(),
            ];
            a.extend(tail.iter().map(|s| s.to_string()));
            serde_json::to_string(&a).unwrap()
        };
        let fork_args = if fork {
            format!("fork_args = {}\n", serde_json::to_string(&FORK).unwrap())
        } else {
            String::new()
        };
        let launch = serde_json::to_string(&["/bin/sh", "-c", "exit 1"]).unwrap();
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
             [accounts]\nconfig_dir_env = \"FK_HOME\"\n{sessions}{hooks}",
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
        let at = Instant::now();
        let id = sup
            .start(
                &StartRequest {
                    kind: "k".into(),
                    checkout: self.repo.clone(),
                    worktree_root: self.root.join("worktrees"),
                    name: "a1".into(),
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
            folder: self.root.join("worktrees").join("a1"),
            directory: false,
            branch: "agent/a1".into(),
            session: Some(session.into()),
            carry_on,
            private_config: None,
            fork_of: fork_of.map(str::to_string),
        })
        .unwrap();
        let _ = std::fs::remove_file(self.log());
        sup.resume(&id, at).unwrap();
        id
    }

    /// Ticks until `n` launches were logged (or a while passed), and returns them.
    fn wait_for(&self, sup: &mut Supervisor, n: usize) -> Vec<String> {
        let end = Instant::now() + Duration::from_secs(10);
        while self.launches().len() < n && Instant::now() < end {
            sup.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(15));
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
    let e = Env::new("resume");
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
    let e = Env::new("carry");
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
    let e = Env::new("unspoken");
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
    let e = Env::new("chain");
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
    let e = Env::new("restored");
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
    let e = Env::new("plain");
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
    let e = Env::new("no-fresh");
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
    let e = Env::new("picked");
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
    let e = Env::new("own");
    e.conversation(HELD);
    let mut sup = e.supervisor(Tool::FailsLater, false, true);
    // Restored with a pair naming the held id twice (a ledger from elsewhere): no pair, so nothing ever resumes "from" it.
    let id = e.resumed(&mut sup, HELD, Some(HELD), false);
    assert_eq!(fork_of(&sup, &id), None);
    sup.stop(&id).unwrap();
}

#[test]
fn a_program_that_reports_another_id_leaves_the_fork_behind() {
    let e = Env::new("other");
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
    let e = Env::new("unrecorded");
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
    let e = Env::new("told");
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
    let e = Env::new("told-plain");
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
    let e = Env::new("recovered");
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
    let e = Env::new("bound");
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
