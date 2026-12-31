//! ADR-0084 (issue #546, second half): a confined agent gets its login from a secret the node holds. Real spawns of a real shell as
//! the "agent" (it dumps its own environment), a real store of owner-only files, the real policy parser. No accounts, tokens or
//! real coding agents: the "secrets" are made-up strings.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
#[path = "private_home/mod.rs"]
mod private_home;
#[path = "short_socket/mod.rs"]
mod short_socket;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use agora_adapters::Manifest;
use agora_core::{AgentId, NodeId};
use agora_node::credentials::{Credentials, Secret, SecretStore};
use agora_node::daemon::read_policy;
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, Restore, StartRequest, Supervisor, SupervisorConfig, SupervisorError,
};
use agora_node::terminal::TerminalOptions;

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

/// A kind that dumps its environment and what it can read of the secrets folder into its working folder, then waits.
fn manifest(kind: &str, declares: &[&str], secrets: &Path) -> Manifest {
    let script = format!(
        "env > probe.tmp && mv probe.tmp probe.txt; \
         tr '\\0' ' ' < /proc/$$/cmdline > cmdline.txt 2>/dev/null; \
         cat {}/* > read.tmp 2> read.err; rc=$?; \
         echo $rc > read.rc.tmp; mv read.rc.tmp read.rc; mv read.tmp read.txt; sleep 60",
        secrets.display()
    );
    let launch = serde_json::to_string(&["/bin/sh", "-c", &script]).unwrap();
    let names = serde_json::to_string(declares).unwrap();
    Manifest::parse(&format!(
        "kind = \"{kind}\"\ndisplay_name = \"{kind}\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = {launch}\n[accounts]\ncredential_env = {names}\n"
    ))
    .unwrap()
}

struct Setup {
    root: PathBuf,
    repo: PathBuf,
}

