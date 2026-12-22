//! ADR-0166 (t-5518 step 2b): the node runs a kind's own updater exactly as planned and signed, or not at all. The updater is
//! `agora-fake-agent`'s stand-in (`update`, `update-version`), copied as `kk` into a folder of each test's own; never a real updater.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex, Once};
use std::time::Duration;

use agora_adapters::manifest::UpdateSpec;
use agora_node::self_updates::{KindView, SelfUpdates};
use agora_protocol::v1;
use agora_protocol::ErrorCode;

/// Variables the updater must never see: the node's own, a kind's declared credential, a stored secret's name.
const AGORA_VAR: &str = "AGORA_SELF_UPDATE_TEST_TOKEN";
const CRED_VAR: &str = "SELF_UPDATE_TEST_CRED";
const SECRET_VAR: &str = "SELF_UPDATE_TEST_SECRET";

fn set_vars() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        for v in [AGORA_VAR, CRED_VAR, SECRET_VAR] {
            // Set once, before any updater of this binary starts, and never removed.
            std::env::set_var(v, "s3cr3t");
        }
    });
}

/// Writes a shim for the real program in the test's folder and returns its path.
type MakeShim = dyn Fn(&Path, &Path) -> PathBuf;

struct Bed {
    dir: PathBuf,
    exe: PathBuf,
    updates: SelfUpdates,
    running: Arc<Mutex<Vec<String>>>,
    lines: Arc<Mutex<Vec<v1::AgentSelfUpdateOutput>>>,
    finished: mpsc::Receiver<v1::AgentSelfUpdateFinished>,
    busy: Arc<AtomicBool>,
    /// Whether the stored secrets' names can be told.
    names_told: Arc<AtomicBool>,
}

fn bed(extra: &[&str], limit: Duration) -> Bed {
    bed_with(extra, limit, None, false)
}

/// A folder with the fake updater as `kk`, run directly, or through `shim` (a file the test writes) when given.
fn bed_with(extra: &[&str], limit: Duration, shim: Option<&MakeShim>, off: bool) -> Bed {
    bed_npm(extra, limit, shim, off, false)
}

