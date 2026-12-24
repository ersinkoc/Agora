//! ADR-0122 for adapter kinds (M8.4): a kind started through an adapter whose `[skills]` names a variable (opencode's
//! `OPENCODE_CONFIG_DIR`) gets the owner's shared skills as that variable set to the agent's skills folder in the node's data folder.
//! A start and a resume give them anew (the shared hook); a restart after a crash keeps what was given (the restart hook prunes and
//! writes the folder again, then the kept folder is used), never asking the shared hook again. Confined, the agent reads the folder and
//! cannot write it. A launch given no skill gets no variable.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "agent_temps/mod.rs"]
mod agent_temps;
#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "private_home/mod.rs"]
mod private_home;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use agora_adapters::manifest::SkillsLayout;
use agora_adapters::Manifest;
use agora_core::{AgentId, NodeId};
use agora_node::sandbox::{Level, SandboxPolicy};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, SharedGiven, StartRequest, Supervisor, SupervisorConfig,
    SupervisorEvent,
};
use agora_node::terminal::TerminalOptions;
use agora_protocol::v1::{SkillDef, SkillFile};

/// Removes a test's folder, and first the private temp folders of the confined agents it started there (before, every run left
/// `agora-agent-*` folders in the temp folder).
fn remove_all(dir: impl AsRef<std::path::Path>) {
    agent_temps::remove_below(dir.as_ref());
    let _ = std::fs::remove_dir_all(dir);
}

fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A home with no configuration of the real person's.
fn home() -> &'static PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        // First, so rustup keeps the real toolchains and old home folders are removed.
        private_home::init();
        // Under the target folder, never under `/tmp`: the sandbox opens `/tmp`, so a folder there would be writable by the agent.
        let h = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("adskills-home-{}", std::process::id()));
        remove_all(&h);
        std::fs::create_dir_all(&h).unwrap();
        std::env::set_var("HOME", &h);
        for v in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM", "XDG_CONFIG_HOME"] {
            std::env::remove_var(v);
        }
        std::env::set_var("GIT_CEILING_DIRECTORIES", env!("CARGO_TARGET_TMPDIR"));
        h
    })
}

fn git(dir: &Path, args: &[&str]) {
    assert!(Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@e")
        .status()
        .unwrap()
        .success());
}

/// What the agent records at each launch, one line each, in `seen` in its worktree: the variable, the skill's file through it, and
/// whether a file can be made in the folder. Then the fake adapter runs.
const RECORD: &str = "printf '%s\\n' \"${OPENCODE_CONFIG_DIR-unset}\" >> seen; \
     (cat \"$OPENCODE_CONFIG_DIR/skills/review/SKILL.md\" 2>/dev/null || echo unreadable) >> seen; \
     (touch \"$OPENCODE_CONFIG_DIR/opencode.json\" 2>/dev/null && echo writable || echo read-only) >> seen; \
     exec \"$0\" --adapter";

/// t-4539: the same for WrongStack's variable, which names the `skills/` folder below the node's folder (`<value>/<name>/SKILL.md`).
const RECORD_WS: &str = "printf '%s\\n' \"${WRONGSTACK_SKILLS_DIRS-unset}\" >> seen; \
     (cat \"$WRONGSTACK_SKILLS_DIRS/review/SKILL.md\" 2>/dev/null || echo unreadable) >> seen; \
     (touch \"$WRONGSTACK_SKILLS_DIRS/x\" 2>/dev/null && echo writable || echo read-only) >> seen; \
     exec \"$0\" --adapter";

/// The kind a rig's supervisor registers: opencode's variable (the node's folder itself) or WrongStack's (its `skills/` folder).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Var {
    Opencode,
    WrongStack,
}

/// The calls the node made to the shared hooks.
#[derive(Default)]
struct Calls {
    given: AtomicUsize,
    restarts: Mutex<Vec<Option<SkillsLayout>>>,
}

struct Rig {
    dir: PathBuf,
    repo: PathBuf,
    confined: bool,
    var: Var,
}

