//! t-5325: the node's own private refs (`refs/agora/...`, the checkpoint fetch's) are written by the node itself, below the held common
//! Git folder ([`agora_platform::ConfinedDir`]), never through git's ref backend. git's backend appends to a reflog that already exists
//! at the ref's name, whatever `core.logAllRefUpdates` says: an agent that plants a link there between the node's check and git's write
//! would have the node append to another file (t-4618's last C1 window).
//!
//! - Every folder of the ref is opened without following a link (made when missing, its parent synced); `<leaf>.lock` is created
//!   exclusively, as git does, so the node and a person's git never write the ref at once; `"<oid>\n"` is written, synced and renamed
//!   over the ref (the name is replaced: a second name of the old file elsewhere is never written); the folder is synced. Nothing under
//!   `logs/` is opened. The write is forced: the checkpoint's refspecs are `+`, and a loose ref wins over a `packed-refs` entry.
//! - Only a checkout whose refs are files: a reftable one is refused ([`refs_are_files`], from the checked config).
//! - A `<ref>.lock` left by a node (or a git) that crashed while writing blocks every later write of that ref, as it does for git:
//!   the write waits [`LOCK_WAIT`] (never past the caller's deadline), then is refused as [`GitError::PrivateRefLocked`] with the
//!   lock's path, which the transfer names to the person (`task.checkpoint_ref_locked`); the person removes the lock file. The node
//!   never removes a lock it did not make: it may be a git's that is still writing.
//! - Windows: renaming over the ref fails instead of replacing it while another process (a git reading the ref) holds it open; the
//!   rename is tried again for up to [`LOCK_WAIT`] (never past the deadline), then the write is refused and the lock removed.
//!
//! Removal ([`remove_folder`], t-5325): a checkpoint's refs are removed the same way, never by `git update-ref -d`, `branch -D`, prune
//! or gc, which unlink the ref's log by path and so delete through a folder link planted at the log's place. The ref folder and the
//! log folder of the same name are opened from the held common Git folder without following a link (none made), every entry is
//! checked first (a link, a folder or anything that is not a plain file anywhere refuses the whole removal; a `.lock` in it is a
//! writer at work, so nothing is removed), then the files are unlinked through the held folders and the empty folders removed.
//! `packed-refs` is never read or written: a checkpoint ref a `git pack-refs` or gc packed stays there until the person deletes
//! `refs/agora` (it keeps a few objects alive; rewriting the person's packed refs by hand is the one place a mistake corrupts them).

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use agora_platform::ConfinedDir;

use super::{GitError, PrivateRefRefusal};

/// The only refs this module writes: the node's own.
const PREFIX: &str = "refs/agora/";
/// How long a write waits for a lock someone else holds (git holds one for milliseconds).
const LOCK_WAIT: Duration = Duration::from_secs(2);

fn refused(why: PrivateRefRefusal) -> GitError {
    GitError::PrivateRef(why)
}

fn io(e: std::io::Error) -> GitError {
    if agora_platform::not_confined(&e) {
        refused(PrivateRefRefusal::Link)
    } else {
        GitError::Io(e.to_string())
    }
}

/// Whether a checkout with this `extensions.refStorage` keeps its refs as files (`files`); reftable does not.
pub(crate) fn refs_are_files(ref_storage: &str) -> bool {
    ref_storage.trim().eq_ignore_ascii_case("files")
}

/// A full object id: 40 (SHA-1) or 64 (SHA-256) lower-case hex digits.
fn is_oid(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64)
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The ref's folders and its leaf, refused unless it is one of the node's own and every part is a plain name.
fn parts(name: &str) -> Result<(Vec<&str>, &str), GitError> {
    if !name.starts_with(PREFIX) || name.len() > 256 {
        return Err(refused(PrivateRefRefusal::Name));
    }
    let all: Vec<&str> = name.split('/').collect();
    if !all.iter().all(|c| parts_plain(c)) {
        return Err(refused(PrivateRefRefusal::Name));
    }
    let (leaf, dirs) = all
        .split_last()
        .ok_or_else(|| refused(PrivateRefRefusal::Name))?;
    Ok((dirs.to_vec(), leaf))
}

