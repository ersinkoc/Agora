//! `agora service` on macOS against a fake launchd (debug builds take `AGORA_LAUNCHCTL` and `AGORA_LAUNCH_AGENTS`): this Mac's own
//! LaunchAgents and launchd are never reached.
#![cfg(target_os = "macos")] // LaunchAgents exist only on macOS
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Has the login session and no job, takes every change and writes each call down.
const FAKE: &str = "#!/bin/sh
echo \"$*\" >>\"$(dirname \"$0\")/log\"
case \"$*\" in
  \"print gui/\"*/*) exit 113;;
esac
exit 0
";

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Scratch {
    fn new(name: &str) -> Self {
        // Short: the node's socket lies under it, and a CI machine's own temporary folder is too long for one.
        let base = PathBuf::from(format!("/private/tmp/agsvc-{name}-{}", std::process::id()));
        let s = Scratch(base);
        for d in ["bin", "agents", "one & only", "two"] {
            std::fs::create_dir_all(s.0.join(d)).unwrap();
        }
        let ctl = s.0.join("bin/launchctl");
        std::fs::write(&ctl, FAKE).unwrap();
        std::fs::set_permissions(&ctl, std::fs::Permissions::from_mode(0o755)).unwrap();
        for home in ["one & only", "two"] {
            std::fs::write(
                s.0.join(home).join("machine.toml"),
                "roles = [\"node\"]\nui = \"none\"\n",
            )
            .unwrap();
            fake_agent_bin::hide_installed_host(&s.0, &s.0.join(home).join("manifests"));
        }
        s
    }

    fn plist(&self) -> PathBuf {
        self.0.join("agents/agora-node.plist")
    }

    fn run(&self, home: &Path, op: &str) -> (i32, String) {
        self.agora(home, &["service", op])
    }

    fn agora(&self, home: &Path, args: &[&str]) -> (i32, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_agora"))
            .args(args)
            .env("AGORA_HOME", home)
            .env("AGORA_LANG", "en")
            .env("AGORA_LAUNCHCTL", self.0.join("bin/launchctl"))
            .env("AGORA_LAUNCH_AGENTS", self.0.join("agents"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        )
    }
}

/// t-13285: one login service per role, and it may start another Agora folder than the one a command is run for. Each command names
/// that folder; only `remove` changes anything, and never the role of the folder it is run for.
#[test]
fn a_login_service_of_another_folder_is_named_and_not_taken_over() {
    let s = Scratch::new("other");
    let one = s.0.join("one & only").canonicalize().unwrap();
    let two = s.0.join("two").canonicalize().unwrap();

    let (code, out) = s.run(&one, "install");
    assert_eq!(code, 0, "{out}");
    let (code, out) = s.run(&one, "status");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("starts when you log in"), "{out}");
    assert!(!out.contains("not the one in"), "{out}");
    let (code, out) = s.run(&one, "install");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("already starts when you log in"), "{out}");

    let named = format!(
        "starts the Agora in {}, not the one in {}",
        one.display(),
        two.display()
    );
    let before = std::fs::read(s.plist()).unwrap();
    let (code, out) = s.run(&two, "status");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&named), "{out}");
    let (code, out) = s.run(&two, "install");
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains(&named) && out.contains("Nothing was changed"),
        "{out}"
    );
    assert_eq!(std::fs::read(s.plist()).unwrap(), before);

    // A live holder of the second folder's node: a `remove` that took the entry for this folder's own would stop it.
    let mut node = Command::new(env!("CARGO_BIN_EXE_agora"))
        .args(["supervise", "node", "--home"])
        .arg(&two)
        .arg("--log")
        .env("AGORA_HOME", &two)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let t = std::time::Instant::now();
    while !s.run(&two, "status").1.contains("running now")
        && t.elapsed() < std::time::Duration::from_secs(20)
    {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let running = s.run(&two, "status").1;
    let (code, out) = s.run(&two, "remove");
    let after = s.run(&two, "status").1;
    let alive = node.try_wait().unwrap().is_none();
    let _ = Command::new(env!("CARGO_BIN_EXE_agora"))
        .arg("down")
        .env("AGORA_HOME", &two)
        .env("AGORA_LAUNCHCTL", s.0.join("bin/launchctl"))
        .env("AGORA_LAUNCH_AGENTS", s.0.join("agents"))
        .stdin(Stdio::null())
        .output();
    let _ = node.kill();
    let _ = node.wait();
    assert!(running.contains("running now"), "{running}");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&named) && out.contains("is removed"), "{out}");
    assert!(alive && after.contains("running now"), "{out}\n{after}");
    assert!(!s.plist().exists());

    // Now it is free for the second folder.
    let (code, out) = s.run(&two, "install");
    assert_eq!(code, 0, "{out}");
    assert!(std::fs::read_to_string(s.plist())
        .unwrap()
        .contains(&format!("<string>{}</string>", two.display())));
}

/// agent-305's read of t-13285: only the person's own `agora service remove` takes another folder's entry away. Turning off this
/// folder's standby leaves it byte for byte, and still ends well.
#[test]
fn turning_off_the_standby_leaves_another_folders_login_service() {
    let s = Scratch::new("standby");
    let one = s.0.join("one & only").canonicalize().unwrap();
    let two = s.0.join("two").canonicalize().unwrap();
    for home in [&one, &two] {
        std::fs::write(
            home.join("machine.toml"),
            "roles = [\"node\", \"standby\"]\nui = \"none\"\n",
        )
        .unwrap();
    }
    let (code, out) = s.run(&one, "install");
    assert_eq!(code, 0, "{out}");
    let entry = s.0.join("agents/agora-standby.plist");
    let before = std::fs::read(&entry).unwrap();
    let (code, out) = s.agora(&two, &["hub", "standby", "disable"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(std::fs::read(&entry).unwrap(), before);
    assert!(!std::fs::read_to_string(two.join("machine.toml"))
        .unwrap()
        .contains("standby"));
    // Its own folder's command takes it away.
    let (code, out) = s.agora(&one, &["hub", "standby", "disable"]);
    assert_eq!(code, 0, "{out}");
    assert!(!entry.exists(), "{out}");
}
