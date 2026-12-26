//! Folder handles for writing below a root without a path being looked up twice (issue #847).
//!
//! A path checked and then opened by name is two steps another process can change in between: a folder or the file swapped for a link.
//! [`ConfinedDir`] holds a folder open and does everything relative to that handle, one name at a time:
//!
//! - **Unix**: `openat`/`mkdirat`/`renameat`/`unlinkat`/`fstatat` on the descriptor; every folder opened with
//!   `O_NOFOLLOW | O_DIRECTORY`, every file created with `O_CREAT | O_EXCL | O_NOFOLLOW`. A link anywhere is refused ([`not_confined`]),
//!   never followed.
//! - **Windows**: `NtCreateFile`/`NtSetInformationFile` with the folder handle as `RootDirectory`, always with
//!   `FILE_OPEN_REPARSE_POINT`, so a link or junction is opened as itself and then refused (its attribute is checked on the handle).
//!   Guaranteed: no link or junction is followed by a name step, and a rename happens inside the held folder. Not guaranteed: the
//!   root itself is opened by path once (the caller compares where the handle really is, [`ConfinedDir::real_path`]); an
//!   alternate data stream or short-name spelling is refused by name rather than resolved ([`valid_component`]); a rename over a file
//!   another process holds open fails instead of replacing it.
//!
//! Names are single components. `..`, separators and anything else a platform treats specially are refused.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::PathBuf;

/// The error inside an [`io::Error`] from [`ConfinedDir`]: a link (or something that is not a folder) stood where a folder was
/// expected, or a name was not a plain component, so nothing was followed and nothing was written there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotConfined;

impl std::fmt::Display for NotConfined {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not_confined")
    }
}

impl std::error::Error for NotConfined {}

/// Whether `e` (from [`ConfinedDir`]) says a link, a non-folder, or a name that is not a plain component was refused.
pub fn not_confined(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<NotConfined>())
}

fn refused() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, NotConfined)
}

/// What an entry is, described without following a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Folder,
    Link,
    /// A FIFO, a device, a socket: never a write target.
    Other,
}

/// One entry of a held folder: its kind, on Unix its permission bits (0 elsewhere), and how many names it has (its hard links; a
/// folder's count is the system's own and means nothing here).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub kind: EntryKind,
    pub mode: u32,
    pub links: u64,
}

/// Whether `name` is one plain component this module will use: not empty, not `.` or `..`, no separator, no NUL; on Windows also
/// nothing the file system gives a second meaning (`:` streams, reserved device names, trailing dots and spaces, short names such as
/// `ID_RSA~1`, wildcard characters). Refusing is the safe answer for a name this does not understand.
pub fn valid_component(name: &OsStr) -> bool {
    let Some(text) = name.to_str() else {
        // Not text: on Windows an unpaired surrogate, on Unix arbitrary bytes. Unix has no second meaning for them.
        return cfg!(unix) && !name.is_empty() && !has_unix_separator_bytes(name);
    };
    if text.is_empty() || text == "." || text == ".." || text.contains(['/', '\\', '\0']) {
        // A backslash is an ordinary character on Unix, but the secret policy treats it as a separator, so it is refused everywhere.
        return false;
    }
    #[cfg(windows)]
    {
        windows_valid(text)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

fn has_unix_separator_bytes(name: &OsStr) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        name.as_bytes()
            .iter()
            .any(|b| matches!(b, b'/' | b'\\' | 0))
    }
    #[cfg(not(unix))]
    {
        let _ = name;
        true
    }
}

/// Whether `name` is one plain component on every system: [`valid_component`]'s Windows rule (no `:` stream, reserved device name,
/// trailing dot or space, 8.3 short name or wildcard) applied wherever this runs. For names written on one machine and used on another
/// (an adapter package's files), so one is refused alike on every system.
pub fn portable_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && windows_valid(name)
}

/// The one Windows name rule, kept in `agora-core` because a lease path is checked by the same rule (t-581).
fn windows_valid(text: &str) -> bool {
    agora_core::filename::windows_plain(text)
}

/// The deepest folder [`ConfinedDir::copy_into`] and [`ConfinedDir::remove_tree`] go into (folders below the one named); deeper is
/// refused, so a hostile tree cannot exhaust the stack or the handles.
pub const MAX_TREE_DEPTH: usize = 256;

/// A folder held open; see the module docs. Every method takes one plain name relative to it.
#[derive(Debug)]
pub struct ConfinedDir {
    dir: File,
}

impl ConfinedDir {
    /// Opens the folder at `path` (the one place a path is looked up; it follows links as any open does, so the caller checks where
    /// the handle really is with [`Self::real_path`]).
    pub fn open_root(path: &std::path::Path) -> io::Result<Self> {
        Ok(Self {
            dir: crate::open_dir(path)?,
        })
    }

