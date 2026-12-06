//! `agora confinement prepare-folder <path> [--undo]` (t-2858, ADR-0050 Amendment B decision 2): the person fits one folder for
//! confined agents, on purpose, once. Agora never changes a folder's permissions by itself (`SELF_GRANT_WRITE_OWNER` stays off): a
//! folder whose label the user cannot set (a data volume's default ACL, such as `D:`'s) is refused before a confined start
//! (`label_failed`), and this command is the one fix the refusal and `agora doctor` name.
//!
//! On Windows the folder's DACL is cut to the user, SYSTEM and Administrators (the layout measured in t-799), and what it had before is
//! handed to the caller first, so `--undo` can put it back. Elsewhere there is nothing to fit: [`PrepareRefusal::NotNeeded`].

use std::path::{Path, PathBuf};

use crate::SandboxRefusal;

/// Why a folder was not fitted or restored. Stable tokens ([`PrepareRefusal::token`]); the words are in `cli.ftl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrepareRefusal {
    /// Not Windows: confined agents need no such step here.
    NotNeeded,
    /// No such folder (or not a folder).
    NotFolder,
    /// A link, a junction or another reparse point: never followed, the folder itself must be named.
    IsLink,
    /// A drive's root (`D:\`): far wider than one project, and what every other folder on the drive inherits.
    DriveRoot,
    /// The user's profile, or a folder holding it: the profile already fits, and its own permissions must stay as Windows set them.
    ProfileRoot,
    /// The Windows folder, Program Files or ProgramData, or a folder in them: cutting them to three accounts would take away what
    /// Windows and every program installed there need (`TrustedInstaller`, `Users`, app packages).
    SystemFolder,
    /// Another user's profile, or a folder in it (or `Public`): it belongs to someone else.
    OtherProfile,
    /// The folder's permissions could not be read.
    Unreadable,
    /// The folder's permissions could not be changed (the user may not change them, or one below could not be reached).
    Denied,
    /// `--undo` for a folder this command never changed (no record of what it had).
    NoRecord,
    /// `--undo` for a folder whose permissions changed since this command fitted it: they are left as they are.
    ChangedSince,
}

impl PrepareRefusal {
    /// The stable token the CLI's words are chosen by.
    pub fn token(self) -> &'static str {
        match self {
            Self::NotNeeded => "not_needed",
            Self::NotFolder => "not_folder",
            Self::IsLink => "is_link",
            Self::DriveRoot => "drive_root",
            Self::ProfileRoot => "profile_root",
            Self::SystemFolder => "system_folder",
            Self::OtherProfile => "other_profile",
            Self::Unreadable => "unreadable",
            Self::Denied => "denied",
            Self::NoRecord => "no_record",
            Self::ChangedSince => "changed_since",
        }
    }
}

/// A folder as a confined start would find it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderState {
    /// The folder, resolved and spelled plainly (`D:\code\agora`): the name shown and the one a record keeps.
    pub path: PathBuf,
    /// Its permissions now (SDDL of its DACL on Windows), exactly as `--undo` would put them back.
    pub acl: String,
    /// What a confined start would refuse at or below it, and the first path it would name; `None`: it fits.
    pub refusal: Option<(PathBuf, SandboxRefusal)>,
}

/// The folders this command never changes, as the system names them (Windows: `winconfine::kept_places`), resolved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeptPlaces {
    /// This user's profile, from the process's own token (never `%USERPROFILE%`).
    pub profile: Option<PathBuf>,
    /// The folder that holds every user's profile (`C:\Users`).
    pub profiles: Option<PathBuf>,
    /// The system's own folders: the Windows folder, Program Files (both), ProgramData.
    pub system: Vec<PathBuf>,
}

/// Whether `path` is `folder` or inside it, compared as the system compares names ([`crate::same_path_text`]).
fn at_or_in(path: &Path, folder: &Path) -> bool {
    path.ancestors().any(|a| crate::same_path_text(a, folder))
}

