//! t-15005: the environment that keeps a test's `agora` away from the login services of the Mac it runs on, where this user's own
//! `agora-node` may be registered: `AGORA_LAUNCH_AGENTS`, an empty folder, and `AGORA_LAUNCHCTL`, a program that answers the login
//! session, knows no job and refuses every change (both taken by debug builds only). Empty on other systems.
use std::path::PathBuf;

pub fn env() -> Vec<(&'static str, PathBuf)> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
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
    let stand_in = self::env();
    env.extend(
        stand_in
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.display().to_string())),
    );
    env
}
