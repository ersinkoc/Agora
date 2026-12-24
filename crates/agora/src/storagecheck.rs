//! When `agora node run` or `agora hub run` cannot start because a write failed, the bare operating-system error ("No space left on
//! device (os error 28)") does not say where or what to do. This probes the folder the program keeps its data in and, when the folder
//! itself is the problem, says which folder and what to do (a stable message id per cause, the folder as its parameter).

use std::io::Write;
use std::path::Path;

use crate::Say;
use agora_i18n::key;

/// Why a folder cannot take a write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Problem {
    /// The disk it is on has no space left.
    Full,
    /// It is on a read-only file system.
    ReadOnly,
    /// This user may not write there.
    Denied,
}

impl Problem {
    fn from_io(e: &std::io::Error) -> Option<Self> {
        use std::io::ErrorKind::{
            PermissionDenied, QuotaExceeded, ReadOnlyFilesystem, StorageFull,
        };
        match e.kind() {
            StorageFull | QuotaExceeded => Some(Self::Full),
            ReadOnlyFilesystem => Some(Self::ReadOnly),
            PermissionDenied => Some(Self::Denied),
            _ => None,
        }
    }

    fn exit_code(self) -> u8 {
        match self {
            Self::Full => EXIT_NO_SPACE,
            Self::ReadOnly | Self::Denied => 1,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Full => key!("cli-storage-full"),
            Self::ReadOnly => key!("cli-storage-read-only"),
            Self::Denied => key!("cli-storage-denied"),
        }
    }
}

/// How `agora node run` and `agora hub run` end when their folder has no room left (`EX_CANTCREAT`): their supervisor waits for room and
/// starts them again, where any other end soon after a start is final. An older supervisor takes it for such an end, as before.
pub(crate) const EXIT_NO_SPACE: u8 = 73;

/// How much [`probe`] writes: a start needs more than one block (logs, locks, a database's log), so a disk with a few kB left is full too.
const PROBE: usize = 1 << 20;

/// Writes [`PROBE`] bytes into a scratch file in `dir` (the nearest folder that exists, when `dir` is not made yet) and removes it. A full
/// disk often still makes the empty file, so they are written and flushed to disk. `None` when it worked or failed another way.
pub(crate) fn probe(dir: &Path) -> Option<Problem> {
    probe_with(dir, |f| {
        f.write_all(&vec![0u8; PROBE]).and_then(|()| f.sync_all())
    })
}

