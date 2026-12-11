//! `ConfinedDir`: folder-relative create, replace and refusal of links (issue #847). The same tests run on every OS; where a link
//! needs a privilege or a call that one OS lacks, [`agora_platform::link_dir`] is the folder link both can make.
#![allow(clippy::unwrap_used)]

use agora_platform::{not_confined, ConfinedDir, EntryKind};
use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

/// A test's folder, removed when the test ends (before, every run left one `agora-confined-*` folder per test). Each test binds it
/// before the handles it opens there, so on Windows none holds the folder by then.
struct Tmp(PathBuf);

impl std::ops::Deref for Tmp {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl AsRef<std::path::Path> for Tmp {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tmp() -> Tmp {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "agora-confined-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    Tmp(fs::canonicalize(&d).unwrap())
}

#[test]
fn creates_folders_and_a_file_then_renames_it_over_another() {
    let d = tmp();
    let root = ConfinedDir::open_root(&d).unwrap();
    assert_eq!(root.real_path().unwrap(), *d);
    let sub = root.subdir(OsStr::new("a"), true).unwrap();
    assert!(root.subdir(OsStr::new("missing"), false).is_err());
    assert_eq!(sub.entry(OsStr::new("f")).unwrap(), None);

    let mut first = sub.create_new(OsStr::new("t1"), 0o644).unwrap();
    std::io::Write::write_all(&mut first, b"one").unwrap();
    sub.rename_over(&first, OsStr::new("t1"), OsStr::new("f"))
        .unwrap();
    drop(first);
    let mut second = sub.create_new(OsStr::new("t2"), 0o644).unwrap();
    std::io::Write::write_all(&mut second, b"two").unwrap();
    // A second create over an existing name is refused; the rename replaces.
    assert!(sub.create_new(OsStr::new("t2"), 0o644).is_err());
    sub.rename_over(&second, OsStr::new("t2"), OsStr::new("f"))
        .unwrap();
    drop(second);
    assert_eq!(fs::read(d.join("a/f")).unwrap(), b"two");
    assert_eq!(
        sub.entry(OsStr::new("f")).unwrap().unwrap().kind,
        EntryKind::File
    );
    sub.remove_file(OsStr::new("f")).unwrap();
    assert_eq!(sub.entry(OsStr::new("f")).unwrap(), None);
}

#[test]
fn names_that_are_not_one_plain_component_are_refused() {
    let d = tmp();
    let root = ConfinedDir::open_root(&d).unwrap();
    for bad in ["..", ".", "a/b", "", "a\\b"] {
        let e = root.subdir(OsStr::new(bad), true).unwrap_err();
        assert!(not_confined(&e), "{bad:?}");
        assert!(root.create_new(OsStr::new(bad), 0o600).is_err(), "{bad:?}");
    }
}

#[test]
fn a_folder_link_is_refused_never_followed() {
    let d = tmp();
    let outside = tmp();
    if agora_platform::link_dir(&outside, &d.join("l")).is_err() {
        return; // this machine cannot make a folder link
    }
    let root = ConfinedDir::open_root(&d).unwrap();
    for create in [false, true] {
        let e = root.subdir(OsStr::new("l"), create).unwrap_err();
        assert!(not_confined(&e), "create={create}: {e}");
    }
    assert_eq!(
        root.entry(OsStr::new("l")).unwrap().unwrap().kind,
        EntryKind::Link
    );
    assert!(fs::read_dir(&outside).unwrap().next().is_none());
}

#[cfg(unix)]
#[test]
fn a_file_link_is_not_followed_by_create_or_rename() {
    let d = tmp();
    let outside_dir = tmp();
    let outside = outside_dir.join("target.txt");
    fs::write(&outside, "keep").unwrap();
    std::os::unix::fs::symlink(&outside, d.join("l")).unwrap();
    let root = ConfinedDir::open_root(&d).unwrap();
    assert_eq!(
        root.entry(OsStr::new("l")).unwrap().unwrap().kind,
        EntryKind::Link
    );
    assert!(root.create_new(OsStr::new("l"), 0o600).is_err());
    let file = root.create_new(OsStr::new("t"), 0o600).unwrap();
    root.rename_over(&file, OsStr::new("t"), OsStr::new("l"))
        .unwrap();
    assert_eq!(fs::read(&outside).unwrap(), b"keep");
    assert!(fs::symlink_metadata(d.join("l")).unwrap().is_file());
}

#[cfg(unix)]
#[test]
fn a_fifo_is_described_as_other_and_a_regular_file_in_the_way_is_not_a_folder() {
    let d = tmp();
    assert!(std::process::Command::new("mkfifo")
        .arg(d.join("p"))
        .status()
        .unwrap()
        .success());
    fs::write(d.join("f"), "x").unwrap();
    let root = ConfinedDir::open_root(&d).unwrap();
    assert_eq!(
        root.entry(OsStr::new("p")).unwrap().unwrap().kind,
        EntryKind::Other
    );
    assert!(not_confined(
        &root.subdir(OsStr::new("f"), true).unwrap_err()
    ));
}

/// Windows spellings that name a stream, a device or a short alias are refused before any call.
#[cfg(windows)]
#[test]
fn windows_second_meanings_are_refused_on_the_handle_api() {
    let d = tmp();
    let root = ConfinedDir::open_root(&d).unwrap();
    for bad in [".env:stream", "NUL", "ID_RSA~1", "x."] {
        assert!(root.create_new(OsStr::new(bad), 0).is_err(), "{bad}");
    }
}

/// macOS: a file system that folds case still reports the real spelling of the held folder.
#[cfg(target_os = "macos")]
#[test]
fn the_real_path_of_a_held_folder_is_the_kernels_spelling() {
    let d = tmp();
    fs::create_dir(d.join("Sub")).unwrap();
    let root = ConfinedDir::open_root(&d).unwrap();
    let sub = root.subdir(OsStr::new("Sub"), false).unwrap();
    assert_eq!(sub.real_path().unwrap(), d.join("Sub"));
}

/// #1000: a file is read through the held folder; nothing there is `NotFound`, anything but a regular file is refused, not followed.
#[test]
fn a_file_is_read_through_the_handle_and_anything_else_is_refused() {
    let d = tmp();
    fs::write(d.join("f"), "one").unwrap();
    fs::create_dir(d.join("sub")).unwrap();
    let root = ConfinedDir::open_root(&d).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut root.open_read(OsStr::new("f")).unwrap(), &mut text)
        .unwrap();
    assert_eq!(text, "one");
    assert_eq!(
        root.open_read(OsStr::new("missing")).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    let e = root.open_read(OsStr::new("sub")).unwrap_err();
    assert_ne!(e.kind(), std::io::ErrorKind::NotFound, "{e}");
    for bad in ["..", "a/b", ""] {
        assert!(
            not_confined(&root.open_read(OsStr::new(bad)).unwrap_err()),
            "{bad:?}"
        );
    }
    let outside = tmp();
    if agora_platform::link_dir(&outside, &d.join("l")).is_ok() {
        let e = root.open_read(OsStr::new("l")).unwrap_err();
        assert_ne!(e.kind(), std::io::ErrorKind::NotFound, "{e}");
    }
}

/// #1000: a link at the name, to a file or to nothing, is refused (never `NotFound`), and a FIFO is refused without waiting.
#[cfg(unix)]
#[test]
fn a_file_link_or_a_fifo_is_not_read() {
    let d = tmp();
    let outside_dir = tmp();
    let outside = outside_dir.join("target.txt");
    fs::write(&outside, "secret").unwrap();
    std::os::unix::fs::symlink(&outside, d.join("l")).unwrap();
    std::os::unix::fs::symlink(d.join("nothing"), d.join("dangling")).unwrap();
    assert!(std::process::Command::new("mkfifo")
        .arg(d.join("p"))
        .status()
        .unwrap()
        .success());
    let root = ConfinedDir::open_root(&d).unwrap();
    for name in ["l", "dangling", "p"] {
        let e = root.open_read(OsStr::new(name)).unwrap_err();
        assert!(not_confined(&e), "{name}: {e}");
    }
}

/// #1000: the lock file is opened in the folder the handle holds, even when that folder was renamed away and another put at its
/// path; it is private and opened again as the same file.
#[test]
fn the_lock_is_opened_in_the_held_folder_not_one_put_at_its_path() {
    let base = tmp();
    let d = base.join("agents");
    fs::create_dir(&d).unwrap();
    let root = ConfinedDir::open_root(&d).unwrap();
    let aside = base.join("held");
    if fs::rename(&d, &aside).is_err() {
        return; // this system does not rename a folder held open
    }
    fs::create_dir(&d).unwrap();
    let lock = root.open_lock(OsStr::new(".lock")).unwrap();
    assert!(lock.metadata().unwrap().is_file());
    drop(lock);
    assert!(aside.join(".lock").is_file());
    assert!(!d.join(".lock").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(aside.join(".lock"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
    // An existing lock file is opened again (never truncated).
    fs::write(aside.join(".lock"), "123").unwrap();
    let mut again = root.open_lock(OsStr::new(".lock")).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut again, &mut text).unwrap();
    assert_eq!(text, "123");
    assert!(not_confined(
        &root.open_lock(OsStr::new("a/b")).unwrap_err()
    ));
}

/// #1000: a link at the lock's name is refused, never followed.
#[cfg(unix)]
#[test]
fn a_link_at_the_lock_name_is_refused() {
    let d = tmp();
    let outside_dir = tmp();
    let outside = outside_dir.join("target");
    fs::write(&outside, "keep").unwrap();
    std::os::unix::fs::symlink(&outside, d.join(".lock")).unwrap();
    let root = ConfinedDir::open_root(&d).unwrap();
    let e = root.open_lock(OsStr::new(".lock")).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "{e}");
    assert_eq!(fs::read(&outside).unwrap(), b"keep");
}

/// t-4618 r4: an entry says how many names it has, read without following a link, so a file hard-linked from elsewhere (a reflog an
/// agent joined to a file of the person's) is told apart from one with a single name. A hard link needs no privilege on NTFS.
#[test]
fn an_entry_counts_its_names() {
    let d = tmp();
    fs::write(d.join("f"), b"x").unwrap();
    let root = ConfinedDir::open_root(&d).unwrap();
    let entry = root.entry(OsStr::new("f")).unwrap().unwrap();
    assert_eq!((entry.kind, entry.links), (EntryKind::File, 1));
    fs::hard_link(d.join("f"), d.join("g")).unwrap();
    for name in ["f", "g"] {
        let entry = root.entry(OsStr::new(name)).unwrap().unwrap();
        assert_eq!((entry.kind, entry.links), (EntryKind::File, 2), "{name}");
    }
    fs::remove_file(d.join("g")).unwrap();
    assert_eq!(root.entry(OsStr::new("f")).unwrap().unwrap().links, 1);
}

/// t-6112: an entry moves from one held folder into another as itself, never replacing anything, and into the folder the handle holds
/// even after that folder's path was swapped for a link.
#[test]
fn an_entry_moves_between_held_folders_as_itself_and_never_replaces() {
    let d = tmp();
    let victim = d.join("victim");
    fs::create_dir(&victim).unwrap();
    fs::create_dir_all(d.join("from").join("tree")).unwrap();
    fs::create_dir(d.join("to")).unwrap();
    fs::write(d.join("from").join("tree").join("f"), "x").unwrap();
    fs::write(d.join("from").join("file"), "y").unwrap();
    fs::write(d.join("to").join("file"), "keep").unwrap();
    agora_platform::link_dir(&victim, &d.join("from").join("link")).unwrap();
    let root = ConfinedDir::open_root(&d).unwrap();
    let from = root.subdir(OsStr::new("from"), false).unwrap();
    let to = root.subdir(OsStr::new("to"), false).unwrap();
    assert!(from.same_volume(&to).unwrap());

    from.move_into(OsStr::new("tree"), &to, OsStr::new("tree"))
        .unwrap();
    assert_eq!(
        fs::read_to_string(d.join("to").join("tree").join("f")).unwrap(),
        "x"
    );
    // A name taken in the new folder is never replaced; nothing moves.
    let e = from
        .move_into(OsStr::new("file"), &to, OsStr::new("file"))
        .unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(
        fs::read_to_string(d.join("to").join("file")).unwrap(),
        "keep"
    );
    assert!(d.join("from").join("file").is_file());
    // A link is moved as the link; what it points at stays where it was, untouched.
    from.move_into(OsStr::new("link"), &to, OsStr::new("link"))
        .unwrap();
    assert_eq!(
        to.entry(OsStr::new("link")).unwrap().unwrap().kind,
        EntryKind::Link
    );
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 0);
    // The held folder, not its path: with `to` renamed and a link to `victim` put at its old path, a move still lands in the held
    // folder. (A system that refuses to rename a folder while it is held open leaves nothing to check.)
    if fs::rename(d.join("to"), d.join("to-moved")).is_ok() {
        agora_platform::link_dir(&victim, &d.join("to")).unwrap();
        from.move_into(OsStr::new("file"), &to, OsStr::new("file2"))
            .unwrap();
        assert_eq!(
            fs::read_to_string(d.join("to-moved").join("file2")).unwrap(),
            "y"
        );
        assert_eq!(fs::read_dir(&victim).unwrap().count(), 0);
    }
    for bad in ["", "..", "a/b"] {
        assert!(from
            .move_into(OsStr::new(bad), &to, OsStr::new("x"))
            .is_err());
        assert!(from
            .move_into(OsStr::new("file"), &to, OsStr::new(bad))
            .is_err());
    }
}

/// t-6112 step 2: a tree is copied between held folders through the handles (folders made new, files written new, a link copied as a
/// link on Unix and never followed), an existing name is never written into, a stop is honoured, and the tree is taken back through
/// the handles without following a link.
#[test]
fn a_tree_is_copied_and_taken_back_through_the_handles() {
    let d = tmp();
    let victim = d.join("victim");
    fs::create_dir(&victim).unwrap();
    fs::write(victim.join("keep"), "k").unwrap();
    fs::create_dir_all(d.join("from").join("t").join("deep")).unwrap();
    fs::create_dir(d.join("to")).unwrap();
    fs::write(d.join("from").join("t").join("f"), "x").unwrap();
    fs::write(d.join("from").join("t").join("deep").join("g"), "y").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            d.join("from").join("t").join("f"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::os::unix::fs::symlink(&victim, d.join("from").join("t").join("out")).unwrap();
    }
    let root = ConfinedDir::open_root(&d).unwrap();
    let from = root.subdir(OsStr::new("from"), false).unwrap();
    let to = root.subdir(OsStr::new("to"), false).unwrap();

    from.copy_into(OsStr::new("t"), &to, OsStr::new("t"), &mut || true)
        .unwrap();
    let t = d.join("to").join("t");
    assert_eq!(fs::read_to_string(t.join("f")).unwrap(), "x");
    assert_eq!(fs::read_to_string(t.join("deep").join("g")).unwrap(), "y");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(t.join("f")).unwrap().permissions().mode() & 0o100,
            0o100
        );
        // The link is a link with the same text; nothing was copied out of what it points at.
        assert_eq!(fs::read_link(t.join("out")).unwrap(), victim);
    }
    // An existing name is never written into.
    let e = from
        .copy_into(OsStr::new("t"), &to, OsStr::new("t"), &mut || true)
        .unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
    // A stop is honoured before anything is made.
    let e = from
        .copy_into(OsStr::new("t"), &to, OsStr::new("t2"), &mut || false)
        .unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::Interrupted);
    assert!(!d.join("to").join("t2").exists());

    // Taken back: everything goes, the link as itself, and what it points at stays.
    to.remove_tree(OsStr::new("t")).unwrap();
    assert!(!t.exists());
    assert_eq!(fs::read_to_string(victim.join("keep")).unwrap(), "k");
    // A link at the name is removed as itself, never followed.
    agora_platform::link_dir(&victim, &d.join("to").join("l")).unwrap();
    to.remove_tree(OsStr::new("l")).unwrap();
    assert!(victim.join("keep").is_file());
    assert!(to.remove_tree(OsStr::new("missing")).is_ok());
    // A new folder is never an existing one.
    assert!(to.create_dir(OsStr::new("n")).is_ok());
    assert_eq!(
        to.create_dir(OsStr::new("n")).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
}