/// The places this command never changes, whatever their permissions (pure: tested on every system; `path` resolved):
/// - a drive's root;
/// - this user's profile, or a folder holding it (the profiles folder too);
/// - the system's folders, or a folder in them;
/// - another user's profile (anything in the profiles folder that is not in this user's own).
///
/// A folder inside this user's own profile is not refused here; it fits already, so the command changes nothing there.
pub fn prepare_refused_place(path: &Path, kept: &KeptPlaces) -> Option<PrepareRefusal> {
    if path.parent().is_none() {
        return Some(PrepareRefusal::DriveRoot);
    }
    if let Some(profile) = &kept.profile {
        if at_or_in(profile, path) {
            return Some(PrepareRefusal::ProfileRoot);
        }
    }
    if kept.system.iter().any(|s| at_or_in(path, s)) {
        return Some(PrepareRefusal::SystemFolder);
    }
    if let Some(profiles) = &kept.profiles {
        let own = kept.profile.as_deref().is_some_and(|p| at_or_in(path, p));
        if at_or_in(path, profiles) && !own {
            return Some(PrepareRefusal::OtherProfile);
        }
    }
    None
}

/// The folders [`prepare_refused_place`] keeps, as this system names them (nothing elsewhere).
pub fn kept_places() -> KeptPlaces {
    #[cfg(windows)]
    {
        crate::winconfine::kept_places()
    }
    #[cfg(not(windows))]
    {
        KeptPlaces::default()
    }
}

