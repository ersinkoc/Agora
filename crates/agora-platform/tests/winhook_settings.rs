//! ADR-0050 Amendment D (t-10581): a confined Windows run reads its own hook settings file, granted by handle while its job lives,
//! by its name and nothing else beside it: not a sibling, not the folder's list; it cannot write the file; a child of the run reads it
//! too. Without the grant the same file is refused, the grant is taken back once the run has ended (the file's ACL is as before
//! and the journal holds no record), and a request the platform cannot grant fails the start before the program runs anything.
//! Switched on with `AGORA_WINDOWS_CONFINEMENT=1`, because confinement is off by default.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_platform::{
    ensure_private_dir, hook_grant_refused, sandbox_supported, spawn, write_private, HookSettings,
    PtyConfig, Sandbox,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn enable() {
    std::env::set_var("AGORA_WINDOWS_CONFINEMENT", "1");
    assert!(sandbox_supported());
}

/// Under the user's own temporary folder, which only the user may read: what the run is not given stays closed to it.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agora-winhook-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn config(work: &Path, script: &Path, hook_settings: Option<HookSettings>) -> PtyConfig {
    let mut cfg = PtyConfig::new(vec![
        "cmd.exe".into(),
        "/c".into(),
        script.display().to_string(),
    ]);
    cfg.cwd = Some(work.to_path_buf());
    cfg.sandbox = Some(Sandbox {
        write: vec![work.to_path_buf()],
        hook_settings,
        ..Default::default()
    });
    cfg
}

fn run(cfg: &PtyConfig) -> String {
    let pty = spawn(cfg).unwrap();
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        match pty.output().recv_timeout(Duration::from_millis(100)) {
            Ok(b) => out.extend(b),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    drop(pty);
    String::from_utf8_lossy(&out).into_owned()
}

fn acl_text(path: &Path) -> String {
    let out = std::process::Command::new("icacls")
        .arg(path)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn records(journal: &Path) -> Vec<String> {
    std::fs::read_dir(journal)
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".hook-grant"))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_confined_run_reads_its_own_settings_file_and_nothing_beside_it() {
    enable();
    let root = scratch("grant");
    let (work, hooks, journal) = (root.join("work"), root.join("hooks"), root.join("journal"));
    std::fs::create_dir_all(&work).unwrap();
    ensure_private_dir(&hooks).unwrap();
    let file = hooks.join("agent-1.json");
    let sibling = hooks.join("agent-2.json");
    write_private(&file, b"{\"own\":1}").unwrap();
    write_private(&sibling, b"{\"other\":2}").unwrap();
    let before = acl_text(&file);
    let script = work.join("run.cmd");
    // Opened by its name (`more <`, as a tool opens its settings file): `type`, `copy` and `findstr` look the name up in the folder
    // first, which needs its listing, never granted. Renaming, deleting and changing the file's ACL under this token are refused in the
    // platform's own test of the grant (`hook_settings_acl_opens_the_exact_file_to_its_restricted_sid`).
    std::fs::write(
        &script,
        format!(
            "@echo off\r\n\
             more < \"{f}\" >nul 2>&1 && echo FILE-OK|| echo FILE-REFUSED\r\n\
             cmd /c more ^< \"{f}\" >nul 2>&1 && echo CHILD-OK|| echo CHILD-REFUSED\r\n\
             more < \"{s}\" >nul 2>&1 && echo SIBLING-READ|| echo SIBLING-REFUSED\r\n\
             dir /b \"{h}\\\" >nul 2>&1 && echo LISTED|| echo LIST-REFUSED\r\n\
             echo x>> \"{f}\" 2>nul && echo WRITTEN|| echo WRITE-REFUSED\r\n",
            f = file.display(),
            s = sibling.display(),
            h = hooks.display(),
        ),
    )
    .unwrap();

    // Without the grant the run cannot read the file.
    let without = run(&config(&work, &script, None));
    assert!(without.contains("FILE-REFUSED"), "{without}");

    let request = HookSettings {
        root: hooks.clone(),
        names: vec!["agent-1.json".into()],
        journal: journal.clone(),
    };
    let with = run(&config(&work, &script, Some(request)));
    for marker in [
        "FILE-OK",
        "CHILD-OK",
        "SIBLING-REFUSED",
        "LIST-REFUSED",
        "WRITE-REFUSED",
    ] {
        assert!(with.contains(marker), "{marker} missing: {with}");
    }
    // Taken back once the run has ended (on a thread of its own, soon after): the file's ACL is as it was, the journal holds no record,
    // and the file is the node's own.
    let end = Instant::now() + Duration::from_secs(15);
    while (acl_text(&file) != before || !records(&journal).is_empty()) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(acl_text(&file), before);
    assert!(records(&journal).is_empty(), "{:?}", records(&journal));
    assert_eq!(std::fs::read(&file).unwrap(), b"{\"own\":1}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_request_that_cannot_be_granted_fails_the_start_before_the_program_runs() {
    enable();
    let root = scratch("refused");
    let (work, hooks, journal) = (root.join("work"), root.join("hooks"), root.join("journal"));
    std::fs::create_dir_all(&work).unwrap();
    ensure_private_dir(&hooks).unwrap();
    let ran = work.join("ran.txt");
    let script = work.join("run.cmd");
    std::fs::write(
        &script,
        format!("@echo off\r\necho ran> \"{}\"\r\n", ran.display()),
    )
    .unwrap();
    // No such file below the hooks folder.
    let request = HookSettings {
        root: hooks.clone(),
        names: vec!["missing.json".into()],
        journal: journal.clone(),
    };
    let err = match spawn(&config(&work, &script, Some(request))) {
        Ok(_) => panic!("started without its grant"),
        Err(e) => e,
    };
    assert!(hook_grant_refused(&err), "{err}");
    std::thread::sleep(Duration::from_millis(500));
    assert!(!ran.exists(), "the program ran");
    assert!(records(&journal).is_empty(), "{:?}", records(&journal));
    // Any other failure is not taken for a refused grant.
    assert!(!hook_grant_refused(&std::io::Error::other("x")));
    let _ = std::fs::remove_dir_all(&root);
}
