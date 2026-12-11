//! ADR-0171 (t-5890): a stand-in for `git clone`, so the node's clone runner is tested without git, a network or any account. It
//! answers only `[-c key=value]... clone ... -- ADDRESS TARGET` and keeps its state in files beside its own program (each test links
//! it as `git` into a folder of its own):
//!
//! - it writes its words to `fake-git-args.txt` and its environment's names to `fake-git-env.txt`;
//! - by the first word of `fake-git-mode.txt` (default `ok`): `ok` makes `TARGET/.git` and `TARGET/README`, prints a progress bar
//!   redrawn with `\r` and ends with status 0; `auth` makes `TARGET/.git`, says the host refused the credentials and ends with 128;
//!   `fail` makes `TARGET/partial` and ends with 128; `secret` prints a line with an address carrying a password, then fails as `fail`;
//!   `hang` makes `TARGET` and waits an hour; `swap VICTIM [AT]` takes `AT` (default `TARGET`) away, puts a link to the folder
//!   `VICTIM` in its place (`agora_platform::link_dir`) and fails as `fail`, as an agent racing the clone could; `swapparent PARENT
//!   VICTIM` (t-6112) renames the folder `PARENT` to `PARENT-moved`, puts a link to `VICTIM` at `PARENT` and then clones as `ok`
//!   (a rename the system refuses, as Windows does for a folder with an open handle below it, is noted in `fake-git-swap-failed.txt`);
//!   `oktree` (t-6112 step 2) clones as `ok` and adds `src/run.sh` (executable on Unix) and, on Unix, a link `lnk` holding `README`;
//!   `oksocket` clones as `ok` and, on Unix, leaves a socket `sock` in the clone, which no copy takes.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

fn beside(name: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Handles `args` (without the program) when they are a clone; `None` otherwise.
pub fn run(args: &[String]) -> Option<ExitCode> {
    let mut i = 0;
    while args.get(i).map(String::as_str) == Some("-c") {
        i += 2;
    }
    if args.get(i).map(String::as_str) != Some("clone") {
        return None;
    }
    let _ = std::fs::write(beside("fake-git-args.txt"), args.join("\n"));
    let names: Vec<String> = std::env::vars_os()
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    let _ = std::fs::write(beside("fake-git-env.txt"), names.join("\n"));
    let target = PathBuf::from(args.last()?);
    let mode = std::fs::read_to_string(beside("fake-git-mode.txt")).unwrap_or_default();
    let mut err = std::io::stderr();
    let _ = writeln!(err, "Cloning into '{}'...", target.display());
    match mode.split_whitespace().next().unwrap_or("ok") {
        "auth" => {
            let _ = std::fs::create_dir_all(target.join(".git"));
            let _ = writeln!(err, "remote: Invalid username or token.");
            let _ = writeln!(
                err,
                "fatal: Authentication failed for 'https://github.com/o/r.git/'"
            );
            Some(ExitCode::from(128))
        }
        "fail" | "secret" => {
            let _ = std::fs::create_dir_all(&target);
            let _ = std::fs::write(target.join("partial"), "x");
            if mode.starts_with("secret") {
                let _ = writeln!(
                    err,
                    "fatal: unable to access 'https://user:hunter2@example.com/x.git/'"
                );
            }
            let _ = writeln!(err, "fatal: repository not found");
            Some(ExitCode::from(128))
        }
        "swap" => {
            let victim = mode.split_whitespace().nth(1).map(PathBuf::from)?;
            let at = mode
                .split_whitespace()
                .nth(2)
                .map_or_else(|| target.clone(), PathBuf::from);
            let _ = std::fs::remove_dir_all(&at);
            let _ = agora_platform::link_dir(&victim, &at);
            let _ = writeln!(err, "fatal: repository not found");
            Some(ExitCode::from(128))
        }
        "hang" => {
            let _ = std::fs::create_dir_all(&target);
            std::thread::sleep(Duration::from_secs(3600));
            Some(ExitCode::SUCCESS)
        }
        "swapparent" => {
            let mut words = mode.split_whitespace().skip(1).map(PathBuf::from);
            let (parent, victim) = (words.next()?, words.next()?);
            let mut moved = parent.clone().into_os_string();
            moved.push("-moved");
            if std::fs::rename(&parent, &moved)
                .and_then(|()| agora_platform::link_dir(&victim, &parent))
                .is_err()
            {
                let _ = std::fs::write(beside("fake-git-swap-failed.txt"), "x");
            }
            let _ = std::fs::create_dir_all(target.join(".git"));
            let _ = std::fs::write(target.join("README"), "fake\n");
            Some(ExitCode::SUCCESS)
        }
        "oktree" => {
            let _ = std::fs::create_dir_all(target.join(".git"));
            let _ = std::fs::write(target.join("README"), "fake\n");
            let _ = std::fs::create_dir_all(target.join("src"));
            let _ = std::fs::write(target.join("src").join("run.sh"), "#!/bin/sh\n");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(
                    target.join("src").join("run.sh"),
                    std::fs::Permissions::from_mode(0o755),
                );
                let _ = std::os::unix::fs::symlink("README", target.join("lnk"));
            }
            Some(ExitCode::SUCCESS)
        }
        "oksocket" => {
            let _ = std::fs::create_dir_all(target.join(".git"));
            let _ = std::fs::write(target.join("README"), "fake\n");
            #[cfg(unix)]
            {
                let _ = std::os::unix::net::UnixListener::bind(target.join("sock"));
            }
            Some(ExitCode::SUCCESS)
        }
        _ => {
            for p in [10, 50, 100] {
                let _ = write!(err, "Receiving objects: {p:3}% ({p}/100)\r");
                let _ = err.flush();
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = writeln!(err, "Receiving objects: 100% (100/100), done.");
            let _ = std::fs::create_dir_all(target.join(".git"));
            let _ = std::fs::write(target.join("README"), "fake\n");
            Some(ExitCode::SUCCESS)
        }
    }
}
