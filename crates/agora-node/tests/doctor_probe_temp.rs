#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `agora doctor` judges the node's confinement with a profile made for a worktree that does not exist (`/nonexistent-agora-doctor`).
//! Making a profile makes that worktree's private temp folder (`agora_node::sandbox::agent_temp`, macOS and Windows), and before, the
//! doctor left it in the system temp folder at every run. Its own test binary: the folder's name is fixed, so no other test may make it
//! meanwhile.

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::path::{Path, PathBuf};

#[test]
fn the_doctor_leaves_no_agent_temp_folder_behind() {
    if !agora_platform::sandbox_supported() {
        return;
    }
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("doctor-probe-temp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("policy"), "sandbox = worktree\n").unwrap();
    let probe = agora_node::sandbox::agent_temp(Path::new("/nonexistent-agora-doctor")).unwrap();
    // One a doctor of an earlier version left: not this run's.
    let _ = std::fs::remove_dir_all(&probe);
    let checks = agora_node::doctor::run(&agora_node::doctor::Inputs {
        data_dir: data,
        socket: root.join("node.sock"),
        manifests_dir: fake_agent_bin::guarded_manifests(root.join("manifests")),
        agora_home: root.join("home"),
    });
    let left = probe.exists();
    let _ = std::fs::remove_dir_all(&probe);
    let _ = std::fs::remove_dir_all(&root);
    assert!(!checks.is_empty());
    assert!(!left, "the doctor left {}", probe.display());
}