    /// ADR-0142 Amendment C: keeps this folder to its owner through the held handle, never by looking its path up again: Unix
    /// `fchmod` to `0700`. Windows sets the owner-only access list on the folder's present path as the kernel reports it for this
    /// handle ([`Self::real_path`]), which only someone who can already write in the owner's folder could change in between.
    pub fn restrict_to_owner(&self) -> io::Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            self.dir
                .set_permissions(std::fs::Permissions::from_mode(0o700))
        }
        #[cfg(not(unix))]
        {
            crate::restrict_to_owner(&self.real_path()?)
        }
    }

    /// Where this folder really is now, as the kernel knows it ([`crate::opened_path`]).
    pub fn real_path(&self) -> io::Result<PathBuf> {
        crate::opened_path(&self.dir)
    }

    /// The folder `name` inside this one, opened without following a link. With `create`, a missing folder is made first. A link, a
    /// file, or anything else that is not a folder is refused ([`not_confined`]).
    pub fn subdir(&self, name: &OsStr, create: bool) -> io::Result<Self> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::subdir(&self.dir, name, create).map(|dir| Self { dir })
    }

    /// What `name` is, without following it; `None` when there is nothing by that name.
    pub fn entry(&self, name: &OsStr) -> io::Result<Option<Entry>> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::entry(&self.dir, name)
    }

    /// A new regular file `name`, opened for writing, failing when anything exists by that name (a link included, never followed).
    /// `mode` is the Unix permission bits (the process umask applies); ignored elsewhere. On Windows the handle is not shared, and
    /// carries the access [`Self::rename_over`] needs.
    pub fn create_new(&self, name: &OsStr, mode: u32) -> io::Result<File> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::create_new(&self.dir, name, mode)
    }

    /// Keep the old owner bits and group/other read and execute before rename. Filesystems
    /// without mutable Unix permissions may leave fewer bits. Windows uses its own ACLs.
    pub fn set_replacement_mode(file: &File, old: u32) -> io::Result<()> {
        #[cfg(unix)]
        imp::set_replacement_mode(file, old & 0o755)?;
        #[cfg(not(unix))]
        let _ = (file, old);
        Ok(())
    }

    /// Renames the file `file` (just made by [`Self::create_new`] as `from`) to `to` inside this folder, replacing a file already
    /// there (a link at `to` is replaced as itself, never followed). Atomic on both systems. On Unix `from` must still be the file `file`
    /// (device and inode compared, regular file), else [`not_confined`] and nothing is renamed.
    pub fn rename_over(&self, file: &File, from: &OsStr, to: &OsStr) -> io::Result<()> {
        if !valid_component(from) || !valid_component(to) {
            return Err(refused());
        }
        imp::rename_over(&self.dir, file, from, to)
    }

    /// Removes `name` only if it is still the file `file` (made by [`Self::create_new`]) has open: on Unix the name is compared with
    /// the handle (device, inode, regular file) and anything else is left alone; on Windows the handle itself is deleted.
    pub fn remove_owned(&self, file: &File, name: &OsStr) -> io::Result<()> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::remove_owned(&self.dir, file, name)
    }

    /// The regular file `name`, opened for reading without following a link and without waiting on it (Unix `O_NONBLOCK`, so a FIFO
    /// does not hold the open). A link (also one to nothing), a folder or anything else that is not a regular file is refused
    /// ([`not_confined`] or another error, never `NotFound`); `NotFound` only when there is nothing by that name.
    pub fn open_read(&self, name: &OsStr) -> io::Result<File> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::open_read(&self.dir, name)
    }

    /// Opens (creating it) the lock file `name` in this folder with the file checks of [`crate::open_lock_private`] (created private,
    /// or an existing regular file with one name and this user's; not shared for delete on Windows), relative to this handle instead
    /// of a folder path. The folder itself is not checked again: it is whatever [`Self::open_root`] opened. Unix `openat` on the held
    /// descriptor; Windows opens it at the folder's present final path and then requires the file to be inside the folder this handle
    /// holds (both final paths read after the open), so a folder put at the path meanwhile is refused (`InvalidInput`), though an
    /// empty file may be left in it. Refusals as there.
    pub fn open_lock(&self, name: &OsStr) -> io::Result<File> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::open_lock(&self.dir, name)
    }

    /// Makes a rename inside this folder durable: Unix `fsync` on the folder. Windows does this at the rename itself (nothing to do).
    pub fn sync(&self) -> io::Result<()> {
        imp::sync(&self.dir)
    }

    /// Removes the file (or link, as itself) `name`. Close any handle to it first.
    pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::remove_file(&self.dir, name)
    }

    /// Removes the empty folder `name` as itself, never what a link there points at: on Unix a link in its place is refused
    /// (`ENOTDIR`; [`Self::remove_file`] removes a link), on Windows a junction or folder link is removed as itself. A folder that is
    /// not empty is not removed. Close any handle to it first.
    pub fn remove_dir(&self, name: &OsStr) -> io::Result<()> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::remove_dir(&self.dir, name)
    }

    /// ADR-0171 (t-6112): moves the entry `name` of this folder, as itself (a link is moved as the link, never followed), to `to_name`
    /// in the folder `to`, never replacing anything there (`AlreadyExists`). Both folders are the held handles, so neither is looked up
    /// again by path. Folders on different volumes fail with [`io::ErrorKind::CrossesDevices`] and nothing moves. On Windows what moved
    /// then takes the access its new folder passes on (its own list reset to inherited, which the system carries to everything below
    /// it), as if it had been made there.
    pub fn move_into(&self, name: &OsStr, to: &ConfinedDir, to_name: &OsStr) -> io::Result<()> {
        if !valid_component(name) || !valid_component(to_name) {
            return Err(refused());
        }
        imp::move_into(&self.dir, name, &to.dir, to_name)
    }

    /// A new folder `name` in this folder, opened without following a link; `AlreadyExists` when anything has that name (a folder
    /// included: never one made by someone else).
    pub fn create_dir(&self, name: &OsStr) -> io::Result<Self> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::create_dir(&self.dir, name).map(|dir| Self { dir })
    }

    /// What the link `name` holds (its text, never followed). Unix only; elsewhere `Unsupported`.
    pub fn read_link(&self, name: &OsStr) -> io::Result<std::ffi::OsString> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::read_link(&self.dir, name)
    }

    /// A new link `name` holding `target` as its text (nothing is looked up through it). Unix only; elsewhere `Unsupported`.
    pub fn make_link(&self, name: &OsStr, target: &OsStr) -> io::Result<()> {
        if !valid_component(name) {
            return Err(refused());
        }
        imp::make_link(&self.dir, name, target)
    }

    /// ADR-0171 (t-6112 step 2): copies the entry `name` of this folder to the new name `to_name` in the folder `to`, through the
    /// handles only: a folder is made new (never an existing one) and copied entry by entry, a file is read without following a link and
    /// written as a new file (its Unix permission bits kept, the process umask applied), and a link is copied as a link with the same
    /// text, never followed (Windows refuses a link: git there makes none unless asked). Anything else (a FIFO, a device) is refused.
    /// `go_on` is asked before each entry; `false` stops the copy with `Interrupted`. A tree deeper than [`MAX_TREE_DEPTH`] folders is
    /// refused there (each level holds two handles and a stack frame). A copy that fails leaves what it made so far:
    /// [`Self::remove_tree`] takes it back.
    pub fn copy_into(
        &self,
        name: &OsStr,
        to: &ConfinedDir,
        to_name: &OsStr,
        go_on: &mut dyn FnMut() -> bool,
    ) -> io::Result<()> {
        self.copy_at(name, to, to_name, go_on, 0)
    }

    fn copy_at(
        &self,
        name: &OsStr,
        to: &ConfinedDir,
        to_name: &OsStr,
        go_on: &mut dyn FnMut() -> bool,
        depth: usize,
    ) -> io::Result<()> {
        if !go_on() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if depth > MAX_TREE_DEPTH {
            return Err(refused());
        }
        let entry = self.entry(name)?.ok_or(io::ErrorKind::NotFound)?;
        match entry.kind {
            EntryKind::Folder => {
                let from = self.subdir(name, false)?;
                let made = to.create_dir(to_name)?;
                for child in from.names()? {
                    from.copy_at(&child, &made, &child, go_on, depth + 1)?;
                }
                Ok(())
            }
            EntryKind::File => {
                let mut from = self.open_read(name)?;
                let mut made = to.create_new(to_name, entry.mode & 0o777)?;
                io::copy(&mut from, &mut made)?;
                Ok(())
            }
            EntryKind::Link => to.make_link(to_name, &self.read_link(name)?),
            EntryKind::Other => Err(refused()),
        }
    }

    /// Removes the entry `name` and, for a folder, everything in it, through the handles: a folder is opened without following a
    /// link and emptied entry by entry, a link is removed as itself. Nothing by that name is not an error. Best effort on Windows for
    /// read-only files (the removal refuses one). A tree deeper than [`MAX_TREE_DEPTH`] folders is refused there.
    pub fn remove_tree(&self, name: &OsStr) -> io::Result<()> {
        self.remove_at(name, 0)
    }

    fn remove_at(&self, name: &OsStr, depth: usize) -> io::Result<()> {
        if depth > MAX_TREE_DEPTH {
            return Err(refused());
        }
        match self.entry(name)? {
            None => Ok(()),
            Some(e) if e.kind == EntryKind::Folder => {
                let folder = self.subdir(name, false)?;
                for child in folder.names()? {
                    folder.remove_at(&child, depth + 1)?;
                }
                drop(folder);
                self.remove_dir(name)
            }
            // A file, or a link as itself (a Windows folder link or junction is removed as a folder entry, never followed).
            Some(_) => self
                .remove_file(name)
                .or_else(|e| self.remove_dir(name).map_err(|_| e)),
        }
    }

    /// The names in this folder (`.` and `..` left out).
    fn names(&self) -> io::Result<Vec<std::ffi::OsString>> {
        let mut names = Vec::new();
        self.visit(|item| {
            names.push(item.name);
            std::ops::ControlFlow::Continue(())
        })?;
        Ok(names)
    }

    /// Whether the folder `other` is on the same volume as this one (Unix device number, Windows volume serial number), so an entry
    /// can be moved between them with [`Self::move_into`].
    pub fn same_volume(&self, other: &ConfinedDir) -> io::Result<bool> {
        imp::same_volume(&self.dir, &other.dir)
    }

    /// Visits this folder's entries through its handle ([`crate::visit_dir`]: `.` and `..` left out, links described as themselves,
    /// stopping at the first [`std::ops::ControlFlow::Break`] without reading further entries).
    pub fn visit(
        &self,
        visitor: impl FnMut(crate::DirItem) -> std::ops::ControlFlow<()>,
    ) -> io::Result<()> {
        crate::visit_dir(&self.dir, visitor)
    }
}

