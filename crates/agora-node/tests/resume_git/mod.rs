use std::path::Path;

// ADR-0209: the folder can acquire a Git identity without moving an existing conversation.
pub fn git_in(folder: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .current_dir(folder)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn first_commit(folder: &Path) {
    git_in(folder, &["init", "-q"]);
    git_in(folder, &["commit", "--allow-empty", "-qm", "first"]);
}
