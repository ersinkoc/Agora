//! t-5219 F2560: the agents' worktrees are copies of the person's projects, so the folder they are made in is the person's only. A
//! missing one is made 0700, one an older version left open is closed before a worktree is put in it, and one that belongs to another
//! user is refused before anything is made (`node.policy_denied`, rule `worktrees_not_owned`). On Windows the folder gets the
//! owner's ACL alone, as it is made and when an older version left it open; a folder that cannot be closed is only logged there.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_adapters::Manifest;
use agora_core::NodeId;
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, StartRequest, Supervisor, SupervisorConfig,
};
use agora_node::terminal::TerminalOptions;
#[cfg(unix)]
use agora_protocol::ErrorCode;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

fn git(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
        .output()
        .unwrap()
}

/// A repository with one commit, under a folder of its own.
fn repo(name: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("agora-pw-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let checkout = root.join("repo");
    std::fs::create_dir_all(&checkout).unwrap();
    assert!(git(&checkout, &["init", "-q", "-b", "main"])
        .status
        .success());
    std::fs::write(checkout.join("a.txt"), "a\n").unwrap();
    assert!(git(&checkout, &["add", "a.txt"]).status.success());
    assert!(git(&checkout, &["commit", "-q", "-m", "a"])
        .status
        .success());
    (root, checkout)
}

/// A supervisor whose one kind names a program that is not there: a start makes its worktree, then fails to launch.
fn supervisor(root: &Path) -> Supervisor {
    let missing = root.join("missing-agora-fake-agent");
    let manifest = Manifest::parse(&format!(
        "kind = \"fixture\"\ndisplay_name = \"Fixture\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [{}]\n",
        serde_json::to_string(&missing.to_string_lossy()).unwrap()
    ))
    .unwrap();
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("fixture"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    sup.register(manifest);
    sup
}

fn request(checkout: &Path, worktrees: &Path, name: &str) -> StartRequest {
    StartRequest {
        kind: "fixture".into(),
        checkout: checkout.to_path_buf(),
        worktree_root: worktrees.to_path_buf(),
        name: name.into(),
        base: None,
    }
}

#[cfg(unix)]
fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[cfg(unix)]
#[test]
fn a_worktree_is_made_only_in_a_folder_that_is_the_persons_only() {
    let (root, checkout) = repo("own");
    let mut sup = supervisor(&root);

    // Missing: made 0700, whatever the umask would give.
    let made = root.join("made").join("worktrees");
    let _ = sup.start(&request(&checkout, &made, "a"), Instant::now());
    assert_eq!(mode(&made), 0o700, "a worktrees folder the node made");

    // Left open by an older version: closed before the worktree is put in it.
    let open = root.join("open");
    std::fs::create_dir_all(&open).unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _ = sup.start(&request(&checkout, &open, "b"), Instant::now());
    assert_eq!(mode(&open), 0o700, "an open worktrees folder");
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn a_worktrees_folder_of_another_user_is_refused_before_anything_is_made() {
    // The filesystem root is another user's (root's) folder, unless the test runs as root: then there is no other user to use.
    let (root, checkout) = repo("other");
    if std::fs::metadata(&root).unwrap().uid() == std::fs::metadata("/").unwrap().uid() {
        let _ = std::fs::remove_dir_all(&root);
        return;
    }
    let before = mode(Path::new("/"));
    let mut sup = supervisor(&root);
    let err = sup
        .start(
            &request(&checkout, Path::new("/"), "agora-pw-refused"),
            Instant::now(),
        )
        .unwrap_err()
        .to_protocol();
    assert_eq!(err.code, ErrorCode::NodePolicyDenied, "{err:?}");
    assert_eq!(
        err.params.get("rule"),
        Some(&"worktrees_not_owned".into()),
        "{err:?}"
    );
    assert_eq!(mode(Path::new("/")), before);
    assert!(!Path::new("/agora-pw-refused").exists());
    let branches = git(&checkout, &["branch", "--list", "agent/*"]);
    assert!(
        branches.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&branches.stdout)
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The folder's access entries from its security descriptor (`icacls /save`, SDDL): each as (flags, account SID). SIDs, never names,
/// so the test reads the same in every language of Windows. `WD` is Everyone; `ID` in the flags marks an inherited entry.
#[cfg(windows)]
fn entries(p: &Path) -> Vec<(String, String)> {
    let saved = p.with_extension("acl");
    let out = Command::new("icacls")
        .arg(p)
        .arg("/save")
        .arg(&saved)
        .arg("/q")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let bytes = std::fs::read(&saved).unwrap();
    let _ = std::fs::remove_file(&saved);
    let wide: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let text = String::from_utf16_lossy(&wide);
    let sddl = text.lines().nth(1).unwrap_or_default();
    let dacl = sddl.split_once("D:").map(|(_, d)| d).unwrap_or_default();
    let dacl = dacl.split("S:").next().unwrap_or_default();
    dacl.split('(')
        .filter_map(|ace| ace.split(')').next())
        .filter(|ace| !ace.is_empty())
        .map(|ace| {
            let fields: Vec<&str> = ace.split(';').collect();
            let flags = fields.get(1).copied().unwrap_or_default().to_owned();
            let sid = fields.last().copied().unwrap_or_default().to_owned();
            (flags, sid)
        })
        .collect()
}

/// Whether Everyone is let in, and whether anything is inherited from the folder above.
#[cfg(windows)]
fn open_or_inherited(p: &Path) -> (bool, bool) {
    let e = entries(p);
    (
        e.iter().any(|(_, sid)| sid == "WD" || sid == "S-1-1-0"),
        e.iter().any(|(flags, _)| flags.contains("ID")),
    )
}

/// Windows: a worktrees folder lets no other user in. One a start makes gets the owner's access alone, not what its parent passes on;
/// one an older install left open (Everyone, inherited) is closed at the next start. Everyone stands in for another user.
#[cfg(windows)]
#[test]
fn a_windows_worktrees_folder_lets_no_other_user_in() {
    let (root, checkout) = repo("own-win");
    // The test's own folder is opened to Everyone, so what is inherited from it shows.
    let open = Command::new("icacls")
        .arg(&root)
        .args(["/grant", "*S-1-1-0:(OI)(CI)(M)"])
        .output()
        .unwrap();
    assert!(open.status.success(), "{open:?}");
    let mut sup = supervisor(&root);

    let made = root.join("made").join("worktrees");
    let _ = sup.start(&request(&checkout, &made, "a"), Instant::now());
    assert!(made.is_dir(), "the start made the worktrees folder");
    let made_entries = entries(&made);

    let old = root.join("old");
    std::fs::create_dir_all(&old).unwrap();
    let before = open_or_inherited(&old);
    let _ = sup.start(&request(&checkout, &old, "b"), Instant::now());
    let old_entries = entries(&old);
    let after = open_or_inherited(&old);
    let made_now = open_or_inherited(&made);
    let _ = std::fs::remove_dir_all(&root);

    assert_eq!(
        before,
        (true, true),
        "the old folder was open and inherited"
    );
    assert_eq!(
        made_now,
        (false, false),
        "a worktrees folder the node made: {made_entries:?}"
    );
    assert_eq!(
        after,
        (false, false),
        "an open worktrees folder: {old_entries:?}"
    );
}
