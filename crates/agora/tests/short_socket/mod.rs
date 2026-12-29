//! #1040 (after #926, #1031): the folder for a test node's control socket, or its whole home (`AGORA_HOME`). A copy of
//! `crates/agora-node/tests/short_socket` (#1039) for this crate's tests, whose shared support moves the
//! test process's home folder and keeps the person's in `AGORA_TEST_REAL_HOME`.
//!
//! - **Short.** A unix socket path must be shorter than SUN_LEN (108 bytes on Linux, 104 on macOS), and the node puts its agents'
//!   mesh sockets beside the control socket (`<folder>/m/agent-N.sock`). Under a deep checkout a folder below the target folder
//!   does not fit. On Windows the path is hashed into a named pipe, so this length check does not apply.
//! - **Out of a confined agent's reach.** The control token sits beside the socket (`<socket>.token`, ADR-0082), and a node refuses
//!   to start a confined agent whose profile reaches it (`control_token_reachable`). On Linux an agent may write all of `/tmp`, so
//!   the system temp folder is no place for it when `TMPDIR` is unset or below `/tmp`.
//!
//! The first place that is both: the test's own folder, a folder in the system temp folder, or one in the real home folder.
#![allow(dead_code)]

use agora_node::sandbox::{Level, SandboxPolicy};
use std::path::{Path, PathBuf};

/// The longest folder used: `<folder>/m/agent-NNNN.sock` adds 20 bytes and stays below macOS's 104.
const MAX_UNIX: usize = 80;

/// A test root for a node and its project. Leave room for the node subfolder too.
/// The fake agent accepts these fixtures only under Cargo's or the system's temporary folder.
pub fn fixture_root(preferred: PathBuf) -> PathBuf {
    let fits = |root: &Path| root.join("node").as_os_str().len() <= MAX_UNIX;
    if cfg!(windows) || fits(&preferred) {
        return preferred;
    }
    let mut nonce = [0; 8];
    getrandom::getrandom(&mut nonce).expect("fixture name");
    let name = format!("ag-{:016x}", u64::from_ne_bytes(nonce));
    let compact = preferred.with_file_name(&name);
    let temp = std::env::temp_dir().join(name);
    if fits(&compact) || reachable(&temp) {
        compact
    } else {
        temp
    }
}

/// A folder for sockets; one made here is removed on drop.
pub struct SocketDir {
    path: PathBuf,
    own: bool,
}

impl SocketDir {
    /// `preferred` (the test's own folder, which the test removes) if it fits; otherwise a new `agora-<tag>-<pid>` folder in the
    /// system temp folder or a `.tmp-test-agora-<tag>-<pid>` folder in the real home folder. Panics, naming the folders tried, when
    /// no place fits.
    pub fn new(preferred: &Path, tag: &str) -> Self {
        let name = format!("agora-{tag}-{}", std::process::id());
        let mut tried = Vec::new();
        let candidates = std::iter::once((preferred.to_path_buf(), false))
            .chain(std::iter::once((std::env::temp_dir().join(&name), true)))
            .chain(
                // Named so that nothing matching `~/.agora*` (the node's own folders) can be taken for it.
                real_home().map(|h| (h.join(format!(".tmp-test-{name}")), true)),
            );
        for (path, own) in candidates {
            if !cfg!(windows) && path.as_os_str().len() > MAX_UNIX {
                tried.push(path);
                continue;
            }
            if own {
                let _ = std::fs::remove_dir_all(&path);
            }
            if std::fs::create_dir_all(&path).is_ok() && !reachable(&path) {
                return Self { path, own };
            }
            if own {
                let _ = std::fs::remove_dir_all(&path);
            }
            tried.push(path);
        }
        panic!("no short folder out of a confined agent's reach for the node's socket; tried {tried:?}");
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The socket `name` in this folder.
    pub fn socket(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for SocketDir {
    fn drop(&mut self) {
        if self.own {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// The home folder this test process was started with: `fake_agent_bin::scratch_home` moves `HOME` before the first node starts.
fn real_home() -> Option<PathBuf> {
    std::env::var_os("AGORA_TEST_REAL_HOME")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())
}

/// Whether a confined agent could read or write a control token in `dir`, by the node's own rule. Only where the node keeps a
/// control token (Linux); elsewhere any short folder does. The agent here is a program named without a folder; the folders these
/// tests start agents from (`target/debug`, `/bin`) hold none of the places tried.
fn reachable(dir: &Path) -> bool {
    if !agora_platform::CONTROL_TOKEN_REQUIRED {
        return false;
    }
    let policy = SandboxPolicy {
        level: Level::Worktree,
        ..SandboxPolicy::default()
    };
    let worktree = Path::new("/agora-test-worktree-that-does-not-exist");
    policy
        .profile("probe", None, worktree, "agent")
        .is_some_and(|p| policy.path_reachable(&dir.join("n.sock.token"), &p))
}
