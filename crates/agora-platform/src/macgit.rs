//! t-13694: `git` on a Mac without Apple's command-line tools. `/usr/bin/git` is there on every Mac, but without the tools it is only a
//! stand-in: each call opens a dialog that offers to install them and then fails. The node asks git by itself, often, so it must not
//! call the stand-in. `xcode-select -p` tells whether the tools are there and opens nothing.

use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// Where a developer folder holds its git.
const GIT_IN_TOOLS: &str = "usr/bin/git";
/// The folder `xcode-select --install` fills.
const COMMAND_LINE_TOOLS: &str = "Library/Developer/CommandLineTools";
const XCODE: &str = "Applications/Xcode.app/Contents/Developer";
/// The link `xcode-select --switch` writes.
const CHOSEN: &str = "var/db/xcode_select_link";

/// What decides the answer of `xcode-select -p`: the chosen folder, and whether there is a git in it, in the command-line tools and in
/// Xcode. While this stays the same, the answer does.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    chosen: Option<PathBuf>,
    git_in: [bool; 3],
}

/// Apple's files below `root` (`/`; a scratch folder in a test), and the last answer about them.
pub(crate) struct AppleGit {
    root: PathBuf,
    last: Mutex<Option<(Seen, bool)>>,
}

impl AppleGit {
    pub(crate) const fn new(root: PathBuf) -> Self {
        Self {
            root,
            last: Mutex::new(None),
        }
    }

    /// The program to start for `git`: the name as it is, or, where that is Apple's stand-in with no tools behind it, the git the tools
    /// would bring. That file is not there, so the start fails as on a machine without git, and works once the tools are installed.
    pub(crate) fn program(&self, path: Option<&OsStr>) -> PathBuf {
        if self.is_stand_in(path) {
            self.root.join(COMMAND_LINE_TOOLS).join(GIT_IN_TOOLS)
        } else {
            PathBuf::from("git")
        }
    }

    pub(crate) fn is_stand_in(&self, path: Option<&OsStr>) -> bool {
        let Some(first) = path.and_then(first_git) else {
            return false;
        };
        let real = |p: &Path| std::fs::canonicalize(p).ok();
        let apples = real(&self.root.join("usr/bin/git"));
        apples.is_some() && real(&first) == apples && !self.tools()
    }

    /// Whether the tools are there. Asked again only when what it depends on has changed; callers at the same time wait for one answer.
    fn tools(&self) -> bool {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let seen = self.look();
        if let Some((before, answer)) = last.as_ref() {
            if *before == seen {
                return *answer;
            }
        }
        let answer = self.ask();
        *last = Some((seen, answer));
        answer
    }

    fn look(&self) -> Seen {
        let chosen = std::fs::read_link(self.root.join(CHOSEN)).ok();
        let has = |folder: &Path| folder.join(GIT_IN_TOOLS).exists();
        Seen {
            git_in: [
                chosen.as_deref().is_some_and(has),
                has(&self.root.join(COMMAND_LINE_TOOLS)),
                has(&self.root.join(XCODE)),
            ],
            chosen,
        }
    }

    /// `xcode-select -p`: it fails when no folder is set up, and may name one that is gone. If it cannot be started, nothing is known
    /// and git is called as before.
    fn ask(&self) -> bool {
        let Ok(out) = Command::new(self.root.join("usr/bin/xcode-select"))
            .arg("-p")
            .stdin(Stdio::null())
            .output()
        else {
            return true;
        };
        let folder = OsString::from(String::from_utf8_lossy(&out.stdout).trim());
        out.status.success() && !folder.is_empty() && Path::new(&folder).join(GIT_IN_TOOLS).exists()
    }
}

