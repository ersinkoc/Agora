//! t-12834 (ADR-0083 Amendment B): where an agent's mesh socket is.
//!
//! Every agent has `<dir>/<agent>.sock`, except one that starts confined on a system whose rules for unix sockets name the socket's
//! file (`agora_platform::socket_rule_names_file`, Landlock ABI 9). A node that starts again binds a new file, which the rules of an
//! agent that kept running do not name, so such an agent gets a folder of its own, `<dir>/<agent>/`, its rule names the folder, and
//! the socket in it is `s`. The folder is made before the start and stays through the node's restarts, until the agent ends: that it
//! is there is the record of which of the two paths the run was given (it lies in the node's private folder, where no agent may write).

use agora_core::AgentId;
use std::io;
use std::path::{Path, PathBuf};

/// The socket's name in a folder of its own: short, a socket's path has 108 bytes at most.
const IN_FOLDER: &str = "s";
/// What `agora_platform::local_listen` locks beside it.
const LOCK: &str = "s.lock";

fn folder(dir: &Path, agent: &AgentId) -> PathBuf {
    dir.join(agent.as_str())
}

/// The path the agent was given (its folder is there), or is given without a folder.
pub fn path(dir: &Path, agent: &AgentId) -> PathBuf {
    let own = folder(dir, agent);
    // Never through a link: the folder is one this node made.
    if std::fs::symlink_metadata(&own).is_ok_and(|m| m.is_dir()) {
        own.join(IN_FOLDER)
    } else {
        dir.join(format!("{}.sock", agent.as_str()))
    }
}

/// Before a start: makes the agent's folder (`own`; one that is there stays the same folder), or takes back one a run before left.
pub fn prepare(dir: &Path, agent: &AgentId, own: bool) -> io::Result<()> {
    let at = folder(dir, agent);
    if !own {
        forget(&at.join(IN_FOLDER));
        return Ok(());
    }
    match std::fs::create_dir(&at) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    // What was there already is used only when it is a folder, never a file or where a link leads; another user's folder is refused
    // by the change of its mode below.
    if !std::fs::symlink_metadata(&at)?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    agora_platform::restrict_to_owner(&at)
}

/// The agent ended: its folder goes with its socket. Nothing for a socket without a folder of its own.
pub fn forget(socket: &Path) {
    if let Some(own) = in_folder(socket) {
        let _ = std::fs::remove_file(socket);
        // The listener leaves its lock file in place, for a next one at the same path; here it is closed and the folder goes.
        let _ = std::fs::remove_file(own.join(LOCK));
        let _ = std::fs::remove_dir(own);
    }
}

/// What a confined agent's rules name for its socket: the folder made for it, else the socket.
pub fn granted(socket: &Path) -> &Path {
    in_folder(socket).unwrap_or(socket)
}

fn in_folder(socket: &Path) -> Option<&Path> {
    (socket.file_name()? == IN_FOLDER)
        .then(|| socket.parent())
        .flatten()
}

/// At the node's start, once the agents that kept running are taken up: the folders of agents that ended while no node ran (`ended`).
/// Only a folder named as the node names its agents (`agent-N`).
pub fn sweep(dir: &Path, ended: impl Fn(&str) -> bool) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let folder = e.file_type().is_ok_and(|t| t.is_dir());
        if folder
            && e.file_name()
                .to_str()
                .is_some_and(|n| is_agent_id(n) && ended(n))
        {
            forget(&e.path().join(IN_FOLDER));
        }
    }
}

pub(crate) fn is_agent_id(name: &str) -> bool {
    name.strip_prefix("agent-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_says_which_path_a_run_was_given() {
        let dir = std::env::temp_dir().join(format!("agora-agent-socket-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = AgentId::new("agent-1");
        let flat = dir.join("agent-1.sock");
        let own = dir.join("agent-1").join("s");
        assert_eq!(path(&dir, &a), flat);
        assert_eq!(granted(&flat), flat);
        prepare(&dir, &a, true).unwrap();
        assert_eq!(path(&dir, &a), own);
        assert_eq!(granted(&own), dir.join("agent-1"));
        // Prepared again (a restart of the agent), the folder is the same one, whatever is in it.
        std::fs::write(&own, "").unwrap();
        prepare(&dir, &a, true).unwrap();
        assert!(own.exists());
        // One that is still running is kept, one that ended goes; a socket without a folder is not touched.
        std::fs::write(&flat, "").unwrap();
        sweep(&dir, |_| false);
        assert!(own.exists());
        sweep(&dir, |id| id == "agent-1");
        assert!(!dir.join("agent-1").exists() && flat.exists());
        // A start without a folder takes back what an earlier run left.
        prepare(&dir, &a, true).unwrap();
        prepare(&dir, &a, false).unwrap();
        assert_eq!(path(&dir, &a), flat);
        forget(&flat);
        assert!(flat.exists());
        // A folder that is not an agent's stays, and so does what is no folder; neither is taken for the agent's own.
        std::fs::create_dir(dir.join("other")).unwrap();
        sweep(&dir, |_| true);
        assert!(dir.join("other").exists());
        std::fs::write(dir.join("agent-1"), "").unwrap();
        assert!(prepare(&dir, &a, true).is_err() && dir.join("agent-1").is_file());
        #[cfg(unix)]
        {
            let b = AgentId::new("agent-2");
            std::os::unix::fs::symlink(dir.join("other"), dir.join("agent-2")).unwrap();
            assert!(prepare(&dir, &b, true).is_err());
            assert_eq!(path(&dir, &b), dir.join("agent-2.sock"));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Two restarts of the node: each serves the agent at the path it was given, in the very folder its rules name, and only the
    /// agent's end takes the folder. An agent that was given the plain path before keeps that one.
    #[cfg(unix)]
    #[test]
    fn an_agent_that_kept_running_finds_its_socket_in_the_same_folder() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("agora-kept-socket-{}", std::process::id()));
        let start = || {
            crate::mesh_server::MeshServer::new(&dir, agora_mesh::broker::Limits::default())
                .unwrap()
        };
        let info = |id: &str| agora_mesh::broker::AgentInfo {
            id: AgentId::new(id),
            kind: "claude".into(),
            node: "n".into(),
            project: "p".into(),
            label: id.into(),
            worktree: "/tmp".into(),
            state: "idle".into(),
        };
        let own = dir.join("a").join("s");
        let mut node = start();
        node.place_socket(&AgentId::new("a"), true).unwrap();
        assert_eq!(node.register(info("a")).unwrap(), own);
        let made = std::fs::metadata(dir.join("a")).unwrap();
        assert_eq!(made.permissions().mode() & 0o777, 0o700);
        for _ in 0..2 {
            drop(node);
            node = start();
            node.sweep_socket_folders(|_| false);
            assert_eq!(node.register(info("a")).unwrap(), own);
            assert_eq!(node.register(info("b")).unwrap(), dir.join("b.sock"));
            assert_eq!(std::fs::metadata(dir.join("a")).unwrap().ino(), made.ino());
            std::os::unix::net::UnixStream::connect(&own).unwrap();
        }
        node.unregister(&AgentId::new("a"));
        assert!(!dir.join("a").exists());
        drop(node);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