/// t-6112 step 2: a tree deeper than `MAX_TREE_DEPTH` folders is refused by the copy and the removal, never walked to the end.
#[test]
fn a_tree_too_deep_is_refused() {
    let d = tmp();
    let mut deep = d.join("from").join("t");
    for _ in 0..=agora_platform::MAX_TREE_DEPTH {
        deep.push("d");
    }
    fs::create_dir_all(&deep).unwrap();
    fs::create_dir(d.join("to")).unwrap();
    let root = ConfinedDir::open_root(&d).unwrap();
    let from = root.subdir(OsStr::new("from"), false).unwrap();
    let to = root.subdir(OsStr::new("to"), false).unwrap();
    assert!(from
        .copy_into(OsStr::new("t"), &to, OsStr::new("t"), &mut || true)
        .is_err());
    assert!(from.remove_tree(OsStr::new("t")).is_err());
    // One level less goes through.
    let mut ok = d.join("from").join("u");
    for _ in 0..agora_platform::MAX_TREE_DEPTH {
        ok.push("d");
    }
    fs::create_dir_all(&ok).unwrap();
    from.copy_into(OsStr::new("u"), &to, OsStr::new("u"), &mut || true)
        .unwrap();
    to.remove_tree(OsStr::new("u")).unwrap();
    assert!(!d.join("to").join("u").exists());
}