/// The fixed part of `FILE_RENAME_INFORMATION` (the layout the system documents, with a pointer-sized `RootDirectory`).
#[cfg(any(windows, test))]
#[repr(C)]
struct RenameHeader {
    /// `ReplaceIfExists` (a BOOLEAN) in the first byte; the rest is zero.
    flags: u32,
    root: usize,
    /// Bytes of the name, not characters.
    name_len: u32,
    name: [u16; 1],
}

/// The buffer for `NtSetInformationFile(FileRenameInformation)`, replacing an existing file when `replace` is set, and the `Length`
/// to pass. The system
/// refuses a length below the whole structure (`size_of`, 24 on 64 bits), which is more than `offset_of(FileName) + name` for a
/// short name (`STATUS_INFO_LENGTH_MISMATCH` for a one-character name), so the length is at least that; the buffer is zeroed, so
/// the padding is zero.
#[cfg(any(windows, test))]
fn rename_buffer(root: usize, name: &[u16], replace: bool) -> io::Result<(Vec<u64>, u32)> {
    let header = std::mem::offset_of!(RenameHeader, name);
    let name_bytes = name.len() * 2;
    let length = (header + name_bytes).max(std::mem::size_of::<RenameHeader>());
    let length32 = u32::try_from(length).map_err(|_| refused())?;
    let mut buffer = vec![0u64; length.div_ceil(8)];
    let base = buffer.as_mut_ptr().cast::<u8>();
    // SAFETY: the buffer is 8-aligned, zeroed and `length` bytes at least; every write below stays inside the header and the name.
    unsafe {
        base.cast::<RenameHeader>().write(RenameHeader {
            flags: u32::from(replace),
            root,
            name_len: u32::try_from(name_bytes).map_err(|_| refused())?,
            name: [0],
        });
        std::ptr::copy_nonoverlapping(name.as_ptr(), base.add(header).cast::<u16>(), name.len());
    }
    Ok((buffer, length32))
}

#[cfg(unix)]
mod imp {
    use super::{refused, Entry, EntryKind};
    use std::ffi::{CString, OsStr};
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;

