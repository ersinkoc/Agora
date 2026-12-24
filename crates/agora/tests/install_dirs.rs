//! #1262: a kind whose program its own installer put in a folder of the user's home (`install_dirs`), not on the node's `PATH`, is
//! listed as installed and starts from there, as a terminal agent and as a structured (ACP) one. The node runs with its own `HOME`, so
//! the user's real home is never read; the program is the fake agent under another name.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(unix)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");
/// The program's name: on no `PATH`, only in the install folder.
const PROGRAM: &str = "agora-install-dirs-tool-xyz";

struct Home(std::path::PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Node(std::process::Child);
impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn agora(home: &Path, user: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(AGORA)
        .args(args)
        .current_dir(home.join("demo"))
        .env("AGORA_HOME", home)
        .env("HOME", user)
        .env("AGORA_LANG", "en")
        .output()
        .expect("run agora");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr),
    )
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

#[test]
fn a_program_in_its_installers_folder_is_installed_and_starts() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let root = std::env::temp_dir().join(format!("agora-install-dirs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let _cleanup = Home(root.clone());
    let (home, user) = (root.join("agora"), root.join("user"));
    let repo = home.join("demo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    // The installer's folder, in the node's home only: the fake agent under the program's name.
    let bin = user.join(".tool/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(fake_agent_bin::path(), bin.join(PROGRAM)).unwrap();
    std::fs::create_dir_all(home.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
    let script = home.join("tool.script.toml");
    std::fs::write(&script, "[[frame]]\ntext = \"ready\"\ndelay_ms = 120000\n").unwrap();
    let head = "version = \"1\"\nmin_engine = 13\ninstall_dirs = [\"~/.tool/bin\"]\n";
    std::fs::write(
        home.join("manifests/tool.toml"),
        format!(
            "kind = \"tool\"\ndisplay_name = \"Tool\"\n{head}[process]\nlaunch = [\"{PROGRAM}\", \"--script\", {:?}]\n",
            script.to_string_lossy()
        ),
    )
    .unwrap();
    std::fs::write(
        home.join("manifests/tool-acp.toml"),
        format!("kind = \"tool-acp\"\ndisplay_name = \"Tool (structured)\"\n{head}[structured]\nacp = {{ argv = [\"{PROGRAM}\", \"--acp\"] }}\n"),
    )
    .unwrap();
    // The same kinds without the folder: not installed (the program is on no PATH).
    std::fs::write(
        home.join("manifests/tool-bare.toml"),
        format!("kind = \"tool-bare\"\ndisplay_name = \"Tool bare\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"{PROGRAM}\"]\n"),
    )
    .unwrap();
    // An installed agent's version probe can keep populating this temporary HOME after
    // the node is gone. Only git and the fake agent are needed here.
    let git_dir = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .find(|dir| agora_platform::runnable_program_in(dir, "git"))
        .expect("git on PATH");
    let git_only = home.join("test-bin");
    std::fs::create_dir(&git_only).unwrap();
    agora_platform::symlink(&git_dir.join("git"), &git_only.join("git")).unwrap();
    let git_dir = git_only;
    let node = Node(
        Command::new(AGORA)
            .args(["node", "run", "--project"])
            .arg(&repo)
            .env("AGORA_HOME", &home)
            .env("HOME", &user)
            .env("PATH", git_dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start node"),
    );
    let end = Instant::now() + Duration::from_secs(60);
    while agora_platform::local_connect(&home.join("node.sock")).is_err() {
        assert!(Instant::now() < end, "node did not create its socket");
        std::thread::sleep(Duration::from_millis(50));
    }

    let (code, kinds) = agora(&home, &user, &["agent", "kinds"]);
    assert_eq!(code, 0, "{kinds}");
    let line = |kind: &str| {
        kinds
            .lines()
            .find(|l| l.split_whitespace().next() == Some(kind))
            .unwrap_or_else(|| panic!("{kind} not listed: {kinds}"))
            .to_string()
    };
    // `kind<TAB>display<TAB>installed|missing`.
    let state = |kind: &str| {
        line(kind)
            .split('\t')
            .nth(2)
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(state("tool"), "installed", "{kinds}");
    assert_eq!(state("tool-acp"), "installed", "{kinds}");
    assert_eq!(state("tool-bare"), "missing", "{kinds}");

    // Both start from the folder: the terminal one shows its frame, the structured one gets through the bridge to idle.
    for (kind, state) in [("tool", "running"), ("tool-acp", "idle")] {
        let (code, started) = agora(&home, &user, &["agent", "start", kind]);
        assert_eq!(code, 0, "{kind}: {started}");
        let id = started
            .split_whitespace()
            .find(|w| w.starts_with("agent-"))
            .expect("an agent id")
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
            .to_string();
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let (_, out) = agora(&home, &user, &["agent", "list"]);
            if out.lines().any(|l| l.contains(&id) && l.contains(state)) {
                break;
            }
            assert!(
                Instant::now() < end,
                "{kind} {id} never showed {state}: {out}"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    drop(node);
}