/// [`probe`] with the write given: whatever it does, half a write too, the file it was given is gone afterwards.
fn probe_with(
    dir: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Option<Problem> {
    let mut at = dir;
    while !at.is_dir() {
        at = at.parent()?;
    }
    let file = at.join(format!(".agora-write-check-{}", std::process::id()));
    let mut created = false;
    let result = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
        .and_then(|mut f| {
            created = true;
            write(&mut f)
        });
    if created {
        let _ = std::fs::remove_file(&file);
    }
    result.err().as_ref().and_then(Problem::from_io)
}

/// Says which folder cannot be written and what to do, when `e`, the error of a write in `dir`, means that. `false` leaves the caller to
/// say what it did before.
pub(crate) fn say_error(say: &Say, dir: &Path, e: &std::io::Error) -> bool {
    let Some(problem) = Problem::from_io(e) else {
        return false;
    };
    say_problem(say, dir, problem);
    true
}

/// Directory writes with their own fallback message keep the original reason for other failures.
pub(crate) fn say_denied(
    say: &dyn crate::remotecmd::Report,
    dir: &Path,
    error: &std::io::Error,
) -> bool {
    if Problem::from_io(error) != Some(Problem::Denied) {
        return false;
    }
    say_problem(say, dir, Problem::Denied);
    true
}

fn say_problem(say: &dyn crate::remotecmd::Report, dir: &Path, problem: Problem) {
    say.err(problem.id(), &[("dir", dir.display().to_string().into())]);
}

/// Whether `e` says that there is no room left: no space, no inodes or a quota that is used up.
pub(crate) fn no_room(e: &std::io::Error) -> bool {
    Problem::from_io(e) == Some(Problem::Full)
}

/// Whether nothing more fits into `dir`: no room, no inodes or a quota that is used up, on any file system. A folder this user may not
/// write in is not that.
pub(crate) fn is_full(dir: &Path) -> bool {
    probe(dir) == Some(Problem::Full)
}

/// After a start failed: says which folder cannot be written and what to do, when it is the cause, and gives the exit code
/// ([`EXIT_NO_SPACE`] for a full disk). `None` leaves the caller to say what it did before.
pub(crate) fn say_if_unwritable(say: &Say, dir: &Path) -> Option<u8> {
    let problem = probe(dir)?;
    say_problem(say, dir, problem);
    Some(problem.exit_code())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("agora-storage-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_this_user_cannot_write_is_found_and_a_writable_one_is_not() {
        use std::os::unix::fs::PermissionsExt;

        let ok = scratch("ok");
        assert_eq!(probe(&ok), None, "control: a writable folder");
        assert_eq!(probe(&ok.join("not/made/yet")), None, "control: made later");
        assert!(
            std::fs::read_dir(&ok).unwrap().next().is_none(),
            "no scratch file is left"
        );
        let closed = scratch("closed");
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o555)).unwrap();
        // A user that ignores permissions (root) can write there: nothing to prove for it.
        if std::fs::write(closed.join("probe"), b"x").is_err() {
            assert_eq!(probe(&closed), Some(Problem::Denied));
            assert_eq!(
                probe(&closed.join("data")),
                Some(Problem::Denied),
                "its folder is the one that fails"
            );
        }
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&closed);
        let _ = std::fs::remove_dir_all(&ok);
    }

    /// t-13343: a disk that fills in the middle of the write leaves no scratch file, and only a lack of room counts as full.
    #[test]
    fn a_write_that_stops_half_way_leaves_nothing_and_is_a_full_disk() {
        let dir = scratch("half");
        for (kind, full) in [
            (std::io::ErrorKind::StorageFull, true),
            (std::io::ErrorKind::QuotaExceeded, true),
            (std::io::ErrorKind::PermissionDenied, false),
        ] {
            let found = probe_with(&dir, |f| {
                f.write_all(b"half")?;
                Err(kind.into())
            });
            assert_eq!(found == Some(Problem::Full), full, "{kind:?}");
            assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
        }
        assert!(!is_full(&dir), "control: room");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_cause_has_its_own_message_in_both_languages() {
        for p in [Problem::Full, Problem::ReadOnly, Problem::Denied] {
            for lang in ["en", "tr"] {
                let text = std::fs::read_to_string(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join(format!("../../locales/{lang}/cli.ftl")),
                )
                .unwrap();
                assert!(
                    text.contains(&format!("{} =", p.id())),
                    "{lang}: {}",
                    p.id()
                );
            }
        }
        use std::io::{Error, ErrorKind};
        assert_eq!(
            Problem::from_io(&Error::from(ErrorKind::StorageFull)),
            Some(Problem::Full)
        );
        assert_eq!(
            Problem::from_io(&Error::from(ErrorKind::ReadOnlyFilesystem)),
            Some(Problem::ReadOnly)
        );
        assert_eq!(
            Problem::from_io(&Error::from(ErrorKind::PermissionDenied)),
            Some(Problem::Denied)
        );
        assert_eq!(Problem::from_io(&Error::from(ErrorKind::NotFound)), None);
    }

    #[test]
    fn probe_does_not_remove_preexisting_file_f517142() {
        let dir = std::env::temp_dir().join(format!("agora-f517142-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!(".agora-write-check-{}", std::process::id()));
        std::fs::write(&file, b"keep").unwrap();
        let _ = probe(&dir);
        let kept = file.exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(kept, "probe deleted a pre-existing file it did not create");
    }
}