/// `path` as a confined start would find it. Refuses what [`prepare_refused_place`] refuses (with this system's [`kept_places`]), a
/// link, and anything that is not a folder. Changes nothing.
pub fn confined_folder_state(path: &Path) -> Result<FolderState, PrepareRefusal> {
    #[cfg(windows)]
    {
        if std::fs::symlink_metadata(path).is_err() {
            return Err(PrepareRefusal::NotFolder);
        }
        if !crate::winconfine::plain_folder(path) {
            let followed = std::fs::metadata(path).is_ok_and(|m| m.is_dir());
            return Err(if followed {
                PrepareRefusal::IsLink
            } else {
                PrepareRefusal::NotFolder
            });
        }
        let resolved = crate::canonicalize_plain(path).map_err(|_| PrepareRefusal::NotFolder)?;
        if let Some(r) = prepare_refused_place(&resolved, &kept_places()) {
            return Err(r);
        }
        let acl =
            crate::winconfine::folder_dacl(&resolved).map_err(|_| PrepareRefusal::Unreadable)?;
        let refusal = crate::winconfine::folder_refusal(&resolved);
        Ok(FolderState {
            path: resolved,
            acl,
            refusal,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err(PrepareRefusal::NotNeeded)
    }
}

/// Fits the folder `state` names (from [`confined_folder_state`], which found it refused): its DACL becomes full control for this user,
/// SYSTEM and Administrators, inherited below, nothing from above. Returns its permissions after the change. The caller records
/// `state.acl` before calling, so a failure part way can still be undone.
pub fn fit_confined_folder(state: &FolderState) -> Result<String, PrepareRefusal> {
    #[cfg(windows)]
    {
        let user =
            crate::winconfine::current_user_sid_text().map_err(|_| PrepareRefusal::Denied)?;
        crate::winconfine::set_folder_dacl(&state.path, &crate::winconfine::fitted_dacl(&user))
            .map_err(|_| PrepareRefusal::Denied)?;
        crate::winconfine::folder_dacl(&state.path).map_err(|_| PrepareRefusal::Unreadable)
    }
    #[cfg(not(windows))]
    {
        let _ = state;
        Err(PrepareRefusal::NotNeeded)
    }
}

/// `--undo`: gives the resolved folder `path` back the permissions `before` (as [`FolderState::acl`] recorded them). When `after` is
/// known (what the fit left), the folder must still have it: one changed since is left alone ([`PrepareRefusal::ChangedSince`]).
/// Returns its permissions after the change.
pub fn restore_confined_folder(
    path: &Path,
    before: &str,
    after: Option<&str>,
) -> Result<String, PrepareRefusal> {
    #[cfg(windows)]
    {
        if !crate::winconfine::plain_folder(path) {
            return Err(PrepareRefusal::NotFolder);
        }
        let now = crate::winconfine::folder_dacl(path).map_err(|_| PrepareRefusal::Unreadable)?;
        if after.is_some_and(|a| a != now) {
            return Err(PrepareRefusal::ChangedSince);
        }
        crate::winconfine::set_folder_dacl(path, before).map_err(|_| PrepareRefusal::Denied)?;
        crate::winconfine::folder_dacl(path).map_err(|_| PrepareRefusal::Unreadable)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, before, after);
        Err(PrepareRefusal::NotNeeded)
    }
}

/// `agora doctor`: whether a confined start would refuse the folder `path` for its label (`label_failed`), checked on the folder
/// itself only (a quick look, not the start's walk of the whole tree). `false` where there is no such refusal (not Windows).
pub fn folder_label_refused(path: &Path) -> bool {
    #[cfg(windows)]
    {
        crate::winconfine::label_refused_here(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(win: bool) -> KeptPlaces {
        let p = |s: &str| Some(PathBuf::from(s));
        if win {
            KeptPlaces {
                profile: p(r"C:\Users\p"),
                profiles: p(r"C:\Users"),
                system: [
                    r"C:\WINDOWS",
                    r"C:\Program Files",
                    r"C:\Program Files (x86)",
                    r"C:\ProgramData",
                ]
                .map(PathBuf::from)
                .to_vec(),
            }
        } else {
            KeptPlaces {
                profile: p("/home/p"),
                profiles: p("/home"),
                system: vec![PathBuf::from("/usr"), PathBuf::from("/opt")],
            }
        }
    }

    #[test]
    fn a_drive_root_profiles_and_system_folders_are_never_changed() {
        use PrepareRefusal::*;
        let win = cfg!(windows);
        let k = kept(win);
        let cases: &[(&str, &str, Option<PrepareRefusal>)] = &[
            (r"D:\", "/", Some(DriveRoot)),
            (r"C:\Users\p", "/home/p", Some(ProfileRoot)),
            (r"C:\Users", "/home", Some(ProfileRoot)),
            (r"C:\WINDOWS", "/usr", Some(SystemFolder)),
            (r"C:\Windows\System32", "/usr/lib", Some(SystemFolder)),
            (r"C:\Program Files\X", "/opt/x", Some(SystemFolder)),
            (r"C:\Program Files (x86)\Y", "/opt/y", Some(SystemFolder)),
            (r"C:\ProgramData\Z", "/opt/z", Some(SystemFolder)),
            (r"C:\Users\q", "/home/q", Some(OtherProfile)),
            (
                r"C:\Users\Public\code",
                "/home/public/code",
                Some(OtherProfile),
            ),
            (r"C:\Users\p\code", "/home/p/code", None),
            (r"D:\code\agora", "/srv/code/agora", None),
            (r"C:\Program Filesx", "/optx", None),
        ];
        for (w, u, want) in cases {
            let path = Path::new(if win { w } else { u });
            assert_eq!(prepare_refused_place(path, &k), *want, "{path:?}");
        }
        // Nothing named: only a drive's root is refused.
        let none = KeptPlaces::default();
        let other = Path::new(if win { r"C:\Users\q" } else { "/home/q" });
        assert_eq!(prepare_refused_place(other, &none), None);
        if win {
            // The system compares names without case, and a share's root is a root.
            assert_eq!(
                prepare_refused_place(Path::new(r"c:\users\P"), &k),
                Some(ProfileRoot)
            );
            assert_eq!(
                prepare_refused_place(Path::new(r"c:\program files\x"), &k),
                Some(SystemFolder)
            );
            assert_eq!(
                prepare_refused_place(Path::new(r"\\server\share\"), &k),
                Some(DriveRoot)
            );
        }
    }

    #[test]
    fn every_refusal_has_its_own_token() {
        let all = [
            PrepareRefusal::NotNeeded,
            PrepareRefusal::NotFolder,
            PrepareRefusal::IsLink,
            PrepareRefusal::DriveRoot,
            PrepareRefusal::ProfileRoot,
            PrepareRefusal::SystemFolder,
            PrepareRefusal::OtherProfile,
            PrepareRefusal::Unreadable,
            PrepareRefusal::Denied,
            PrepareRefusal::NoRecord,
            PrepareRefusal::ChangedSince,
        ];
        let mut tokens: Vec<_> = all.iter().map(|r| r.token()).collect();
        tokens.sort_unstable();
        tokens.dedup();
        assert_eq!(tokens.len(), all.len());
    }

    #[cfg(not(windows))]
    #[test]
    fn elsewhere_there_is_nothing_to_fit() {
        let dir = std::env::temp_dir();
        assert_eq!(
            confined_folder_state(&dir).err(),
            Some(PrepareRefusal::NotNeeded)
        );
        assert!(!folder_label_refused(&dir));
    }
}
