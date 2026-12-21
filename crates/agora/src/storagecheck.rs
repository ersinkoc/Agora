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

    fn id(self) -> &'static str {
        match self {
            Self::Full => key!("cli-storage-full"),
            Self::ReadOnly => key!("cli-storage-read-only"),
            Self::Denied => key!("cli-storage-denied"),
        }
    }
}

/// Writes one block into a scratch file in `dir` (the nearest folder that exists, when `dir` is not made yet) and removes it. A full
/// disk often still makes the empty file, so the block is written and flushed to disk. `None` when it worked or failed another way.
pub(crate) fn probe(dir: &Path) -> Option<Problem> {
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
            f.write_all(&[0u8; 4096]).and_then(|()| f.sync_all())
        });
    if created {
        let _ = std::fs::remove_file(&file);
    }
    result.err().as_ref().and_then(Problem::from_io)
}

/// After a start failed: says which folder cannot be written and what to do, when it is the cause. `false` leaves the caller to say
/// what it did before.
pub(crate) fn say_if_unwritable(say: &Say, dir: &Path) -> bool {
    let Some(problem) = probe(dir) else {
        return false;
    };
    say.err(problem.id(), &[("dir", dir.display().to_string().into())]);
    true
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("agora-storage-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_folder_this_user_cannot_write_is_found_and_a_writable_one_is_not() {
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