/// The folder `dirs` below `root`, each step opened without following a link and made when missing; each folder's parent is synced
/// after the step, so a folder made here survives a crash with the ref in it.
fn walk(root: &ConfinedDir, dirs: &[&str]) -> std::io::Result<ConfinedDir> {
    let (first, rest) = dirs
        .split_first()
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    let mut cur = root.subdir(OsStr::new(first), true)?;
    root.sync()?;
    for d in rest {
        let next = cur.subdir(OsStr::new(d), true)?;
        cur.sync()?;
        cur = next;
    }
    Ok(cur)
}

/// Writes `oid` into the node's private ref `name` below `common`, the checkout's held common Git folder, as the module documentation
/// describes. [`GitError::PrivateRef`] when a link stands on the way, the name is not the node's, the id is not a full one, or the
/// lock stays taken ([`GitError::PrivateRefLocked`]). Neither wait goes past `deadline`.
pub(crate) fn write_ref(
    common: &ConfinedDir,
    name: &str,
    oid: &str,
    deadline: Instant,
) -> Result<(), GitError> {
    if !is_oid(oid) {
        return Err(refused(PrivateRefRefusal::Oid));
    }
    let (dirs, leaf) = parts(name)?;
    let dir = walk(common, &dirs).map_err(io)?;
    let lock_name = format!("{leaf}.lock");
    let lock = OsStr::new(&lock_name);
    let until = (Instant::now() + LOCK_WAIT).min(deadline);
    let mut file = loop {
        match dir.create_new(lock, 0o644) {
            Ok(f) => break f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                // Where the person finds it: the held folder's real place (the name below the common folder if that is unknown).
                let at = dir
                    .real_path()
                    .map(|p| p.join(&lock_name))
                    .unwrap_or_else(|_| PathBuf::from(format!("{name}.lock")));
                return Err(GitError::PrivateRefLocked(at));
            }
            Err(e) => return Err(io(e)),
        }
    };
    let written = file
        .write_all(format!("{oid}\n").as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| GitError::Io(e.to_string()))
        .and_then(|()| rename_waiting(&dir, &file, lock, OsStr::new(leaf), deadline))
        .and_then(|()| dir.sync().map_err(io));
    if written.is_err() {
        // Only the lock this call made, and only while the name is still that file.
        let _ = dir.remove_owned(&file, lock);
    }
    written
}

/// `rename_over`, tried again for up to [`LOCK_WAIT`] (never past `deadline`) on Windows, where a ref another process holds open cannot
/// be replaced.
fn rename_waiting(
    dir: &ConfinedDir,
    file: &std::fs::File,
    from: &OsStr,
    to: &OsStr,
    deadline: Instant,
) -> Result<(), GitError> {
    let until = (Instant::now() + LOCK_WAIT).min(deadline);
    loop {
        match dir.rename_over(file, from, to) {
            Ok(()) => return Ok(()),
            Err(e) if agora_platform::not_confined(&e) => return Err(io(e)),
            Err(_) if cfg!(windows) && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(e) => return Err(io(e)),
        }
    }
}

/// What [`remove_folder`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Removal {
    /// Neither the ref folder nor its log folder is there.
    Nothing,
    Done,
    /// A ref in it was written after the cutoff: kept.
    Young,
}

/// The most entries one checkpoint's folder may hold for a removal (a checkpoint has its branch, or one ref per commit).
const MAX_REMOVED: usize = 1024;