/// [`bed_with`], and with `npm` the fake program also stands in for npm, as `npm` in the folder's own `npm` folder (t-6307).
fn bed_npm(extra: &[&str], limit: Duration, shim: Option<&MakeShim>, off: bool, npm: bool) -> Bed {
    set_vars();
    static N: AtomicU32 = AtomicU32::new(0);
    // Beside the fake agent's binary (its build folder), so the link below is on the same volume.
    let base = fake_agent_bin::path_buf()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!(
        "agora-self-update-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let real = dir
        .join("bin")
        .join(format!("kk{}", std::env::consts::EXE_SUFFIX));
    // A hard link, not a copy: a copy is a file this process just wrote, and on Linux another test's fork can still hold it open for
    // writing when it is run ("text file busy"). A link opens nothing for writing; a copy only where links are not possible.
    // On macOS a copy always: when another test removes its link to the same file while this one starts, the system kills the start
    // (signal 9, about one in two runs of these tests).
    if cfg!(target_os = "macos") || std::fs::hard_link(fake_agent_bin::path_buf(), &real).is_err() {
        std::fs::copy(fake_agent_bin::path_buf(), &real).unwrap();
    }
    let exe = match shim {
        Some(make) => make(&dir, &real),
        None => real,
    };
    let npm = npm.then(|| {
        std::fs::create_dir_all(dir.join("npm")).unwrap();
        let npm = dir
            .join("npm")
            .join(format!("npm{}", std::env::consts::EXE_SUFFIX));
        if cfg!(target_os = "macos")
            || std::fs::hard_link(fake_agent_bin::path_buf(), &npm).is_err()
        {
            std::fs::copy(fake_agent_bin::path_buf(), &npm).unwrap();
        }
        npm
    });
    let mut command = vec!["kk".to_string(), "update".to_string()];
    command.extend(extra.iter().map(|s| s.to_string()));
    let spec = UpdateSpec {
        command,
        check: vec!["kk".into(), "update".into(), "--check-only".into()],
        version: vec!["kk".into(), "update-version".into()],
        check_current: "current {version}".into(),
        check_available: "available {version} -> {latest}".into(),
        version_regex: r"(\d+\.\d+\.\d+)".into(),
    };
    let running = Arc::new(Mutex::new(Vec::new()));
    let lines = Arc::new(Mutex::new(Vec::new()));
    let (tx, finished) = mpsc::channel();
    let tx = Mutex::new(tx);
    let busy = Arc::new(AtomicBool::new(false));
    let names_told = Arc::new(AtomicBool::new(true));
    let told = Arc::clone(&names_told);
    let (r, l, found) = (Arc::clone(&running), Arc::clone(&lines), exe.clone());
    let updates = SelfUpdates::new(
        "laptop".into(),
        dir.join("home"),
        dir.join("data"),
        Arc::clone(&busy),
        None,
        Arc::new(move |kind: &str| {
            (kind == "kk").then(|| KindView {
                spec: spec.clone(),
                program: "kk".into(),
                install_dirs: Vec::new(),
                running: r.lock().unwrap().clone(),
                credential_env: vec![CRED_VAR.into()],
            })
        }),
        Arc::new(|text: &str| text.replace("fake updater", "<redacted>")),
        Arc::new(move || {
            told.load(Ordering::Acquire)
                .then(|| vec![SECRET_VAR.to_string()])
        }),
    )
    .with_locate(
        Arc::new(move |program, _| {
            if program == "npm" {
                npm.clone()
            } else {
                Some(found.clone())
            }
        }),
        limit,
    )
    .with_output(Arc::new(move |line| l.lock().unwrap().push(line)))
    .with_finished(Arc::new(move |f, _| {
        let _ = tx.lock().unwrap().send(f.clone());
    }))
    .with_off(off);
    Bed {
        dir,
        exe,
        updates,
        running,
        lines,
        finished,
        busy,
        names_told,
    }
}

impl Bed {
    fn plan(&self, check: bool, allow: bool) -> v1::AgentSelfUpdatePlanResult {
        self.updates
            .plan_result(&v1::AgentSelfUpdatePlan {
                kind: "kk".into(),
                check,
                allow_while_running: allow,
            })
            .expect("plan")
    }

    fn run(&self, plan: &v1::AgentSelfUpdatePlanResult) -> v1::AgentSelfUpdateFinished {
        let started = self
            .updates
            .start(&v1::AgentSelfUpdate {
                kind: "kk".into(),
                check: plan.check,
                action_hash: plan.action_hash.clone(),
                authorization: None,
            })
            .expect("start");
        let f = self
            .finished
            .recv_timeout(Duration::from_secs(60))
            .expect("finished");
        assert_eq!(f.update_id, started.update_id);
        // The slot is free again once the run is recorded.
        for _ in 0..100 {
            if !self.busy.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        f
    }

    fn file(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.join("bin").join(name)).ok()
    }
}

impl Drop for Bed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_planned_updater_runs_and_the_new_version_is_read() {
    let b = bed(&[], Duration::from_secs(60));
    let plan = b.plan(false, false);
    assert_eq!(plan.node_id, "laptop");
    assert_eq!(plan.argv, ["kk", "update"]);
    assert_eq!(plan.executable, b.exe.to_str().unwrap());
    assert_eq!(plan.from_version, "1.0.0");
    assert_eq!(plan.action_hash.len(), 32);
    let f = b.run(&plan);
    assert_eq!(
        (
            f.error_code.as_str(),
            f.from_version.as_str(),
            f.to_version.as_str()
        ),
        ("", "1.0.0", "2.0.0"),
        "{f:?}"
    );
    assert_eq!(b.file("fake-update-args.txt").as_deref(), Some(""));
    let lines = b.lines.lock().unwrap();
    assert!(lines
        .iter()
        .any(|l| !l.stderr && l.line == "Checking for updates..."));
    // Redacted before it is sent.
    assert!(
        lines
            .iter()
            .any(|l| l.stderr && l.line == "note: <redacted>"),
        "{lines:?}"
    );
    let mut seqs: Vec<_> = lines.iter().map(|l| l.seq).collect();
    seqs.sort_unstable();
    assert_eq!(seqs, (1..=seqs.len() as u64).collect::<Vec<_>>());
    assert!(lines
        .iter()
        .all(|l| l.update_id == f.update_id && l.node_id == "laptop"));
}

#[test]
fn the_updater_never_sees_the_nodes_variables_credentials_or_secrets() {
    let b = bed(&[], Duration::from_secs(60));
    let f = b.run(&b.plan(false, false));
    assert!(f.error_code.is_empty(), "{f:?}");
    let env = b.file("fake-update-env.txt").unwrap();
    let names: Vec<&str> = env.lines().collect();
    for gone in [AGORA_VAR, CRED_VAR, SECRET_VAR] {
        assert!(
            !names.iter().any(|n| n.eq_ignore_ascii_case(gone)),
            "{gone} reached the updater"
        );
    }
    assert!(
        names.iter().any(|n| n.eq_ignore_ascii_case("PATH")),
        "{names:?}"
    );
}

/// While the names of the stored secrets cannot be told, nothing is planned and a plan signed before runs nothing.
#[test]
fn an_update_waits_while_the_stored_secrets_names_cannot_be_told() {
    let b = bed(&[], Duration::from_secs(60));
    let plan = b.plan(false, false);
    b.names_told.store(false, Ordering::Release);
    let refused = b
        .updates
        .plan_result(&v1::AgentSelfUpdatePlan {
            kind: "kk".into(),
            check: false,
            allow_while_running: false,
        })
        .unwrap_err();
    assert!(
        format!("{refused:?}").contains("secrets_unreadable"),
        "{refused:?}"
    );
    let f = b.run(&plan);
    assert!(!f.error_code.is_empty(), "{f:?}");
    assert!(b.file("fake-update-args.txt").is_none(), "the updater ran");
}

#[test]
fn a_plan_that_changed_since_it_was_signed_runs_nothing() {
    let b = bed(&[], Duration::from_secs(60));
    let plan = b.plan(false, false);
    // The version read now differs from the signed one (another update ran meanwhile).
    std::fs::write(b.dir.join("bin").join("fake-update-version.txt"), "1.5.0").unwrap();
    let f = b.run(&plan);
    assert_eq!(
        f.error_code,
        ErrorCode::AgentUpdateApprovalMismatch.as_str()
    );
    assert!(b.file("fake-update-args.txt").is_none(), "the updater ran");
}

#[test]
fn running_agents_of_the_kind_stop_the_update_unless_the_signed_plan_allowed_it() {
    let b = bed(&[], Duration::from_secs(60));
    b.running.lock().unwrap().push("agent-4".into());
    let plan = b.plan(false, false);
    assert_eq!(plan.running_agent_ids, ["agent-4"]);
    let f = b.run(&plan);
    assert_eq!(f.error_code, ErrorCode::AgentUpdateRunning.as_str());
    assert!(b.file("fake-update-args.txt").is_none(), "the updater ran");
    let allowed = b.plan(false, true);
    assert_ne!(allowed.action_hash, plan.action_hash);
    let f = b.run(&allowed);
    assert!(f.error_code.is_empty(), "{f:?}");
}

#[test]
fn a_check_runs_the_check_words_and_says_so() {
    let b = bed(&[], Duration::from_secs(60));
    let plan = b.plan(true, false);
    assert_eq!(plan.argv, ["kk", "update", "--check-only"]);
    let f = b.run(&plan);
    assert!(f.check);
    assert_eq!(f.from_version, "1.0.0");
    assert_eq!(f.to_version, "1.0.0");
    assert_eq!(f.latest_version, "2.0.0");
    assert_eq!(
        f.checked_program_sha256,
        agora_node::device_trust::hex(
            ring::digest::digest(&ring::digest::SHA256, plan.executable.as_bytes()).as_ref()
        )
    );
    assert_eq!(
        b.file("fake-update-args.txt").as_deref(),
        Some("--check-only")
    );
}

#[test]
fn a_failing_updater_ends_with_its_exit_status() {
    let b = bed(&["--fail"], Duration::from_secs(60));
    let f = b.run(&b.plan(false, false));
    assert_eq!(
        (f.error_code.as_str(), f.exit_code, f.to_version.as_str()),
        (ErrorCode::AgentUpdateFailed.as_str(), 2, "")
    );
}

#[test]
fn an_updater_past_its_limit_is_ended_with_its_tree() {
    let b = bed(&["--hang"], Duration::from_secs(2));
    let f = b.run(&b.plan(false, false));
    assert_eq!(f.error_code, ErrorCode::AgentUpdateTimeout.as_str());
}

#[test]
fn a_child_the_updater_leaves_behind_is_ended_with_it() {
    let b = bed(&["--child"], Duration::from_secs(60));
    let f = b.run(&b.plan(false, false));
    assert!(f.error_code.is_empty() || f.error_code == ErrorCode::AgentUpdateProbeFailed.as_str());
    let pid: u32 = b
        .file("fake-update-grandchild.pid")
        .expect("the child started")
        .trim()
        .parse()
        .unwrap();
    let mut gone = false;
    for _ in 0..100 {
        if !agora_platform::process_exists(pid) {
            gone = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(gone, "the updater's child {pid} outlived it");
}

#[test]
fn a_redrawn_progress_bar_and_an_endless_line_are_sent_bounded() {
    let b = bed(&["--long"], Duration::from_secs(60));
    let f = b.run(&b.plan(false, false));
    assert!(f.error_code.is_empty() || f.error_code == ErrorCode::AgentUpdateProbeFailed.as_str());
    let lines = b.lines.lock().unwrap();
    assert!(
        lines.iter().any(|l| l.line == "downloading 50%"),
        "{lines:?}"
    );
    let long = lines
        .iter()
        .find(|l| l.line.starts_with("xxx"))
        .expect("the long line");
    assert!(long.cut && long.line.len() <= agora_node::self_updates::MAX_LINE);
}

#[test]
fn nothing_is_planned_or_run_while_the_policy_is_off_or_another_install_runs() {
    let b = bed(&[], Duration::from_secs(60));
    b.busy.store(true, Ordering::Release);
    let e = b
        .updates
        .plan_result(&v1::AgentSelfUpdatePlan {
            kind: "kk".into(),
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::AgentUpdateInProgress);
    b.busy.store(false, Ordering::Release);
    let unknown = b
        .updates
        .plan_result(&v1::AgentSelfUpdatePlan {
            kind: "other".into(),
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::AgentUpdateNoUpdater);
    let off_bed = bed_with(&[], Duration::from_secs(60), None, true);
    let off = &off_bed.updates;
    let e = off
        .plan_result(&v1::AgentSelfUpdatePlan {
            kind: "kk".into(),
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::AgentUpdatePolicyOff);
    let e = off
        .start(&v1::AgentSelfUpdate {
            kind: "kk".into(),
            action_hash: vec![0; 32],
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::AgentUpdatePolicyOff);
}

#[test]
fn a_run_the_node_stopped_in_is_recorded_as_interrupted_at_its_next_start() {
    let b = bed(&[], Duration::from_secs(60));
    let markers = b.dir.join("data").join("self-updates");
    std::fs::create_dir_all(&markers).unwrap();
    std::fs::write(markers.join("su-1796888100000-0"), "kk check\n").unwrap();
    // A file the node never wrote is removed without being taken for a run.
    std::fs::write(markers.join("not-an-update"), "kk update\n").unwrap();
    b.updates.finish_interrupted();
    let f = b.finished.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        (
            f.update_id.as_str(),
            f.kind.as_str(),
            f.check,
            f.error_code.as_str(),
            f.detail.as_str()
        ),
        (
            "su-1796888100000-0",
            "kk",
            true,
            ErrorCode::AgentUpdateFailed.as_str(),
            "interrupted"
        )
    );
    assert!(b.finished.try_recv().is_err());
    assert_eq!(std::fs::read_dir(&markers).unwrap().count(), 0);
}

/// Windows: a tool installed by npm is a `.cmd` shim; its words, `=` and `:` among them, reach the program as they are.
#[test]
fn a_cmd_shim_gets_each_word_as_it_is() {
    if !cfg!(windows) {
        return;
    }
    let shim = |dir: &Path, real: &Path| {
        let file = dir.join("bin").join("kk.cmd");
        std::fs::write(&file, format!("@\"{}\" %*\r\n", real.display())).unwrap();
        file
    };
    let b = bed_with(
        &["a=b:c", "pkg@1.2.3"],
        Duration::from_secs(60),
        Some(&shim),
        false,
    );
    let plan = b.plan(false, false);
    assert!(plan.executable.ends_with("kk.cmd"));
    assert_eq!(plan.from_version, "1.0.0");
    let f = b.run(&plan);
    assert_eq!(f.to_version, "2.0.0", "{f:?}");
    assert_eq!(
        b.file("fake-update-args.txt").as_deref(),
        Some("a=b:c\npkg@1.2.3")
    );
}

/// t-6307: a program whose update left it unable to start (its version probe fails now, though it read before) is said so, whether
/// its updater ended well or not; never "updated".
#[test]
fn a_program_that_no_longer_starts_after_its_update_is_said_so() {
    let b = bed(&["--break"], Duration::from_secs(60));
    let plan = b.plan(false, false);
    assert_eq!(plan.from_version, "1.0.0");
    let f = b.run(&plan);
    assert_eq!(
        (
            f.error_code.as_str(),
            f.detail.as_str(),
            f.to_version.as_str()
        ),
        ("agent.update.probe_failed", "no_longer_starts", ""),
        "{f:?}"
    );
    let b = bed(&["--break", "--fail"], Duration::from_secs(60));
    let f = b.run(&b.plan(false, false));
    assert_eq!(
        (f.error_code.as_str(), f.detail.as_str(), f.exit_code),
        ("agent.update.failed", "no_longer_starts", 2),
        "{f:?}"
    );
    // A failure that leaves the program starting keeps its own detail.
    let b = bed(&["--fail"], Duration::from_secs(60));
    let f = b.run(&b.plan(false, false));
    assert_eq!(
        (f.error_code.as_str(), f.detail.as_str()),
        ("agent.update.failed", "exit_status"),
        "{f:?}"
    );
}

/// `kk` installed by npm: linked from the package's own folder below `node_modules`, the package's `package.json` as given.
fn npm_installed(package_json: &'static str) -> impl Fn(&Path, &Path) -> PathBuf {
    move |dir: &Path, real: &Path| {
        let package = dir
            .join("prefix")
            .join("lib")
            .join("node_modules")
            .join("@fake")
            .join("kk");
        std::fs::create_dir_all(package.join("bin")).unwrap();
        std::fs::write(package.join("package.json"), package_json).unwrap();
        let exe = package
            .join("bin")
            .join(format!("kk{}", std::env::consts::EXE_SUFFIX));
        if std::fs::hard_link(real, &exe).is_err() {
            std::fs::copy(real, &exe).unwrap();
        }
        exe
    }
}

const SCRIPTED: &str =
    r#"{"name": "@fake/kk", "version": "1.0.0", "scripts": {"postinstall": "node install.cjs"}}"#;

fn npm_bed(package_json: &'static str, version: &str, config: &str) -> Bed {
    let shim = npm_installed(package_json);
    let b = bed_npm(&[], Duration::from_secs(60), Some(&shim), false, true);
    std::fs::write(b.dir.join("npm").join("fake-npm-version.txt"), version).unwrap();
    std::fs::write(b.dir.join("npm").join("fake-npm-config.txt"), config).unwrap();
    b
}

fn npm_calls(b: &Bed) -> String {
    std::fs::read_to_string(b.dir.join("npm").join("fake-npm-calls.txt")).unwrap_or_default()
}

fn plan_err(b: &Bed, check: bool) -> Option<agora_protocol::Error> {
    b.updates
        .plan_result(&v1::AgentSelfUpdatePlan {
            kind: "kk".into(),
            check,
            allow_while_running: false,
        })
        .err()
}

/// t-6307: npm 12 skips a package's install scripts unless `allow-scripts` names it; an update it would install that way is refused
/// at plan time, with the package named, and nothing runs.
#[test]
fn an_update_npm_would_install_without_its_install_scripts_is_refused() {
    let b = npm_bed(SCRIPTED, "12.0.2", "allow-scripts=canvas,@fake/kk@1.0.0\n");
    let e = plan_err(&b, false).expect("refused");
    assert_eq!(e.code, ErrorCode::AgentUpdateNoUpdater);
    let param = |k: &str| match e.params.get(k) {
        Some(agora_protocol::error::ParamValue::Str(s)) => s.clone(),
        other => format!("{other:?}"),
    };
    assert_eq!(
        (param("kind"), param("detail"), param("package")),
        (
            "kk".to_string(),
            "npm_scripts".to_string(),
            "@fake/kk".to_string()
        )
    );
    // npm's list as it stands, for the window's command that adds the package and keeps the rest.
    assert_eq!(param("allowed"), "canvas,@fake/kk@1.0.0");
    // npm was asked exactly these words, never through a shell.
    assert_eq!(
        npm_calls(&b),
        "--version\nconfig get allow-scripts dangerously-allow-all-scripts\n"
    );
    // A check runs no install: offered.
    assert!(plan_err(&b, true).is_none());
    // The updater never ran.
    let bin = Path::new(&b.plan(true, false).executable)
        .parent()
        .unwrap()
        .to_path_buf();
    assert!(!bin.join("fake-update-args.txt").exists());
}

#[test]
fn an_update_npm_runs_the_install_scripts_of_is_offered() {
    // Named in allow-scripts.
    let b = npm_bed(SCRIPTED, "12.0.2", "allow-scripts=canvas,@fake/kk\n");
    assert!(plan_err(&b, false).is_none());
    // Every script allowed.
    let b = npm_bed(SCRIPTED, "12.0.2", "dangerously-allow-all-scripts=true\n");
    assert!(plan_err(&b, false).is_none());
    // npm 11 runs install scripts.
    let b = npm_bed(SCRIPTED, "11.6.2", "");
    assert!(plan_err(&b, false).is_none());
    assert_eq!(npm_calls(&b), "--version\n");
    // A package without an install script: npm is not even asked.
    let b = npm_bed(
        r#"{"name": "@fake/kk", "scripts": {"test": "x"}}"#,
        "12.0.2",
        "",
    );
    assert!(plan_err(&b, false).is_none());
    assert_eq!(npm_calls(&b), "");
    // A package.json naming another package is not taken as the program's.
    let b = npm_bed(
        r#"{"name": "@fake/other", "scripts": {"postinstall": "x"}}"#,
        "12.0.2",
        "",
    );
    assert!(plan_err(&b, false).is_none());
}