impl Rig {
    fn new(name: &str) -> Self {
        home();
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("adskills-{}-{name}", std::process::id()));
        remove_all(&dir);
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let confined = agora_platform::sandbox_supported();
        if !confined {
            eprintln!("no confinement on this machine: the folder's read-only check is skipped");
        }
        Self {
            dir,
            repo,
            confined,
            var: Var::Opencode,
        }
    }

    fn with(mut self, var: Var) -> Self {
        self.var = var;
        self
    }

    fn data(&self) -> PathBuf {
        self.dir.join("data")
    }

    /// The node's skills folder of `agent`, as `SharedItems::skills_dir` names it.
    fn skills_dir(data: &Path, agent: &AgentId) -> PathBuf {
        data.join("skills").join(agent.as_str())
    }

    /// A supervisor with one adapter kind, `oc`, that takes skills through `OPENCODE_CONFIG_DIR`, confined where the machine can,
    /// whose shared hook gives the skill `review` when `give` says so.
    fn supervisor(&self, give: bool, calls: &Arc<Calls>) -> Supervisor {
        let fake = fake_agent_bin::path_buf();
        let (record, var, engine) = match self.var {
            Var::Opencode => (RECORD, "OPENCODE_CONFIG_DIR", 17),
            Var::WrongStack => (RECORD_WS, "WRONGSTACK_SKILLS_DIRS", 24),
        };
        let manifest = Manifest::parse(&format!(
            "kind = \"oc\"\ndisplay_name = \"OC\"\nversion = \"1\"\nmin_engine = {engine}\n\
             [adapter]\ncommand = [\"/bin/sh\", \"-c\", {record:?}, {:?}]\n\
             [skills]\nlayout = \"skills_folder\"\nenv = \"{var}\"\n",
            fake.to_str().unwrap()
        ))
        .unwrap();
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("node-1"),
            restart: RestartPolicy {
                max_restarts: 3,
                base_delay: Duration::from_millis(200),
                max_delay: Duration::from_millis(200),
            },
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(manifest);
        sup.set_sandbox(SandboxPolicy {
            level: if self.confined {
                Level::Worktree
            } else {
                Level::Off
            },
            read: vec![fake],
            protect: vec![self.data()],
            data_dir: Some(self.data()),
            ..Default::default()
        });
        let (data, for_given) = (self.data(), Arc::clone(calls));
        sup.set_shared_hook(Box::new(move |id, _, _, servers, layout| {
            assert!(!servers, "an adapter kind takes no shared server");
            assert_eq!(
                layout.as_ref().map(|s| s.layout),
                Some(SkillsLayout::SkillsFolder)
            );
            assert!(
                layout.as_ref().is_some_and(|s| s.loads),
                "only Codex's plugin cache is probed"
            );
            let n = for_given.given.fetch_add(1, Ordering::SeqCst) + 1;
            let dir = Self::skills_dir(&data, id);
            let skills = if give {
                let skill = SkillDef {
                    files: vec![SkillFile {
                        path: "SKILL.md".into(),
                        content: format!("given {n}\n").into_bytes(),
                    }],
                    ..Default::default()
                };
                vec![("review".to_string(), skill)]
            } else {
                Vec::new()
            };
            if !skills.is_empty() {
                agora_node::shared_items::write_skills(&dir, SkillsLayout::SkillsFolder, &skills)
                    .unwrap();
            }
            Some(SharedGiven {
                servers_file: PathBuf::new(),
                servers: Vec::new(),
                skills_dir: dir,
                skills,
            })
        }));
        let data = self.data();
        sup.set_kept_shared_hook(Box::new(move |id, _| {
            (PathBuf::new(), Self::skills_dir(&data, id))
        }));
        let for_restart = Arc::clone(calls);
        sup.set_restart_shared_hook(Box::new(move |_, _, _, layout| {
            for_restart.restarts.lock().unwrap().push(layout);
        }));
        sup
    }

    fn request(&self, name: &str) -> StartRequest {
        StartRequest {
            kind: "oc".into(),
            checkout: self.repo.clone(),
            worktree_root: self.dir.join("worktrees"),
            name: name.into(),
            base: None,
        }
    }

    /// The lines agent `name` recorded, waiting for `lines` of them.
    fn seen(&self, sup: &mut Supervisor, name: &str, lines: usize) -> Vec<String> {
        let file = self.dir.join("worktrees").join(name).join("seen");
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            let got: Vec<String> = text.lines().map(str::to_string).collect();
            if got.len() >= lines || Instant::now() >= end {
                assert_eq!(got.len(), lines, "{text:?}");
                return got;
            }
            sup.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// One launch's three lines as expected for a launch given the skill as `given N`: the variable names the folder, or for WrongStack
    /// its `skills/` folder.
    fn launch(&self, dir: &Path, n: usize) -> Vec<String> {
        let named = match self.var {
            Var::Opencode => dir.to_path_buf(),
            Var::WrongStack => dir.join("skills"),
        };
        vec![
            named.to_str().unwrap().to_string(),
            format!("given {n}"),
            if self.confined {
                "read-only"
            } else {
                "writable"
            }
            .to_string(),
        ]
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        remove_all(&self.dir);
    }
}