/// The existing folder `dirs` below `root`, each step opened without following a link and none made (`None`: a step is missing).
fn walk_existing(root: &ConfinedDir, dirs: &[&str]) -> Result<Option<ConfinedDir>, GitError> {
    let mut cur: Option<ConfinedDir> = None;
    for d in dirs {
        let here = cur.as_ref().unwrap_or(root);
        match here.entry(OsStr::new(d)).map_err(io)? {
            None => return Ok(None),
            Some(e) if e.kind == agora_platform::EntryKind::Folder => {
                cur = Some(here.subdir(OsStr::new(d), false).map_err(io)?);
            }
            Some(_) => return Err(refused(PrivateRefRefusal::Link)),
        }
    }
    Ok(cur)
}

/// A checked folder and its entries (name, last written).
type Checked = (ConfinedDir, Vec<(OsString, SystemTime)>);

/// The folder `leaf` in `parent` with its entries, each a plain file with a plain name (when it is there): anything else refuses.
fn checked(parent: &ConfinedDir, leaf: &str) -> Result<Option<Checked>, GitError> {
    match parent.entry(OsStr::new(leaf)).map_err(io)? {
        None => return Ok(None),
        Some(e) if e.kind == agora_platform::EntryKind::Folder => {}
        Some(_) => return Err(refused(PrivateRefRefusal::Link)),
    }
    let dir = parent.subdir(OsStr::new(leaf), false).map_err(io)?;
    let mut items = Vec::new();
    let mut too_many = false;
    dir.visit(|item| {
        if items.len() >= MAX_REMOVED {
            too_many = true;
            return std::ops::ControlFlow::Break(());
        }
        items.push((item.name, item.modified));
        std::ops::ControlFlow::Continue(())
    })
    .map_err(io)?;
    if too_many {
        return Err(refused(PrivateRefRefusal::Name));
    }
    for (name, _) in &items {
        let text = name
            .to_str()
            .ok_or_else(|| refused(PrivateRefRefusal::Name))?;
        if text.ends_with(".lock") {
            let at = dir
                .real_path()
                .map(|p| p.join(text))
                .unwrap_or_else(|_| PathBuf::from(text));
            return Err(GitError::PrivateRefLocked(at));
        }
        if !parts_plain(text) {
            return Err(refused(PrivateRefRefusal::Name));
        }
        match dir.entry(name).map_err(io)? {
            Some(e) if e.kind == agora_platform::EntryKind::File => {}
            // Gone since it was listed: nothing to remove.
            None => {}
            Some(_) => return Err(refused(PrivateRefRefusal::Link)),
        }
    }
    Ok(Some((dir, items)))
}

/// One plain ref name component, as [`parts`] takes them.
fn parts_plain(c: &str) -> bool {
    !c.is_empty()
        && c != "."
        && c != ".."
        && !c.ends_with(".lock")
        && c.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The folders right inside the node's private ref folder `folder` (e.g. each checkpoint's in `refs/agora/checkpoint`), by name: none
/// when it is not there. A link on the way refuses; an entry that is not a folder with a plain name is left out.
pub(crate) fn subfolders(common: &ConfinedDir, folder: &str) -> Result<Vec<String>, GitError> {
    let (dirs, leaf) = parts(folder)?;
    let mut path = dirs.clone();
    path.push(leaf);
    let Some(dir) = walk_existing(common, &path)? else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    dir.visit(|item| {
        if names.len() >= MAX_REMOVED {
            return std::ops::ControlFlow::Break(());
        }
        if let Some(name) = item.name.to_str().filter(|n| item.is_dir && parts_plain(n)) {
            names.push(name.to_string());
        }
        std::ops::ControlFlow::Continue(())
    })
    .map_err(io)?;
    Ok(names)
}