impl Setup {
    /// Under the target folder, not `/tmp`: a confined node refuses to start where agents may write (ADR-0082).
    fn new(name: &str) -> Self {
        private_home::init();
        let mut base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        // A target folder given as `../x` keeps its `..` here, and the policy takes no path with one: the grants of these tests would
        // be dropped, and the starts they refuse allowed.
        if cfg!(unix) {
            base = std::fs::canonicalize(base).unwrap();
        }
        let root = base.join(format!("cred-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        Self { root, repo }
    }

    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    fn store(&self) -> SecretStore {
        SecretStore::in_data(&self.data())
    }

    fn put(&self, name: &str, value: &str) {
        self.store()
            .set(name, &Secret::new(value).unwrap())
            .unwrap();
    }

    /// A supervisor as the node builds it: the policy file's sandbox and credentials lines, the kinds, the store.
    fn supervisor(&self, policy: &str, kinds: &[(&str, &[&str])]) -> Supervisor {
        std::fs::write(self.data().join("policy"), policy).unwrap();
        let p = read_policy(&self.data().join("policy"));
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("node-cred"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        let mut sandbox = p.sandbox;
        sandbox.settings_mut().protect = vec![self.root.clone()];
        sup.set_sandbox(sandbox);
        sup.set_credentials(Credentials::new(self.store(), p.credentials));
        for (kind, names) in kinds {
            sup.register(manifest(kind, names, self.store().dir()));
        }
        sup
    }

    fn request(&self, kind: &str, name: &str) -> StartRequest {
        StartRequest {
            kind: kind.into(),
            checkout: self.repo.clone(),
            worktree_root: self.root.join("worktrees"),
            name: name.into(),
            base: None,
        }
    }

    fn worktree(&self, name: &str) -> PathBuf {
        self.root.join("worktrees").join(name)
    }

    /// The environment the agent in `name` dumped, as lines.
    fn probe(&self, name: &str) -> Vec<String> {
        let file = self.worktree(name).join("probe.txt");
        let end = Instant::now() + Duration::from_secs(15);
        while !file.exists() {
            assert!(Instant::now() < end, "the agent never reported");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::read_to_string(file)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn read(&self, name: &str, file: &str) -> String {
        let p = self.worktree(name).join(file);
        let end = Instant::now() + Duration::from_secs(15);
        while !p.exists() {
            assert!(Instant::now() < end, "no {file}");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::read_to_string(p).unwrap()
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        // The private temp folder of each agent that started here (removed with its worktree, which these tests never remove).
        for e in std::fs::read_dir(self.root.join("worktrees"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if let Some(temp) = agora_node::sandbox::agent_temp(&e.path()) {
                let _ = std::fs::remove_dir_all(temp);
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn has(env: &[String], line: &str) -> bool {
    env.iter().any(|l| l == line)
}

fn names(env: &[String], name: &str) -> bool {
    env.iter().any(|l| l.starts_with(&format!("{name}=")))
}

/// A canary belongs to one test process, supplied before its threads start. Other cases never see its writes or its end.
fn in_credential_child(name: &str, vars: &[(&str, &str)]) -> bool {
    const ROLE: &str = "AGORA_CREDENTIAL_TEST_CASE";
    if std::env::var(ROLE).as_deref() == Ok(name) {
        for &(key, value) in vars {
            assert_eq!(
                std::env::var_os(key),
                Some(value.into()),
                "the child got its canary {key}"
            );
        }
        return false;
    }
    let before: Vec<_> = vars
        .iter()
        .map(|(key, _)| (*key, std::env::var_os(key)))
        .collect();
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env(ROLE, name)
        .envs(vars.iter().copied())
        .output()
        .unwrap();
    for (key, value) in before {
        assert_eq!(
            std::env::var_os(key),
            value,
            "a credential child changed its parent's {key}"
        );
    }
    assert!(
        out.status.success()
            && String::from_utf8_lossy(&out.stdout)
                .lines()
                .any(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;")),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    true
}

#[test]
fn a_kind_gets_its_listed_secret_and_no_other_kind_does() {
    let s = Setup::new("kinds");
    s.put("CRA_TOKEN", "stored-value-a");
    s.put("CRB_TOKEN", "stored-value-b");
    // The node's own environment carries the OTHER kind's token and one that no manifest names.
    std::env::set_var("CRB_TOKEN", "node-env-b");
    std::env::set_var("CR_KEEP_ME", "kept");
    let mut sup = s.supervisor(
        "credentials.cra = CRA_TOKEN\n",
        &[("cra", &["CRA_TOKEN"]), ("crb", &["CRB_TOKEN"])],
    );
    let now = Instant::now();
    sup.start(&s.request("cra", "a1"), now).unwrap();
    // Kind b stands for a helper of another kind (ADR-0057): it starts through the same path as its own kind.
    sup.start(&s.request("crb", "b1"), now).unwrap();
    let a = s.probe("a1");
    let b = s.probe("b1");
    assert!(has(&a, "CRA_TOKEN=stored-value-a"));
    // Scrub: B's declared name is not inherited by A, though the node's environment has it.
    assert!(!names(&a, "CRB_TOKEN"), "{a:?}");
    // Not a credential name of any kind: untouched.
    assert!(has(&a, "CR_KEEP_ME=kept"));
    // Kind b has no policy line: neither the stored secret of A nor its own name (node environment) reaches it.
    assert!(!names(&b, "CRA_TOKEN"), "{b:?}");
    assert!(!names(&b, "CRB_TOKEN"), "{b:?}");
    assert!(has(&b, "CR_KEEP_ME=kept"));
    // The value is in the environment only: not in the command line.
    if let Ok(cmdline) = std::fs::read_to_string(s.worktree("a1").join("cmdline.txt")) {
        assert!(!cmdline.contains("stored-value-a"));
    }
    for id in sup
        .list()
        .iter()
        .map(|a| a.id.clone())
        .collect::<Vec<AgentId>>()
    {
        sup.stop(&id).unwrap();
    }
}

#[test]
fn the_nodes_environment_is_the_fallback_for_the_kinds_own_listed_name() {
    let s = Setup::new("fallback");
    std::env::set_var("CRF_TOKEN", "from-node-env");
    let mut sup = s.supervisor("credentials.crf = CRF_TOKEN\n", &[("crf", &["CRF_TOKEN"])]);
    sup.start(&s.request("crf", "f1"), Instant::now()).unwrap();
    assert!(has(&s.probe("f1"), "CRF_TOKEN=from-node-env"));
    // A stored secret wins over the environment.
    s.put("CRF_TOKEN", "stored-wins");
    sup.start(&s.request("crf", "f2"), Instant::now()).unwrap();
    assert!(has(&s.probe("f2"), "CRF_TOKEN=stored-wins"));
    // Negative control: without the policy line the kind gets nothing, from either source.
    let mut sup2 = s.supervisor("", &[("crf", &["CRF_TOKEN"])]);
    sup2.start(&s.request("crf", "f3"), Instant::now()).unwrap();
    assert!(!names(&s.probe("f3"), "CRF_TOKEN"));
}

#[test]
fn a_malformed_policy_line_passes_nothing() {
    let s = Setup::new("malformed");
    s.put("CRM_TOKEN", "stored-m");
    std::env::set_var("CRM_TOKEN", "env-m");
    for (i, line) in [
        "credentials.crm = CRM_TOKEN, X=1",
        "credentials.crm = CRM_TOKEN, *",
        "credentials.crm = 1BAD",
        "credentials.crm = ",
        "credentials.crm = CRM_TOKEN, crm_token",
    ]
    .iter()
    .enumerate()
    {
        let mut sup = s.supervisor(&format!("{line}\n"), &[("crm", &["CRM_TOKEN"])]);
        let name = format!("m{i}");
        sup.start(&s.request("crm", &name), Instant::now()).unwrap();
        let env = s.probe(&name);
        assert!(!names(&env, "CRM_TOKEN"), "{line}: {env:?}");
        assert!(!env
            .iter()
            .any(|l| l.contains("stored-m") || l.contains("env-m")));
    }
    // Positive control: the well-formed line passes it.
    let mut sup = s.supervisor("credentials.crm = CRM_TOKEN\n", &[("crm", &["CRM_TOKEN"])]);
    sup.start(&s.request("crm", "ok"), Instant::now()).unwrap();
    assert!(has(&s.probe("ok"), "CRM_TOKEN=stored-m"));
}

#[test]
fn a_listed_name_the_manifest_does_not_declare_is_not_passed() {
    let s = Setup::new("undeclared");
    s.put("CRU_OTHER", "undeclared-value");
    let mut sup = s.supervisor("credentials.cru = CRU_OTHER\n", &[("cru", &["CRU_TOKEN"])]);
    sup.start(&s.request("cru", "u1"), Instant::now()).unwrap();
    assert!(!names(&s.probe("u1"), "CRU_OTHER"));
}

#[test]
fn a_resumed_agent_gets_its_secret_again() {
    let s = Setup::new("resume");
    s.put("CRR_TOKEN", "resume-me");
    let policy = "credentials.crr = CRR_TOKEN\n";
    let kinds: &[(&str, &[&str])] = &[("crr", &["CRR_TOKEN"])];
    let mut sup = s.supervisor(policy, kinds);
    let id = sup.start(&s.request("crr", "r1"), Instant::now()).unwrap();
    assert!(has(&s.probe("r1"), "CRR_TOKEN=resume-me"));
    let project = agora_node::git::discover_checkout(&s.repo).unwrap().project;
    sup.stop(&id).unwrap();
    drop(sup);
    // The node restarted: a new supervisor, the agent restored from the ledger, then resumed (ADR-0060).
    std::fs::remove_file(s.worktree("r1").join("probe.txt")).unwrap();
    let mut sup = s.supervisor(policy, kinds);
    sup.restore(Restore {
        account: None,
        picked: false,
        id: id.clone(),
        kind: "crr".into(),
        project,
        folder: s.worktree("r1"),
        directory: false,
        branch: "agent/r1".into(),
        session: None,
        carry_on: false,
        private_config: None,
        fork_of: None,
        moved: None,
    })
    .unwrap();
    sup.resume(&id, Instant::now()).unwrap();
    assert!(has(&s.probe("r1"), "CRR_TOKEN=resume-me"));
    // And a resume under a policy that no longer lists it passes nothing.
    sup.stop(&id).unwrap();
    std::fs::remove_file(s.worktree("r1").join("probe.txt")).unwrap();
    let mut sup = s.supervisor("", kinds);
    let project = agora_node::git::discover_checkout(&s.repo).unwrap().project;
    sup.restore(Restore {
        account: None,
        picked: false,
        id: id.clone(),
        kind: "crr".into(),
        project,
        folder: s.worktree("r1"),
        directory: false,
        branch: "agent/r1".into(),
        session: None,
        carry_on: false,
        private_config: None,
        fork_of: None,
        moved: None,
    })
    .unwrap();
    sup.resume(&id, Instant::now()).unwrap();
    assert!(!names(&s.probe("r1"), "CRR_TOKEN"));
    sup.stop(&id).unwrap();
}

/// Landlock (Linux) or Seatbelt (macOS): a confined agent gets its own secret and cannot read the folder the secrets are in.
/// ADR-0162 (b): a kind that reads `name` from the descriptor its variable `var` names (`[accounts] credential_fd_env`). It dumps its
/// environment, then what it read from that descriptor (`fd.txt`), and waits.
fn fd_manifest(kind: &str, name: &str, var: &str) -> Manifest {
    let script = format!(
        "env > probe.tmp && mv probe.tmp probe.txt; \
         cat \"/dev/fd/${var}\" > fd.tmp 2> fd.err; mv fd.tmp fd.txt; sleep 60"
    );
    let launch = serde_json::to_string(&["/bin/sh", "-c", &script]).unwrap();
    Manifest::parse(&format!(
        "kind = \"{kind}\"\ndisplay_name = \"{kind}\"\nversion = \"1\"\nmin_engine = 25\n[process]\nlaunch = {launch}\n\
         [accounts]\ncredential_env = [\"{name}\"]\ncredential_fd_env = {{ {name} = \"{var}\" }}\n"
    ))
    .unwrap()
}

/// t-5405: every descriptor below 10 held open, so the pipe a start makes next has a number of two digits, as it has whenever many
/// descriptors are open (tests run side by side, a busy node). The agent must read such a number too; dash, Ubuntu's `/bin/sh`, takes
/// only one digit in `<&N`. Each open takes the lowest free number, so once one returns 10 or more, none below it is free.
fn hold_single_digit_descriptors() -> Vec<std::fs::File> {
    use std::os::fd::AsRawFd;
    let mut held = Vec::new();
    loop {
        let file = std::fs::File::open("/dev/null").unwrap();
        let fd = file.as_raw_fd();
        held.push(file);
        if fd >= 10 {
            return held;
        }
    }
}

/// ADR-0162 (b): the login reaches the agent on a pipe; its own name is in the agent's environment nowhere, not even from what the
/// node inherited, and the descriptor's variable holds a number only.
fn assert_login_on_a_descriptor(s: &Setup, policy: &str, name: &str) {
    assert_eq!(std::env::var_os("CRD_KEY"), Some("node-env-value".into()));
    let mut sup = s.supervisor(policy, &[]);
    sup.register(fd_manifest("crd", "CRD_KEY", "CRD_KEY_FD"));
    let low = hold_single_digit_descriptors();
    sup.start(&s.request("crd", name), Instant::now()).unwrap();
    drop(low);
    let env = s.probe(name);
    assert!(!names(&env, "CRD_KEY"), "{env:?}");
    let fd = env
        .iter()
        .find_map(|l| l.strip_prefix("CRD_KEY_FD="))
        .unwrap_or_else(|| panic!("no descriptor variable: {env:?}"));
    assert!(
        fd.parse::<u32>().is_ok_and(|n| n >= 3),
        "not a descriptor number: {fd}"
    );
    assert!(env.iter().all(|l| !l.contains("fd-value")), "{env:?}");
    assert_eq!(s.read(name, "fd.txt"), "fd-value");
    for id in sup
        .list()
        .iter()
        .map(|a| a.id.clone())
        .collect::<Vec<AgentId>>()
    {
        sup.stop(&id).unwrap();
    }
}

#[test]
fn a_kind_that_reads_its_login_from_a_descriptor_gets_it_on_a_pipe() {
    if in_credential_child(
        "a_kind_that_reads_its_login_from_a_descriptor_gets_it_on_a_pipe",
        &[("CRD_KEY", "node-env-value")],
    ) {
        return;
    }
    let s = Setup::new("fd");
    s.put("CRD_KEY", "fd-value");
    assert_login_on_a_descriptor(&s, "credentials.crd = CRD_KEY\n", "d1");
}

#[test]
fn a_confined_kind_that_reads_its_login_from_a_descriptor_gets_it_on_a_pipe() {
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: no confinement here");
        return;
    }
    if in_credential_child(
        "a_confined_kind_that_reads_its_login_from_a_descriptor_gets_it_on_a_pipe",
        &[("CRD_KEY", "node-env-value")],
    ) {
        return;
    }
    let s = Setup::new("fd-confined");
    s.put("CRD_KEY", "fd-value");
    assert_login_on_a_descriptor(&s, "sandbox = worktree\ncredentials.crd = CRD_KEY\n", "d2");
}

/// t-6741 (engine 44): a kind that reads two logins from descriptors, both listed for it. A start passes one descriptor: the kind's
/// `credential_fd_first`, else the first in its own `credential_env` order, whatever the order the policy lists them in, goes on the
/// pipe; the other is set nowhere (neither its name nor its descriptor's variable), so the tool gets one login and none in its
/// environment.
#[test]
fn of_two_logins_on_descriptors_both_listed_one_goes_on_the_pipe_and_the_other_nowhere() {
    if in_credential_child(
        "of_two_logins_on_descriptors_both_listed_one_goes_on_the_pipe_and_the_other_nowhere",
        &[("CRD_TOKEN", "node-env-token"), ("CRD_KEY", "node-env-key")],
    ) {
        return;
    }
    let s = Setup::new("fd-two");
    s.put("CRD_TOKEN", "token-value");
    s.put("CRD_KEY", "key-value");
    let script = "env > probe.tmp && mv probe.tmp probe.txt; \
         cat \"/dev/fd/${CRD_TOKEN_FD:-${CRD_KEY_FD}}\" > fd.tmp 2> fd.err; mv fd.tmp fd.txt; sleep 60";
    let launch = serde_json::to_string(&["/bin/sh", "-c", script]).unwrap();
    let mut sup = s.supervisor(
        "credentials.crd = CRD_KEY, CRD_TOKEN\ncredentials.crf = CRD_TOKEN, CRD_KEY\n",
        &[],
    );
    sup.register(
        Manifest::parse(&format!(
            "kind = \"crd\"\ndisplay_name = \"crd\"\nversion = \"1\"\nmin_engine = 44\n[process]\nlaunch = {launch}\n\
             [accounts]\ncredential_env = [\"CRD_TOKEN\", \"CRD_KEY\"]\n\
             credential_fd_env = {{ CRD_TOKEN = \"CRD_TOKEN_FD\", CRD_KEY = \"CRD_KEY_FD\" }}\n"
        ))
        .unwrap(),
    );
    sup.start(&s.request("crd", "d5"), Instant::now()).unwrap();
    let env = s.probe("d5");
    for gone in ["CRD_TOKEN", "CRD_KEY", "CRD_KEY_FD"] {
        assert!(!names(&env, gone), "{gone}: {env:?}");
    }
    assert!(names(&env, "CRD_TOKEN_FD"), "{env:?}");
    assert!(env.iter().all(|l| !l.contains("-value")), "{env:?}");
    assert_eq!(s.read("d5", "fd.txt"), "token-value");
    // With the kind's own preference (`credential_fd_first`), that login goes on the pipe whatever the order listed.
    sup.register(
        Manifest::parse(&format!(
            "kind = \"crf\"\ndisplay_name = \"crf\"\nversion = \"1\"\nmin_engine = 44\n[process]\nlaunch = {launch}\n\
             [accounts]\ncredential_env = [\"CRD_TOKEN\", \"CRD_KEY\"]\n\
             credential_fd_env = {{ CRD_TOKEN = \"CRD_TOKEN_FD\", CRD_KEY = \"CRD_KEY_FD\" }}\ncredential_fd_first = \"CRD_KEY\"\n"
        ))
        .unwrap(),
    );
    sup.start(&s.request("crf", "d6"), Instant::now()).unwrap();
    let env = s.probe("d6");
    for gone in ["CRD_TOKEN", "CRD_KEY", "CRD_TOKEN_FD"] {
        assert!(!names(&env, gone), "{gone}: {env:?}");
    }
    assert!(names(&env, "CRD_KEY_FD"), "{env:?}");
    assert!(env.iter().all(|l| !l.contains("-value")), "{env:?}");
    assert_eq!(s.read("d6", "fd.txt"), "key-value");
    for id in sup
        .list()
        .iter()
        .map(|a| a.id.clone())
        .collect::<Vec<AgentId>>()
    {
        sup.stop(&id).unwrap();
    }
}

#[test]
fn a_kind_not_listed_for_its_descriptor_login_gets_neither_the_pipe_nor_the_name() {
    if in_credential_child(
        "a_kind_not_listed_for_its_descriptor_login_gets_neither_the_pipe_nor_the_name",
        &[("CRD_KEY", "node-env-value")],
    ) {
        return;
    }
    let s = Setup::new("fd-unlisted");
    s.put("CRD_KEY", "fd-value");
    let mut sup = s.supervisor("", &[]);
    sup.register(fd_manifest("crd", "CRD_KEY", "CRD_KEY_FD"));
    sup.start(&s.request("crd", "d3"), Instant::now()).unwrap();
    let env = s.probe("d3");
    assert!(!names(&env, "CRD_KEY"), "{env:?}");
    assert!(!names(&env, "CRD_KEY_FD"), "{env:?}");
    for id in sup
        .list()
        .iter()
        .map(|a| a.id.clone())
        .collect::<Vec<AgentId>>()
    {
        sup.stop(&id).unwrap();
    }
}

#[test]
fn a_confined_agent_gets_the_secret_and_cannot_read_the_store() {
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: no confinement here");
        return;
    }
    let s = Setup::new("confined");
    s.put("CRC_TOKEN", "confined-value");
    s.put("CRC_OTHER", "another-secret-the-agent-must-not-read");
    let mut sup = s.supervisor(
        "sandbox = worktree\ncredentials.crc = CRC_TOKEN\n",
        &[("crc", &["CRC_TOKEN"])],
    );
    sup.start(&s.request("crc", "c1"), Instant::now()).unwrap();
    assert!(has(&s.probe("c1"), "CRC_TOKEN=confined-value"));
    // The agent got the value it was given, but could not read the store: the read failed and nothing of it was kept.
    let rc = s.read("c1", "read.rc");
    assert_ne!(
        rc.trim(),
        "0",
        "the confined agent could read the secrets folder"
    );
    let read = s.read("c1", "read.txt");
    assert!(!read.contains("another-secret"), "{read}");
    assert!(!read.contains("confined-value"), "{read}");
    // Negative control: unconfined, the same probe can read it.
    let s2 = Setup::new("unconfined");
    s2.put("CRC_TOKEN", "confined-value");
    let mut sup2 = s2.supervisor("credentials.crc = CRC_TOKEN\n", &[("crc", &["CRC_TOKEN"])]);
    sup2.start(&s2.request("crc", "c2"), Instant::now())
        .unwrap();
    s2.probe("c2");
    assert!(s2.read("c2", "read.txt").contains("confined-value"));
}

/// A grant spelled through a link to the data folder, or one that is the link's own folder above it, reaches the secrets folder as
/// surely as one spelled by its name: the refusal compares where the names lead, not only the names (Landlock resolves links).
#[test]
#[cfg(unix)]
fn a_grant_spelled_through_a_link_to_the_secrets_folder_refuses_the_start() {
    if !agora_platform::sandbox_supported() {
        return;
    }
    let s = Setup::new("reach-link");
    s.put("CRL_TOKEN", "x");
    let link = s.root.join("data-link");
    std::os::unix::fs::symlink(s.data(), &link).unwrap();
    let up = s.root.join("up-link");
    std::os::unix::fs::symlink(&s.root, &up).unwrap();
    for (name, grant) in [("data link", link.clone()), ("root link", up.clone())] {
        let policy = format!(
            "sandbox = worktree\nsandbox.read = {}\ncredentials.crl = CRL_TOKEN\n",
            grant.display()
        );
        let mut sup = s.supervisor(&policy, &[("crl", &["CRL_TOKEN"])]);
        let e = sup
            .start(&s.request("crl", "l1"), Instant::now())
            .unwrap_err();
        assert!(
            matches!(
                e,
                SupervisorError::SandboxRefused(_, _, "secrets_reachable")
            ),
            "{name}: {e:?}"
        );
    }
}

#[test]
fn a_grant_that_reaches_the_secrets_folder_refuses_the_start() {
    if !agora_platform::sandbox_supported() {
        return;
    }
    let s = Setup::new("reach");
    s.put("CRG_TOKEN", "x");
    let policy = format!(
        "sandbox = worktree\nsandbox.read = {}\ncredentials.crg = CRG_TOKEN\n",
        s.data().display()
    );
    let mut sup = s.supervisor(&policy, &[("crg", &["CRG_TOKEN"])]);
    let e = sup
        .start(&s.request("crg", "g1"), Instant::now())
        .unwrap_err();
    assert!(
        matches!(
            e,
            SupervisorError::SandboxRefused(_, _, "secrets_reachable")
        ),
        "{e:?}"
    );
    // A refused start leaves nothing behind: not the agent's private temp folder either (follow-ups, agent-67 2026-12-07).
    let temp = agora_node::sandbox::agent_temp(&s.worktree("g1")).unwrap();
    assert!(!temp.exists(), "a refused start left {}", temp.display());
}

/// A folder of secrets that cannot be listed may hold some, and each is still read by its name: a grant that reaches it is refused as if
/// it did.
#[cfg(unix)]
#[test]
fn a_grant_that_reaches_a_secrets_folder_that_cannot_be_listed_refuses_the_start() {
    use std::os::unix::fs::PermissionsExt;
    if !agora_platform::sandbox_supported() {
        return;
    }
    let s = Setup::new("unlisted");
    s.put("CRU_TOKEN", "x");
    let policy = format!(
        "sandbox = worktree\nsandbox.read = {}\ncredentials.cru = CRU_TOKEN\n",
        s.store().dir().display()
    );
    let mut sup = s.supervisor(&policy, &[("cru", &["CRU_TOKEN"])]);
    let dir = s.store().dir().to_path_buf();
    let mode = |m| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o300);
    // Root lists it all the same.
    let unlisted = std::fs::read_dir(&dir).is_err();
    let readable = s.store().get("CRU_TOKEN").is_some();
    let started = sup.start(&s.request("cru", "u1"), Instant::now());
    mode(0o700);
    if !unlisted {
        return;
    }
    assert!(readable, "the secret is read by its name");
    let e = started.unwrap_err();
    assert!(
        matches!(
            e,
            SupervisorError::SandboxRefused(_, _, "secrets_reachable")
        ),
        "{e:?}"
    );
}

/// The value is nowhere a node writes: not in the event store, the ledger, or any file of the node's data folder but the store itself.
#[test]
fn the_value_is_in_no_file_of_the_node() {
    use agora_node::control::Client;
    use agora_node::daemon::{Node, NodeConfig};
    use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

    let s = Setup::new("nofile");
    let value = "never-written-anywhere-9f3a1c";
    s.put("CRN_TOKEN", value);
    std::fs::write(s.data().join("policy"), "credentials.crn = CRN_TOKEN\n").unwrap();
    std::fs::create_dir_all(s.root.join("manifests")).unwrap();
    let m = manifest("crn", &["CRN_TOKEN"], s.store().dir());
    let launch = serde_json::to_string(&m.process.launch).unwrap();
    std::fs::write(
        s.root.join("manifests/crn.toml"),
        format!(
            "kind = \"crn\"\ndisplay_name = \"crn\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = {launch}\n[accounts]\ncredential_env = [\"CRN_TOKEN\"]\n"
        ),
    )
    .unwrap();
    // #926: the socket's folder fits whatever the checkout's depth, and its control token is out of the agent's reach.
    let sockets = short_socket::SocketDir::new(&s.root, "cred-nofile");
    let node = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-nofile".into(),
        socket: sockets.socket("node.sock"),
        data_dir: s.data(),
        worktree_root: s.root.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(s.root.join("manifests")),
        projects: vec![s.repo.clone()],
        limits: NodeLimits::default(),
    })
    .unwrap();
    let mut c = Client::connect(node.socket().unwrap()).unwrap();
    let started = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "crn".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap();
    let Some(Ok_::AgentStart(started)) = started.result else {
        panic!("not started");
    };
    // The agent really has it ...
    let dir = std::fs::read_dir(s.root.join("worktrees"))
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
    let end = Instant::now() + Duration::from_secs(15);
    while !dir.join("probe.txt").exists() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(20));
    }
    let probe = std::fs::read_to_string(dir.join("probe.txt")).unwrap();
    assert!(probe.contains(&format!("CRN_TOKEN={value}")));
    // ... and nothing the node keeps does. Give the event sink a moment to write.
    std::thread::sleep(Duration::from_millis(500));
    drop(node);
    let mut looked = 0;
    let mut stack = vec![s.data()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p == s.store().dir() {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(bytes) = std::fs::read(&p) {
                looked += 1;
                assert!(
                    !bytes.windows(value.len()).any(|w| w == value.as_bytes()),
                    "the value is in {}",
                    p.display()
                );
            }
        }
    }
    assert!(looked > 1, "the data folder was not searched");
    let _ = started;
}

#[test]
fn the_policy_file_lists_names_per_kind_and_a_bad_line_lists_none() {
    let s = Setup::new("policy");
    let read = |text: &str| {
        std::fs::write(s.data().join("policy"), text).unwrap();
        read_policy(&s.data().join("policy"))
    };
    let p = read(
        "credentials.claude-code = A_TOKEN, B_KEY\ncredentials.codex=OPENAI_API_KEY\n# comment\n",
    );
    assert_eq!(p.credentials["claude-code"], ["A_TOKEN", "B_KEY"]);
    assert_eq!(p.credentials["codex"], ["OPENAI_API_KEY"]);
    assert!(p.problems.is_empty() && p.credentials_malformed.is_empty());
    // A bad line empties that kind only and is remembered for `agora doctor`; the later good line for the same kind wins.
    let p = read("credentials.codex = A=1\ncredentials.claude-code = A_TOKEN\n");
    assert!(!p.credentials.contains_key("codex"));
    assert_eq!(p.credentials_malformed, ["codex"]);
    assert_eq!(p.credentials["claude-code"], ["A_TOKEN"]);
    let p = read("credentials.codex = A=1\ncredentials.codex = OK_NAME\n");
    assert_eq!(p.credentials["codex"], ["OK_NAME"]);
    // A key that names no kind is a problem line (and forbids skipping permissions, as any line the node does not understand).
    let p = read("credentials. = A_TOKEN\ncredentials.Bad_Kind = A_TOKEN\n");
    assert!(p.credentials.is_empty());
    assert_eq!(p.problems.len(), 2);
}

/// The fake agent: this test process's own copy, built once (`crates/agora-fake-agent/support/mod.rs`).
fn fake_agent() -> String {
    fake_agent_bin::path()
}

/// Audit F830: the refusal holds for an adapter (L2/L3) kind too, at its first start and when it is resumed after a secret was stored.
/// The adapter copies what it can read of the store into its folder before it becomes the fake adapter.
#[test]
fn a_grant_that_reaches_the_secrets_folder_refuses_an_adapter_start_and_resume() {
    if !agora_platform::sandbox_supported() {
        return;
    }
    let s = Setup::new("reach-adapter");
    let fake = fake_agent();
    let policy = format!(
        "sandbox = worktree\nsandbox.read = {}, {}\ncredentials.cra = CRA_TOKEN\n",
        s.data().display(),
        Path::new(&fake).parent().unwrap().display()
    );
    std::fs::write(s.data().join("policy"), &policy).unwrap();
    let mut sup = s.supervisor(&policy, &[]);
    let command = serde_json::to_string(&[
        "/bin/sh",
        "-c",
        &format!(
            "cat {}/* > read.txt 2> /dev/null; exec {fake} --adapter",
            s.store().dir().display()
        ),
    ])
    .unwrap();
    sup.register(
        Manifest::parse(&format!(
            "kind = \"cra\"\ndisplay_name = \"cra\"\nversion = \"1\"\nmin_engine = 4\n[adapter]\ncommand = {command}\n[accounts]\ncredential_env = [\"CRA_TOKEN\"]\n"
        ))
        .unwrap(),
    );
    // An empty store does not refuse: the adapter starts, then is stopped.
    let id = sup.start(&s.request("cra", "a1"), Instant::now()).unwrap();
    sup.stop(&id).unwrap();
    let _ = std::fs::remove_file(s.worktree("a1").join("read.txt"));
    s.put("CRA_OTHER", "a-secret-the-adapter-must-not-read");
    let refused = |e: SupervisorError| {
        matches!(
            e,
            SupervisorError::SandboxRefused(_, _, "secrets_reachable")
        )
    };
    // Resumed once the store holds a secret: refused, nothing read.
    assert!(refused(sup.resume(&id, Instant::now()).unwrap_err()));
    assert!(!s.worktree("a1").join("read.txt").exists());
    // A first start: refused, nothing read.
    assert!(refused(
        sup.start(&s.request("cra", "a2"), Instant::now())
            .unwrap_err()
    ));
    assert!(!s.worktree("a2").join("read.txt").exists());
    // Nor its private temp folder; the resumed agent keeps its own, which its worktree still holds.
    let temp = agora_node::sandbox::agent_temp(&s.worktree("a2")).unwrap();
    assert!(!temp.exists(), "a refused start left {}", temp.display());
    assert_eq!(
        agora_node::sandbox::agent_temp(&s.worktree("a1"))
            .unwrap()
            .exists(),
        agora_platform::PRIVATE_TEMP
    );
}

/// Review of the refused-start fix (agora-ac, F1): an adapter whose confined start gets past its checks and then fails at its launch
/// (its program is missing), in a selected folder the node never removes, leaves no private temp folder there either.
#[test]
fn a_confined_adapter_start_that_fails_at_its_launch_leaves_no_temp_folder() {
    if !agora_platform::sandbox_supported() {
        return;
    }
    let s = Setup::new("launch-fails");
    let mut sup = s.supervisor("sandbox = worktree\n", &[]);
    sup.register(
        Manifest::parse(
            "kind = \"crx\"\ndisplay_name = \"crx\"\nversion = \"1\"\nmin_engine = 4\n[adapter]\ncommand = [\"/nonexistent/agora-no-such-adapter\"]\n",
        )
        .unwrap(),
    );
    let folder = s.repo.clone();
    let project = agora_node::git::discover_checkout(&folder).unwrap().project;
    let req = StartRequest {
        kind: "crx".into(),
        checkout: folder.clone(),
        worktree_root: s.root.join("worktrees"),
        name: "x".into(),
        base: None,
    };
    let e = sup
        .start_in_directory(&req, project, Instant::now())
        .unwrap_err();
    let temp = agora_node::sandbox::agent_temp(&folder).unwrap();
    let left = temp.exists();
    let _ = std::fs::remove_dir_all(&temp);
    assert!(!left, "a start that failed ({e:?}) left {}", temp.display());
}

/// A kind that runs `script` in `sh` in its worktree and is given the logins `declares` names (when the policy lists them).
fn scripted(kind: &str, declares: &[&str], script: &str) -> Manifest {
    let launch = serde_json::to_string(&["/bin/sh", "-c", script]).unwrap();
    let names = serde_json::to_string(declares).unwrap();
    Manifest::parse(&format!(
        "kind = \"{kind}\"\ndisplay_name = \"{kind}\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = {launch}\n[accounts]\ncredential_env = {names}\n"
    ))
    .unwrap()
}

/// t-4668 (F1802's Linux sibling, docs/reviews/2026-12-09-evidence-audit-linux-proc-environ.md): Landlock's ptrace rule keeps a
/// confined agent out of another agent's environment, where its login is, and out of the node's: `/proc/<pid>/environ` is refused,
/// while the agent reads its own. Negative control: the same reader in an agent of a kind that is not confined reads both. (macOS:
/// readable, F1802; there a confined agent reads them through `sysctl(KERN_PROCARGS2)`, and there is no `/proc`: skipped.)
#[test]
fn a_confined_agent_cannot_read_another_agents_login_or_the_nodes_environment() {
    if !agora_platform::sandbox_supported() || !Path::new("/proc/self/environ").exists() {
        eprintln!("skipped: no confinement or no /proc here");
        return;
    }
    let s = Setup::new("proc-environ");
    s.put("CRQ_TOKEN", "victim-login-canary");
    s.put("CRP_TOKEN", "reader-login-canary");
    let mut sup = s.supervisor(
        "sandbox.kind.crq = worktree\nsandbox.kind.crp = worktree\n\
         credentials.crq = CRQ_TOKEN\ncredentials.crp = CRP_TOKEN\n",
        &[],
    );
    // The victim says its pid and waits. Each reader waits for `targets` (lines: label pid), copies each one's environment (and its
    // own) and the exit code of the read, then says it is done.
    sup.register(scripted(
        "crq",
        &["CRQ_TOKEN"],
        "echo $$ > pid.tmp; mv pid.tmp pid; sleep 60",
    ));
    let reader = "while [ ! -f targets ]; do sleep 0.05; done; { echo self $$; cat targets; } > all; \
                  while read l t; do tr '\\0' '\\n' > env.$l 2> /dev/null < /proc/$t/environ; echo $? > rc.$l; done < all; \
                  echo done > done.tmp; mv done.tmp done; sleep 60";
    sup.register(scripted("crp", &["CRP_TOKEN"], reader));
    sup.register(scripted("cro", &[], reader));
    // The node's stand-in: a process of the user outside every sandbox, with a canary in its environment from its start.
    let mut node = Command::new("/bin/sh")
        .args(["-c", "sleep 60"])
        .env("CR_NODE_CANARY", "node-env-canary")
        .spawn()
        .unwrap();
    let now = Instant::now();
    sup.start(&s.request("crq", "q1"), now).unwrap();
    sup.start(&s.request("crp", "p1"), now).unwrap();
    sup.start(&s.request("cro", "o1"), now).unwrap();
    let victim = s.read("q1", "pid").trim().to_string();
    // Precondition: each target holds its canary where an unconfined process can read it.
    let environ = |pid: &str| {
        String::from_utf8_lossy(&std::fs::read(format!("/proc/{pid}/environ")).unwrap())
            .into_owned()
    };
    assert!(environ(&victim).contains("CRQ_TOKEN=victim-login-canary"));
    assert!(environ(&node.id().to_string()).contains("CR_NODE_CANARY=node-env-canary"));
    let targets = format!("victim {victim}\nnode {}\n", node.id());
    for w in ["p1", "o1"] {
        std::fs::write(s.worktree(w).join("targets.tmp"), &targets).unwrap();
        std::fs::rename(
            s.worktree(w).join("targets.tmp"),
            s.worktree(w).join("targets"),
        )
        .unwrap();
        s.read(w, "done");
    }
    let got = |w: &str, l: &str| {
        (
            s.read(w, &format!("rc.{l}")).trim().to_string(),
            s.read(w, &format!("env.{l}")),
        )
    };
    // The confined reader reads its own environment, its login included: the read itself works under the sandbox.
    let (rc, env) = got("p1", "self");
    assert!(
        rc == "0" && env.contains("CRP_TOKEN=reader-login-canary"),
        "{rc} {env}"
    );
    // Negative control: unconfined, the same reader gets the victim's login and the node's canary.
    let (rc, env) = got("o1", "victim");
    assert!(
        rc == "0" && env.contains("CRQ_TOKEN=victim-login-canary"),
        "{rc} {env}"
    );
    let (rc, env) = got("o1", "node");
    assert!(
        rc == "0" && env.contains("CR_NODE_CANARY=node-env-canary"),
        "{rc} {env}"
    );
    // Confined: both refused, and nothing of them kept.
    for (l, canary) in [
        ("victim", "victim-login-canary"),
        ("node", "node-env-canary"),
    ] {
        let (rc, env) = got("p1", l);
        assert_ne!(rc, "0", "the confined agent read the {l}'s environment");
        assert!(!env.contains(canary), "{l}: {env}");
    }
    // Refused, not gone: both targets still run (a zombie's state, after the name's `)`, is `Z`).
    for pid in [victim, node.id().to_string()] {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let state = stat.rsplit(')').next().unwrap_or("").trim_start();
        assert!(!state.is_empty() && !state.starts_with('Z'), "{pid} ended");
    }
    let _ = node.kill();
    let _ = node.wait();
    for id in sup
        .list()
        .iter()
        .map(|a| a.id.clone())
        .collect::<Vec<AgentId>>()
    {
        sup.stop(&id).unwrap();
    }
}
