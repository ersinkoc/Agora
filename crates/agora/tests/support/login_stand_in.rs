//! The test's `agora` must not reach this machine's login services. macOS uses a fake launchctl and an empty LaunchAgents folder;
//! Linux finds a fake systemctl first on PATH; Windows takes a fake `schtasks` (`AGORA_SCHTASKS`, debug builds only). The fakes know
//! no job and refuse every change.
use std::path::PathBuf;

pub fn env() -> Vec<(&'static str, PathBuf)> {
    #[cfg(target_os = "linux")]
    {
        linux_env()
    }
    #[cfg(target_os = "macos")]
    {
        mac_env()
    }
    #[cfg(windows)]
    {
        windows_env()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "macos")]
fn mac_env() -> Vec<(&'static str, PathBuf)> {
    static MADE: std::sync::OnceLock<[PathBuf; 2]> = std::sync::OnceLock::new();
    let [program, agents] = MADE.get_or_init(|| {
        // One folder under the target folder for every run: nothing is left behind by each, and nothing in it changes.
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("login-stand-in");
        let agents = dir.join("LaunchAgents");
        std::fs::create_dir_all(&agents).unwrap();
        let program = dir.join("launchctl");
        // Written whole under a name of this process, then renamed: another test program may be starting it.
        let part = dir.join(format!("launchctl-{}", std::process::id()));
        std::fs::write(
            &part,
            "#!/bin/sh\ncase \"$*\" in\n  \"print gui/\"*/*) exit 113;;\n  \"print gui/\"*) exit 0;;\nesac\nexit 1\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::rename(&part, &program).unwrap();
        [program, agents]
    });
    vec![
        ("AGORA_LAUNCHCTL", program.clone()),
        ("AGORA_LAUNCH_AGENTS", agents.clone()),
    ]
}

/// The same beside `env`, for a terminal a test opens itself.
#[allow(dead_code)] // Not every test program opens one.
pub fn pty_env(mut env: Vec<(String, String)>) -> Vec<(String, String)> {
    // Changed only on Linux (its PATH).
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut stand_in = self::env();
    #[cfg(target_os = "linux")]
    if let Some((_, path)) = env.iter_mut().find(|(key, _)| key == "PATH") {
        // A PTY fixture may supply its own tools on PATH. Keep those, with only the fake systemctl in front.
        let fake = stand_in
            .iter()
            .find(|(key, _)| *key == "PATH")
            .and_then(|(_, path)| std::env::split_paths(path).next())
            .unwrap();
        *path =
            std::env::join_paths(std::iter::once(fake).chain(std::env::split_paths(path.as_str())))
                .unwrap()
                .to_string_lossy()
                .into_owned();
        stand_in.retain(|(key, _)| *key != "PATH");
    }
    env.extend(
        stand_in
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.display().to_string())),
    );
    env
}

/// Keep a fixture's tool PATH while putting the Linux login stand-in first.
#[allow(dead_code)] // Only tests with their own tool PATH need this.
pub fn env_with_path(path: &std::ffi::OsStr) -> Vec<(&'static str, PathBuf)> {
    let mut vars = self::env();
    #[cfg(target_os = "linux")]
    {
        let fake = vars
            .iter()
            .find(|(key, _)| *key == "PATH")
            .and_then(|(_, path)| std::env::split_paths(path).next())
            .unwrap();
        let joined =
            std::env::join_paths(std::iter::once(fake).chain(std::env::split_paths(path))).unwrap();
        vars.iter_mut().find(|(key, _)| *key == "PATH").unwrap().1 = PathBuf::from(joined);
    }
    #[cfg(not(target_os = "linux"))]
    vars.push(("PATH", PathBuf::from(path)));
    vars
}

#[cfg(target_os = "linux")]
fn linux_env() -> Vec<(&'static str, PathBuf)> {
    static MADE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let dir = MADE.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("login-stand-in-linux");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("systemctl");
        let part = dir.join(format!("systemctl-{}", std::process::id()));
        std::fs::write(
            &part,
            "#!/bin/sh\n[ -z \"${AGORA_LOGIN_STAND_IN_LOG:-}\" ] || printf '%s\\n' \"$*\" >> \"$AGORA_LOGIN_STAND_IN_LOG\"\n[ \"$1\" = --user ] || exit 1\ncase \"$2\" in\n  is-enabled) printf '%s\\n' not-found; exit 1;;\n  show) printf 'FragmentPath=\\nDropInPaths=\\n'; exit 0;;\nesac\nexit 1\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::rename(&part, &program).unwrap();
        dir
    });
    let path = std::env::join_paths(std::iter::once(dir.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    vec![("PATH", PathBuf::from(path))]
}

/// Windows: `AGORA_SCHTASKS`, a stand-in for the Task Scheduler program. The task list (`/query /fo csv /nh`) answers with no task;
/// `/query /tn <name> /xml` and every change fail, as they would for a task that is not there.
#[cfg(windows)]
fn windows_env() -> Vec<(&'static str, PathBuf)> {
    static MADE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let program = MADE.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("login-stand-in");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("schtasks.cmd");
        if !program.exists() {
            // Written whole under a name of this process, then renamed: another test program may be starting it. Windows does not
            // rename over a file that is running, so a stand-in another test program put there first is kept (it is the same).
            let part = dir.join(format!("schtasks-{}.part", std::process::id()));
            std::fs::write(
                &part,
                "@echo off\r\nif /i \"%~1\"==\"/query\" if /i \"%~2\"==\"/fo\" exit /b 0\r\nexit /b 1\r\n",
            )
            .unwrap();
            if std::fs::rename(&part, &program).is_err() {
                assert!(program.exists(), "the stand-in could not be put in place");
                let _ = std::fs::remove_file(&part);
            }
        }
        program
    });
    vec![("AGORA_SCHTASKS", program.clone())]
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn linux_systemctl_counts_and_refuses_changes() {
    let vars = env();
    let path = vars
        .iter()
        .find(|(key, _)| *key == "PATH")
        .unwrap()
        .1
        .clone();
    let fake = std::env::split_paths(path.as_os_str())
        .next()
        .unwrap()
        .join("systemctl");
    assert!(fake.is_file(), "the test must find its own systemctl first");
    let log = fake
        .parent()
        .unwrap()
        .join(format!("probe-{}", std::process::id()));
    let _ = std::fs::remove_file(&log);
    for (args, success) in [
        (vec!["--user", "is-enabled", "agora-node.service"], false),
        (vec!["--user", "show", "agora-node.service"], true),
        (vec!["--user", "start", "agora-node.service"], false),
    ] {
        // Just written: a child that another test forked before the file was closed keeps it busy until its exec (ETXTBSY).
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let out = loop {
            let out = std::process::Command::new(&fake)
                .args(&args)
                .env("AGORA_LOGIN_STAND_IN_LOG", &log)
                .output();
            match out {
                Err(e)
                    if e.kind() == std::io::ErrorKind::ExecutableFileBusy
                        && std::time::Instant::now() < until =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                other => break other.unwrap(),
            }
        };
        assert_eq!(out.status.success(), success, "{args:?}: {out:?}");
        if args[1] == "is-enabled" {
            assert_eq!(out.stdout, b"not-found\n");
        }
    }
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 3);
    std::fs::remove_file(log).unwrap();
}