/// Removes the node's private ref folder `folder` (`refs/agora/...`, e.g. one checkpoint's `refs/agora/checkpoint/<hex>`) and the log
/// folder of the same name below `common`, the checkout's held common Git folder, as the module documentation describes. With `cutoff`,
/// a folder holding a ref written after it is kept ([`Removal::Young`]). [`GitError::PrivateRef`] when a link or anything that is not
/// a plain file stands on the way or in either folder (nothing is removed then), [`GitError::PrivateRefLocked`] when a `.lock` is in
/// one (a writer at work). `packed-refs` is never touched.
pub(crate) fn remove_folder(
    common: &ConfinedDir,
    folder: &str,
    cutoff: Option<SystemTime>,
) -> Result<Removal, GitError> {
    let (dirs, leaf) = parts(folder)?;
    let mut log_dirs = vec!["logs"];
    log_dirs.extend_from_slice(&dirs);
    // Every check before any removal: a link in either tree refuses the whole of it.
    let refs_parent = walk_existing(common, &dirs)?;
    let logs_parent = walk_existing(common, &log_dirs)?;
    let refs = match &refs_parent {
        Some(p) => checked(p, leaf)?,
        None => None,
    };
    let logs = match &logs_parent {
        Some(p) => checked(p, leaf)?,
        None => None,
    };
    if refs.is_none() && logs.is_none() {
        return Ok(Removal::Nothing);
    }
    if let (Some(cutoff), Some((_, items))) = (cutoff, &refs) {
        if items.iter().any(|(_, modified)| *modified > cutoff) {
            return Ok(Removal::Young);
        }
    }
    for (parent, found) in [(refs_parent, refs), (logs_parent, logs)] {
        let (Some(parent), Some((dir, items))) = (parent, found) else {
            continue;
        };
        for (name, _) in &items {
            match dir.remove_file(name) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io(e)),
            }
        }
        dir.sync().map_err(io)?;
        drop(dir);
        // A file a git wrote there since the check keeps the folder; it is removed at a later removal.
        match parent.remove_dir(OsStr::new(leaf)) {
            Ok(()) => parent.sync().map_err(io)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => {}
            Err(e) => return Err(io(e)),
        }
    }
    Ok(Removal::Done)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // No global config: an identity of its own, since Linux cannot guess an email from a host with no domain.
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@x")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@x")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A repository with one commit; returns (folder, its common Git folder, the commit's id).
    fn repo(tag: &str) -> (PathBuf, PathBuf, String) {
        crate::git::test_slots::enter();
        let dir = std::env::temp_dir().join(format!("agora-pref-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        git(
            &dir,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@x",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "a",
            ],
        );
        let head = git(&dir, &["rev-parse", "HEAD"]);
        (dir.clone(), dir.join(".git"), head)
    }

    fn held(common: &Path) -> ConfinedDir {
        ConfinedDir::open_root(common).unwrap()
    }

    const NAME: &str = "refs/agora/checkpoint/742d31/branch";

    /// A deadline past every wait.
    fn later() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    fn refusal(e: &GitError) -> Option<PrivateRefRefusal> {
        match e {
            GitError::PrivateRef(r) => Some(*r),
            _ => None,
        }
    }

    #[test]
    fn a_private_ref_is_written_with_no_reflog_and_git_reads_it() {
        let (dir, common, head) = repo("write");
        git(&dir, &["config", "core.logAllRefUpdates", "always"]);
        write_ref(&held(&common), NAME, &head, later()).unwrap();
        assert_eq!(git(&dir, &["rev-parse", NAME]), head);
        assert!(!common.join("logs/refs/agora").exists(), "no reflog");
        assert!(!common.join(format!("{NAME}.lock")).exists());
        // Forced: a second write replaces the first.
        let other = git(&dir, &["commit-tree", "-m", "b", "HEAD^{tree}"]);
        write_ref(&held(&common), NAME, &other, later()).unwrap();
        assert_eq!(git(&dir, &["rev-parse", NAME]), other);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A symbolic ref (`ref: ...`) at the private name is replaced, never followed: the branch it names is unchanged, as with
    /// `update-ref`'s `no-deref`.
    #[test]
    fn a_symbolic_ref_at_the_name_is_replaced_not_followed() {
        let (dir, common, head) = repo("symref");
        std::fs::create_dir_all(common.join("refs/agora/checkpoint/742d31")).unwrap();
        std::fs::write(common.join(NAME), "ref: refs/heads/main\n").unwrap();
        let other = git(&dir, &["commit-tree", "-m", "b", "HEAD^{tree}"]);
        write_ref(&held(&common), NAME, &other, later()).unwrap();
        assert_eq!(git(&dir, &["rev-parse", "refs/heads/main"]), head);
        assert_eq!(
            std::fs::read_to_string(common.join(NAME)).unwrap(),
            format!("{other}\n")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_loose_write_wins_over_a_packed_entry() {
        let (dir, common, head) = repo("packed");
        write_ref(&held(&common), NAME, &head, later()).unwrap();
        git(&dir, &["pack-refs", "--all"]);
        assert!(!common.join(NAME).exists(), "packed away");
        let other = git(&dir, &["commit-tree", "-m", "b", "HEAD^{tree}"]);
        write_ref(&held(&common), NAME, &other, later()).unwrap();
        assert_eq!(git(&dir, &["rev-parse", NAME]), other);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The refusal names the lock where the person finds it (t-5325 review), and the wait never goes past the caller's deadline.
    #[test]
    fn a_lock_someone_else_holds_is_waited_for_then_refused_and_left_alone() {
        let (dir, common, head) = repo("locked");
        std::fs::create_dir_all(common.join("refs/agora/checkpoint/742d31")).unwrap();
        std::fs::write(common.join(format!("{NAME}.lock")), "theirs").unwrap();
        let began = Instant::now();
        let e = write_ref(&held(&common), NAME, &head, later()).unwrap_err();
        assert!(began.elapsed() >= LOCK_WAIT, "waited for the lock");
        let real = std::fs::canonicalize(&common)
            .unwrap()
            .join(format!("{NAME}.lock"));
        assert!(
            matches!(&e, GitError::PrivateRefLocked(at) if *at == real),
            "{e:?}"
        );
        let began = Instant::now();
        let e = write_ref(
            &held(&common),
            NAME,
            &head,
            began + Duration::from_millis(200),
        )
        .unwrap_err();
        assert!(matches!(e, GitError::PrivateRefLocked(_)), "{e:?}");
        assert!(
            began.elapsed() < Duration::from_millis(1500),
            "bounded by the deadline: {:?}",
            began.elapsed()
        );
        assert_eq!(
            std::fs::read_to_string(common.join(format!("{NAME}.lock"))).unwrap(),
            "theirs"
        );
        assert!(!common.join(NAME).exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_the_nodes_own_names_and_full_ids_are_written() {
        let (dir, common, head) = repo("names");
        for bad in [
            "refs/heads/main",
            "refs/agora/../heads/x",
            "refs/agora/x.lock",
            "refs/agora/a b",
            "refs/agora/",
        ] {
            let e = write_ref(&held(&common), bad, &head, later()).unwrap_err();
            assert_eq!(refusal(&e), Some(PrivateRefRefusal::Name), "{bad}");
        }
        for bad in ["abc".to_string(), head.to_uppercase()] {
            let e = write_ref(&held(&common), NAME, &bad, later()).unwrap_err();
            assert_eq!(refusal(&e), Some(PrivateRefRefusal::Oid), "{bad}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_files_ref_storage_is_files() {
        assert!(refs_are_files("files"));
        assert!(refs_are_files("FILES"));
        assert!(!refs_are_files("reftable"));
        assert!(!refs_are_files(""));
    }

    /// The C1 window itself: a log name planted as a hard link to a file the test owns is never written through, and a ref name
    /// planted as a hard link is replaced, not written through.
    #[cfg(unix)]
    #[test]
    fn a_planted_hard_link_is_never_written_through() {
        let (dir, common, head) = repo("hardlink");
        git(&dir, &["config", "core.logAllRefUpdates", "always"]);
        let canary = dir.join("canary");
        std::fs::write(&canary, "keep\n").unwrap();
        std::fs::create_dir_all(common.join("logs/refs/agora/checkpoint/742d31")).unwrap();
        std::fs::hard_link(&canary, common.join(format!("logs/{NAME}"))).unwrap();
        std::fs::create_dir_all(common.join("refs/agora/checkpoint/742d31")).unwrap();
        let ref_canary = dir.join("ref-canary");
        std::fs::write(&ref_canary, "keep\n").unwrap();
        std::fs::hard_link(&ref_canary, common.join(NAME)).unwrap();
        write_ref(&held(&common), NAME, &head, later()).unwrap();
        assert_eq!(std::fs::read_to_string(&canary).unwrap(), "keep\n");
        assert_eq!(std::fs::read_to_string(&ref_canary).unwrap(), "keep\n");
        assert_eq!(git(&dir, &["rev-parse", NAME]), head);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A folder of the ref's path that is a symbolic link is refused, with nothing written behind it.
    #[cfg(unix)]
    #[test]
    fn a_folder_link_on_the_way_is_refused() {
        let (dir, common, head) = repo("folderlink");
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(common.join("refs/agora")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, common.join("refs/agora/checkpoint")).unwrap();
        let e = write_ref(&held(&common), NAME, &head, later()).unwrap_err();
        assert_eq!(refusal(&e), Some(PrivateRefRefusal::Link), "{e:?}");
        assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The same with a junction, Windows' folder link (WHITE runs it).
    #[cfg(windows)]
    #[test]
    fn a_junction_on_the_way_is_refused() {
        let (dir, common, head) = repo("junction");
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(common.join("refs/agora")).unwrap();
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(common.join("refs\\agora\\checkpoint"))
            .arg(&elsewhere)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "mklink /J");
        let e = write_ref(&held(&common), NAME, &head, later()).unwrap_err();
        assert_eq!(refusal(&e), Some(PrivateRefRefusal::Link), "{e:?}");
        assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// t-5325: a checkpoint's refs and their log folder are removed through the held folders; other refs stay, and `packed-refs` is
    /// never touched, byte for byte (a packed checkpoint ref stays packed: the module's residual).
    #[test]
    fn a_checkpoints_refs_go_through_held_folders_and_packed_refs_is_never_touched() {
        let (dir, common, head) = repo("remove");
        let folder = "refs/agora/checkpoint/742d31";
        write_ref(&held(&common), NAME, &head, later()).unwrap();
        write_ref(
            &held(&common),
            &format!("{folder}/commit-0"),
            &head,
            later(),
        )
        .unwrap();
        let other = "refs/agora/checkpoint/aa/branch";
        write_ref(&held(&common), other, &head, later()).unwrap();
        // A log a person's git wrote, and a packed checkpoint ref of another task.
        std::fs::create_dir_all(common.join("logs").join(folder)).unwrap();
        std::fs::write(common.join("logs").join(NAME), "log\n").unwrap();
        let packed = "refs/agora/checkpoint/bb/branch";
        write_ref(&held(&common), packed, &head, later()).unwrap();
        git(&dir, &["pack-refs", "--no-prune", "--include", packed]);
        std::fs::remove_file(common.join(packed)).unwrap();
        let before = std::fs::read(common.join("packed-refs")).unwrap();
        assert_eq!(
            subfolders(&held(&common), "refs/agora/checkpoint")
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            remove_folder(&held(&common), folder, None).unwrap(),
            Removal::Done
        );
        assert!(!common.join(folder).exists() && !common.join("logs").join(folder).exists());
        assert_eq!(git(&dir, &["rev-parse", other]), head);
        assert_eq!(std::fs::read(common.join("packed-refs")).unwrap(), before);
        assert_eq!(
            remove_folder(&held(&common), folder, None).unwrap(),
            Removal::Nothing
        );
        // The packed one: nothing loose to remove, and it stays packed.
        remove_folder(&held(&common), "refs/agora/checkpoint/bb", None).unwrap();
        assert_eq!(std::fs::read(common.join("packed-refs")).unwrap(), before);
        assert_eq!(git(&dir, &["rev-parse", packed]), head);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The design's red test: a folder link planted at the log's place over a canary refuses the whole removal (the canary and the
    /// ref stay), where `git update-ref -d` deletes the canary through it.
    #[cfg(unix)]
    #[test]
    fn a_folder_link_at_the_log_refuses_the_whole_removal() {
        let (dir, common, head) = repo("remove-link");
        let folder = "refs/agora/checkpoint/742d31";
        write_ref(&held(&common), NAME, &head, later()).unwrap();
        let canary = dir.join("canary");
        std::fs::create_dir_all(&canary).unwrap();
        std::fs::write(canary.join("branch"), "precious").unwrap();
        std::fs::create_dir_all(common.join("logs/refs/agora/checkpoint")).unwrap();
        std::os::unix::fs::symlink(&canary, common.join("logs").join(folder)).unwrap();
        let e = remove_folder(&held(&common), folder, None).unwrap_err();
        assert_eq!(refusal(&e), Some(PrivateRefRefusal::Link), "{e:?}");
        assert_eq!(
            std::fs::read_to_string(canary.join("branch")).unwrap(),
            "precious"
        );
        assert_eq!(git(&dir, &["rev-parse", NAME]), head, "the ref stays too");
        // What the removal must never be: git's own deletes the canary through the link.
        git(&dir, &["update-ref", "-d", NAME]);
        assert!(
            !canary.join("branch").exists(),
            "git follows the planted link"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A link on the ref's own way, anything but a plain file in the folder, or a writer's `.lock` there refuses, and nothing goes; with
    /// a cutoff a folder holding a ref written after it is kept.
    #[test]
    fn a_removal_refuses_what_is_not_its_own_and_keeps_young_refs() {
        let (dir, common, head) = repo("remove-refuse");
        let folder = "refs/agora/checkpoint/742d31";
        write_ref(&held(&common), NAME, &head, later()).unwrap();
        std::fs::create_dir_all(common.join(folder).join("sub")).unwrap();
        let e = remove_folder(&held(&common), folder, None).unwrap_err();
        assert_eq!(refusal(&e), Some(PrivateRefRefusal::Link), "{e:?}");
        std::fs::remove_dir(common.join(folder).join("sub")).unwrap();
        std::fs::write(common.join(format!("{NAME}.lock")), "theirs").unwrap();
        let e = remove_folder(&held(&common), folder, None).unwrap_err();
        assert!(matches!(e, GitError::PrivateRefLocked(_)), "{e:?}");
        assert_eq!(git(&dir, &["rev-parse", NAME]), head);
        std::fs::remove_file(common.join(format!("{NAME}.lock"))).unwrap();
        let now = std::time::SystemTime::now();
        assert_eq!(
            remove_folder(
                &held(&common),
                folder,
                Some(now - Duration::from_secs(3600))
            )
            .unwrap(),
            Removal::Young
        );
        assert_eq!(git(&dir, &["rev-parse", NAME]), head);
        assert_eq!(
            remove_folder(
                &held(&common),
                folder,
                Some(now + Duration::from_secs(3600))
            )
            .unwrap(),
            Removal::Done
        );
        let e = remove_folder(&held(&common), "refs/heads/main", None).unwrap_err();
        assert_eq!(
            refusal(&e),
            Some(PrivateRefRefusal::Name),
            "never a ref outside refs/agora"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_link_on_the_refs_way_refuses_a_removal() {
        let (dir, common, head) = repo("remove-way");
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(elsewhere.join("742d31")).unwrap();
        std::fs::write(elsewhere.join("742d31/branch"), format!("{head}\n")).unwrap();
        std::fs::create_dir_all(common.join("refs/agora")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, common.join("refs/agora/checkpoint")).unwrap();
        let e = remove_folder(&held(&common), "refs/agora/checkpoint/742d31", None).unwrap_err();
        assert_eq!(refusal(&e), Some(PrivateRefRefusal::Link), "{e:?}");
        assert!(elsewhere.join("742d31/branch").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
