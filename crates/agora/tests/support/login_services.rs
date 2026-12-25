//! No login service of this machine is ever reached by a test.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Every command, the hub's and `Drop`'s included, runs with no login service anywhere, beside its scratch home (t-3488): a fake
/// `systemctl` first on `PATH` that knows no unit (Linux), and a fake Task Scheduler program, `AGORA_SCHTASKS` (taken by debug builds,
/// Windows), that lists no task and refuses every change. On macOS (t-6052), debug builds take `AGORA_LAUNCH_AGENTS`, an empty scratch
/// folder, and `AGORA_LAUNCHCTL`, a fake that answers the login session but knows no job and refuses every change. The real systemctl,
/// the real Task Scheduler and the Mac's own LaunchAgents and launchd (where this machine's own `agora-node` job may be registered) are
/// never reached. Each call of the fake scheduler and the fake launchctl is logged; see [`scheduler_left_alone`].
pub fn no_login_service(c: &mut Command, home: &Path) {
    let fake = fake_bin(home);
    let ctl = fake.join("systemctl");
    if !ctl.exists() {
        std::fs::write(
            &ctl,
            "#!/bin/sh
echo not-found
exit 1
",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&ctl, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let scheduler = fake.join("schtasks.cmd");
    if !scheduler.exists() {
        // `/query /fo csv /nh` (the task list) answers with no task; `/query /tn <name> /xml` and every change fail.
        std::fs::write(
            &scheduler,
            "@echo off
echo %*>>\"%~dp0schtasks.log\"
if /i \"%~1\"==\"/query\" if /i \"%~2\"==\"/fo\" exit /b 0
exit /b 1
",
        )
        .unwrap();
    }
    let launchctl = fake.join("launchctl");
    if !launchctl.exists() {
        // `print gui/<uid>` (the login session) answers; `print gui/<uid>/<label>` knows no job; every change fails.
        std::fs::write(
            &launchctl,
            "#!/bin/sh
echo \"$*\" >>\"$(dirname \"$0\")/launchctl.log\"
case \"$*\" in
  \"print gui/\"*/*) exit 113;;
  \"print gui/\"*) exit 0;;
esac
exit 1
",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&launchctl, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let launch_agents = fake.join("LaunchAgents");
    std::fs::create_dir_all(&launch_agents).unwrap();
    let path = std::env::join_paths(std::iter::once(fake.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    c.env("PATH", path)
        .env("AGORA_SCHTASKS", &scheduler)
        .env("AGORA_LAUNCHCTL", &launchctl)
        .env("AGORA_LAUNCH_AGENTS", &launch_agents);
}

/// The folder of the fake login service programs: beside the scratch homes, which all share one parent.
pub fn fake_bin(home: &Path) -> PathBuf {
    let fake = home.parent().unwrap().join("fake-bin");
    std::fs::create_dir_all(&fake).unwrap();
    fake
}
