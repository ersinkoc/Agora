//! The confined-agent tests need their target folder outside `/tmp` where the node refuses protected paths (Linux).
//!
//! Those tests keep the node's folders, the control token and the "outside" folders under `CARGO_TARGET_TMPDIR`. On Linux every
//! confined agent may also write `/tmp` (`sandbox.rs`, the profile's `write` list), and a grant that reaches a protected path is
//! refused, so with the target folder under `/tmp` every confined start fails with `SandboxRefused(…, "worktree",
//! "protected_path_reachable")`, `"control_token_reachable"` or `agent.sandbox_unavailable`. This test fails first and says why
//! (`docs/design/testing.md`).

use std::path::Path;

#[test]
fn the_target_folder_lies_outside_tmp() {
    if !agora_platform::PROTECTED_PATHS_BY_REFUSAL {
        return;
    }
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let target = canonical(Path::new(env!("CARGO_TARGET_TMPDIR")));
    let tmp = canonical(Path::new("/tmp"));
    assert!(
        !target.starts_with(&tmp),
        "the target folder {} lies under /tmp: every confined agent may write /tmp on Linux, so the node refuses to start the \
         confined agents of these tests (protected_path_reachable, control_token_reachable). Set CARGO_TARGET_DIR outside /tmp, \
         e.g. under ~/.cache (docs/design/testing.md).",
        target.display()
    );
}