/// The `git` a start by name takes: the first on `path` that can run.
fn first_git(path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join("git"))
        .find(|p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

/// This Mac's own. A test seam, in debug builds only: `AGORA_APPLE_ROOT` naming a folder by its full path stands in for `/`, so a test
/// plays a Mac without the tools and never opens Apple's dialog. A release build ignores it.
pub(crate) fn this_mac() -> &'static AppleGit {
    static MAC: std::sync::OnceLock<AppleGit> = std::sync::OnceLock::new();
    MAC.get_or_init(|| {
        let given = std::env::var_os("AGORA_APPLE_ROOT").map(PathBuf::from);
        AppleGit::new(
            given
                .filter(|p| cfg!(debug_assertions) && p.is_absolute())
                .unwrap_or_else(|| PathBuf::from("/")),
        )
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::fs;

    struct Mac(PathBuf);
    impl Drop for Mac {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Mac {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("agora-macgit-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let mac = Mac(root);
            mac.program("usr/bin/git", "exit 1");
            mac.answers(
                "echo 'xcode-select: error: unable to get active developer directory' >&2; exit 2",
            );
            mac
        }
        fn program(&self, at: &str, body: &str) {
            let p = self.0.join(at);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            // A new file each time: one that is running cannot be written on some systems.
            let _ = fs::remove_file(&p);
            fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
        fn answers(&self, body: &str) {
            let asked = self.0.join("asked");
            self.program(
                "usr/bin/xcode-select",
                &format!("echo \"$*\" >> '{}'\n{body}", asked.display()),
            );
        }
        fn asked(&self) -> usize {
            fs::read_to_string(self.0.join("asked")).map_or(0, |t| t.lines().count())
        }
        fn path(&self) -> OsString {
            self.0.join("usr/bin").into_os_string()
        }
    }

    #[test]
    fn the_stand_in_is_never_named_until_the_tools_are_there_and_they_are_asked_for_once() {
        let mac = Mac::new("install");
        let apple = AppleGit::new(mac.0.clone());
        let tools = mac.0.join("Library/Developer/CommandLineTools");
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    assert_eq!(apple.program(Some(&mac.path())), tools.join("usr/bin/git"));
                });
            }
        });
        assert_eq!(mac.asked(), 1);
        // The installer makes the folder before its git is in it.
        fs::create_dir_all(&tools).unwrap();
        assert!(apple.is_stand_in(Some(&mac.path())));
        assert_eq!(mac.asked(), 1);
        mac.answers(&format!("echo '{}'", tools.display()));
        mac.program("Library/Developer/CommandLineTools/usr/bin/git", "exit 0");
        for _ in 0..3 {
            assert_eq!(apple.program(Some(&mac.path())), Path::new("git"));
        }
        assert_eq!(mac.asked(), 2);
        // Removed again: `xcode-select -p` still names the chosen folder, which is gone.
        fs::remove_dir_all(&tools).unwrap();
        assert!(apple.is_stand_in(Some(&mac.path())));
        assert_eq!(mac.asked(), 3);
    }

    #[test]
    fn another_git_first_on_the_path_and_no_git_at_all_are_left_alone() {
        let mac = Mac::new("other");
        let apple = AppleGit::new(mac.0.clone());
        mac.program("opt/homebrew/bin/git", "exit 0");
        let brew = mac.0.join("opt/homebrew/bin");
        let both = std::env::join_paths([brew.as_os_str(), &mac.path()]).unwrap();
        assert_eq!(apple.program(Some(&both)), Path::new("git"));
        assert_eq!(
            apple.program(Some(mac.0.join("none").as_os_str())),
            Path::new("git")
        );
        assert_eq!(apple.program(None), Path::new("git"));
        assert_eq!(mac.asked(), 0);
        // By a link it is still Apple's.
        fs::create_dir_all(mac.0.join("bin")).unwrap();
        std::os::unix::fs::symlink(mac.0.join("usr/bin/git"), mac.0.join("bin/git")).unwrap();
        assert!(apple.is_stand_in(Some(mac.0.join("bin").as_os_str())));
    }

    #[test]
    fn a_mac_without_xcode_select_calls_git_as_before() {
        let mac = Mac::new("none");
        fs::remove_file(mac.0.join("usr/bin/xcode-select")).unwrap();
        let apple = AppleGit::new(mac.0.clone());
        assert_eq!(apple.program(Some(&mac.path())), Path::new("git"));
    }
}
