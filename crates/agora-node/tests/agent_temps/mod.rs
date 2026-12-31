//! The private temp folders (`agora_node::sandbox::agent_temp`) of the confined agents a test started below its own folder. The node
//! removes one only with its worktree, and a test removes its folder instead, so before, every run left `agora-agent-*` folders in the
//! system temp folder (macOS and Windows). Call [`remove_below`] before the test's folder itself is removed, once its agents have ended.

use std::path::Path;

/// Removes the agent temp folder of every folder at most six levels below `root` (by its name and by its real path, as a
/// worktree may have been named either way).
pub fn remove_below(root: &Path) {
    let mut todo = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = todo.pop() {
        for d in [Some(dir.clone()), std::fs::canonicalize(&dir).ok()]
            .into_iter()
            .flatten()
        {
            if let Some(temp) = agora_node::sandbox::agent_temp(&d) {
                let _ = std::fs::remove_dir_all(temp);
            }
        }
        if depth == 6 {
            continue;
        }
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                todo.push((e.path(), depth + 1));
            }
        }
    }
}