/// Ticks until `want` holds of what the tick reported, for at most 15 s.
fn tick_until(sup: &mut Supervisor, mut want: impl FnMut(&[SupervisorEvent]) -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let events = sup.tick(Instant::now());
        if want(&events) {
            return;
        }
        assert!(Instant::now() < end, "timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_adapter_agent_gets_its_skills_at_a_start_keeps_them_through_a_restart_and_gets_them_anew_at_a_resume(
) {
    let _serial = serial();
    let rig = Rig::new("fresh");
    let calls = Arc::new(Calls::default());
    let mut sup = rig.supervisor(true, &calls);
    let id = sup.start(&rig.request("one"), Instant::now()).unwrap();
    let dir = Rig::skills_dir(&rig.data(), &id);
    // A start: given anew, the variable names the node's folder, and a confined agent reads it and cannot write it.
    let first = rig.seen(&mut sup, "one", 3);
    assert_eq!(first, rig.launch(&dir, 1));
    assert_eq!(calls.given.load(Ordering::SeqCst), 1);
    assert!(calls.restarts.lock().unwrap().is_empty());
    // A crash: the restart keeps what was given (the restart hook ran with the layout first); the shared hook is not asked again.
    let _ = sup.adapter_prompt(&id, "crash", false);
    tick_until(&mut sup, |e| {
        e.iter()
            .any(|e| matches!(e, SupervisorEvent::AdapterCrashed { .. }))
    });
    let restarted = rig.seen(&mut sup, "one", 6);
    assert_eq!(restarted[3..], rig.launch(&dir, 1)[..]);
    assert_eq!(calls.given.load(Ordering::SeqCst), 1);
    assert_eq!(
        *calls.restarts.lock().unwrap(),
        [Some(SkillsLayout::SkillsFolder)]
    );
    // A stop and a resume: a resume is a launch, so they are given anew.
    sup.stop(&id).unwrap();
    sup.resume(&id, Instant::now()).unwrap();
    let resumed = rig.seen(&mut sup, "one", 9);
    assert_eq!(resumed[6..], rig.launch(&dir, 2)[..]);
    assert_eq!(calls.given.load(Ordering::SeqCst), 2);
    sup.stop(&id).unwrap();
}

#[test]
fn an_adapter_agent_given_no_skill_gets_no_variable_at_a_start_or_a_restart() {
    let _serial = serial();
    let rig = Rig::new("none");
    let calls = Arc::new(Calls::default());
    let mut sup = rig.supervisor(false, &calls);
    let id = sup.start(&rig.request("one"), Instant::now()).unwrap();
    let unset = ["unset", "unreadable", "read-only"].map(str::to_string);
    assert_eq!(rig.seen(&mut sup, "one", 3), unset);
    let _ = sup.adapter_prompt(&id, "crash", false);
    tick_until(&mut sup, |e| {
        e.iter()
            .any(|e| matches!(e, SupervisorEvent::AdapterCrashed { .. }))
    });
    assert_eq!(rig.seen(&mut sup, "one", 6)[3..], unset[..]);
    sup.stop(&id).unwrap();
}

/// t-4539 (M8.4): WrongStack's structured kind takes its skills through `WRONGSTACK_SKILLS_DIRS`, which names the `skills/` folder below
/// the node's folder; a restart keeps it, and a confined agent reads it and cannot write it.
#[test]
fn a_wrongstack_adapter_agent_gets_its_skills_folder_below_the_nodes_folder() {
    let _serial = serial();
    let rig = Rig::new("ws").with(Var::WrongStack);
    let calls = Arc::new(Calls::default());
    let mut sup = rig.supervisor(true, &calls);
    let id = sup.start(&rig.request("one"), Instant::now()).unwrap();
    let dir = Rig::skills_dir(&rig.data(), &id);
    assert_eq!(rig.seen(&mut sup, "one", 3), rig.launch(&dir, 1));
    let _ = sup.adapter_prompt(&id, "crash", false);
    tick_until(&mut sup, |e| {
        e.iter()
            .any(|e| matches!(e, SupervisorEvent::AdapterCrashed { .. }))
    });
    assert_eq!(rig.seen(&mut sup, "one", 6)[3..], rig.launch(&dir, 1)[..]);
    sup.stop(&id).unwrap();
}