    // A mount can report fixed permissions and refuse chmod. Only tolerate a known refusal
    // when the open file already has no more than the allowed bits, including no special bits.
    fn safe_mode_refusal(code: Option<i32>, actual: u32, wanted: u32) -> bool {
        code.is_some_and(|c| [libc::EPERM, libc::ENOTSUP, libc::EOPNOTSUPP].contains(&c))
            && actual & !wanted == 0
    }

    #[test]
    fn only_a_mode_refusal_within_the_allowed_bits_is_tolerated() {
        for (code, actual, allowed) in [
            (Some(libc::EPERM), 0o750, true),
            (Some(libc::ENOTSUP), 0o700, true),
            (Some(libc::EOPNOTSUPP), 0o600, true),
            (Some(libc::EPERM), 0o777, false),
            (Some(libc::EPERM), 0o751, false),
            (Some(libc::ENOTSUP), 0o4750, false),
            (Some(libc::EIO), 0o600, false),
            (None, 0o600, false),
        ] {
            assert_eq!(safe_mode_refusal(code, actual, 0o750), allowed);
        }
    }

    pub(super) fn set_replacement_mode(file: &File, wanted: u32) -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let bits = || file.metadata().map(|m| m.permissions().mode() & 0o7777);
        if bits()? == wanted {
            return Ok(());
        }
        let result = file.set_permissions(std::fs::Permissions::from_mode(wanted));
        let actual = bits()?;
        match result {
            Err(e) if safe_mode_refusal(e.raw_os_error(), actual, wanted) => Ok(()),
            Err(e) => Err(e),
            // Some mounts silently ignore chmod. Never publish wider permissions.
            Ok(()) if actual & !wanted != 0 => Err(io::ErrorKind::PermissionDenied.into()),
            Ok(()) => Ok(()),
        }
    }

    fn cname(name: &OsStr) -> io::Result<CString> {
        CString::new(name.as_bytes()).map_err(|_| refused())
    }

    fn open_at(dir: &File, name: &CString, flags: libc::c_int, mode: u32) -> io::Result<File> {
        // SAFETY: a live directory descriptor and a NUL-terminated name; on success the new descriptor is ours alone.
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_CLOEXEC | libc::O_NOCTTY,
                mode as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is a fresh descriptor returned by `openat`.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    pub(super) fn subdir(dir: &File, name: &OsStr, create: bool) -> io::Result<File> {
        let c = cname(name)?;
        let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW;
        let mut tried_create = false;
        loop {
            match open_at(dir, &c, flags, 0) {
                Ok(f) => return Ok(f),
                // A link (ELOOP, or ENOTDIR on systems that report the directory flag first) or a file in the way.
                Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
                    return Err(refused())
                }
                Err(e) if create && !tried_create && e.kind() == io::ErrorKind::NotFound => {
                    tried_create = true;
                    // SAFETY: a live directory descriptor and a NUL-terminated name.
                    let r = unsafe { libc::mkdirat(dir.as_raw_fd(), c.as_ptr(), 0o777) };
                    if r < 0 {
                        let e = io::Error::last_os_error();
                        // Created by someone else in between: open what is there (still without following).
                        if e.kind() != io::ErrorKind::AlreadyExists {
                            return Err(e);
                        }
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub(super) fn entry(dir: &File, name: &OsStr) -> io::Result<Option<Entry>> {
        let c = cname(name)?;
        // SAFETY: zeroed `stat` is a valid out-parameter; descriptor and name are live.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let r = unsafe {
            libc::fstatat(
                dir.as_raw_fd(),
                c.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if r < 0 {
            let e = io::Error::last_os_error();
            return if e.kind() == io::ErrorKind::NotFound {
                Ok(None)
            } else {
                Err(e)
            };
        }
        let kind = match st.st_mode & libc::S_IFMT {
            libc::S_IFREG => EntryKind::File,
            libc::S_IFDIR => EntryKind::Folder,
            libc::S_IFLNK => EntryKind::Link,
            _ => EntryKind::Other,
        };
        // `st_mode` is 16 bits on macOS and 32 on Linux.
        #[allow(clippy::useless_conversion)]
        let mode = u32::from(st.st_mode & 0o7777);
        // `st_nlink` is 64 bits on Linux and 16 on macOS.
        #[allow(clippy::useless_conversion)]
        let links = u64::from(st.st_nlink);
        Ok(Some(Entry { kind, mode, links }))
    }

    pub(super) fn open_read(dir: &File, name: &OsStr) -> io::Result<File> {
        let c = cname(name)?;
        let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK;
        let file = match open_at(dir, &c, flags, 0) {
            Ok(f) => f,
            // A link at the name (ELOOP), refused rather than followed.
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => return Err(refused()),
            Err(e) => return Err(e),
        };
        if !file.metadata()?.is_file() {
            return Err(refused());
        }
        Ok(file)
    }

    pub(super) fn open_lock(dir: &File, name: &OsStr) -> io::Result<File> {
        crate::unix::open_private_at(dir, name, false)
    }

    pub(super) fn sync(dir: &File) -> io::Result<()> {
        dir.sync_all()
    }

    pub(super) fn create_new(dir: &File, name: &OsStr, mode: u32) -> io::Result<File> {
        let c = cname(name)?;
        // O_NONBLOCK: never waits on a FIFO (O_EXCL already refuses one that exists); regular files ignore it.
        let flags =
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_NONBLOCK;
        let file = open_at(dir, &c, flags, mode)?;
        if !file.metadata()?.is_file() {
            return Err(refused());
        }
        Ok(file)
    }

    /// Whether `name` in `dir` is still the very file `file` has open: same device and inode, and a regular file (not followed).
    // `st_dev` and `st_ino` widths differ between Linux and macOS.
    #[allow(clippy::unnecessary_cast)]
    fn is_same_file(dir: &File, file: &File, name: &OsStr) -> io::Result<bool> {
        use std::os::unix::fs::MetadataExt;
        let c = cname(name)?;
        // SAFETY: zeroed `stat` is a valid out-parameter; descriptor and name are live.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let r = unsafe {
            libc::fstatat(
                dir.as_raw_fd(),
                c.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if r < 0 {
            let e = io::Error::last_os_error();
            return if e.kind() == io::ErrorKind::NotFound {
                Ok(false)
            } else {
                Err(e)
            };
        }
        let mine = file.metadata()?;
        Ok(st.st_mode & libc::S_IFMT == libc::S_IFREG
            && st.st_ino as u64 == mine.ino()
            && st.st_dev as u64 == mine.dev())
    }

    pub(super) fn rename_over(dir: &File, file: &File, from: &OsStr, to: &OsStr) -> io::Result<()> {
        // The temporary name must still be the file this process made: a name swapped for a link or another file is not renamed.
        if !is_same_file(dir, file, from)? {
            return Err(refused());
        }
        let (f, t) = (cname(from)?, cname(to)?);
        // SAFETY: one live directory descriptor for both sides and NUL-terminated names; `renameat` replaces `to` itself, never
        // what a link there points at.
        let r = unsafe { libc::renameat(dir.as_raw_fd(), f.as_ptr(), dir.as_raw_fd(), t.as_ptr()) };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn remove_owned(dir: &File, file: &File, name: &OsStr) -> io::Result<()> {
        // Only what this process made: anything else under the name is not ours to remove.
        if !is_same_file(dir, file, name)? {
            return Ok(());
        }
        remove_file(dir, name)
    }

    pub(super) fn remove_file(dir: &File, name: &OsStr) -> io::Result<()> {
        let c = cname(name)?;
        // SAFETY: a live directory descriptor and a NUL-terminated name; flags 0 removes a non-directory entry itself.
        let r = unsafe { libc::unlinkat(dir.as_raw_fd(), c.as_ptr(), 0) };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn create_dir(dir: &File, name: &OsStr) -> io::Result<File> {
        let c = cname(name)?;
        // SAFETY: a live directory descriptor and a NUL-terminated name.
        if unsafe { libc::mkdirat(dir.as_raw_fd(), c.as_ptr(), 0o777) } < 0 {
            return Err(io::Error::last_os_error());
        }
        subdir(dir, name, false)
    }

    pub(super) fn read_link(dir: &File, name: &OsStr) -> io::Result<std::ffi::OsString> {
        use std::os::unix::ffi::OsStringExt;
        let c = cname(name)?;
        let mut buf = vec![0u8; 4096];
        // SAFETY: a live directory descriptor, a NUL-terminated name and a buffer of the stated length.
        let n = unsafe {
            libc::readlinkat(
                dir.as_raw_fd(),
                c.as_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
            )
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        let n = usize::try_from(n).map_err(|_| refused())?;
        // A full buffer may be cut: refused rather than copied short.
        if n >= buf.len() {
            return Err(refused());
        }
        buf.truncate(n);
        Ok(std::ffi::OsString::from_vec(buf))
    }

    pub(super) fn make_link(dir: &File, name: &OsStr, target: &OsStr) -> io::Result<()> {
        let (c, t) = (cname(name)?, cname(target)?);
        // SAFETY: NUL-terminated texts and a live directory descriptor; the target is stored as text, never looked up.
        if unsafe { libc::symlinkat(t.as_ptr(), dir.as_raw_fd(), c.as_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// A system or file system without the no-replace rename says so with one of these.
    fn no_replace_unsupported(e: &io::Error) -> bool {
        e.raw_os_error().is_some_and(|c| {
            c == libc::EINVAL || c == libc::ENOSYS || c == libc::ENOTSUP || c == libc::EOPNOTSUPP
        })
    }

    pub(super) fn move_into(
        dir: &File,
        name: &OsStr,
        to: &File,
        to_name: &OsStr,
    ) -> io::Result<()> {
        let (f, t) = (cname(name)?, cname(to_name)?);
        match crate::unix::rename_noreplace_at(dir, &f, to, &t) {
            // Without the no-replace rename: the new name is looked at first, then the plain rename used. It never follows a link at
            // either name either (a link there would be replaced as itself); what it could replace is only what appeared there in
            // between, inside the folder `to`.
            Err(e) if no_replace_unsupported(&e) => {
                if entry(to, to_name)?.is_some() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                // SAFETY: two live directory descriptors and NUL-terminated names.
                let r = unsafe {
                    libc::renameat(dir.as_raw_fd(), f.as_ptr(), to.as_raw_fd(), t.as_ptr())
                };
                if r < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            }
            r => r,
        }
    }

    pub(super) fn same_volume(a: &File, b: &File) -> io::Result<bool> {
        use std::os::unix::fs::MetadataExt;
        Ok(a.metadata()?.dev() == b.metadata()?.dev())
    }

    pub(super) fn remove_dir(dir: &File, name: &OsStr) -> io::Result<()> {
        let c = cname(name)?;
        // SAFETY: a live directory descriptor and a NUL-terminated name; `AT_REMOVEDIR` removes an empty folder entry itself and
        // refuses a link (`ENOTDIR`) instead of following it.
        let r = unsafe { libc::unlinkat(dir.as_raw_fd(), c.as_ptr(), libc::AT_REMOVEDIR) };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(windows)]
mod imp {
    use super::{refused, rename_buffer, Entry, EntryKind};
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io;
    use std::mem::{size_of, size_of_val};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::ptr::null_mut;
    use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
    use windows_sys::Wdk::Storage::FileSystem::{
        FileDispositionInformation, FileRenameInformation, NtCreateFile, NtSetInformationFile,
        FILE_CREATE, FILE_DIRECTORY_FILE, FILE_DISPOSITION_INFORMATION, FILE_NON_DIRECTORY_FILE,
        FILE_OPEN, FILE_OPEN_IF, FILE_OPEN_REPARSE_POINT, FILE_RENAME_INFORMATION,
        FILE_SYNCHRONOUS_IO_NONALERT,
    };
    use windows_sys::Win32::Foundation::{
        RtlNtStatusToDosError, OBJ_CASE_INSENSITIVE, STATUS_NOT_A_DIRECTORY, STATUS_SUCCESS,
        UNICODE_STRING,
    };
    use windows_sys::Win32::Security::Authorization::{SetSecurityInfo, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{
        InitializeAcl, ACL, ACL_REVISION, DACL_SECURITY_INFORMATION,
        UNPROTECTED_DACL_SECURITY_INFORMATION,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FileAttributeTagInfo, FileStandardInfo, GetFileInformationByHandleEx, GetFileType, DELETE,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO,
        FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_STANDARD_INFO, FILE_TRAVERSE,
        FILE_TYPE_DISK, SYNCHRONIZE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, READ_CONTROL, WRITE_DAC,
    };
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    // The private header must be the system's structure.
    const _: () = {
        assert!(size_of::<super::RenameHeader>() == size_of::<FILE_RENAME_INFORMATION>());
        assert!(
            std::mem::offset_of!(super::RenameHeader, name)
                == std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName)
        );
        assert!(
            std::mem::offset_of!(super::RenameHeader, root)
                == std::mem::offset_of!(FILE_RENAME_INFORMATION, RootDirectory)
        );
        assert!(
            std::mem::offset_of!(super::RenameHeader, name_len)
                == std::mem::offset_of!(FILE_RENAME_INFORMATION, FileNameLength)
        );
    };

    fn status_error(status: i32) -> io::Error {
        // SAFETY: converting an NTSTATUS to a Win32 error code touches no memory.
        let code = unsafe { RtlNtStatusToDosError(status) };
        io::Error::from_raw_os_error(code as i32)
    }

    /// `NtCreateFile` relative to `dir`, with case-insensitive matching as every Win32 open has. Callers always pass
    /// `FILE_OPEN_REPARSE_POINT` so a link is opened as itself.
    fn nt_open(
        dir: &File,
        name: &OsStr,
        access: u32,
        share: u32,
        disposition: u32,
        options: u32,
    ) -> io::Result<File> {
        let mut wide: Vec<u16> = name.encode_wide().collect();
        let bytes = u16::try_from(wide.len() * 2).map_err(|_| refused())?;
        let object_name = UNICODE_STRING {
            Length: bytes,
            MaximumLength: bytes,
            Buffer: wide.as_mut_ptr(),
        };
        let attributes = OBJECT_ATTRIBUTES {
            Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
            RootDirectory: dir.as_raw_handle(),
            ObjectName: &object_name,
            Attributes: OBJ_CASE_INSENSITIVE,
            ..Default::default()
        };
        let mut handle = null_mut();
        let mut block = IO_STATUS_BLOCK::default();
        // SAFETY: live, initialized structures; the name is relative to a held directory handle, so no path is looked up.
        let status = unsafe {
            NtCreateFile(
                &mut handle,
                access,
                &attributes,
                &mut block,
                std::ptr::null(),
                0,
                share,
                disposition,
                options | FILE_SYNCHRONOUS_IO_NONALERT,
                std::ptr::null(),
                0,
            )
        };
        if status != STATUS_SUCCESS {
            return Err(if status == STATUS_NOT_A_DIRECTORY {
                refused()
            } else {
                status_error(status)
            });
        }
        // SAFETY: the call succeeded, so `handle` is a new handle owned by nobody else.
        Ok(unsafe { File::from_raw_handle(handle) })
    }

    /// How many names the opened entry has (`NumberOfLinks`), read from its own handle, so a link is counted, never its target.
    fn links(file: &File) -> io::Result<u64> {
        let mut info = FILE_STANDARD_INFO::default();
        // SAFETY: a live handle and a correctly sized out-structure.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileStandardInfo,
                (&mut info as *mut FILE_STANDARD_INFO).cast(),
                size_of::<FILE_STANDARD_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(u64::from(info.NumberOfLinks))
    }

    fn attributes(file: &File) -> io::Result<u32> {
        let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
        // SAFETY: a live handle and a correctly sized out-structure.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileAttributeTagInfo,
                (&mut info as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
                size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(info.FileAttributes)
    }

    const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

    pub(super) fn subdir(dir: &File, name: &OsStr, create: bool) -> io::Result<File> {
        let child = nt_open(
            dir,
            name,
            FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            SHARE_ALL,
            if create { FILE_OPEN_IF } else { FILE_OPEN },
            FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT,
        )?;
        // Opened as itself: a link or junction shows its reparse attribute here and is refused, never followed.
        let attrs = attributes(&child)?;
        if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 || attrs & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Err(refused());
        }
        Ok(child)
    }

    pub(super) fn entry(dir: &File, name: &OsStr) -> io::Result<Option<Entry>> {
        let file = match nt_open(
            dir,
            name,
            FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            SHARE_ALL,
            FILE_OPEN,
            FILE_OPEN_REPARSE_POINT,
        ) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let attrs = attributes(&file)?;
        let kind = if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            EntryKind::Link
        } else if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
            EntryKind::Folder
        } else {
            // SAFETY: a live handle.
            if unsafe { GetFileType(file.as_raw_handle()) } == FILE_TYPE_DISK {
                EntryKind::File
            } else {
                EntryKind::Other
            }
        };
        Ok(Some(Entry {
            kind,
            mode: 0,
            links: links(&file)?,
        }))
    }

    pub(super) fn open_read(dir: &File, name: &OsStr) -> io::Result<File> {
        let file = nt_open(
            dir,
            name,
            FILE_GENERIC_READ,
            SHARE_ALL,
            FILE_OPEN,
            FILE_NON_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT,
        )?;
        // Opened as itself: a link shows its reparse attribute here and is refused, never read through.
        let attrs = attributes(&file)?;
        // SAFETY: a live handle.
        let disk = unsafe { GetFileType(file.as_raw_handle()) } == FILE_TYPE_DISK;
        if attrs & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0 || !disk {
            return Err(refused());
        }
        Ok(file)
    }

    pub(super) fn open_lock(dir: &File, name: &OsStr) -> io::Result<File> {
        crate::windows::open_private_in(dir, name, false)
    }

    pub(super) fn sync(_dir: &File) -> io::Result<()> {
        Ok(())
    }

    pub(super) fn create_new(dir: &File, name: &OsStr, _mode: u32) -> io::Result<File> {
        // Not shared: nobody else can open the temporary file while it is written. DELETE lets it be renamed through this handle.
        nt_open(
            dir,
            name,
            FILE_GENERIC_WRITE | DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            0,
            FILE_CREATE,
            FILE_NON_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT,
        )
    }

    pub(super) fn rename_over(
        dir: &File,
        file: &File,
        _from: &OsStr,
        to: &OsStr,
    ) -> io::Result<()> {
        let name: Vec<u16> = to.encode_wide().collect();
        // Relative to the held folder: the new name is looked up there, never as a path.
        let (buffer, length) = rename_buffer(dir.as_raw_handle() as usize, &name, true)?;
        let mut block = IO_STATUS_BLOCK::default();
        // SAFETY: a live handle opened with DELETE access and a fully initialized information structure of the stated length.
        let status = unsafe {
            NtSetInformationFile(
                file.as_raw_handle(),
                &mut block,
                buffer.as_ptr().cast(),
                length,
                FileRenameInformation,
            )
        };
        if status != STATUS_SUCCESS {
            return Err(status_error(status));
        }
        Ok(())
    }

    pub(super) fn create_dir(dir: &File, name: &OsStr) -> io::Result<File> {
        // FILE_CREATE: fails on any entry by that name, a folder included.
        nt_open(
            dir,
            name,
            FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            SHARE_ALL,
            FILE_CREATE,
            FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT,
        )
    }

    pub(super) fn read_link(_: &File, _: &OsStr) -> io::Result<std::ffi::OsString> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn make_link(_: &File, _: &OsStr, _: &OsStr) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn move_into(
        dir: &File,
        name: &OsStr,
        to: &File,
        to_name: &OsStr,
    ) -> io::Result<()> {
        // Opened as itself (`FILE_OPEN_REPARSE_POINT`): a link or junction is moved as itself, never what it points at. DELETE for the
        // rename, READ_CONTROL and WRITE_DAC for the access below.
        let item = nt_open(
            dir,
            name,
            DELETE | READ_CONTROL | WRITE_DAC | SYNCHRONIZE,
            SHARE_ALL,
            FILE_OPEN,
            FILE_OPEN_REPARSE_POINT,
        )?;
        let wide: Vec<u16> = to_name.encode_wide().collect();
        // Relative to the held folder `to`, and never replacing: a name taken there is `STATUS_OBJECT_NAME_COLLISION`
        // (`AlreadyExists`), another volume `STATUS_NOT_SAME_DEVICE` (`CrossesDevices`).
        let (buffer, length) = rename_buffer(to.as_raw_handle() as usize, &wide, false)?;
        let mut block = IO_STATUS_BLOCK::default();
        // SAFETY: a live handle opened with DELETE access and a fully initialized information structure of the stated length.
        let status = unsafe {
            NtSetInformationFile(
                item.as_raw_handle(),
                &mut block,
                buffer.as_ptr().cast(),
                length,
                FileRenameInformation,
            )
        };
        if status != STATUS_SUCCESS {
            return Err(status_error(status));
        }
        inherit_access(&item)
    }

    /// Resets the moved entry's own access list to empty and unprotected, so it holds what its new folder passes on; the system carries
    /// that to everything below it that inherits (as `winconfine::set_folder_dacl` measured), so the access the node's own staging
    /// folder passed on is gone.
    fn inherit_access(item: &File) -> io::Result<()> {
        // An empty ACL (8 bytes) in an aligned buffer.
        let mut acl_buf = [0u32; 4];
        let acl = acl_buf.as_mut_ptr().cast::<ACL>();
        // SAFETY: a 16-byte buffer holds an empty ACL of revision 2.
        if unsafe { InitializeAcl(acl, 16, ACL_REVISION) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a live handle opened with WRITE_DAC and an initialized ACL that outlives the call.
        let err = unsafe {
            SetSecurityInfo(
                item.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                acl,
                std::ptr::null(),
            )
        };
        if err == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(err as i32))
        }
    }

    pub(super) fn same_volume(a: &File, b: &File) -> io::Result<bool> {
        Ok(volume(a)? == volume(b)?)
    }

    fn volume(file: &File) -> io::Result<u32> {
        // SAFETY: an all-zero structure is a valid out-buffer.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a live handle and a valid out-pointer.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(info.dwVolumeSerialNumber)
    }

    pub(super) fn remove_file(dir: &File, name: &OsStr) -> io::Result<()> {
        let file = nt_open(
            dir,
            name,
            DELETE | SYNCHRONIZE,
            SHARE_ALL,
            FILE_OPEN,
            FILE_NON_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT,
        )?;
        set_delete(&file)
    }

    pub(super) fn remove_dir(dir: &File, name: &OsStr) -> io::Result<()> {
        // Opened as itself (`FILE_OPEN_REPARSE_POINT`): a junction or folder link is deleted as itself, never its target. A folder
        // that is not empty refuses the delete.
        let folder = nt_open(
            dir,
            name,
            DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            SHARE_ALL,
            FILE_OPEN,
            FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT,
        )?;
        set_delete(&folder)
    }

    /// Deletes through the handle this process made (opened with DELETE, not shared): no name is looked up, so nothing else can
    /// be removed.
    pub(super) fn remove_owned(_dir: &File, file: &File, _name: &OsStr) -> io::Result<()> {
        set_delete(file)
    }

    fn set_delete(file: &File) -> io::Result<()> {
        let info = FILE_DISPOSITION_INFORMATION {
            DeleteFile: u8::from(true),
        };
        let mut block = IO_STATUS_BLOCK::default();
        // SAFETY: a live handle with DELETE access and a correctly sized information structure.
        let status = unsafe {
            NtSetInformationFile(
                file.as_raw_handle(),
                &mut block,
                (&info as *const FILE_DISPOSITION_INFORMATION).cast(),
                size_of_val(&info) as u32,
                FileDispositionInformation,
            )
        };
        if status != STATUS_SUCCESS {
            return Err(status_error(status));
        }
        Ok(())
    }
}

#[cfg(not(any(unix, windows)))]
mod imp {
    use super::Entry;
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io;

    fn unsupported<T>() -> io::Result<T> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
    pub(super) fn subdir(_: &File, _: &OsStr, _: bool) -> io::Result<File> {
        unsupported()
    }
    pub(super) fn entry(_: &File, _: &OsStr) -> io::Result<Option<Entry>> {
        unsupported()
    }
    pub(super) fn open_read(_: &File, _: &OsStr) -> io::Result<File> {
        unsupported()
    }
    pub(super) fn open_lock(_: &File, _: &OsStr) -> io::Result<File> {
        unsupported()
    }
    pub(super) fn sync(_: &File) -> io::Result<()> {
        unsupported()
    }
    pub(super) fn create_new(_: &File, _: &OsStr, _: u32) -> io::Result<File> {
        unsupported()
    }
    pub(super) fn rename_over(_: &File, _: &File, _: &OsStr, _: &OsStr) -> io::Result<()> {
        unsupported()
    }
    pub(super) fn remove_file(_: &File, _: &OsStr) -> io::Result<()> {
        unsupported()
    }
    pub(super) fn remove_owned(_: &File, _: &File, _: &OsStr) -> io::Result<()> {
        unsupported()
    }
    pub(super) fn remove_dir(_: &File, _: &OsStr) -> io::Result<()> {
        unsupported()
    }
    pub(super) fn move_into(_: &File, _: &OsStr, _: &File, _: &OsStr) -> io::Result<()> {
        unsupported()
    }
    pub(super) fn create_dir(_: &File, _: &OsStr) -> io::Result<File> {
        unsupported()
    }
    pub(super) fn read_link(_: &File, _: &OsStr) -> io::Result<std::ffi::OsString> {
        unsupported()
    }
    pub(super) fn make_link(_: &File, _: &OsStr, _: &OsStr) -> io::Result<()> {
        unsupported()
    }
    pub(super) fn same_volume(_: &File, _: &File) -> io::Result<bool> {
        unsupported()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod name_tests {
    use super::*;

    #[test]
    fn the_rename_buffer_is_never_shorter_than_the_whole_structure() {
        let header = std::mem::size_of::<RenameHeader>();
        assert_eq!(std::mem::offset_of!(RenameHeader, flags), 0);
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(std::mem::offset_of!(RenameHeader, root), 8);
            assert_eq!(std::mem::offset_of!(RenameHeader, name_len), 16);
            assert_eq!(std::mem::offset_of!(RenameHeader, name), 20);
            assert_eq!(header, 24);
        }
        for text in ["f", "ab", "abc", "a-longer-file-name.txt"] {
            let name: Vec<u16> = text.encode_utf16().collect();
            let (buffer, length) = rename_buffer(0x1234, &name, true).unwrap();
            let length = length as usize;
            let offset = std::mem::offset_of!(RenameHeader, name);
            assert_eq!(length, (offset + name.len() * 2).max(header), "{text}");
            assert!(length >= header && length <= buffer.len() * 8, "{text}");
            let bytes: &[u8] =
                unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast(), length) };
            assert_eq!(bytes[0], 1, "replace flag");
            let (keep, _) = rename_buffer(0x1234, &name, false).unwrap();
            // SAFETY: the same buffer layout, at least `header` bytes long.
            let kept: &[u8] = unsafe { std::slice::from_raw_parts(keep.as_ptr().cast(), header) };
            assert_eq!(kept[0], 0, "no replace");
            #[cfg(target_pointer_width = "64")]
            assert_eq!(bytes[8..16], 0x1234usize.to_ne_bytes(), "root handle");
            let len_field = u32::from_ne_bytes(
                bytes[std::mem::offset_of!(RenameHeader, name_len)..][..4]
                    .try_into()
                    .unwrap(),
            );
            assert_eq!(len_field as usize, name.len() * 2);
            let got: Vec<u16> = bytes[offset..offset + name.len() * 2]
                .chunks(2)
                .map(|c| u16::from_ne_bytes([c[0], c[1]]))
                .collect();
            assert_eq!(got, name, "{text}");
        }
    }

    #[test]
    fn plain_components_only() {
        for ok in ["a", "a.txt", ".hidden", "with space", "ünï"] {
            assert!(valid_component(OsStr::new(ok)), "{ok}");
        }
        for bad in ["", ".", "..", "a/b", "a\\b", "a\0b"] {
            assert!(!valid_component(OsStr::new(bad)), "{bad:?}");
        }
    }

    /// The Windows rules are plain string checks, so they run everywhere.
    #[test]
    fn windows_second_meanings_are_refused() {
        for bad in [
            ".env:stream",
            "a.txt::$DATA",
            "NUL",
            "nul.txt",
            "Com1",
            "lpt9.log",
            "trailing.",
            "trailing ",
            "ID_RSA~1",
            "a*b",
            "a?b",
            "q\"",
            "a|b",
            "tab\tname",
            "CON",
            "con.txt",
            "COM9",
            "LPT1",
            "AUX",
            "PRN.x",
            "CONIN$",
            "a<b",
            "a>b",
            "PROGRA~1",
        ] {
            assert!(!windows_valid(bad), "{bad:?}");
        }
        for ok in ["a.txt", "console.rs", "com10", "tilde~a", "lpt"] {
            assert!(windows_valid(ok), "{ok:?}");
        }
    }
}
