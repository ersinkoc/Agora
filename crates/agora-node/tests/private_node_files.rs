//! Issue #877: the node's own folders (its data: event buffer, session ledger, `hub-link`; its agents' mesh sockets) are closed to
//! every other user at start, also when an older version left them open. On Unix a folder's mode closes everything below it, which
//! is what is checked here; the Windows ACL is `agora_platform::restrict_to_owner`'s own and is checked on a real Windows machine.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use agora_node::daemon::{Node, NodeConfig};
use agora_node::supervisor::NodeLimits;

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

fn start(dir: &Path) -> Node {
    let manifests = dir.join("manifests");
    std::fs::create_dir_all(&manifests).unwrap();
    Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-test".into(),
        // Short path: Unix socket paths are limited to about 100 bytes.
        socket: dir.join("c.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(manifests),
        projects: vec![],
        limits: NodeLimits::default(),
    })
    .expect("start node")
}

fn fresh(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("agora-877-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
        .create(&dir)
        .unwrap();
    dir
}

#[test]
fn a_new_node_makes_its_data_and_mesh_folders_its_users_only() {
    let dir = fresh("new");
    let node = start(&dir);
    assert_eq!(mode(&dir.join("data")), 0o700);
    assert_eq!(mode(&dir.join("m")), 0o700);
    drop(node);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn folders_an_older_version_left_open_are_closed_at_the_next_start() {
    let dir = fresh("old");
    for sub in ["data", "data/events", "m"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
        std::fs::set_permissions(dir.join(sub), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::write(dir.join("data/hub-link"), "up\n").unwrap();
    std::fs::set_permissions(
        dir.join("data/hub-link"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let node = start(&dir);
    // The folder's mode is what keeps others out of everything below it (the files keep their own modes).
    assert_eq!(mode(&dir.join("data")), 0o700);
    assert_eq!(mode(&dir.join("m")), 0o700);
    drop(node);
    let _ = std::fs::remove_dir_all(&dir);
}

/// G019: a node killed while git listed an index from its private copy left `git-index-<pid>-<n>` in its data folder; the next start
/// removes it once the folder is its own. A second node on a folder in use touches nothing there.
#[test]
fn a_killed_runs_index_copy_is_removed_at_the_next_start_and_only_by_the_folders_node() {
    let dir = fresh("index-copies");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    // No process has this id: above every system's largest.
    let left = dir.join("data/git-index-99999999-0");
    // Written twenty minutes ago: a copy younger than ten minutes is never taken for a leftover.
    let leave = || {
        std::fs::write(&left, b"index").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&left)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(20 * 60))
            .unwrap();
    };
    leave();
    let node = start(&dir);
    assert!(!left.exists(), "the killed run's copy is removed");
    leave();
    let second = Node::start(&NodeConfig {
        resume_all: false,
        node_id: "node-test".into(),
        socket: dir.join("d.sock"),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: fake_agent_bin::guarded_manifests(dir.join("manifests")),
        projects: vec![],
        limits: NodeLimits::default(),
    });
    assert!(second.is_err(), "the folder is the first node's");
    assert!(
        left.exists(),
        "a node refused the folder removes nothing in it"
    );
    drop(node);
    let _ = std::fs::remove_dir_all(&dir);
}
