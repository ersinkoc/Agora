//! Windows backend of the local control channel (ADR-0045): a named pipe with an owner-only security descriptor, behind the same
//! functions and types the Unix socket backend implements. The pipe is opened for overlapped I/O, so a read that waits in one
//! thread never blocks a write from another thread on the same pipe, and a read can time out or be cancelled.
//!
//! Every operation waits for its own completion (or cancels and waits for the cancellation) before it returns, so the buffer and the
//! `OVERLAPPED` it passed to the system are never used after they are gone.

use std::io;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE,
    ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_OPERATION_ABORTED,
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, GENERIC_READ, GENERIC_WRITE,
    HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows_sys::Win32::System::Console::{
    FlushConsoleInputBuffer, GetConsoleMode, GetConsoleScreenBufferInfo, GetStdHandle,
    SetConsoleMode, CONSOLE_SCREEN_BUFFER_INFO, ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT,
    ENABLE_PROCESSED_INPUT, ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_INPUT,
    ENABLE_VIRTUAL_TERMINAL_PROCESSING, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, WaitNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

pub(crate) const NULL_DEVICE: &str = "NUL";

#[cfg(test)]
pub(crate) use tests::after_create;

/// Keep std's command-line, environment and pipe handling while placing the helper in its job before it can create children.
/// ADR-0197 (t-11956): `limits` (a job's priority and memory cap) are set on the job while the child is still suspended.
pub(crate) fn spawn_bounded_child(
    cmd: &mut std::process::Command,
    limits: crate::winjob::JobLimits,
) -> io::Result<(
    std::process::Child,
    crate::winhold::JobHandle,
    Option<crate::winjob::MemoryWatch>,
)> {
    use std::os::windows::{io::AsRawHandle, process::CommandExt};
    use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_SUSPENDED};

    // A background job is created at its class too, so not even its first instruction runs higher.
    let class = if limits.background {
        BELOW_NORMAL_PRIORITY_CLASS
    } else {
        0
    };
    let mut child = cmd
        .creation_flags(crate::winproc::NO_WINDOW_FLAGS | CREATE_SUSPENDED | class)
        .spawn()?;
    let process = child.as_raw_handle().cast();
    let started = crate::winhold::kill_on_close_job(process).and_then(|job| {
        let memory = crate::winjob::apply(job.raw(), process, limits)?;
        resume_suspended_child(process, child.id()).map(|()| (job, memory))
    });
    match started {
        Ok((job, memory)) => Ok((child, job, memory)),
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(error)
        }
    }
}

fn resume_suspended_child(process: HANDLE, pid: u32) -> io::Result<()> {
    use windows_sys::Win32::System::Threading::{
        GetProcessIdOfThread, OpenThread, ResumeThread, THREAD_QUERY_LIMITED_INFORMATION,
        THREAD_SUSPEND_RESUME,
    };

    let tid = initial_thread_id(process)?;
    // SAFETY: opens the numeric thread ID with only the rights needed below.
    let thread = unsafe {
        OpenThread(
            THREAD_QUERY_LIMITED_INFORMATION | THREAD_SUSPEND_RESUME,
            0,
            tid,
        )
    };
    if thread.is_null() {
        return Err(io::Error::last_os_error());
    }
    let thread = Handle(thread);
    // SAFETY: a live thread handle. Check its owner before resuming in case the thread ID was reused.
    if unsafe { GetProcessIdOfThread(thread.0) } != pid {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    // SAFETY: a live handle with suspend/resume access, belonging to the child already assigned to the job.
    match unsafe { ResumeThread(thread.0) } {
        1 => Ok(()),
        u32::MAX => Err(io::Error::last_os_error()),
        _ => Err(io::Error::from(io::ErrorKind::InvalidData)),
    }
}

fn initial_thread_id(process: HANDLE) -> io::Result<u32> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Diagnostics::ProcessSnapshotting::{
        PssCaptureSnapshot, PssFreeSnapshot, PssWalkMarkerCreate, PssWalkMarkerFree,
        PssWalkSnapshot, HPSS, HPSSWALK, PSS_CAPTURE_THREADS, PSS_THREAD_ENTRY, PSS_WALK_THREADS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    struct Snapshot(HPSS);
    impl Drop for Snapshot {
        fn drop(&mut self) {
            // SAFETY: this snapshot was allocated locally and is freed exactly once.
            unsafe { PssFreeSnapshot(GetCurrentProcess(), self.0) };
        }
    }
    struct WalkMarker(HPSSWALK);
    impl Drop for WalkMarker {
        fn drop(&mut self) {
            // SAFETY: this marker was created successfully and is freed exactly once.
            unsafe { PssWalkMarkerFree(self.0) };
        }
    }

    // Rust 1.99's Child does not expose the creation thread. Capture only this suspended child's thread IDs.
    let mut snapshot = null_mut();
    // SAFETY: the child supplies a live process handle and snapshot points to writable storage.
    let status = unsafe { PssCaptureSnapshot(process, PSS_CAPTURE_THREADS, 0, &mut snapshot) };
    if status != ERROR_SUCCESS {
        return Err(os_error(status));
    }
    let snapshot = Snapshot(snapshot);
    let mut marker = null_mut();
    // SAFETY: use the default allocator and a writable output slot.
    let status = unsafe { PssWalkMarkerCreate(null(), &mut marker) };
    if status != ERROR_SUCCESS {
        return Err(os_error(status));
    }
    let marker = WalkMarker(marker);
    let mut entry = PSS_THREAD_ENTRY::default();
    // SAFETY: both handles are live and entry is writable storage of the size PSS_WALK_THREADS requires.
    let status = unsafe {
        PssWalkSnapshot(
            snapshot.0,
            PSS_WALK_THREADS,
            marker.0,
            (&mut entry as *mut PSS_THREAD_ENTRY).cast(),
            std::mem::size_of::<PSS_THREAD_ENTRY>() as u32,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(os_error(status));
    }
    Ok(entry.ThreadId)
}

/// Only the owner of the pipe and the system may open it; nobody else on the machine, and nobody over the network.
const OWNER_ONLY: &str = "D:P(A;;GA;;;OW)(A;;GA;;;SY)";

/// See [`crate::copy_to_new_file_in_child`]: Windows has no "text file busy", so the copy is made here, into a new file only.
pub(crate) fn copy_to_new_file(src: &Path, dst: &Path) -> io::Result<()> {
    let mut from = std::fs::File::open(src)?;
    let mut to = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)?;
    let copied = io::copy(&mut from, &mut to).and_then(|_| to.sync_all());
    if copied.is_err() {
        drop(to);
        let _ = std::fs::remove_file(dst);
    }
    copied
}

/// Gives `path` a protected DACL that admits the current user and SYSTEM only, what `0600`/`0700` do on Unix (private keys and tokens,
/// the folder of installed adapters). Nothing is inherited from above it any more, so a folder that lets other users in (a data
/// volume's default ACL) does not reach it. `inherit` also covers what is, or will be, below a folder.
pub(crate) fn set_owner_only(path: &Path, inherit: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Security::Authorization::{SetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, ACL, DACL_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION,
    };
    let sd = owner_only_descriptor(inherit)?;
    let (mut present, mut defaulted, mut dacl) = (0i32, 0i32, null_mut::<ACL>());
    // SAFETY: `sd` is a valid descriptor that outlives every use of `dacl`.
    if unsafe { GetSecurityDescriptorDacl(sd.0, &mut present, &mut dacl, &mut defaulted) } == 0 {
        return Err(os_error(unsafe { GetLastError() }));
    }
    let name: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: a NUL-terminated path and a valid DACL.
    let err = unsafe {
        SetNamedSecurityInfoW(
            name.as_ptr().cast_mut(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            dacl,
            null(),
        )
    };
    if err == 0 {
        Ok(())
    } else {
        Err(os_error(err))
    }
}

/// The protected descriptor of [`set_owner_only`]: the current user and SYSTEM, nothing inherited from above.
fn owner_only_descriptor(inherit: bool) -> io::Result<Descriptor> {
    let user = crate::winconfine::current_user_sid_text()?;
    let flags = if inherit { "OICI" } else { "" };
    Descriptor::from_sddl(&format!("D:P(A;{flags};FA;;;{user})(A;{flags};FA;;;SY)"))
}

/// Creates the file at `path`, which must not exist yet (`CREATE_NEW`, so a planted file or link is not followed), already owner-only:
/// the descriptor is given at creation, so there is no moment in which the file carries what its folder passes on and another user
/// could open it (#320). The handle is not inheritable. The handle that creates the file and a lock file's handle are not shared for
/// delete, so a lock file can be neither renamed nor removed while it is open; an append log's handle is. Both are shared for read and
/// write, so another process creating or opening the same file at the same moment gets in beside it rather than failing with a
/// sharing violation (two installs started together); only this user can open it at all.
/// See [`crate::open_append_private`] (`append`) and [`crate::open_lock_private`] (read and write). The folder is opened as itself (never through a link) and held without letting anyone rename or
/// delete it until the log is open, so it cannot be swapped for a link meanwhile; the log is then checked through its own handle: one
/// name, not a link, and really inside the held folder (both final paths). An existing log is made owner-only through its handle.
pub(crate) fn open_private(dir: &Path, path: &Path, append: bool) -> io::Result<std::fs::File> {
    let held = hold_dir(dir)?;
    open_private_held(&held, path, append)
}

/// [`open_private`] for `name` in a folder already held open (`dir`, #1000, [`crate::ConfinedDir::open_lock`]). The file is opened at
/// the path the handle has now (its final path) and then must really be inside the folder the handle holds, both final paths taken
/// after the open: a folder renamed away and another put at its path in between is refused (`InvalidInput`), never used.
pub(crate) fn open_private_in(
    dir: &std::fs::File,
    name: &std::ffi::OsStr,
    append: bool,
) -> io::Result<std::fs::File> {
    let path = PathBuf::from(final_path(dir)?).join(name);
    open_private_held(dir, &path, append)
}

/// How [`open_private_held`] shares the handle that creates a held file: for read and write, never for delete. Another process that
/// finds the name between that creation and its own open must still open it (a creation handle not shared made two installs started
/// together fail with a sharing violation).
const HELD_CREATE_SHARE: u32 = windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ
    | windows_sys::Win32::Storage::FileSystem::FILE_SHARE_WRITE;

/// The part of [`open_private`] after its folder is held (`held`): `path` is created private or opened, then checked through its own
/// handle, including that it is inside `held`.
fn open_private_held(held: &std::fs::File, path: &Path, append: bool) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_APPEND_DATA, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL, SYNCHRONIZE, WRITE_DAC,
    };
    let refuse = || io::Error::new(io::ErrorKind::InvalidInput, "a link");
    // Shared for read and write: another process that finds the name between this creation and the open below must still open it
    // (a creation handle not shared made two installs started together fail with a sharing violation). Never shared for delete.
    match create_private_new(path, HELD_CREATE_SHARE) {
        Ok(f) => drop(f),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    // FILE_APPEND_DATA without FILE_WRITE_DATA: every write goes to the end, as with `append(true)`. A lock file is read and written.
    let data = if append {
        FILE_APPEND_DATA
    } else {
        windows_sys::Win32::Foundation::GENERIC_READ | GENERIC_WRITE
    };
    // A lock file is not shared for delete: while it is open it can be neither renamed nor removed, so a process that judges the
    // lock by the file alone (an older install lock that takes over a lock it cannot read) cannot move it from under its holder
    // (review of audit F100). Every opener of a lock file shares read and write, so they still open it side by side.
    let share = if append {
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
    } else {
        FILE_SHARE_READ | FILE_SHARE_WRITE
    };
    let file = std::fs::OpenOptions::new()
        .access_mode(data | WRITE_DAC | READ_CONTROL | FILE_READ_ATTRIBUTES | SYNCHRONIZE)
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let (links, reparse) = link_facts(&file)?;
    if reparse || links > 1 || !file.metadata()?.is_file() {
        return Err(refuse());
    }
    let (inside, folder) = (final_path(&file)?, final_path(held)?);
    if !inside.to_lowercase().starts_with(&format!(
        "{}\\",
        folder.trim_end_matches('\\').to_lowercase()
    )) {
        return Err(refuse());
    }
    // A file another user owns keeps its owner's rights over it whatever its ACL says: refused.
    if !owned_by_this_user(&file)? {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    set_owner_only_handle(&file, false)?;
    Ok(file)
}

/// See [`crate::check_own_file`]: the name is opened as itself (`FILE_FLAG_OPEN_REPARSE_POINT`) for its attributes and owner only, and
/// checked through that handle.
/// [`crate::show_error_message`] on Windows: `MessageBoxW` with no owner window, an error icon and OK, brought to the foreground.
pub(crate) fn error_message(title: &str, text: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND,
    };
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (title, text) = (wide(title), wide(text));
    // SAFETY: both strings end in a NUL and live until the call returns; a null owner is allowed (the box has no parent window).
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        ) != 0
    }
}

pub(crate) fn check_own_file(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, READ_CONTROL, SYNCHRONIZE,
    };
    let refuse = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a plain file with one name",
        )
    };
    match std::fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_file() => return Err(refuse()),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    }
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | READ_CONTROL | SYNCHRONIZE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let (links, reparse) = link_facts(&file)?;
    if reparse || links > 1 || !file.metadata()?.is_file() {
        return Err(refuse());
    }
    if !owned_by_this_user(&file)? {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    Ok(())
}

/// Opens folder `dir` as itself (`FILE_FLAG_OPEN_REPARSE_POINT`) without sharing delete, so it can be neither renamed nor removed while
/// the handle lives; `InvalidInput` when it is a link or junction, or not a folder.
fn hold_dir(dir: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ, FILE_SHARE_WRITE, SYNCHRONIZE,
    };
    let held = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | SYNCHRONIZE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)?;
    let (_, reparse) = link_facts(&held)?;
    if reparse || !held.metadata()?.is_dir() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "a link"));
    }
    Ok(held)
}

/// The final path of an open file or folder (`GetFinalPathNameByHandleW`), links resolved.
fn final_path(file: &std::fs::File) -> io::Result<String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: a live handle and a buffer of `buf.len()` units.
        let n = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle() as HANDLE,
                buf.as_mut_ptr(),
                buf.len() as u32,
                0,
            )
        } as usize;
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        if n < buf.len() {
            return Ok(String::from_utf16_lossy(&buf[..n]));
        }
        buf.resize(n + 1, 0);
    }
}

/// See [`crate::ensure_private_dir`]: the folder (created by the caller when missing) is opened as itself, never through a link or
/// junction, without sharing delete; it must be owned by this user, and is given the owner-only ACL (inherited by what it holds)
/// through that same handle.
pub(crate) fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL, SYNCHRONIZE, WRITE_DAC,
    };
    let refuse = || io::Error::new(io::ErrorKind::InvalidInput, "a link");
    let held = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | READ_CONTROL | WRITE_DAC | SYNCHRONIZE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)?;
    let (_, reparse) = link_facts(&held)?;
    if reparse || !held.metadata()?.is_dir() {
        return Err(refuse());
    }
    if !owned_by_this_user(&held)? {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    set_owner_only_handle(&held, true)
}

/// See [`crate::folder_access`]. The folder is opened to read its access only (`READ_CONTROL`), as itself when it is a link.
pub(crate) fn folder_access(dir: &Path) -> io::Result<crate::FolderAccess> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetSecurityInfo, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        GetAce, ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL,
    };
    /// `ACCESS_ALLOWED_ACE_TYPE`, and `INHERIT_ONLY_ACE`: an entry that is only passed on.
    const ALLOWED: u8 = 0;
    const INHERIT_ONLY: u8 = 0x08;
    /// List the folder (`FILE_LIST_DIRECTORY`), `GENERIC_ALL`, `GENERIC_READ`.
    const READS: u32 = 0x0000_0001 | 0x1000_0000 | 0x8000_0000;
    /// The system, the Administrators group and the owner's own entry (`OWNER RIGHTS`) can enter any folder of this user anyway.
    const ALWAYS: [&str; 3] = ["S-1-5-18", "S-1-5-32-544", "S-1-3-4"];

    let folder = match std::fs::OpenOptions::new()
        .access_mode(READ_CONTROL)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(crate::FolderAccess::Missing),
        Err(e) => return Err(e),
    };
    // A folder an elevated process made is owned by the Administrators group (or the system): that owner is no other user.
    let owner = owner_sid_text(&folder)?;
    if !owned_by_this_user(&folder)? && !ALWAYS[..2].contains(&owner.as_str()) {
        return Ok(crate::FolderAccess::OpenToOthers);
    }
    let mut acl: *mut ACL = null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: a live handle and valid out pointers; `sd` is LocalAlloc'd and owned by `Descriptor` below, `acl` points into it.
    let err = unsafe {
        GetSecurityInfo(
            folder.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut acl,
            null_mut(),
            &mut sd,
        )
    };
    if err != 0 {
        return Err(os_error(err));
    }
    let _descriptor = Descriptor(sd);
    // No access list at all lets everyone in.
    if acl.is_null() {
        return Ok(crate::FolderAccess::OpenToOthers);
    }
    let me = crate::winconfine::current_user_sid_text()?;
    let token_owner = crate::winconfine::current_owner_sid_text().ok();
    // SAFETY: a valid ACL inside the descriptor held above.
    let count = unsafe { (*acl).AceCount };
    for i in 0..u32::from(count) {
        let mut ace = null_mut();
        // SAFETY: an index below AceCount of a valid ACL.
        if unsafe { GetAce(acl, i, &mut ace) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: every ACE starts with an ACE_HEADER.
        let header = unsafe { &*(ace.cast::<ACE_HEADER>()) };
        if header.AceType != ALLOWED || header.AceFlags & INHERIT_ONLY != 0 {
            continue;
        }
        // SAFETY: an access-allowed ACE has the ACCESS_ALLOWED_ACE layout.
        let allowed = unsafe { &*(ace.cast::<ACCESS_ALLOWED_ACE>()) };
        if allowed.Mask & READS == 0 {
            continue;
        }
        let sid: PSID = (&allowed.SidStart as *const u32).cast_mut().cast();
        let mut text: *mut u16 = null_mut();
        // SAFETY: `sid` is a valid SID inside the ACE; `text` receives a LocalAlloc'd string.
        if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a NUL-terminated wide string from the system.
        let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
        // SAFETY: `len` units are valid.
        let who = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
        // SAFETY: allocated by ConvertSidToStringSidW, freed once.
        unsafe { LocalFree(text.cast()) };
        if who != me
            && token_owner.as_deref() != Some(who.as_str())
            && !ALWAYS.contains(&who.as_str())
        {
            return Ok(crate::FolderAccess::OpenToOthers);
        }
    }
    Ok(crate::FolderAccess::OwnerOnly)
}

/// The text of the owner's SID of an open file or folder (opened with `READ_CONTROL`).
fn owner_sid_text(file: &std::fs::File) -> io::Result<String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetSecurityInfo, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};
    let mut owner: PSID = null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: a live handle and valid out pointers; `sd` is LocalAlloc'd and freed below, `owner` points into it.
    let err = unsafe {
        GetSecurityInfo(
            file.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sd,
        )
    };
    if err != 0 {
        return Err(os_error(err));
    }
    let mut text: *mut u16 = null_mut();
    // SAFETY: `owner` is a valid SID inside `sd`; `text` receives a LocalAlloc'd string.
    let converted = unsafe { ConvertSidToStringSidW(owner, &mut text) } != 0;
    let sid = if converted {
        // SAFETY: a NUL-terminated wide string from the system.
        let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
        // SAFETY: `len` units are valid.
        let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
        // SAFETY: allocated by ConvertSidToStringSidW, freed once.
        unsafe { LocalFree(text.cast()) };
        Some(s)
    } else {
        None
    };
    // SAFETY: allocated by GetSecurityInfo, freed once (after the last use of `owner`).
    unsafe { LocalFree(sd) };
    sid.ok_or_else(io::Error::last_os_error)
}

/// Whether an open file or folder (opened with `READ_CONTROL`) is owned by this process's user, or by the default owner of its token
/// (the Administrators group when it runs elevated, which owns what such a process creates).
fn owned_by_this_user(file: &std::fs::File) -> io::Result<bool> {
    let sid = owner_sid_text(file)?;
    Ok(sid == crate::winconfine::current_user_sid_text()?
        || crate::winconfine::current_owner_sid_text().is_ok_and(|o| o == sid))
}

/// Require exactly the DACL used by write_private. Compare the system's normalised SDDL for
/// both descriptors so a null ACL, inherited access or an extra grant cannot pass.
pub(crate) fn private_file(file: &std::fs::File) -> io::Result<bool> {
    if link_facts(file)? != (1, false) || !file.metadata()?.is_file() || !owned_by_this_user(file)?
    {
        return Ok(false);
    }
    owner_only_acl(file, false)
}

fn owner_only_acl(file: &std::fs::File, inherit: bool) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::DACL_SECURITY_INFORMATION;

    fn dacl(sd: &Descriptor) -> io::Result<Vec<u16>> {
        let mut text = null_mut();
        let mut len = 0;
        // SAFETY: sd is a live security descriptor. The system allocates the result.
        if unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                sd.0,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &mut text,
                &mut len,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the conversion returned len wide characters, released once after copying.
        let result = unsafe { std::slice::from_raw_parts(text, len as usize) }.to_vec();
        unsafe { LocalFree(text.cast()) };
        Ok(result)
    }

    let mut sd = null_mut();
    let mut acl = null_mut();
    // SAFETY: the open handle stays live. Descriptor owns the returned allocation.
    let err = unsafe {
        GetSecurityInfo(
            file.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut acl,
            null_mut(),
            &mut sd,
        )
    };
    if err != 0 {
        return Err(os_error(err));
    }
    let actual = Descriptor(sd);
    Ok(!acl.is_null() && dacl(&actual)? == dacl(&owner_only_descriptor(inherit)?)?)
}

/// [`set_owner_only`] through an open handle (opened with `WRITE_DAC`), so it applies to exactly the file that was checked.
fn set_owner_only_handle(file: &std::fs::File, inherit: bool) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::Authorization::{SetSecurityInfo, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, ACL, DACL_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION,
    };
    let sd = owner_only_descriptor(inherit)?;
    let (mut present, mut defaulted, mut dacl) = (0i32, 0i32, null_mut::<ACL>());
    // SAFETY: `sd` is a valid descriptor that outlives every use of `dacl`.
    if unsafe { GetSecurityDescriptorDacl(sd.0, &mut present, &mut dacl, &mut defaulted) } == 0 {
        return Err(os_error(unsafe { GetLastError() }));
    }
    // SAFETY: a live handle opened with WRITE_DAC and a valid DACL.
    let err = unsafe {
        SetSecurityInfo(
            file.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            dacl,
            null(),
        )
    };
    if err == 0 {
        Ok(())
    } else {
        Err(os_error(err))
    }
}

/// How many names (hard links) an open file has, and whether the handle is a reparse point (a link opened with
/// `FILE_FLAG_OPEN_REPARSE_POINT`): asked of the handle, so a name swapped after the open cannot change the answer.
pub(crate) fn link_facts(file: &std::fs::File) -> io::Result<(u32, bool)> {
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let info = file_info(file)?;
    Ok((
        info.nNumberOfLinks,
        info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0,
    ))
}

pub(crate) fn file_info(
    file: &std::fs::File,
) -> io::Result<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    // SAFETY: an all-zero structure is a valid out-buffer.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a live handle owned by `file` and a valid out-pointer.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle() as HANDLE, &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

pub(crate) fn open_file_identity(file: &std::fs::File) -> io::Result<crate::OpenFileIdentity> {
    let m = file_info(file)?;
    Ok(crate::OpenFileIdentity(
        u64::from(m.dwVolumeSerialNumber),
        (u64::from(m.nFileIndexHigh) << 32) | u64::from(m.nFileIndexLow),
        None,
    ))
}

pub(crate) fn directory_identity(path: &Path) -> io::Result<crate::DirectoryIdentity> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandleEx, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let dir = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let info = file_info(&dir)?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    // A link (a symbolic link or a junction: a name-surrogate reparse point) is not a folder here; another reparse point (a OneDrive
    // placeholder, a deduplicated folder) is the folder itself.
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        use windows_sys::Win32::Storage::FileSystem::{
            FileAttributeTagInfo, FILE_ATTRIBUTE_TAG_INFO,
        };
        // SAFETY: an all-zero structure is a valid out-buffer.
        let mut tag: FILE_ATTRIBUTE_TAG_INFO = unsafe { std::mem::zeroed() };
        // SAFETY: the live directory handle and the out-buffer both remain valid for the call.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                dir.as_raw_handle() as HANDLE,
                FileAttributeTagInfo,
                (&mut tag as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
                std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
            )
        };
        // IsReparseTagNameSurrogate: bit 29 of the tag. No answer counts as a link.
        if ok == 0 || tag.ReparseTag & 0x2000_0000 != 0 {
            return Err(io::ErrorKind::NotADirectory.into());
        }
    }
    let Ok((volume, file_id)) = volume_file_id(&dir) else {
        // FAT, exFAT and some network shares do not answer FileIdInfo: the volume serial and 64-bit file index of the handle's basic
        // information then stand for it (unique on such a volume while the folder exists).
        return Ok(crate::DirectoryIdentity(
            u64::from(info.dwVolumeSerialNumber),
            (u128::from(info.nFileIndexHigh) << 32) | u128::from(info.nFileIndexLow),
        ));
    };
    Ok(crate::DirectoryIdentity(volume, file_id))
}

pub(crate) fn volume_file_id(file: &std::fs::File) -> io::Result<(u64, u128)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO,
    };
    let mut id = FILE_ID_INFO::default();
    // SAFETY: a live file handle with a correctly sized out-buffer.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&mut id as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        id.VolumeSerialNumber,
        u128::from_le_bytes(id.FileId.Identifier),
    ))
}

/// Creates the file at `path`, which must not exist yet (`CREATE_NEW`), for writing, with the owner-only descriptor given at its
/// creation (#320). `share` is the share mode of the new handle: `0` keeps everyone else out while it is open (a file written and then
/// renamed), `FILE_SHARE_READ | FILE_SHARE_WRITE` lets another opener of the same file in beside it ([`open_private`]).
/// Creates the folder `dir` (its parent must exist) with the owner-only descriptor, inherited by what it will hold, given at its
/// creation: it is never open to whatever its parent passes on, not even until a later change. One that is there already is left for
/// the caller to check (`AlreadyExists`).
pub(crate) fn create_dir_owner_only(dir: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::CreateDirectoryW;
    let sd = owner_only_descriptor(true)?;
    let attrs = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    };
    let name: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: a NUL-terminated path; `attrs` and the descriptor it points to live for the call.
    if unsafe { CreateDirectoryW(name.as_ptr(), &attrs) } == 0 {
        return Err(os_error(unsafe { GetLastError() }));
    }
    Ok(())
}

pub(crate) fn create_private_new(path: &Path, share: u32) -> io::Result<std::fs::File> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{CREATE_NEW, FILE_ATTRIBUTE_NORMAL};
    let sd = owner_only_descriptor(false)?;
    let attrs = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    };
    let name: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: a NUL-terminated path; `attrs` and the descriptor it points to live for the call.
    let h = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_WRITE,
            share,
            &attrs,
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(os_error(unsafe { GetLastError() }));
    }
    // SAFETY: a fresh handle that this `File` now owns and closes.
    Ok(unsafe { std::fs::File::from_raw_handle(h) })
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The name cannot be resolved (`ERROR_CANT_RESOLVE_FILENAME`: too many levels of symbolic links), or resolving it stopped at a
/// link (`ERROR_STOPPED_ON_SYMLINK`).
pub(crate) fn link_loop(e: &io::Error) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_CANT_RESOLVE_FILENAME, ERROR_STOPPED_ON_SYMLINK};
    e.raw_os_error().is_some_and(|code| {
        code == ERROR_CANT_RESOLVE_FILENAME as i32 || code == ERROR_STOPPED_ON_SYMLINK as i32
    })
}

fn os_error(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

/// An owned system handle.
struct Handle(HANDLE);

// SAFETY: a handle is an opaque id the system lets any thread use; I/O on it is serialised by the system.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is owned and closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// A manual-reset event for one operation.
struct Event(Handle);

/// One manual-reset event for the lifetime of an accept loop. A stop before
/// the listener starts waiting stays visible to that wait.
#[derive(Clone)]
pub(crate) struct AcceptStop(std::sync::Arc<Event>);

impl AcceptStop {
    pub(crate) fn new() -> io::Result<Self> {
        Event::new().map(|event| Self(std::sync::Arc::new(event)))
    }

    pub(crate) fn signal(&self) {
        // SAFETY: this reference keeps the event alive through the call.
        unsafe { SetEvent(self.0 .0 .0) };
    }
}

/// A wake that can be given again and again: an event the wait it ends resets by itself, so a signal that comes while the caller looks
/// at what it was woken for is still there for the next wait.
pub(crate) struct Wake(Event);

impl Wake {
    pub(crate) fn new() -> io::Result<Self> {
        Event::with_reset(false).map(Self)
    }

    pub(crate) fn signal(&self) {
        // SAFETY: a live event handle.
        unsafe { SetEvent(self.0 .0 .0) };
    }
}

impl Event {
    fn new() -> io::Result<Self> {
        Self::with_reset(true)
    }

    fn with_reset(manual: bool) -> io::Result<Self> {
        // SAFETY: plain call; null attributes and name.
        let h = unsafe { CreateEventW(null(), i32::from(manual), 0, null()) };
        if h.is_null() {
            return Err(os_error(unsafe { GetLastError() }));
        }
        Ok(Self(Handle(h)))
    }
}

fn overlapped(event: &Event) -> OVERLAPPED {
    // SAFETY: an all-zero OVERLAPPED is the documented initial state.
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    ov.hEvent = event.0 .0;
    ov
}

/// The pipe name for a socket path: the file name for people, a hash of the whole path so two sockets of the same name in different
/// folders do not meet. The path is hashed in one spelling (absolute, `\`, no `..`, not verbatim), so every spelling of one socket file
/// names one pipe, as every spelling reaches one socket on Unix. A path already in that spelling hashes as before.
fn pipe_name(path: &Path) -> Vec<u16> {
    let normal = std::path::absolute(path).map_or_else(|_| path.to_path_buf(), plain_path);
    let full = normal.to_string_lossy().to_lowercase();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in full.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let stem: String = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(32)
        .collect();
    wide(&format!(r"\\.\pipe\agora-{stem}-{h:016x}"))
}

/// A security descriptor made from [`OWNER_ONLY`], freed on drop.
struct Descriptor(PSECURITY_DESCRIPTOR);

unsafe impl Send for Descriptor {}
unsafe impl Sync for Descriptor {}

impl Descriptor {
    fn owner_only() -> io::Result<Self> {
        Self::from_sddl(OWNER_ONLY)
    }

    fn from_sddl(sddl: &str) -> io::Result<Self> {
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: a valid NUL-terminated string and a valid out pointer.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide(sddl).as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(os_error(unsafe { GetLastError() }));
        }
        Ok(Self(sd))
    }
}

/// A service has a noninteractive window station, even if a person is signed in.
pub(crate) fn graphical_session() -> bool {
    use windows_sys::Win32::System::StationsAndDesktops::{
        GetProcessWindowStation, GetUserObjectInformationW, UOI_FLAGS, USEROBJECTFLAGS,
    };
    const VISIBLE: u32 = 1; // WSF_VISIBLE
    let mut flags = USEROBJECTFLAGS::default();
    // SAFETY: the process owns its window station, and the size matches the writable structure.
    let ok = unsafe {
        GetUserObjectInformationW(
            GetProcessWindowStation(),
            UOI_FLAGS,
            (&raw mut flags).cast(),
            std::mem::size_of::<USEROBJECTFLAGS>() as u32,
            std::ptr::null_mut(),
        )
    };
    ok != 0 && flags.dwFlags & VISIBLE != 0
}

/// A security descriptor from `sddl`, for tests that make objects another process could have made (`winconfine::stop_event_tests`).
#[cfg(test)]
pub(crate) struct TestDescriptor(Descriptor);

#[cfg(test)]
impl TestDescriptor {
    pub(crate) fn ptr(&self) -> PSECURITY_DESCRIPTOR {
        self.0 .0
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
pub(crate) fn descriptor_for_test(sddl: &str) -> TestDescriptor {
    TestDescriptor(Descriptor::from_sddl(sddl).expect("a valid SDDL string"))
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by the call above with LocalAlloc.
        unsafe { LocalFree(self.0 as _) };
    }
}

/// What each direction of a local pipe holds before a write waits for the reader.
const PIPE_BUFFER: u32 = 64 * 1024;

/// Most bytes one `WriteFile` is given while a write timeout is set (#1089, measured on Windows 11). A pending write that is larger than
/// the pipe's buffer can be partly taken by the reader and still report 0 bytes written when it is cancelled, so a send that timed
/// out and is tried again would send those bytes twice. A write no larger than the buffer is all or nothing: once the reader takes
/// any of it, the rest fits the buffer and the write completes, so one that is cancelled moved nothing. A quarter of the buffer keeps
/// well inside that.
const BOUNDED_WRITE: usize = PIPE_BUFFER as usize / 4;

fn create_instance(name: &[u16], sd: &Descriptor, first: bool) -> io::Result<Handle> {
    let attrs = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    };
    let mut open = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
    if first {
        // The first instance must be ours: nobody else may already be serving (or squatting on) this name.
        open |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // SAFETY: valid name and attributes for the duration of the call.
    let h = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            open,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            PIPE_BUFFER,
            PIPE_BUFFER,
            0,
            &attrs,
        )
    };
    if h == INVALID_HANDLE_VALUE {
        let e = unsafe { GetLastError() };
        return Err(if e == ERROR_ACCESS_DENIED || e == ERROR_PIPE_BUSY {
            io::Error::new(
                io::ErrorKind::AddrInUse,
                "another process serves this control channel",
            )
        } else {
            os_error(e)
        });
    }
    Ok(Handle(h))
}

struct Pending {
    event: Event,
    ov: Box<OVERLAPPED>,
}

// SAFETY: the pending operation is only touched under the listener's mutex; the event handle is usable from any thread.
unsafe impl Send for Pending {}

struct ListenState {
    instance: Option<Handle>,
    pending: Option<Pending>,
}

#[cfg(test)]
thread_local! {
    /// A test's way to make the next completed connect fail, so it can see what the listener leaves behind then.
    static FAIL_CONNECT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub struct Listener {
    /// An empty file at the socket path while this listens, as the Unix backend has a socket file: callers and tests look at the path
    /// to see that a node is up. The pipe is what is served; a file left by a crash is harmless.
    marker: std::path::PathBuf,
    name: Vec<u16>,
    sd: Descriptor,
    state: Mutex<ListenState>,
    nonblocking: AtomicBool,
}

pub fn listen(path: &Path) -> io::Result<Listener> {
    listen_with(path, Descriptor::owner_only()?)
}

/// The listening end of one agent's own channel (its mesh endpoint). Under confinement (ADR-0050 Amendment B) the agent runs with a
/// restricted token at Low integrity: besides the owner and SYSTEM, the pipe names exactly that agent's SID (`identity`), which only
/// its token holds among the restricting SIDs, so no other confined agent passes the second access check; and it carries a Low label
/// so that no-write-up lets the Low agent write to it. Without an identity it is owner-only like [`listen`].
pub fn listen_agent(path: &Path, identity: Option<&str>) -> io::Result<Listener> {
    match identity {
        Some(sid)
            if sid.starts_with("S-1-")
                && sid[4..].chars().all(|c| c.is_ascii_digit() || c == '-') =>
        {
            // A restricted token passes two checks. The user's own entry carries the first one (an `OWNER RIGHTS` entry does not
            // for a restricted token: measured), the agent's entry the second; any other confined agent fails the second.
            let user = crate::winconfine::current_user_sid_text()?;
            listen_with(
                path,
                Descriptor::from_sddl(&format!(
                    "{OWNER_ONLY}(A;;GRGW;;;{user})(A;;GRGW;;;{sid})S:(ML;;NW;;;LW)"
                ))?,
            )
        }
        Some(_) => Err(io::Error::from(io::ErrorKind::InvalidInput)),
        None => listen(path),
    }
}

/// `\\.\pipe\...` for a socket path, as text (see [`crate::local_endpoint_name`]).
pub(crate) fn pipe_name_text(path: &Path) -> String {
    let w = pipe_name(path);
    String::from_utf16_lossy(&w[..w.len().saturating_sub(1)])
}

fn listen_with(path: &Path, sd: Descriptor) -> io::Result<Listener> {
    let name = pipe_name(path);
    let first = create_instance(&name, &sd, true)?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(path, b"")?;
    Ok(Listener {
        marker: path.to_path_buf(),
        name,
        sd,
        state: Mutex::new(ListenState {
            instance: Some(first),
            pending: None,
        }),
        nonblocking: AtomicBool::new(false),
    })
}

impl Listener {
    pub fn set_nonblocking(&self, nonblocking: bool) {
        self.nonblocking.store(nonblocking, Ordering::Release);
    }

    pub fn accept(&self) -> io::Result<Stream> {
        let wait = if self.nonblocking.load(Ordering::Acquire) {
            0
        } else {
            INFINITE
        };
        // Clients that left before they were accepted are skipped, however many there were.
        loop {
            if let Some(s) = self.accept_once(wait, None)? {
                return Ok(s);
            }
        }
    }

    /// Waits up to `timeout` for the next client and returns it as soon as it connects; `None` when none came (or the one that came
    /// had already left). The connect started here stays pending between calls, so a client arriving between two of them is
    /// picked up by the next one. Ignores [`Self::set_nonblocking`].
    pub fn accept_timeout(&self, timeout: Duration) -> io::Result<Option<Stream>> {
        self.accept_until_stop(timeout, None)
    }

    pub(crate) fn accept_until_stop(
        &self,
        timeout: Duration,
        stop: Option<&AcceptStop>,
    ) -> io::Result<Option<Stream>> {
        // Rounded up, so a wait shorter than a millisecond still waits instead of spinning; below INFINITE, which never ends.
        let ms = timeout
            .as_nanos()
            .div_ceil(1_000_000)
            .min(u128::from(INFINITE - 1)) as u32;
        match self.accept_once(ms, stop) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            r => r,
        }
    }

    /// One accept, waiting up to `wait_ms` for a client (`WouldBlock` when none came); `None` when the instance's client had
    /// already left (the instance is reset for the next one).
    fn accept_once(&self, wait_ms: u32, stop: Option<&AcceptStop>) -> io::Result<Option<Stream>> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?;
        if st.instance.is_none() {
            st.instance = Some(create_instance(&self.name, &self.sd, false)?);
        }
        let inst = st.instance.as_ref().map_or(null_mut(), |h| h.0);
        let mut connected = false;
        if st.pending.is_none() {
            let event = Event::new()?;
            let mut ov = Box::new(overlapped(&event));
            // SAFETY: `inst` is a live pipe instance opened for overlapped I/O; `ov` lives in `pending` until it completes.
            let ok = unsafe { ConnectNamedPipe(inst, std::ptr::addr_of_mut!(*ov)) };
            if ok != 0 {
                connected = true;
            } else {
                match unsafe { GetLastError() } {
                    ERROR_PIPE_CONNECTED => connected = true,
                    ERROR_IO_PENDING => st.pending = Some(Pending { event, ov }),
                    // A client connected and left before this accept: the instance stays "being closed" until it is disconnected,
                    // and every later accept would fail on it. Reset it (the name stays served) and wait for the next client.
                    ERROR_NO_DATA => {
                        // SAFETY: a live pipe instance with no operation pending.
                        unsafe { DisconnectNamedPipe(inst) };
                        return Ok(None);
                    }
                    e => return Err(os_error(e)),
                }
            }
        }
        if !connected {
            let Some(p) = st.pending.as_ref() else {
                return Err(io::Error::other("no pending connection"));
            };
            let w = if let Some(stop) = stop {
                let events = [stop.0 .0 .0, p.event.0 .0];
                // SAFETY: the caller holds the stop event and the listener lock keeps
                // the pending operation and its event alive throughout the wait.
                match unsafe { WaitForMultipleObjects(2, events.as_ptr(), 0, wait_ms) } {
                    // Leave the pending operation in place. Drop cancels and drains it.
                    WAIT_OBJECT_0 => return Ok(None),
                    n if n == WAIT_OBJECT_0 + 1 => WAIT_OBJECT_0,
                    other => other,
                }
            } else {
                // SAFETY: a live event handle.
                unsafe { WaitForSingleObject(p.event.0 .0, wait_ms) }
            };
            if w == WAIT_TIMEOUT {
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
            if w != WAIT_OBJECT_0 {
                return Err(os_error(unsafe { GetLastError() }));
            }
            let mut n = 0u32;
            // SAFETY: the operation completed (the event is signalled); `ov` is the one it was started with.
            let ok = unsafe { GetOverlappedResult(inst, &*p.ov, &mut n, 0) };
            let err = (ok == 0).then(|| unsafe { GetLastError() });
            #[cfg(test)]
            let err = if FAIL_CONNECT.with(std::cell::Cell::take) {
                Some(ERROR_BROKEN_PIPE)
            } else {
                err
            };
            st.pending = None;
            if let Some(e) = err {
                // This instance is unusable. Its replacement is made before it is closed, so the name is never without an instance
                // of this listener's: no other process could create the first one in between (W6, t-582 review). If none can be made,
                // the next accept tries again.
                st.instance = create_instance(&self.name, &self.sd, false).ok();
                return Err(os_error(e));
            }
        }
        // A fresh instance is ready before the connected one is handed out, so the next client finds one.
        let next = create_instance(&self.name, &self.sd, false)?;
        let conn = st.instance.replace(next);
        let conn = conn.ok_or_else(|| io::Error::other("no instance"))?;
        Stream::from_handle(conn).map(Some)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.marker);
        if let Ok(mut st) = self.state.lock() {
            if let (Some(mut p), Some(inst)) = (st.pending.take(), st.instance.as_ref()) {
                let mut n = 0u32;
                // A raw pointer, never a reference: the system may still write through it until the connect is over.
                let ovp = std::ptr::addr_of_mut!(*p.ov);
                // SAFETY: cancel the connect and wait until it is over, so `ov` is not used after it is freed.
                unsafe {
                    CancelIoEx(inst.0, ovp);
                    GetOverlappedResult(inst.0, ovp, &mut n, 1);
                }
            }
        }
    }
}

/// How long a client waits for a free pipe instance while every one is busy (#974).
const CONNECT_BUSY_LIMIT: Duration = Duration::from_secs(5);

/// A ready pipe name of Agora's own (`\\.\pipe\agora-...`, as [`pipe_name`] forms it; any case of the prefix): ADR-0190 decision 5
/// hands a host the name the node serves, and the host, `agora mesh stdio --socket` and `agora agent report` connect to it as it is
/// (t-10710). Anything else, another program's pipe name included, is hashed as a socket path, so a `--socket` from a repository's
/// own config never points Agora's relay outside Agora's pipes.
fn ready_pipe_name(path: &Path) -> Option<Vec<u16>> {
    const PREFIX: &str = r"\\.\pipe\agora-";
    let text = path.to_str()?;
    let head = text.get(..PREFIX.len())?;
    (head.eq_ignore_ascii_case(PREFIX) && text.len() > PREFIX.len()).then(|| wide(text))
}

pub fn connect(path: &Path) -> io::Result<Stream> {
    connect_until(path, std::time::Instant::now() + CONNECT_BUSY_LIMIT)
}

/// [`connect`], waiting for a free instance no longer than `until` (t-12343), and never past [`CONNECT_BUSY_LIMIT`].
pub fn connect_until(path: &Path, until: std::time::Instant) -> io::Result<Stream> {
    let name = ready_pipe_name(path).unwrap_or_else(|| pipe_name(path));
    let end = until.min(std::time::Instant::now() + CONNECT_BUSY_LIMIT);
    loop {
        // SAFETY: valid NUL-terminated name; no attributes or template. The server may only identify this process, never act as it:
        // a pipe's server can otherwise impersonate its client, and one that squats a name (T79) with the privilege to impersonate
        // would act as the node.
        let h = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED
                    | windows_sys::Win32::Storage::FileSystem::SECURITY_SQOS_PRESENT
                    | windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION,
                null_mut(),
            )
        };
        if h != INVALID_HANDLE_VALUE {
            return Stream::from_handle(Handle(h));
        }
        match unsafe { GetLastError() } {
            // Every instance is serving someone: wait for a free one. Clients that wait together all wake when one comes free and
            // only one of them gets it, so the others wait again, until the limit (#974: one wait let all but about two of
            // several clients connecting at once fail).
            ERROR_PIPE_BUSY => {
                let left = end.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return Err(os_error(ERROR_PIPE_BUSY));
                }
                // At least 1 ms: 0 would mean the pipe's own default wait.
                let ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX).max(1);
                // SAFETY: valid name.
                unsafe { WaitNamedPipeW(name.as_ptr(), ms) };
            }
            ERROR_FILE_NOT_FOUND => return Err(io::Error::from(io::ErrorKind::NotFound)),
            e => return Err(os_error(e)),
        }
    }
}

#[derive(Clone)]
pub struct Stream {
    handle: Arc<Handle>,
    timeout: Arc<Mutex<Option<Duration>>>,
    /// How long a write may wait for the reader (`None`: for ever); see [`BOUNDED_WRITE`].
    write_timeout: Arc<Mutex<Option<Duration>>>,
    closed: Arc<AtomicBool>,
    /// Set for good by `shutdown`. Every read and write also waits on it, so one submitted after `shutdown` already cancelled the
    /// handle's I/O (it passed the `closed` check just before) still cannot wait for ever on a peer that stopped reading.
    stop: Arc<Event>,
}

impl Stream {
    fn from_handle(h: Handle) -> io::Result<Self> {
        Ok(Self {
            handle: Arc::new(h),
            timeout: Arc::new(Mutex::new(None)),
            write_timeout: Arc::new(Mutex::new(None)),
            closed: Arc::new(AtomicBool::new(false)),
            stop: Arc::new(Event::new()?),
        })
    }

    /// ADR-0079 decision 5: on a connection a [`Listener`] accepted, the process id of the client at the other end (which cannot be
    /// reused while it is connected). The terminal holder checks it against the node that holds the role lock.
    #[allow(dead_code)] // ADR-0079 W2 calls it; until then only the tests do.
    pub(crate) fn client_pid(&self) -> io::Result<u32> {
        let mut pid = 0u32;
        // SAFETY: a live pipe handle and a valid out pointer.
        if unsafe { GetNamedPipeClientProcessId(self.handle.0, &mut pid) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(pid)
    }

    /// M2.6: on a connection this process made, the process id of the server at the other end. A pipe name is global on a machine, so
    /// whoever created it first serves it: the node checks this against the holder it expects before trusting anything from it.
    pub(crate) fn server_pid(&self) -> io::Result<u32> {
        let mut pid = 0u32;
        // SAFETY: a live pipe handle and a valid out pointer.
        if unsafe { GetNamedPipeServerProcessId(self.handle.0, &mut pid) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(pid)
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(self.clone())
    }

    pub fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        *self
            .timeout
            .lock()
            .map_err(|_| io::Error::other("poisoned"))? = t;
        Ok(())
    }

    /// How long a write may wait for the reader to take it; past that the write is cancelled and fails with `TimedOut`, having sent
    /// nothing, so it can be tried again. While a timeout is set, a write sends at most [`BOUNDED_WRITE`] bytes. A zero timeout is
    /// refused, as std refuses it for a socket.
    pub fn set_write_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        if t.is_some_and(|t| t.is_zero()) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        *self
            .write_timeout
            .lock()
            .map_err(|_| io::Error::other("poisoned"))? = t;
        Ok(())
    }

    /// Wakes a thread waiting in `read` (it then sees the end of the stream) or `write` (it fails), on every clone, and makes later
    /// reads and writes fail. An operation already past the `closed` check when this runs is ended too: its wait sees `stop`.
    pub fn shutdown(&self) -> io::Result<()> {
        self.closed.store(true, Ordering::Release);
        // SAFETY: a live event handle.
        unsafe { SetEvent(self.stop.0 .0) };
        // SAFETY: cancels every pending operation on the handle; a null `OVERLAPPED` means all of them.
        unsafe { CancelIoEx(self.handle.0, null()) };
        Ok(())
    }

    /// Waits for the operation `ov` started on this handle, up to `limit`, or until `shutdown`; `None` when the time ran out and
    /// `Some(0)` after a shutdown (the operation is then cancelled and finished before this returns). `ov` is the very pointer the
    /// operation was started with, never a reference: the system writes through it until the operation ends.
    fn finish(
        &self,
        ov: *mut OVERLAPPED,
        event: &Event,
        limit: Option<Duration>,
    ) -> io::Result<Option<u32>> {
        let ms = limit.map_or(INFINITE, |d| {
            u32::try_from(d.as_millis())
                .unwrap_or(INFINITE - 1)
                .min(INFINITE - 1)
        });
        let events = [event.0 .0, self.stop.0 .0];
        // SAFETY: two live event handles; wait for either.
        let w = unsafe { WaitForMultipleObjects(2, events.as_ptr(), 0, ms) };
        let mut n = 0u32;
        if w != WAIT_OBJECT_0 {
            // Timed out, shut down, or the wait failed: the operation may still be running, so cancel it and wait for it to end
            // before the buffer and `ov` are given back.
            let failed =
                (w != WAIT_TIMEOUT && w != WAIT_OBJECT_0 + 1).then(|| unsafe { GetLastError() });
            // SAFETY: cancel, then wait for the cancellation so the buffer is free again.
            unsafe {
                CancelIoEx(self.handle.0, ov);
                // A count is taken also from a call that failed (the cancellation): bytes a read took are in its buffer, and bytes a
                // write moved must not be sent again. On Windows 11 a cancelled pipe read or write never failed with a count (18,000
                // races, #1150): it either completed whole or moved nothing. So this only guards a system that reports one.
                GetOverlappedResult(self.handle.0, ov, &mut n, 1);
                if n > 0 {
                    return Ok(Some(n));
                }
            }
            return match failed {
                Some(e) => Err(os_error(e)),
                None if w == WAIT_TIMEOUT => Ok(None),
                None => Ok(Some(0)),
            };
        }
        // SAFETY: the operation completed; `ov` is the one it was started with.
        if unsafe { GetOverlappedResult(self.handle.0, ov, &mut n, 0) } != 0 {
            return Ok(Some(n));
        }
        match unsafe { GetLastError() } {
            ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA => Ok(Some(0)),
            ERROR_OPERATION_ABORTED if self.closed.load(Ordering::Acquire) => Ok(Some(0)),
            e => Err(os_error(e)),
        }
    }

    /// Waits up to `timeout` until bytes (or the end of the stream) can be read, or `wake` is signalled. It is a read of no bytes, which
    /// ends once there is something to read and takes nothing, so one that is cancelled loses nothing either.
    pub(crate) fn wait_read(&self, wake: &Wake, timeout: Duration) -> io::Result<crate::WakeWait> {
        use crate::WakeWait::{Readable, Signalled, TimedOut};
        if self.closed.load(Ordering::Acquire) {
            return Ok(Readable);
        }
        let event = Event::new()?;
        let mut ov = overlapped(&event);
        // Only this pointer is used from here on, while the system may write through it.
        let ovp = std::ptr::addr_of_mut!(ov);
        let mut none = [0u8; 1];
        let mut n = 0u32;
        // SAFETY: a read of no bytes into a live buffer; `ov` stays alive until the operation has ended below.
        let ok = unsafe { ReadFile(self.handle.0, none.as_mut_ptr().cast(), 0, &mut n, ovp) };
        // Anything but "pending" is for the read itself to report.
        if ok != 0 || unsafe { GetLastError() } != ERROR_IO_PENDING {
            return Ok(Readable);
        }
        let ms = u32::try_from(timeout.as_millis())
            .unwrap_or(INFINITE - 1)
            .min(INFINITE - 1);
        let events = [event.0 .0, self.stop.0 .0, wake.0 .0 .0];
        // SAFETY: three live event handles; wait for any.
        let w = unsafe { WaitForMultipleObjects(3, events.as_ptr(), 0, ms) };
        if w == WAIT_OBJECT_0 {
            return Ok(Readable);
        }
        let failed = (w != WAIT_TIMEOUT && w != WAIT_OBJECT_0 + 1 && w != WAIT_OBJECT_0 + 2)
            .then(|| unsafe { GetLastError() });
        // SAFETY: the operation may still run: cancel it and wait for its end before `ov` goes.
        unsafe {
            CancelIoEx(self.handle.0, ovp);
            GetOverlappedResult(self.handle.0, ovp, &mut n, 1);
        }
        match failed {
            Some(e) => Err(os_error(e)),
            None if w == WAIT_TIMEOUT => Ok(TimedOut),
            None if w == WAIT_OBJECT_0 + 2 => Ok(Signalled),
            None => Ok(Readable),
        }
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        if self.closed.load(Ordering::Acquire) {
            return Ok(0);
        }
        self.read_unchecked(buf)
    }

    /// `read` after its `closed` check: what a reader that passed the check just before `shutdown` runs.
    fn read_unchecked(&self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let event = Event::new()?;
        let mut ov = overlapped(&event);
        // Only this pointer is used from here on, while the system may write through it.
        let ovp = std::ptr::addr_of_mut!(ov);
        let mut n = 0u32;
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: `buf` and `ov` stay alive until `finish` has seen the operation end.
        let ok = unsafe { ReadFile(self.handle.0, buf.as_mut_ptr().cast(), len, &mut n, ovp) };
        if ok != 0 {
            return Ok(n as usize);
        }
        match unsafe { GetLastError() } {
            ERROR_IO_PENDING => {}
            ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA => return Ok(0),
            e => return Err(os_error(e)),
        }
        let limit = *self
            .timeout
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?;
        match self.finish(ovp, &event, limit)? {
            Some(n) => Ok(n as usize),
            None => Err(io::Error::from(io::ErrorKind::TimedOut)),
        }
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        if self.closed.load(Ordering::Acquire) {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        self.write_unchecked(buf)
    }

    /// `write` after its `closed` check: what a writer that passed the check just before `shutdown` runs.
    fn write_unchecked(&self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let limit = *self
            .write_timeout
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?;
        // A write that can be cancelled must be one the pipe takes whole or not at all (see `BOUNDED_WRITE`).
        let buf = match limit {
            Some(_) => &buf[..buf.len().min(BOUNDED_WRITE)],
            None => buf,
        };
        let event = Event::new()?;
        let mut ov = overlapped(&event);
        // Only this pointer is used from here on, while the system may write through it.
        let ovp = std::ptr::addr_of_mut!(ov);
        let mut n = 0u32;
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: `buf` and `ov` stay alive until `finish` has seen the operation end.
        let ok = unsafe { WriteFile(self.handle.0, buf.as_ptr().cast(), len, &mut n, ovp) };
        if ok != 0 {
            return Ok(n as usize);
        }
        match unsafe { GetLastError() } {
            ERROR_IO_PENDING => {}
            ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA => {
                return Err(io::Error::from(io::ErrorKind::BrokenPipe))
            }
            e => return Err(os_error(e)),
        }
        match self.finish(ovp, &event, limit)? {
            Some(0) => Err(io::Error::from(io::ErrorKind::BrokenPipe)),
            Some(n) => Ok(n as usize),
            None => Err(io::Error::from(io::ErrorKind::TimedOut)),
        }
    }
}

/// Raw mode for the console on stdin: no line editing, no echo, no Ctrl-C handling by the console, keys delivered as the bytes a
/// terminal sends (virtual-terminal input). Output is switched to understand escape sequences too. Fails when stdin is not a console.
pub(crate) fn enable_raw_mode() -> io::Result<crate::RawMode> {
    // SAFETY: plain calls on the process's standard handles; modes are read before they are changed.
    unsafe {
        let stdin = GetStdHandle(STD_INPUT_HANDLE);
        let mut saved_in = 0u32;
        if GetConsoleMode(stdin, &mut saved_in) == 0 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "stdin is not a console",
            ));
        }
        let raw = (saved_in & !(ENABLE_ECHO_INPUT | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT))
            | ENABLE_VIRTUAL_TERMINAL_INPUT;
        if SetConsoleMode(stdin, raw) == 0 {
            return Err(os_error(GetLastError()));
        }
        let stdout = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut out = 0u32;
        let saved_out = if GetConsoleMode(stdout, &mut out) != 0 {
            SetConsoleMode(
                stdout,
                out | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
            );
            Some(out)
        } else {
            None
        };
        Ok(crate::RawMode {
            saved_in,
            saved_out,
        })
    }
}

pub(crate) fn restore_mode(saved: &crate::RawMode) {
    // SAFETY: restoring modes read earlier from the same handles.
    unsafe {
        SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), saved.saved_in);
        if let Some(out) = saved.saved_out {
            SetConsoleMode(GetStdHandle(STD_OUTPUT_HANDLE), out);
        }
    }
}

/// Console settings for typing a secret: no echo, no line editing and no Ctrl-C handling by the console (Ctrl-C arrives as a byte, so
/// the reader can restore the mode before it stops). Restored when dropped, on every path.
pub(crate) struct SecretMode(u32);

impl Drop for SecretMode {
    fn drop(&mut self) {
        // SAFETY: restoring the mode read earlier from the same handle.
        unsafe { SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), self.0) };
    }
}

pub(crate) fn secret_mode() -> io::Result<SecretMode> {
    let mut saved = 0u32;
    // SAFETY: plain calls on the process's standard input handle; the mode is read before it is changed.
    unsafe {
        let stdin = GetStdHandle(STD_INPUT_HANDLE);
        if GetConsoleMode(stdin, &mut saved) == 0 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "stdin is not a console",
            ));
        }
        let quiet = saved & !(ENABLE_ECHO_INPUT | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT);
        if SetConsoleMode(stdin, quiet) == 0 {
            return Err(os_error(GetLastError()));
        }
    }
    Ok(SecretMode(saved))
}

/// Discards the keys typed (or held, or sent) before now.
pub(crate) fn flush_input() {
    // SAFETY: a plain call on the process's standard input handle.
    unsafe {
        FlushConsoleInputBuffer(GetStdHandle(STD_INPUT_HANDLE));
    }
}

/// The characters of the keys pressed on the console within `wait` (`crate::read_confirmation_until`), as UTF-8: `None` when none
/// came. The console's input records are read directly: a key press with a character gives that character (as often as it repeats,
/// at most 256 times), and every other record (a key release, a key with no character, the mouse, focus, a resize) is consumed and
/// gives nothing, so a wait never ends in a read that blocks. A console has no end of input, so the result is never empty.
pub(crate) fn terminal_key(wait: Duration) -> io::Result<Option<Vec<u8>>> {
    use windows_sys::Win32::System::Console::{
        GetNumberOfConsoleInputEvents, ReadConsoleInputW, INPUT_RECORD, KEY_EVENT,
    };
    let ms = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX - 1);
    let mut units: Vec<u16> = Vec::new();
    // SAFETY: plain calls on the process's standard input handle; `records` is a valid buffer of the length passed, and only the
    // records the call says it filled are read, each as the union member its `EventType` names.
    unsafe {
        let stdin = GetStdHandle(STD_INPUT_HANDLE);
        match WaitForSingleObject(stdin, ms) {
            WAIT_OBJECT_0 => {}
            WAIT_TIMEOUT => return Ok(None),
            _ => return Err(os_error(GetLastError())),
        }
        let mut waiting = 0u32;
        if GetNumberOfConsoleInputEvents(stdin, &mut waiting) == 0 {
            return Err(os_error(GetLastError()));
        }
        if waiting == 0 {
            return Ok(None);
        }
        let mut records: [INPUT_RECORD; 16] = std::mem::zeroed();
        let mut read = 0u32;
        // At least one record is waiting, so this returns at once.
        if ReadConsoleInputW(stdin, records.as_mut_ptr(), records.len() as u32, &mut read) == 0 {
            return Err(os_error(GetLastError()));
        }
        for r in records.iter().take(read as usize) {
            if u32::from(r.EventType) != KEY_EVENT {
                continue;
            }
            let k = r.Event.KeyEvent;
            let c = k.uChar.UnicodeChar;
            if k.bKeyDown != 0 && c != 0 {
                for _ in 0..k.wRepeatCount.clamp(1, 256) {
                    units.push(c);
                }
            }
        }
    }
    if units.is_empty() {
        return Ok(None);
    }
    Ok(Some(String::from_utf16_lossy(&units).into_bytes()))
}

/// Size of the console window on stdout.
pub(crate) fn terminal_size() -> Option<(u16, u16)> {
    // SAFETY: an all-zero info structure is a valid out-buffer.
    let mut info: CONSOLE_SCREEN_BUFFER_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: the standard output handle and a valid out pointer.
    if unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &mut info) } == 0 {
        return None;
    }
    let w = info.srWindow;
    let (cols, rows) = (
        i32::from(w.Right) - i32::from(w.Left) + 1,
        i32::from(w.Bottom) - i32::from(w.Top) + 1,
    );
    (cols > 0 && rows > 0).then_some((cols as u16, rows as u16))
}

/// See [`crate::check_env`]: the node's own values of the variables programs find their files by.
pub(crate) fn check_env(confined: bool) -> Vec<(String, std::ffi::OsString)> {
    const FILES: &[&str] = &[
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "PATHEXT",
        "COMSPEC",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "SystemDrive",
        "windir",
        "ProgramData",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
    ];
    const TEMP: &[&str] = &["TEMP", "TMP"];
    let temp = if confined { &[][..] } else { TEMP };
    FILES
        .iter()
        .chain(temp)
        .filter_map(|name| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(|v| ((*name).to_string(), v))
        })
        .collect()
}

const MAX_PATH: usize = 260;

/// PATH_NOT_FOUND and DIRECTORY also describe a missing folder. Check the directory with Rust's long-path-aware
/// operations. Count the ordinary spelling in UTF-16 units, without the prefix added by canonicalization.
pub(crate) fn start_path_limit(dir: &Path, e: &io::Error) -> Option<(i64, i64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        ERROR_DIRECTORY, ERROR_FILENAME_EXCED_RANGE, ERROR_PATH_NOT_FOUND,
    };
    if !matches!(
        e.raw_os_error()? as u32,
        ERROR_DIRECTORY | ERROR_FILENAME_EXCED_RANGE | ERROR_PATH_NOT_FOUND
    ) {
        return None;
    }
    let prefix = match dir.components().next() {
        Some(std::path::Component::Prefix(p)) => match p.kind() {
            std::path::Prefix::VerbatimDisk(_) => 4,
            std::path::Prefix::VerbatimUNC(..) => 6,
            _ => 0,
        },
        _ => 0,
    };
    let length = dir.as_os_str().encode_wide().count().saturating_sub(prefix);
    (length >= MAX_PATH && dir.is_dir()).then_some((length as i64, MAX_PATH as i64))
}

/// `std::fs::canonicalize` answers in the verbatim form (`\\?\C:\work`, `\\?\UNC\server\share`), which `cmd.exe` refuses as a current
/// folder (it falls back to `C:\Windows`) and which some tools cannot open. Gives the ordinary spelling when it means the same file:
/// a drive path or a UNC share, shorter than `MAX_PATH`, whose parts need no verbatim escaping. Otherwise the path is returned as it is.
pub(crate) fn plain_path(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    let plain = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' {
            rest.to_owned()
        } else {
            return path;
        }
    } else {
        return path;
    };
    // Parts that only the verbatim form can name: a trailing dot or space is trimmed, and a device name (`CON`, `NUL`, `COM1`)
    // means the device, in the ordinary spelling. Those keep the verbatim form.
    let device = |p: &str| {
        let stem = p.split('.').next().unwrap_or(p).to_ascii_uppercase();
        matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ((stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.len() == 4
                && stem.as_bytes()[3].is_ascii_digit())
    };
    let odd = plain
        .split('\\')
        .filter(|p| !p.is_empty())
        .any(|p| p.ends_with('.') || p.ends_with(' ') || device(p));
    if plain.len() >= MAX_PATH || odd || plain.contains('/') {
        return path;
    }
    PathBuf::from(plain)
}

/// See [`crate::opened_path`]: `GetFinalPathNameByHandleW` (the `\\?\` spelling, as `std::fs::canonicalize` gives).
pub(crate) fn opened_path(file: &std::fs::File) -> io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut buf = vec![0u16; 512];
    loop {
        let cap = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: a live handle owned by `file`; `buf` holds `cap` UTF-16 units. 0 = normalized name, DOS volume name.
        let n =
            unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), buf.as_mut_ptr(), cap, 0) };
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        // A buffer too small gets the size it needs (with the terminating NUL); a fitting one the length without it.
        if n < cap {
            buf.truncate(n as usize);
            return Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf)));
        }
        buf.resize(n as usize, 0);
    }
}

/// `IO_REPARSE_TAG_APPEXECLINK`: an App Execution Alias, the file a Microsoft Store app puts on `PATH` (under
/// `%LOCALAPPDATA%\Microsoft\WindowsApps`).
const APPEXECLINK: u32 = 0x8000_001B;

/// See [`crate::is_app_execution_alias`]: the reparse tag of `path` itself (opened as the reparse point, never followed), read with
/// attribute access only. Anything that cannot be opened or read is not an alias.
pub(crate) fn is_app_execution_alias(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileAttributeTagInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES,
    };
    let Ok(file) = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
    else {
        return false;
    };
    // SAFETY: an all-zero FILE_ATTRIBUTE_TAG_INFO is a valid out-buffer.
    let mut info: FILE_ATTRIBUTE_TAG_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: a live handle owned by `file`; `info` is the structure the class names, with its size.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            (&mut info as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    ok != 0
        && info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        && info.ReparseTag == APPEXECLINK
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod alias_tests {
    use super::*;

    /// A plain file, a folder, a missing path and a junction (a reparse point of another kind) are not aliases: the check reads the
    /// tag, not only the reparse attribute.
    #[test]
    fn only_an_app_execution_alias_counts() {
        let dir = std::env::temp_dir().join(format!("agora-alias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("target")).unwrap();
        let file = dir.join("pwsh.exe");
        std::fs::write(&file, b"MZ").unwrap();
        let junction = dir.join("junction");
        crate::link_dir(&dir.join("target"), &junction).unwrap();
        assert!(crate::is_reparse_point(
            &std::fs::symlink_metadata(&junction).unwrap()
        ));
        for p in [&file, &dir, &dir.join("missing.exe"), &junction] {
            assert!(!is_app_execution_alias(p), "{}", p.display());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Store's own alias, where this machine has one (`pwsh` from the Microsoft Store on WHITE).
    #[test]
    #[ignore = "a probe: needs a Store app's alias, e.g. PowerShell from the Microsoft Store"]
    fn a_store_alias_is_one() {
        let local = std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA");
        let alias = Path::new(&local).join(r"Microsoft\WindowsApps\pwsh.exe");
        println!(
            "ALIAS {}: {}",
            alias.display(),
            is_app_execution_alias(&alias)
        );
        assert!(is_app_execution_alias(&alias));
    }
}

/// A symbolic link at `link` to the file `target` ([`crate::symlink_file`]). Windows creates one without elevation only in
/// Developer Mode (`SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE`, which std asks for); otherwise it fails with the privilege error.
pub(crate) fn symlink_file(target: &Path, link: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

/// See [`crate::link_dir`]: a junction, made by `cmd`'s own `mklink /J` (no privilege needed, unlike a symbolic link). Both paths
/// are spelled with `\\`: `mklink` reads a `/` inside one (`h/link`) as a switch. `cmd` also parses `&`, `^` and `%…%` in its
/// arguments, so this serves test folders only; a real path would need `FSCTL_SET_REPARSE_POINT` instead.
pub(crate) fn junction(target: &Path, link: &Path) -> io::Result<()> {
    let native = |p: &Path| p.as_os_str().to_string_lossy().replace('/', "\\");
    let out = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(native(link))
        .arg(native(target))
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ))
    }
}

/// See [`crate::open_dir`]: follow the path once, then callers verify the resulting handle before enumerating it.
pub(crate) fn open_dir(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let dir = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .map_err(|e| io::Error::new(e.kind(), format!("open directory: {e}")))?;
    if !dir.metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    Ok(dir)
}

/// See [`crate::HeldFolder::open`]: as [`open_dir`], but without delete sharing, so while the handle is open the folder can be neither
/// renamed nor removed (a rename needs delete access, which this handle does not share).
pub(crate) fn open_dir_held(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let dir = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    if !dir.metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    Ok(dir)
}

#[allow(dead_code)]
pub(crate) fn hold_hook_journal(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let dir = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if link_facts(&dir)?.1
        || !dir.metadata()?.is_dir()
        || !owned_by_this_user(&dir)?
        || !owner_only_acl(&dir, true)?
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(dir)
}

/// See [`crate::visit_dir`]: a fresh synchronous handle to the same object, then one directory entry per query.
/// No path is reopened, no reparse target is traversed for entry metadata, and no later entry is requested after Break.
pub(crate) fn visit_dir(
    dir: &std::fs::File,
    visitor: &mut dyn FnMut(crate::DirItem) -> std::ops::ControlFlow<()>,
) -> io::Result<()> {
    use std::ffi::OsString;
    use std::mem::{offset_of, size_of, size_of_val};
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
    use windows_sys::Wdk::Storage::FileSystem::{
        FileDirectoryInformation, NtOpenFile, NtQueryDirectoryFile, FILE_DIRECTORY_FILE,
        FILE_DIRECTORY_INFORMATION, FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT,
    };
    use windows_sys::Win32::Foundation::{
        RtlNtStatusToDosError, STATUS_NO_MORE_FILES, STATUS_SUCCESS, UNICODE_STRING,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_LIST_DIRECTORY,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, SYNCHRONIZE,
    };
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    let mut empty = [0u16];
    let name = UNICODE_STRING {
        Length: 0,
        MaximumLength: 2,
        Buffer: empty.as_mut_ptr(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: dir.as_raw_handle(),
        ObjectName: &name,
        ..Default::default()
    };
    let mut handle = null_mut();
    let mut opened = IO_STATUS_BLOCK::default();
    // SAFETY: live input/output structures; an empty name relative to the held directory reopens that object, without a
    // path lookup. Explicit directory and synchronous options give this enumeration its own cursor and completed queries.
    let status = unsafe {
        NtOpenFile(
            &mut handle,
            FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            &attributes,
            &mut opened,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
        )
    };
    if status != STATUS_SUCCESS {
        // SAFETY: converting the open operation's returned NTSTATUS.
        let error = os_error(unsafe { RtlNtStatusToDosError(status) });
        return Err(io::Error::new(
            error.kind(),
            format!("reopen directory: {error}"),
        ));
    }
    let handle = Handle(handle);
    // Eight-byte aligned and large enough for a complete record plus a maximum-length UTF-16 name, with bounded memory.
    let mut buffer = vec![0u64; 16 * 1024];
    let mut first = true;
    loop {
        let mut result = IO_STATUS_BLOCK::default();
        // SAFETY: a synchronous owned handle, a live aligned output buffer and status block. No APC or event. Single-entry
        // mode preserves the callback's early-stop contract; the first call restarts only this enumeration's own cursor.
        let status = unsafe {
            NtQueryDirectoryFile(
                handle.0,
                null_mut(),
                None,
                null(),
                &mut result,
                buffer.as_mut_ptr().cast(),
                size_of_val(buffer.as_slice()) as u32,
                FileDirectoryInformation,
                u8::from(true),
                null(),
                u8::from(first),
            )
        };
        first = false;
        if status == STATUS_NO_MORE_FILES {
            return Ok(());
        }
        if status != STATUS_SUCCESS {
            // SAFETY: converting the returned NTSTATUS to a normal Win32 error code.
            let error = os_error(unsafe { RtlNtStatusToDosError(status) });
            return Err(io::Error::new(
                error.kind(),
                format!("query directory: {error}"),
            ));
        }
        let name_offset = offset_of!(FILE_DIRECTORY_INFORMATION, FileName);
        if result.Information < name_offset || result.Information > size_of_val(buffer.as_slice()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // SAFETY: the buffer is aligned, initialized, and contains the fixed portion of the returned record.
        let entry = unsafe { &*buffer.as_ptr().cast::<FILE_DIRECTORY_INFORMATION>() };
        let bytes = entry.FileNameLength as usize;
        if bytes == 0 || !bytes.is_multiple_of(2) || bytes > result.Information - name_offset {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // SAFETY: the name is UTF-16 aligned; its whole byte range was checked against the completed query's output.
        let name = unsafe {
            std::slice::from_raw_parts(
                buffer.as_ptr().cast::<u8>().add(name_offset).cast::<u16>(),
                bytes / 2,
            )
        };
        let name = OsString::from_wide(name);
        if name == "." || name == ".." {
            continue;
        }
        let link = entry.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
        let item = crate::DirItem {
            name,
            is_dir: !link && entry.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0,
            len: if link {
                0
            } else {
                u64::try_from(entry.EndOfFile).unwrap_or(0)
            },
            modified: directory_time(entry.LastWriteTime),
        };
        if visitor(item).is_break() {
            return Ok(());
        }
    }
}

/// NT directory timestamps are signed 100 ns ticks since 1601; preserve dates on either side of the Unix epoch.
fn directory_time(ticks: i64) -> std::time::SystemTime {
    const UNIX_EPOCH_TICKS: i128 = 116_444_736_000_000_000;
    let delta = i128::from(ticks) - UNIX_EPOCH_TICKS;
    let magnitude = delta.unsigned_abs();
    let duration = Duration::new(
        (magnitude / 10_000_000) as u64,
        ((magnitude % 10_000_000) * 100) as u32,
    );
    let epoch = std::time::UNIX_EPOCH;
    if delta < 0 {
        epoch.checked_sub(duration)
    } else {
        epoch.checked_add(duration)
    }
    .unwrap_or(epoch)
}

/// See [`crate::interface_addresses`]: `GetAdaptersAddresses`, unicast addresses only, read into plain values before the buffer is freed.
pub(crate) fn interface_addresses() -> io::Result<Vec<crate::InterfaceAddr>> {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{
        IpSuffixOriginRandom, AF_INET, AF_INET6, AF_UNSPEC,
    };

    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    // A u64 buffer: the structures need 8-byte alignment.
    let mut size: u32 = 16 * 1024;
    let mut buf: Vec<u64> = Vec::new();
    let mut attempts = 0;
    loop {
        buf.clear();
        buf.resize((size as usize).div_ceil(8), 0);
        // SAFETY: `buf` is writable for at least `size` bytes and 8-byte aligned; `size` is the length the call may write.
        let rc = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_UNSPEC),
                flags,
                null(),
                buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(),
                &mut size,
            )
        };
        if rc == ERROR_SUCCESS {
            break;
        }
        attempts += 1;
        // The list grew between the two calls: `size` now holds the length needed; try again a few times.
        if rc != ERROR_BUFFER_OVERFLOW || attempts >= 5 {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
    }
    let mut out = Vec::new();
    let mut adapter = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while !adapter.is_null() {
        // SAFETY: `adapter` is a node of the list the call wrote into `buf`, which outlives this loop.
        let a = unsafe { &*adapter };
        adapter = a.Next;
        // The interface's index per family (M7.5 step 3, ADR-0065 decision 4): `IfIndex` for IPv4, `Ipv6IfIndex` for IPv6; 0 when
        // the adapter has none for that family.
        // SAFETY: both members of the union are plain integers (`Alignment` only pads it), so reading `IfIndex` is always defined.
        let if_index = unsafe { a.Anonymous1.Anonymous.IfIndex };
        let ipv6_if_index = a.Ipv6IfIndex;
        let name = if a.AdapterName.is_null() {
            String::new()
        } else {
            // SAFETY: `AdapterName` is a NUL-terminated ASCII string inside `buf`.
            unsafe { std::ffi::CStr::from_ptr(a.AdapterName.cast()) }
                .to_string_lossy()
                .into_owned()
        };
        let mut unicast = a.FirstUnicastAddress;
        while !unicast.is_null() {
            // SAFETY: a node of the unicast list inside `buf`.
            let u = unsafe { &*unicast };
            unicast = u.Next;
            let (sockaddr, len) = (u.Address.lpSockaddr, u.Address.iSockaddrLength);
            if sockaddr.is_null() || len < 2 {
                continue;
            }
            // SAFETY: the system says `len` bytes at `lpSockaddr` are the address, inside `buf`.
            let bytes = unsafe { std::slice::from_raw_parts(sockaddr.cast::<u8>(), len as usize) };
            let family = u16::from_ne_bytes([bytes[0], bytes[1]]);
            // `sockaddr_in`: family 2 bytes, port 2, address 4. `sockaddr_in6`: family 2, port 2, flow info 4, address 16.
            let ip = if family == AF_INET && bytes.len() >= 8 {
                IpAddr::V4(Ipv4Addr::new(bytes[4], bytes[5], bytes[6], bytes[7]))
            } else if family == AF_INET6 && bytes.len() >= 24 {
                let mut o = [0u8; 16];
                o.copy_from_slice(&bytes[8..24]);
                IpAddr::V6(Ipv6Addr::from(o))
            } else {
                continue;
            };
            out.push(crate::InterfaceAddr {
                name: name.clone(),
                ip,
                prefix_len: u.OnLinkPrefixLength,
                up: a.OperStatus == IfOperStatusUp,
                loopback: a.IfType == IF_TYPE_SOFTWARE_LOOPBACK,
                // A random suffix is a privacy (temporary) address; a preferred lifetime of zero is a deprecated one. Only IPv6.
                transient: family == AF_INET6
                    && (u.SuffixOrigin == IpSuffixOriginRandom || u.PreferredLifetime == 0),
                index: if family == AF_INET6 {
                    ipv6_if_index
                } else {
                    if_index
                },
            });
        }
    }
    Ok(out)
}

/// See [`crate::ListenerScan`]: every TCP socket in the listening state, IPv4 and IPv6, as (owning pid, local address, when the socket
/// was made in 100 ns units since 1601, 0 when the system does not say). `GetExtendedTcpTable` with `TCP_TABLE_OWNER_MODULE_LISTENER`
/// lists every listener of the machine with its owner, one call per family, so no process is opened. The wildcard address is reported
/// as it is (`0.0.0.0`, `::`).
pub(crate) fn tcp_listeners() -> io::Result<Vec<(u32, std::net::SocketAddr, u64)>> {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        MIB_TCP6ROW_OWNER_MODULE, MIB_TCP6TABLE_OWNER_MODULE, MIB_TCPROW_OWNER_MODULE,
        MIB_TCPTABLE_OWNER_MODULE, MIB_TCP_STATE_LISTEN,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    let listen = MIB_TCP_STATE_LISTEN as u32;
    // `dwLocalPort` holds the port in network order in its low 16 bits; `liCreateTimestamp` is a FILETIME, never negative.
    let port = |p: u32| u16::from_be(p as u16);
    let made = |t: i64| u64::try_from(t).unwrap_or(0);
    let mut out = Vec::new();
    let v4 = tcp_table(u32::from(AF_INET))?;
    for r in table_rows::<MIB_TCPROW_OWNER_MODULE>(
        &v4,
        std::mem::offset_of!(MIB_TCPTABLE_OWNER_MODULE, table),
    ) {
        if r.dwState == listen {
            let ip = Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes());
            out.push((
                r.dwOwningPid,
                SocketAddr::from((ip, port(r.dwLocalPort))),
                made(r.liCreateTimestamp),
            ));
        }
    }
    let v6 = tcp_table(u32::from(AF_INET6))?;
    for r in table_rows::<MIB_TCP6ROW_OWNER_MODULE>(
        &v6,
        std::mem::offset_of!(MIB_TCP6TABLE_OWNER_MODULE, table),
    ) {
        if r.dwState == listen {
            let ip = Ipv6Addr::from(r.ucLocalAddr);
            out.push((
                r.dwOwningPid,
                SocketAddr::V6(SocketAddrV6::new(
                    ip,
                    port(r.dwLocalPort),
                    0,
                    r.dwLocalScopeId,
                )),
                made(r.liCreateTimestamp),
            ));
        }
    }
    Ok(out)
}

/// One family's `GetExtendedTcpTable(TCP_TABLE_OWNER_MODULE_LISTENER)`, in a buffer of 8-byte words (the rows hold 64-bit fields).
/// A family the system does not offer (`ERROR_NOT_SUPPORTED`) is an empty table.
fn tcp_table(family: u32) -> io::Result<Vec<u64>> {
    use windows_sys::Win32::Foundation::{
        ERROR_INSUFFICIENT_BUFFER, ERROR_NOT_SUPPORTED, NO_ERROR,
    };
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, TCP_TABLE_OWNER_MODULE_LISTENER,
    };
    let mut size: u32 = 16 * 1024;
    let mut buf: Vec<u64> = Vec::new();
    for _ in 0..5 {
        buf.clear();
        buf.resize((size as usize).div_ceil(8), 0);
        let mut given = u32::try_from(buf.len() * 8).unwrap_or(u32::MAX);
        // SAFETY: `buf` is writable for `given` bytes and 8-byte aligned; the call writes at most `given` bytes, or sets `given` to
        // the size it needs and writes nothing.
        let rc = unsafe {
            GetExtendedTcpTable(
                buf.as_mut_ptr().cast(),
                &mut given,
                0,
                family,
                TCP_TABLE_OWNER_MODULE_LISTENER,
                0,
            )
        };
        match rc {
            NO_ERROR => return Ok(buf),
            ERROR_NOT_SUPPORTED => return Ok(Vec::new()),
            // The table grew between the calls: `given` is the size it needs now; a little more for the next change.
            ERROR_INSUFFICIENT_BUFFER => size = given.saturating_add(4096),
            rc => return Err(io::Error::from_raw_os_error(rc as i32)),
        }
    }
    Err(io::Error::from_raw_os_error(
        ERROR_INSUFFICIENT_BUFFER as i32,
    ))
}

/// The rows of a `MIB_TCP*TABLE_OWNER_MODULE` the system wrote into `buf`: the `u32` count first, the rows from `rows_at` bytes on,
/// never past the buffer whatever the count says.
fn table_rows<T: Copy>(buf: &[u64], rows_at: usize) -> Vec<T> {
    let bytes = buf.len() * 8;
    if bytes < rows_at {
        return Vec::new();
    }
    // SAFETY: `buf` holds at least 4 bytes (`rows_at` is past the count), 8-byte aligned.
    let count = unsafe { buf.as_ptr().cast::<u32>().read() } as usize;
    let fit = (bytes - rows_at) / std::mem::size_of::<T>();
    let base = buf.as_ptr().cast::<u8>();
    (0..count.min(fit))
        .map(|i| {
            // SAFETY: row `i` lies inside `buf` (`i < fit`); the rows are plain integers, so any bytes are a valid value, read
            // unaligned in case the system's layout differs from the declared alignment.
            unsafe {
                base.add(rows_at + i * std::mem::size_of::<T>())
                    .cast::<T>()
                    .read_unaligned()
            }
        })
        .collect()
}

/// See [`crate::open_read_no_follow`]: a reparse point (link, junction) at `path` is opened as itself.
pub(crate) fn open_read_no_follow(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// See [`crate::open_read_beneath_no_follow`]: `dir` is opened as it is named and held ([`open_dir_held`]), each of `folders` is
/// opened from the folder before it by its handle ([`open_beneath`]), never by a path, and held until the file is open, and `file` is
/// opened from the last of them the same way. A reparse point (a junction, a symbolic link) anywhere is refused, as is a name that is
/// not one plain name (a stream, `f:s`).
pub(crate) fn open_read_beneath_no_follow(
    dir: &Path,
    folders: &[&std::ffi::OsStr],
    file: &std::ffi::OsStr,
) -> io::Result<std::fs::File> {
    // Every folder on the way stays open, not shared for delete, until the file is open: none of them can be renamed or removed
    // meanwhile (each one would also refuse it as long as the next is open beneath it, but the hold does not depend on that).
    let mut last = open_dir_held(dir)?;
    let mut held = Vec::with_capacity(folders.len());
    for name in folders {
        let next = open_beneath(&last, name, true)?;
        held.push(std::mem::replace(&mut last, next));
    }
    let opened = open_beneath(&last, file, false);
    drop((last, held));
    opened
}

/// Opens `name` in the folder held by `at` (`NtOpenFile` relative to its handle: no path is looked up again, so a folder renamed or
/// swapped above `at` does not matter), as itself (`FILE_OPEN_REPARSE_POINT`); a reparse point is refused (`InvalidInput`). A folder
/// (`folder`) is opened to be walked and held, not shared for delete; a file is opened to read, shared as `std::fs::File::open` shares.
fn open_beneath(
    at: &std::fs::File,
    name: &std::ffi::OsStr,
    folder: bool,
) -> io::Result<std::fs::File> {
    use windows_sys::Win32::Foundation::GENERIC_READ;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE,
        SYNCHRONIZE,
    };
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    let (access, share) = if folder {
        (FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE, share)
    } else {
        (GENERIC_READ | SYNCHRONIZE, share | FILE_SHARE_DELETE)
    };
    open_beneath_with(at, name, folder, access, share)
}

fn open_beneath_with(
    at: &std::fs::File,
    name: &std::ffi::OsStr,
    folder: bool,
    access: u32,
    share: u32,
) -> io::Result<std::fs::File> {
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
    use windows_sys::Wdk::Storage::FileSystem::{
        NtOpenFile, FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN_REPARSE_POINT,
        FILE_SYNCHRONOUS_IO_NONALERT,
    };
    use windows_sys::Win32::Foundation::{
        RtlNtStatusToDosError, OBJ_CASE_INSENSITIVE, STATUS_SUCCESS, UNICODE_STRING,
    };
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;
    let refuse = || io::Error::new(io::ErrorKind::InvalidInput, "not a plain name");
    let mut wide: Vec<u16> = name.encode_wide().collect();
    // One plain name: no separator, no stream (`:`), not `.` or `..`, and within a UNICODE_STRING's length.
    if wide.is_empty()
        || name == "."
        || name == ".."
        || wide
            .iter()
            .any(|&c| matches!(char::from_u32(u32::from(c)), Some('\\' | '/' | ':' | '\0')))
        || wide.len() * 2 > usize::from(u16::MAX)
    {
        return Err(refuse());
    }
    let bytes = (wide.len() * 2) as u16;
    let object = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: wide.as_mut_ptr(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: at.as_raw_handle(),
        ObjectName: &object,
        // Names are looked up as everywhere else on Windows (and as `CreateFileW` looks them up): case-insensitively.
        Attributes: OBJ_CASE_INSENSITIVE,
        ..Default::default()
    };
    let kind = if folder {
        FILE_DIRECTORY_FILE
    } else {
        FILE_NON_DIRECTORY_FILE
    };
    let mut handle = null_mut();
    let mut status_block = IO_STATUS_BLOCK::default();
    // SAFETY: live input and output structures; `object` points into `wide`, alive for the call, and the root is a live handle.
    // Synchronous I/O, as a `std::fs::File` needs.
    let status = unsafe {
        NtOpenFile(
            &mut handle,
            access,
            &attributes,
            &mut status_block,
            share,
            kind | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
        )
    };
    if status != STATUS_SUCCESS {
        // SAFETY: converting the open's returned NTSTATUS.
        return Err(os_error(unsafe { RtlNtStatusToDosError(status) }));
    }
    // SAFETY: `handle` was just opened here and nothing else owns it.
    let opened = std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(handle) });
    if link_facts(&opened)?.1 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "a link"));
    }
    Ok(opened)
}

/// Open objects kept alive together while a settings grant exists. The node supplies the
/// root from its own protected directory, and each name below it is resolved by handle.
#[allow(dead_code)] // The grant is dormant until the confined launch path is wired.
pub(crate) struct HookSettingsHandles {
    pub(crate) ancestors: Vec<HookSettingsObject>,
    pub(crate) leaf: HookSettingsObject,
}

#[allow(dead_code)]
pub(crate) struct HookSettingsObject {
    pub(crate) handle: std::fs::File,
    pub(crate) volume: u64,
    pub(crate) file_id: u128,
}

#[allow(dead_code)]
pub(crate) struct HookSettingsRoot(HookSettingsObject);

const HOOK_ACL_ACCESS: u32 = {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_READ_ATTRIBUTES, READ_CONTROL, SYNCHRONIZE, WRITE_DAC,
    };
    FILE_READ_ATTRIBUTES | READ_CONTROL | WRITE_DAC | SYNCHRONIZE
};

/// Open the node's protected hooks folder relative to its trusted parent.
#[allow(dead_code)]
pub(crate) fn open_hook_settings_root(
    parent: &std::fs::File,
    name: &std::ffi::OsStr,
) -> io::Result<HookSettingsRoot> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_LIST_DIRECTORY, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE,
    };
    let directory = open_beneath_with(
        parent,
        name,
        true,
        HOOK_ACL_ACCESS | FILE_LIST_DIRECTORY | FILE_TRAVERSE,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
    )?;
    Ok(HookSettingsRoot(hook_settings_object(directory, true)?))
}

#[allow(dead_code)]
pub(crate) fn hold_hook_settings(
    trusted_root: &HookSettingsRoot,
    folders: &[&std::ffi::OsStr],
    leaf: &std::ffi::OsStr,
) -> io::Result<HookSettingsHandles> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_LIST_DIRECTORY, FILE_READ_DATA, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE,
    };

    const DIRECTORY_ACCESS: u32 = HOOK_ACL_ACCESS | FILE_LIST_DIRECTORY | FILE_TRAVERSE;
    const DIRECTORY_SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE;
    let root = hook_settings_object(trusted_root.0.handle.try_clone()?, true)?;

    let mut ancestors = Vec::with_capacity(folders.len() + 1);
    let mut parent = root;
    for folder in folders {
        let next = open_beneath_with(
            &parent.handle,
            folder,
            true,
            DIRECTORY_ACCESS,
            DIRECTORY_SHARE,
        )?;
        ancestors.push(parent);
        parent = hook_settings_object(next, true)?;
    }
    // Data access makes the leaf open participate in Windows share-mode checks.
    let file = open_beneath_with(
        &parent.handle,
        leaf,
        false,
        HOOK_ACL_ACCESS | FILE_READ_DATA,
        FILE_SHARE_READ,
    )?;
    ancestors.push(parent);
    let leaf = hook_settings_object(file, false)?;
    Ok(HookSettingsHandles { ancestors, leaf })
}

fn hook_settings_object(handle: std::fs::File, directory: bool) -> io::Result<HookSettingsObject> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileType, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_TYPE_DISK,
    };
    let info = file_info(&handle)?;
    let attributes = info.dwFileAttributes;
    // SAFETY: GetFileType only borrows the live object handle.
    let disk = unsafe { GetFileType(handle.as_raw_handle()) } == FILE_TYPE_DISK;
    if !disk
        || attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (attributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
        || !owned_by_this_user(&handle)?
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // Recovery requires the full file ID. Volumes that cannot provide it refuse the grant.
    let (volume, file_id) = volume_file_id(&handle)?;
    Ok(HookSettingsObject {
        handle,
        volume,
        file_id,
    })
}

/// The folders a bare program name is looked up in, in the order the standard library looks (and `CreateProcess` would not):
/// `child_path` (the child's own `PATH`, when it sets one), this program's folder, the system folders, then this process's `PATH`.
/// A relative entry is dropped, so a name is never found in a current folder, which for an agent is its project folder.
pub(crate) fn search_dirs(child_path: Option<&std::ffi::OsStr>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path) = child_path {
        dirs.extend(std::env::split_paths(path));
    }
    if let Some(own) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        dirs.push(own);
    }
    let root = PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| std::ffi::OsString::from(r"C:\Windows")),
    );
    dirs.push(root.join("System32"));
    dirs.push(root);
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.retain(|d| d.is_absolute());
    dirs
}

pub(crate) const COMMON_PROGRAM_FOLDERS: &[&str] = &[
    "~/.local/bin",
    "~/.cargo/bin",
    "~/.bun/bin",
    "~/AppData/Roaming/npm",
    "~/.deno/bin",
    "~/go/bin",
    "~/AppData/Local/Microsoft/WinGet/Links",
    "~/.wrongstack/bin",
];

pub(crate) fn runnable_program_in(folder: &Path, program: &str) -> bool {
    let extensions = ["exe", "com", "bat", "cmd"];
    match Path::new(program).extension().and_then(|ext| ext.to_str()) {
        Some(ext) => {
            extensions.iter().any(|e| ext.eq_ignore_ascii_case(e)) && folder.join(program).is_file()
        }
        None => extensions
            .iter()
            .any(|ext| folder.join(format!("{program}.{ext}")).is_file()),
    }
}

/// See [`crate::program_path`]. Only a bare name with no extension is looked at, and only when no `<name>.exe` exists in
/// [`search_dirs`] (so whatever starts today starts the same): then the first `.com`, `.bat` or `.cmd` of that name, folder by folder.
pub(crate) fn program_path(program: &str, child_path: Option<&std::ffi::OsStr>) -> PathBuf {
    let unchanged = PathBuf::from(program);
    if program.is_empty() || program.contains(['\\', '/', ':', '.', '\0']) {
        return unchanged;
    }
    let dirs = search_dirs(child_path);
    if dirs
        .iter()
        .any(|d| d.join(format!("{program}.exe")).is_file())
    {
        return unchanged;
    }
    dirs.iter()
        .flat_map(|d| [".com", ".bat", ".cmd"].map(|ext| d.join(format!("{program}{ext}"))))
        .find(|p| p.is_file())
        .unwrap_or(unchanged)
}

/// The largest npm shim read; real ones are well under 1 KiB.
const MAX_SHIM_BYTES: u64 = 16 * 1024;

/// The package folders an npm `.cmd` shim's text names through `"%dp0%\node_modules\...`, relative to `node_modules`, or `None` when
/// one of them is not plain (an empty, `.` or `..` component, a drive, a variable, a wildcard) or they do not all name the same package.
fn npm_shim_packages(text: &str) -> Option<Vec<String>> {
    const MARK: &str = "\"%dp0%\\node_modules\\";
    let mut found: Vec<String> = Vec::new();
    for (at, _) in text.match_indices(MARK) {
        let rest = &text[at + MARK.len()..];
        let rel = &rest[..rest.find('"')?];
        let parts: Vec<&str> = rel.split('\\').collect();
        let take = if parts.first()?.starts_with('@') {
            2
        } else {
            1
        };
        if parts.len() <= take {
            return None;
        }
        let pkg = &parts[..take];
        let plain = |c: &&str| {
            !c.is_empty()
                && *c != "."
                && *c != ".."
                && !c.contains(['%', ':', '*', '?', '/', '<', '>', '|', '\0'])
        };
        if !parts.iter().all(plain) {
            return None;
        }
        let name = pkg.join("\\");
        if !found.contains(&name) {
            found.push(name);
        }
    }
    Some(found)
}

/// See [`crate::npm_package`].
pub(crate) fn npm_package(shim: &Path) -> Option<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    if !shim
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd"))
    {
        return None;
    }
    let meta = std::fs::symlink_metadata(shim).ok()?;
    if !meta.is_file() || meta.len() > MAX_SHIM_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(shim).ok()?;
    let [name] = npm_shim_packages(&text)?.try_into().ok()?;
    let dir = shim.parent()?;
    // Each folder from `node_modules` down to the package: a real folder, not a link or a junction (a reparse point of any kind).
    let mut at = dir.join("node_modules");
    let mut steps = vec![at.clone()];
    for part in name.split('\\') {
        at = at.join(part);
        steps.push(at.clone());
    }
    for step in &steps {
        let m = std::fs::symlink_metadata(step).ok()?;
        if !m.is_dir()
            || m.file_attributes()
                & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                != 0
        {
            return None;
        }
    }
    // Where it really is: still inside the shim's folder.
    let (real_dir, real_pkg) = (
        std::fs::canonicalize(dir).ok()?,
        std::fs::canonicalize(&at).ok()?,
    );
    real_pkg
        .starts_with(real_dir.join("node_modules"))
        .then_some(at)
}

/// W3 (t-582 review): where a bare name with no extension is found as `<name>.exe`, in [`search_dirs`]' order (the child's own `PATH`
/// first), as the standard library starts it. For a caller of `CreateProcessW` itself, which would search this process's `PATH` and
/// current folder instead. `None` for any other name, or where no folder has it.
pub(crate) fn exe_path(program: &str, child_path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    if program.is_empty() || program.contains(['\\', '/', ':', '.', '\0']) {
        return None;
    }
    search_dirs(child_path)
        .into_iter()
        .map(|d| d.join(format!("{program}.exe")))
        .find(|p| p.is_file())
}

/// Shutdown safety: the session ends (a log off, a shutdown or a restart) or this process's console is closed: see [`catch_session_end`].
static SESSION_ENDING: AtomicBool = AtomicBool::new(false);

/// How long a session-end notice is held once it came: the system ends the process as soon as its handler returns, so the handler
/// waits while the process stops cleanly (`agora node`: its ledger, usage and event log first, within moments; its conversation's
/// last batch after the drain, within its own 5 s deadline). Windows ends a process with only a hidden window about 5 s after
/// `WM_ENDSESSION` anyway, so a stop that takes that long loses the conversation's last batch (up to a second of it).
///
/// A Restart Manager close (an installer replacing a file the node holds: `ENDSESSION_CLOSEAPP` in `lParam`) is heard the same way and
/// stops the node cleanly; its supervisor does not start it again after that clean end, so the node is down until the next logon or
/// `agora up`.
const SESSION_END_HOLD: Duration = Duration::from_secs(5);

fn hold_for_stop() {
    SESSION_ENDING.store(true, Ordering::SeqCst);
    let end = std::time::Instant::now() + SESSION_END_HOLD;
    while std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// t-15523: the session's end is certain: `WM_ENDSESSION` said it ends, or a log off or a shutdown reached the console handler. Never
/// set by a query that may still be called off, by `WM_ENDSESSION` saying it is not ending, by a console's closing or by another
/// process's stop request.
static SESSION_ENDED: AtomicBool = AtomicBool::new(false);

/// See [`crate::os_session_ended`].
pub(crate) fn session_ended() -> bool {
    SESSION_ENDED.load(Ordering::SeqCst)
}

/// See [`crate::stop_requested`] on Windows: the session ends, or another process asked this one to stop ([`request_stop`]).
pub(crate) fn session_ending() -> bool {
    SESSION_ENDING.load(Ordering::SeqCst) || STOP_ASKED.load(Ordering::SeqCst)
}

/// A stop request reached this process: its stop event ([`catch_stop_event`]), or Ctrl-C or Ctrl-Break in its console ([`asked_by_key`]).
static STOP_ASKED: AtomicBool = AtomicBool::new(false);

/// When the first stop request came, for [`STOP_ECHO`].
static STOP_ASKED_AT: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// A key less than this after the first request is that request again, not a second one, as on Unix (`unix::STOP_ECHO_MS`): Ctrl-C reaches
/// every process of the console, a supervisor among them, which passes its own on; and a held key repeats.
const STOP_ECHO: Duration = Duration::from_secs(1);

/// Whether the process stops cleanly once and a second request ends it ([`crate::catch_stop_requests_once`]); else each is passed on.
static STOP_ONCE: AtomicBool = AtomicBool::new(false);

/// A stop request came: kept, and passed on to the process [`crate::forward_stop_to`] names.
fn stop_asked() {
    // Before the request is said caught, so whoever sees it caught also sees when.
    let _ = STOP_ASKED_AT.set(std::time::Instant::now());
    STOP_ASKED.store(true, Ordering::SeqCst);
    let target = STOP_FORWARD.load(Ordering::SeqCst);
    if target != 0 {
        let _ = crate::terminate_process(target);
    }
}

/// Ctrl-C or Ctrl-Break in this process's console. `false`: Windows ends the process now, as it does without a handler.
fn asked_by_key() -> bool {
    if STOP_ONCE.load(Ordering::SeqCst) && STOP_ASKED.load(Ordering::SeqCst) {
        return STOP_ASKED_AT
            .get()
            .is_some_and(|first| first.elapsed() < STOP_ECHO);
    }
    stop_asked();
    true
}

/// The process a stop request is passed on to ([`crate::forward_stop_to`]; 0: none).
static STOP_FORWARD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// [`crate::program_version`]: the fixed file version and the product name in the file's first language.
pub(crate) fn program_version(program: &Path) -> Option<crate::ProgramVersion> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };
    let name: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(program.as_os_str())
        .chain(Some(0))
        .collect();
    let mut unused = 0;
    // SAFETY: `name` ends with a NUL and outlives the call; `unused` is writable.
    let size = unsafe { GetFileVersionInfoSizeW(name.as_ptr(), &mut unused) };
    // A block is a few kilobytes; a larger one is not read.
    if size == 0 || size > 1024 * 1024 {
        return None;
    }
    let mut block = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: `block` holds at least `size` writable bytes; the name as above.
    if unsafe { GetFileVersionInfoW(name.as_ptr(), 0, size, block.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    // The value named `key`, inside `block`, with its length as the call gives it, when at least `least` bytes are left of the block.
    let value = |key: &str, least: usize| {
        let key = wide(key);
        let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
        // SAFETY: `block` was filled by the call above, `key` ends with a NUL, both results are writable.
        let found =
            unsafe { VerQueryValueW(block.as_ptr().cast(), key.as_ptr(), &mut at, &mut len) };
        let offset = (at as usize).checked_sub(block.as_ptr() as usize)?;
        let left = (block.len() * 8).checked_sub(offset)?;
        (found != 0 && left >= least).then_some((at.cast_const(), len as usize, left))
    };
    let (fixed, len, _) = value("\\", std::mem::size_of::<VS_FIXEDFILEINFO>())?;
    if len < std::mem::size_of::<VS_FIXEDFILEINFO>() {
        return None;
    }
    // SAFETY: that many bytes of `block` start there; read without asking for an alignment.
    let fixed = unsafe { std::ptr::read_unaligned(fixed.cast::<VS_FIXEDFILEINFO>()) };
    let (tongue, len, _) = value("\\VarFileInfo\\Translation", 4)?;
    if len < 4 {
        return None;
    }
    // SAFETY: as above, two 16-bit words.
    let [language, page] = unsafe { std::ptr::read_unaligned(tongue.cast::<[u16; 2]>()) };
    let key = format!("\\StringFileInfo\\{language:04x}{page:04x}\\ProductName");
    let (text, chars, left) = value(&key, 2)?;
    let text: Vec<u16> = (0..chars.min(left / 2))
        // SAFETY: each index is below the 16-bit units left of `block`.
        .map(|i| unsafe { std::ptr::read_unaligned(text.cast::<u16>().add(i)) })
        .take_while(|c| *c != 0)
        .collect();
    Some(crate::ProgramVersion {
        product: String::from_utf16(&text).ok()?,
        version: [
            fixed.dwFileVersionMS >> 16,
            fixed.dwFileVersionMS & 0xffff,
            fixed.dwFileVersionLS >> 16,
        ],
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod folder_in_use_tests {
    /// t-19520: a file held open below, with or without delete sharing, and a program standing in the folder or below it; each time
    /// everything is still there, and the folder is free once they are gone.
    #[test]
    fn a_folder_with_something_open_in_it_is_in_use_and_stays_as_it_is() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = std::env::temp_dir().join(format!("agora-in-use-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let sub = d.join("work/sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("f"), "x").unwrap();
        let work = d.join("work");
        assert!(!crate::folder_in_use(&work));
        for share in [3, 7] {
            let mut o = std::fs::OpenOptions::new();
            let held = o.read(true).share_mode(share).open(sub.join("f")).unwrap();
            assert!(crate::folder_in_use(&work), "{share}");
            drop(held);
            assert!(!crate::folder_in_use(&work), "{share}");
        }
        for stands in [&work, &sub] {
            let mut c = std::process::Command::new("ping");
            c.args(["-n", "60", "127.0.0.1"])
                .stdout(std::process::Stdio::piped());
            let mut c = c.current_dir(stands).spawn().unwrap();
            // Its first word says that it has started and stands there; before, the folder may be taken for a moment and free again.
            let mut word = [0u8];
            std::io::Read::read_exact(c.stdout.as_mut().unwrap(), &mut word).unwrap();
            let used = crate::folder_in_use(&work);
            c.kill().unwrap();
            c.wait().unwrap();
            assert!(used, "{}", stands.display());
        }
        assert!(!crate::folder_in_use(&work) && !crate::folder_in_use(&d.join("none")));
        assert_eq!(std::fs::read(sub.join("f")).unwrap(), b"x");
        std::fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod terminate_if_started_tests {
    use super::*;

    /// A process that catches a request to stop (its stop event is there) gets the request and is not ended; one without is ended; a wrong
    /// start time does neither. `agora down` relies on the first: a node killed instead loses what it was still writing (t-19520).
    #[test]
    fn a_process_is_asked_to_stop_before_it_is_ended_and_only_the_one_that_started_then() {
        use windows_sys::Win32::System::Threading::CreateEventW;
        let mut c = std::process::Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = c.id();
        let start = crate::process_start_time(pid).unwrap();
        // Stands in for the event such a process makes itself.
        let name = stop_event_name(pid);
        // SAFETY: a NUL-terminated name; the handle is closed below.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) };
        assert!(!event.is_null());
        // SAFETY: a live handle.
        let asked = || unsafe { WaitForSingleObject(event, 0) } == 0;
        let wrong = crate::terminate_if_started(pid, start + 1).unwrap_err();
        assert_eq!(wrong.kind(), io::ErrorKind::NotFound);
        assert!(!asked());
        crate::terminate_if_started(pid, start).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let (asked, runs) = (asked(), c.try_wait().unwrap().is_none());
        // SAFETY: a live handle, closed once.
        unsafe { CloseHandle(event) };
        crate::terminate_if_started(pid, start).unwrap();
        c.wait().unwrap();
        assert!(asked && runs, "asked {asked}, still runs {runs}");
        let ended = crate::terminate_if_started(pid, start).unwrap_err();
        assert_eq!(ended.kind(), io::ErrorKind::NotFound);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod program_version_tests {
    /// t-19338: a program of Windows itself says its product and version; a program without version information, a text file and a
    /// missing one say nothing.
    #[test]
    fn a_program_file_says_its_product_and_version() {
        let system = std::env::var_os("SystemRoot").unwrap();
        let shell = std::path::Path::new(&system)
            .join("System32")
            .join("cmd.exe");
        let said = crate::program_version(&shell).unwrap();
        assert!(said.product.contains("Windows"), "{said:?}");
        assert!(said.version[0] >= 6, "{said:?}");
        let me = std::env::current_exe().unwrap();
        assert_eq!(crate::program_version(&me), None);
        let text = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert_eq!(crate::program_version(&text), None);
        assert_eq!(crate::program_version(&text.with_extension("none")), None);
    }
}

/// The name of process `pid`'s stop event: in this session's namespace, so only a process of this logon session can name it.
fn stop_event_name(pid: u32) -> Vec<u16> {
    wide(&format!("Local\\agora-stop-{pid}"))
}

/// The stop request a detached process can hear on Windows, as `SIGTERM` is on Unix (ADR-0104 O2): an event named for this process
/// ([`stop_event_name`], made by [`make_stop_event`]), which [`request_stop`] sets. A thread waits on it, then sets
/// [`crate::stop_requested`] and passes the request on to the process [`crate::forward_stop_to`] names, as the Unix handler does. Once
/// per process; a process whose event cannot be made (for any reason) catches no request, and [`crate::terminate_process`] ends it
/// outright. Only a failed start of the watcher thread is an error.
pub(crate) fn catch_stop_event() -> io::Result<()> {
    use std::os::windows::io::IntoRawHandle;
    static MADE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let mut failed = None;
    MADE.get_or_init(|| {
        let event = match make_stop_event(std::process::id()) {
            // Kept for the process's life: the watcher below waits on it.
            Ok(event) => event.into_raw_handle() as usize,
            // Not made (the name is taken by an event, a mutex or anything else another process made first, or the system refused):
            // this process catches no request and is ended outright, as before. Refusing to start for it would let any process of the
            // session, a confined agent too, stop this one from starting.
            Err(_) => return false,
        };
        let watcher = std::thread::Builder::new()
            .name("agora-stop-request".into())
            .spawn(move || {
                // SAFETY: the event handle above, never closed.
                unsafe { WaitForSingleObject(event as HANDLE, INFINITE) };
                stop_asked();
            });
        if let Err(e) = watcher {
            // SAFETY: the event made above; the closure that would have owned it was dropped unrun. Closed, so no request is set into
            // an event nobody waits on: the asker finds none and ends this process outright.
            unsafe { CloseHandle(event as HANDLE) };
            failed = Some(e);
            return false;
        }
        true
    });
    failed.map_or(Ok(()), Err)
}

/// Makes process `pid`'s stop event: a manual-reset event, not set, named `Local\agora-stop-<pid>` (this logon session's namespace)
/// with the owner-only descriptor of the holder's pipe ([`OWNER_ONLY`]: the owner and SYSTEM, nobody else). A confined agent's token
/// restricts it to its own SID, `Everyone` and `Users` (t-817 (b): no logon SID), never this user, so it cannot set the event. It can
/// make one of that name before the process does (the namespace lets it), but that one is labelled Low, which [`request_stop`] refuses
/// (tested). An event of that name that is already there is refused here (`AlreadyExists`): a pid is one process's at a time, so
/// another process made it, and a request set into it would never reach this one.
pub(crate) fn make_stop_event(pid: u32) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;
    let descriptor = Descriptor::owner_only()?;
    let attrs = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    let name = stop_event_name(pid);
    // SAFETY: valid attributes whose descriptor outlives the call, a manual-reset event not set, a NUL-terminated name.
    let event = unsafe { CreateEventW(&attrs, 1, 0, name.as_ptr()) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    // Read before anything else can change the thread's last error.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    // SAFETY: a handle this call opened and nothing else owns.
    let event = unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(event.cast()) };
    if existed {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    Ok(event)
}

pub(crate) fn log_file() -> std::io::Result<std::fs::File> {
    use std::os::windows::io::AsHandle;
    std::io::stderr()
        .as_handle()
        .try_clone_to_owned()
        .map(std::fs::File::from)
}

/// See [`crate::end_as_stopped`] on Windows: the code `TerminateProcess` gave this process before it heard stop events (1, as
/// `winproc::terminate` ends a process), or 0 when the session's end was the request.
pub(crate) fn end_as_stopped() -> ! {
    std::process::exit(if STOP_ASKED.load(Ordering::SeqCst) {
        1
    } else {
        0
    })
}

/// See [`crate::forward_stop_to`] on Windows. A request that came before the target was set is passed on by the caller, which checks
/// [`crate::stop_requested`] right after (the supervisor does).
pub(crate) fn forward_stop_to(pid: Option<u32>) {
    STOP_FORWARD.store(pid.unwrap_or(0), Ordering::SeqCst);
}

/// Asks process `pid` to stop through its stop event ([`catch_stop_event`]). `false` when it has none (it does not catch stop requests,
/// or it is gone) or when the event of that name is labelled below Medium (a confined agent made it): the caller ends it otherwise.
pub(crate) fn request_stop(pid: u32) -> bool {
    use windows_sys::Win32::Storage::FileSystem::READ_CONTROL;
    use windows_sys::Win32::System::Threading::{OpenEventW, EVENT_MODIFY_STATE};
    let name = stop_event_name(pid);
    // SAFETY: a NUL-terminated name; the handle is closed right after.
    let event = unsafe { OpenEventW(EVENT_MODIFY_STATE | READ_CONTROL, 0, name.as_ptr()) };
    if event.is_null() {
        return false;
    }
    // One a confined agent made under this name (it may: [`make_stop_event`]) is Low and never reaches the process: not used.
    if crate::winconfine::kernel_object_labelled_below_medium(event) {
        // SAFETY: a live handle, closed once.
        unsafe { CloseHandle(event) };
        return false;
    }
    // SAFETY: a live handle with EVENT_MODIFY_STATE, closed once.
    let set = unsafe { SetEvent(event) } != 0;
    // SAFETY: as above.
    unsafe { CloseHandle(event) };
    set
}

/// See [`crate::wait_unreaped`] on Windows: until `child`'s process has ended, on the handle it keeps.
pub(crate) fn wait_child(child: &std::process::Child) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::WAIT_FAILED;
    // SAFETY: the child's own process handle, open while `child` lives.
    if unsafe { WaitForSingleObject(child.as_raw_handle().cast(), INFINITE) } == WAIT_FAILED {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

unsafe extern "system" fn session_window(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, WM_ENDSESSION, WM_QUERYENDSESSION,
    };
    match msg {
        // The session may end: this process never holds it up.
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if wparam != 0 {
                SESSION_ENDED.store(true, Ordering::SeqCst);
                hold_for_stop();
            }
            0
        }
        // SAFETY: the arguments the system passed to this window procedure, handed on unchanged.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// The console handler of a process that is asked to stop by its keys alone ([`crate::catch_stop_requests`]).
unsafe extern "system" fn console_keys(kind: u32) -> windows_sys::core::BOOL {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT};
    match kind {
        CTRL_C_EVENT | CTRL_BREAK_EVENT => asked_by_key().into(),
        // The console's closing and the session's end: the next handler.
        _ => 0,
    }
}

/// Ctrl-C and Ctrl-Break are a stop request from now on. A process without a console, or one started with Ctrl-C turned off
/// (`CREATE_NEW_PROCESS_GROUP`), hears none, as before.
pub(crate) fn catch_console_keys() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: registers a handler that only reads and sets atomics and may ask another process to stop, on a thread the system makes for it.
    ONCE.call_once(|| unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(console_keys), 1);
    });
}

unsafe extern "system" fn console_stop(kind: u32) -> windows_sys::core::BOOL {
    use windows_sys::Win32::System::Console::{
        CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    };
    match kind {
        CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT => {
            SESSION_ENDED.store(true, Ordering::SeqCst);
            hold_for_stop();
            1
        }
        CTRL_CLOSE_EVENT => {
            hold_for_stop();
            1
        }
        // Ctrl-C and Ctrl-Break: [`console_keys`].
        _ => 0,
    }
}

/// The session-end window's thread: a hidden top-level window (a message-only one hears no session end) and its message loop.
fn session_window_loop() {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, GetMessageW, RegisterClassW, TranslateMessage, MSG,
        WNDCLASSW,
    };
    let class = wide("AgoraSessionEnd");
    // SAFETY: plain calls with valid arguments: a null module name (this program), a class that names a live window procedure and a
    // NUL-terminated name that outlives the window, and a message buffer this thread owns.
    unsafe {
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(session_window),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class.as_ptr(),
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// See [`crate::catch_stop_requests_once`]: a second request by key ends the process.
pub(crate) fn stop_once() {
    STOP_ONCE.store(true, Ordering::SeqCst);
}

/// See [`crate::catch_stop_requests_once`] on Windows: the session's end and the console's closing become a stop request.
/// A process with no console (the node, started detached) hears the session end only through a window: a hidden one, on a thread of
/// its own. With a console, its closing is heard too (a log off or a shutdown reaches a console handler only in a process without
/// windows, so the window hears those). Each holds the notice ([`SESSION_END_HOLD`]) while the process stops.
pub(crate) fn catch_session_end() -> io::Result<()> {
    // SAFETY: registers a handler that only stores to an atomic and sleeps; a process without a console may fail this, which is fine.
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(console_stop), 1);
    }
    std::thread::Builder::new()
        .name("agora-session-end".into())
        .spawn(session_window_loop)
        .map(|_| ())
}

/// The shutdown level [`hear_session_end_first`] asks for: the top of the range Windows leaves to applications that are to be told
/// first (0x300 to 0x3FF; the default is 0x280, and 0x400 and up is the system's own).
const SESSION_END_FIRST_LEVEL: u32 = 0x3FF;

/// The shutdown level [`end_with_session_last`] asks for: the bottom of the range Windows leaves to applications that are to be ended
/// last (0x100 to 0x1FF; below is the system's own).
const SESSION_END_LAST_LEVEL: u32 = 0x100;

/// See [`crate::hear_session_end_first`].
pub(crate) fn hear_session_end_first() -> io::Result<()> {
    shutdown_level_to(SESSION_END_FIRST_LEVEL)
}

/// See [`crate::end_with_session_last`].
pub(crate) fn end_with_session_last() -> io::Result<()> {
    shutdown_level_to(SESSION_END_LAST_LEVEL)
}

fn shutdown_level_to(level: u32) -> io::Result<()> {
    use windows_sys::Win32::System::Threading::SetProcessShutdownParameters;
    // SAFETY: a plain call on this process's own shutdown parameters, no pointers.
    if unsafe { SetProcessShutdownParameters(level, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// This process's own shutdown level (tests).
#[cfg(test)]
fn shutdown_level() -> u32 {
    use windows_sys::Win32::System::Threading::GetProcessShutdownParameters;
    let (mut level, mut flags) = (0u32, 0u32);
    // SAFETY: two out-parameters this frame owns.
    assert!(unsafe { GetProcessShutdownParameters(&mut level, &mut flags) } != 0);
    level
}

/// See [`crate::held_open_elsewhere`]: opened for deleting, sharing everything, which a handle that does not share deleting refuses (as
/// a rename would be refused: SQLite opens its files so); a handle that shares it (Rust's own) does not keep a rename from working.
pub(crate) fn held_open_elsewhere(path: &Path) -> io::Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, DELETE, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    let name: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: a NUL-terminated wide path that outlives the call; no security attributes, no template.
    let h = unsafe {
        CreateFileW(
            name.as_ptr(),
            DELETE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        // SAFETY: read right after the failed call.
        return match unsafe { GetLastError() } {
            ERROR_SHARING_VIOLATION => Ok(true),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
            e => Err(os_error(e)),
        };
    }
    // SAFETY: the handle just opened, closed once.
    unsafe { CloseHandle(h) };
    Ok(false)
}

/// [`crate::rename_no_replace`] on Windows: `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` (nor `MOVEFILE_COPY_ALLOWED`), which
/// fails when anything has the new name.
pub(crate) fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    move_file(from, to, 0)
}

/// See [`crate::folder_in_use`].
pub(crate) fn folder_in_use(dir: &Path) -> bool {
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
    };
    let refused = [
        ERROR_ACCESS_DENIED,
        ERROR_SHARING_VIOLATION,
        ERROR_LOCK_VIOLATION,
    ];
    move_file(dir, dir, 0).is_err_and(|e| {
        e.raw_os_error()
            .is_some_and(|c| refused.contains(&(c as u32)))
    })
}

pub(crate) fn rename_replace_durable(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    move_file(from, to, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)
}

fn move_file(from: &Path, to: &Path, flags: u32) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let w = |p: &Path| -> Vec<u16> {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let (from, to) = (w(from), w(to));
    // SAFETY: two NUL-terminated wide paths that outlive the call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) } != 0 {
        return Ok(());
    }
    Err(os_error(unsafe { GetLastError() }))
}

/// Winsock started for this process (once): the sockets made here with `WSASocketW` need it before the standard library has made one.
fn winsock_started() -> io::Result<()> {
    use windows_sys::Win32::Networking::WinSock::{WSAStartup, WSADATA};
    static STARTED: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    // Winsock counts its starts; the standard library starts it too, and neither ever stops it while the process runs.
    let started = *STARTED.get_or_init(|| {
        // SAFETY: `data` is a writable WSADATA that outlives the call.
        let mut data: WSADATA = unsafe { std::mem::zeroed() };
        unsafe { WSAStartup(0x0202, &mut data) }
    });
    if started != 0 {
        return Err(io::Error::from_raw_os_error(started));
    }
    Ok(())
}

/// A listener on `127.0.0.1:port` that no other socket can share while it is open (threat model T27). Windows lets a socket with
/// `SO_REUSEADDR` bind beside one that did not ask for exclusivity, and the standard library and tokio never ask; so the socket is
/// made here with `SO_EXCLUSIVEADDRUSE` set before `bind`, the way the standard library makes its own (overlapped, not inherited
/// by child processes), and handed over as a standard listener.
pub(crate) fn bind_loopback_exclusive(port: u16) -> io::Result<std::net::TcpListener> {
    use std::os::windows::io::FromRawSocket;
    use windows_sys::Win32::Networking::WinSock::{
        bind, closesocket, listen, setsockopt, WSAGetLastError, WSASocketW, AF_INET,
        INADDR_LOOPBACK, INVALID_SOCKET, IN_ADDR, IN_ADDR_0, IPPROTO_TCP, SOCKADDR, SOCKADDR_IN,
        SOCK_STREAM, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, WSA_FLAG_NO_HANDLE_INHERIT,
        WSA_FLAG_OVERLAPPED,
    };
    winsock_started()?;
    let last = || io::Error::from_raw_os_error(unsafe { WSAGetLastError() });
    // SAFETY: no protocol info is passed; the flags are the ones the standard library uses for its own sockets.
    let s = unsafe {
        WSASocketW(
            i32::from(AF_INET),
            SOCK_STREAM,
            IPPROTO_TCP,
            null(),
            0,
            WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT,
        )
    };
    if s == INVALID_SOCKET {
        return Err(last());
    }
    // From here the socket is closed on every error path.
    let fail = |e: io::Error| {
        // SAFETY: `s` is a socket this function made and has not handed out.
        unsafe { closesocket(s) };
        Err(e)
    };
    let on: i32 = 1;
    // SAFETY: an int option of the size given, on the socket just made.
    if unsafe {
        setsockopt(
            s,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            (&on as *const i32).cast(),
            std::mem::size_of::<i32>() as i32,
        )
    } != 0
    {
        return fail(last());
    }
    let addr = SOCKADDR_IN {
        sin_family: AF_INET,
        sin_port: port.to_be(),
        sin_addr: IN_ADDR {
            S_un: IN_ADDR_0 {
                S_addr: INADDR_LOOPBACK.to_be(),
            },
        },
        sin_zero: [0; 8],
    };
    // SAFETY: a SOCKADDR_IN of the length given, alive for the call.
    if unsafe {
        bind(
            s,
            (&addr as *const SOCKADDR_IN).cast::<SOCKADDR>(),
            std::mem::size_of::<SOCKADDR_IN>() as i32,
        )
    } != 0
    {
        return fail(last());
    }
    // The standard library's own backlog.
    if unsafe { listen(s, 128) } != 0 {
        return fail(last());
    }
    // SAFETY: a valid, bound and listening socket this function owns; the listener takes it over and closes it when dropped.
    Ok(unsafe { std::net::TcpListener::from_raw_socket(s as u64) })
}

/// See [`crate::free_space`].
pub(crate) fn free_space(path: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let w: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free: u64 = 0;
    // SAFETY: a NUL-terminated wide path and an out value that outlive the call; the two other outputs are optional (null).
    if unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, null_mut(), null_mut()) } != 0 {
        return Ok(free);
    }
    Err(os_error(unsafe { GetLastError() }))
}

// ----- ADR-0136: the machine's figures -----

/// A `FILETIME` as one number (100 ns units).
fn filetime_u64(t: &windows_sys::Win32::Foundation::FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

/// The busy and the total CPU time from `GetSystemTimes`' three counters: the kernel time includes the idle time, so the total is
/// kernel + user and the busy part is that less idle.
fn cpu_ticks(idle: u64, kernel: u64, user: u64) -> (u64, u64) {
    let total = kernel.saturating_add(user);
    (total.saturating_sub(idle), total)
}

/// See [`crate::awake`]: the unbiased interrupt time (100 ns units since the boot, sleep and hibernation left out), or `None` when the
/// call fails.
pub(crate) fn unbiased_interrupt_time() -> Option<std::time::Duration> {
    let mut units = 0u64;
    // SAFETY: the one argument is a valid pointer to a u64 the call writes.
    let ok = unsafe {
        windows_sys::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime(&mut units)
    };
    (ok != 0).then(|| std::time::Duration::from_nanos(units.saturating_mul(100)))
}

/// See [`crate::boot_id`]: the number of successful boots the system keeps, readable without elevation.
pub(crate) fn boot_number() -> Option<u32> {
    registry_dword(
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters",
        "BootId",
    )
}

/// See [`crate::sleep_counting_ms`]: the tick count since the start, sleep included, exact to about 16 ms.
pub(crate) fn sleep_counting_ms() -> Option<u64> {
    // SAFETY: a plain call with no arguments.
    Some(unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() })
}

/// See [`crate::machine_stats`]: `GetSystemTimes` (summed over every CPU, in 100 ns units), every processor group's active CPUs, and
/// `GlobalMemoryStatusEx` (`ullAvailPhys` is what the system can give without swapping).
pub(crate) fn machine_stats() -> io::Result<crate::MachineStats> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{GetActiveProcessorCount, GetSystemTimes};
    // SAFETY: all-zero FILETIMEs are valid out-buffers.
    let (mut idle, mut kernel, mut user): (FILETIME, FILETIME, FILETIME) =
        unsafe { std::mem::zeroed() };
    // SAFETY: three valid out pointers.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return Err(os_error(unsafe { GetLastError() }));
    }
    let (busy, total) = cpu_ticks(
        filetime_u64(&idle),
        filetime_u64(&kernel),
        filetime_u64(&user),
    );
    // SAFETY: ALL_PROCESSOR_GROUPS; a plain call.
    let cpu_count = unsafe { GetActiveProcessorCount(0xFFFF) };
    // SAFETY: an all-zero MEMORYSTATUSEX with its length set, as the call requires.
    let mut mem: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a valid, sized out-buffer.
    if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0 {
        return Err(os_error(unsafe { GetLastError() }));
    }
    Ok(crate::MachineStats {
        cpu_count: cpu_count.max(1),
        cpu_busy_ticks: busy,
        cpu_total_ticks: total,
        memory_total_bytes: mem.ullTotalPhys,
        memory_available_bytes: mem.ullAvailPhys,
    })
}

/// The volume (`\\?\Volume{...}\`) mounted at `root` (a drive's root or a folder mount point, with its trailing `\`).
fn volume_of_root(root: &str) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
    let mut name = [0u16; 64];
    // SAFETY: a NUL-terminated wide string and a buffer of the length given.
    let ok = unsafe {
        GetVolumeNameForVolumeMountPointW(wide(root).as_ptr(), name.as_mut_ptr(), name.len() as u32)
    };
    (ok != 0).then(|| {
        let n = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..n])
    })
}

/// The volume that holds `path` (which need not exist all the way down: the nearest existing folder above it decides).
fn volume_of_path(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetVolumePathNameW;
    let absolute = std::path::absolute(path).ok()?;
    let here = absolute.ancestors().find(|p| p.exists())?;
    let mut root = [0u16; 1024];
    // SAFETY: a NUL-terminated wide path and a buffer of the length given.
    let ok = unsafe {
        GetVolumePathNameW(
            here.as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
                .as_ptr(),
            root.as_mut_ptr(),
            root.len() as u32,
        )
    };
    if ok == 0 {
        return None;
    }
    let n = root.iter().position(|&c| c == 0).unwrap_or(root.len());
    volume_of_root(&String::from_utf16_lossy(&root[..n]))
}

/// The fixed drives (`C:\`), each with its volume, one per volume (a `subst` letter has none and is left out; a volume under two
/// letters counts once, under the first).
fn fixed_drives() -> io::Result<Vec<(String, String)>> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDriveStringsW};
    const DRIVE_FIXED: u32 = 3;
    let mut buf = [0u16; 512];
    // SAFETY: a buffer of the length given; the answer is NUL-separated roots ending in two NULs.
    let n = unsafe { GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) } as usize;
    if n == 0 || n > buf.len() {
        return Err(os_error(unsafe { GetLastError() }));
    }
    let mut drives: Vec<(String, String)> = Vec::new();
    for root in buf[..n]
        .split(|&c| c == 0)
        .filter(|r| !r.is_empty())
        .map(String::from_utf16_lossy)
    {
        // SAFETY: a NUL-terminated wide root.
        if unsafe { GetDriveTypeW(wide(&root).as_ptr()) } != DRIVE_FIXED {
            continue;
        }
        if let Some(volume) = volume_of_root(&root) {
            if !drives.iter().any(|(_, v)| *v == volume) {
                drives.push((root, volume));
            }
        }
    }
    Ok(drives)
}

/// [`crate::disks`]' order on Windows: the system drive first, then those holding a mark, then the rest by letter; at most 8. `drives`
/// are (root, volume); `marks` the volume of each mark (`None` when it has none of these).
fn order_drives(
    drives: &[(String, String)],
    system_root: &str,
    marks: &[Option<String>],
) -> Vec<(String, Vec<usize>)> {
    let mut out: Vec<(String, Vec<usize>)> = drives
        .iter()
        .map(|(root, volume)| {
            let holds = marks
                .iter()
                .enumerate()
                .filter(|(_, m)| m.as_deref() == Some(volume.as_str()))
                .map(|(k, _)| k)
                .collect();
            (root.clone(), holds)
        })
        .collect();
    out.sort_by(|a, b| {
        let rank =
            |d: &(String, Vec<usize>)| (!d.0.eq_ignore_ascii_case(system_root), d.1.is_empty());
        rank(a).cmp(&rank(b)).then_with(|| a.0.cmp(&b.0))
    });
    out.truncate(8);
    out
}

/// See [`crate::disks`]: the fixed drives (one per volume), mount `C:\`; a mark lies on the drive whose volume holds it. Space is
/// `GetDiskFreeSpaceExW`'s (free is what this user may use, its quota included).
pub(crate) fn disks(marks: &[&Path]) -> io::Result<Vec<crate::DiskSpace>> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let drives = fixed_drives()?;
    let system_root = format!(
        r"{}\",
        std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
    );
    let mark_volumes: Vec<Option<String>> = marks.iter().map(|m| volume_of_path(m)).collect();
    Ok(order_drives(&drives, &system_root, &mark_volumes)
        .into_iter()
        .filter_map(|(mount, holds)| {
            let (mut free, mut total) = (0u64, 0u64);
            // SAFETY: a NUL-terminated wide root and two out values; the third output is optional.
            let ok = unsafe {
                GetDiskFreeSpaceExW(wide(&mount).as_ptr(), &mut free, &mut total, null_mut())
            };
            (ok != 0 && total > 0).then_some(crate::DiskSpace {
                mount,
                total_bytes: total,
                free_bytes: free,
                holds,
            })
        })
        .collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::io::{Read, Write};

    // Only the helper's test thread pauses here. A broken handshake lets normal
    // startup and cleanup finish rather than abandoning a suspended child.
    thread_local! {
        static EXIT_AT_CREATE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    pub(crate) fn after_create(pid: u32) {
        if EXIT_AT_CREATE.get() {
            println!("\ncreated:{pid}");
            let mut answer = [0];
            if std::io::stdout().flush().is_ok()
                && std::io::stdin().read_exact(&mut answer).is_ok()
                && answer == [1]
            {
                std::process::exit(73);
            }
        }
    }

    /// t-17218: stop the launcher immediately after creation, before it can
    /// assign or resume the process. A deadline in that launcher cannot help.
    #[test]
    fn a_git_reader_dies_if_its_launcher_exits_at_creation() {
        use std::io::BufRead;
        use std::process::{Command, Stdio};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, TerminateProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        };

        const HELPER: &str = "AGORA_TEST_GIT_READER_AT_CREATE";
        if std::env::var_os(HELPER).is_some() {
            EXIT_AT_CREATE.set(true);
            let mut git = crate::git_command();
            git.arg("--version")
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            let (mut child, _tree) = crate::spawn_git_reader(&mut git, true).unwrap();
            let _ = child.kill();
            let _ = child.wait();
            panic!("launcher never received the exit signal");
        }

        let mut launcher = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::tests::a_git_reader_dies_if_its_launcher_exits_at_creation",
                "--nocapture",
            ])
            .env(HELPER, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = std::io::BufReader::new(launcher.stdout.take().unwrap());
        let pid = loop {
            let mut line = String::new();
            assert_ne!(output.read_line(&mut line).unwrap(), 0, "missing child");
            if let Some(pid) = line.trim().strip_prefix("created:") {
                break pid.parse::<u32>().unwrap();
            }
        };
        // SAFETY: the launcher still owns this exact child and is waiting for us.
        // Keep the handle across its exit. Never look up or kill a reused PID.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, pid) };
        assert!(!handle.is_null(), "{}", std::io::Error::last_os_error());
        let git = Handle(handle);
        let sent = launcher.stdin.take().unwrap().write_all(&[1]);
        let status = launcher.wait();
        // SAFETY: the owned process handle has wait and terminate rights. Clean
        // up even on the failing version before reporting any assertion.
        let ended = unsafe {
            let result = WaitForSingleObject(git.0, 5000);
            if result != WAIT_OBJECT_0 {
                assert_ne!(TerminateProcess(git.0, 1), 0);
                assert_eq!(WaitForSingleObject(git.0, 5000), WAIT_OBJECT_0);
            }
            result
        };
        sent.unwrap();
        assert_eq!(status.unwrap().code(), Some(73));
        assert_eq!(
            ended, WAIT_OBJECT_0,
            "Git survived the launcher at creation"
        );
    }

    #[test]
    fn hook_settings_handles_pin_the_leaf_and_ancestors() {
        let dir = std::env::temp_dir().join(format!("agora-hook-grant-pin-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let run = dir.join("run");
        std::fs::create_dir(&run).unwrap();
        let leaf = run.join("settings.json");
        std::fs::write(&leaf, b"{}").unwrap();

        let parent = open_dir_held(dir.parent().unwrap()).unwrap();
        let root = open_hook_settings_root(&parent, dir.file_name().unwrap()).unwrap();
        let hold =
            hold_hook_settings(&root, &[OsStr::new("run")], OsStr::new("settings.json")).unwrap();
        assert_eq!(hold.ancestors.len(), 2);
        assert_eq!(
            (hold.leaf.volume, hold.leaf.file_id),
            volume_file_id(&std::fs::File::open(&leaf).unwrap()).unwrap()
        );
        drop(root);
        assert!(std::fs::rename(&leaf, run.join("moved.json")).is_err());
        assert!(std::fs::rename(&run, dir.join("moved")).is_err());
        let old_id = hold.leaf.file_id;
        drop(hold);
        std::fs::rename(&leaf, run.join("moved.json")).unwrap();
        std::fs::write(&leaf, b"{}").unwrap();
        let root = open_hook_settings_root(&parent, dir.file_name().unwrap()).unwrap();
        let hold =
            hold_hook_settings(&root, &[OsStr::new("run")], OsStr::new("settings.json")).unwrap();
        assert_ne!(hold.leaf.file_id, old_id);
        drop((hold, root, parent));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hook_settings_handles_refuse_a_junction_and_a_hard_link() {
        let dir =
            std::env::temp_dir().join(format!("agora-hook-grant-link-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let target = dir.join("target");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("settings.json"), b"{}").unwrap();
        junction(&target, &dir.join("junction")).unwrap();
        std::fs::hard_link(target.join("settings.json"), dir.join("linked.json")).unwrap();
        std::fs::write(dir.join("plain.json"), b"{}").unwrap();
        std::fs::write(dir.join("plain.json:stream"), b"stream").unwrap();
        let parent = open_dir_held(dir.parent().unwrap()).unwrap();
        let root = open_hook_settings_root(&parent, dir.file_name().unwrap()).unwrap();

        assert!(hold_hook_settings(
            &root,
            &[OsStr::new("junction")],
            OsStr::new("settings.json")
        )
        .is_err());
        assert!(hold_hook_settings(&root, &[], OsStr::new("linked.json")).is_err());
        assert!(hold_hook_settings(&root, &[], OsStr::new("plain.json:stream")).is_err());
        assert!(hold_hook_settings(&root, &[], OsStr::new("target")).is_err());
        assert!(open_hook_settings_root(&root.0.handle, OsStr::new("junction")).is_err());
        drop((root, parent));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn common_program_lookup_finds_windows_executables_and_shims() {
        let dir =
            std::env::temp_dir().join(format!("agora-common-programs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        for name in ["fixture.exe", "npm-agent.cmd", "file.ps1"] {
            std::fs::write(dir.join(name), []).unwrap();
        }
        assert!(crate::runnable_program_in(&dir, "fixture"));
        assert!(crate::runnable_program_in(&dir, "npm-agent"));
        assert!(crate::runnable_program_in(&dir, "npm-agent.cmd"));
        assert!(!crate::runnable_program_in(&dir, "file.ps1"));
        assert!(!crate::runnable_program_in(&dir, "../fixture.exe"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// T27: while the panel's port is open, a socket with `SO_REUSEADDR` cannot bind beside it (it could beside a plain std or tokio
    /// listener), and it is free again once closed.
    #[test]
    fn the_panel_port_cannot_be_shared_while_it_is_open_and_is_free_again_after() {
        use windows_sys::Win32::Networking::WinSock::{
            bind, closesocket, setsockopt, socket, AF_INET, INADDR_LOOPBACK, IN_ADDR, IN_ADDR_0,
            IPPROTO_TCP, SOCKADDR, SOCKADDR_IN, SOCK_STREAM, SOL_SOCKET, SO_REUSEADDR,
        };
        let squat = |port: u16| -> bool {
            // SAFETY: plain socket calls on a socket this test owns and closes.
            unsafe {
                let s = socket(i32::from(AF_INET), SOCK_STREAM, IPPROTO_TCP);
                let on: i32 = 1;
                setsockopt(s, SOL_SOCKET, SO_REUSEADDR, (&on as *const i32).cast(), 4);
                let addr = SOCKADDR_IN {
                    sin_family: AF_INET,
                    sin_port: port.to_be(),
                    sin_addr: IN_ADDR {
                        S_un: IN_ADDR_0 {
                            S_addr: INADDR_LOOPBACK.to_be(),
                        },
                    },
                    sin_zero: [0; 8],
                };
                let ok = bind(
                    s,
                    (&addr as *const SOCKADDR_IN).cast::<SOCKADDR>(),
                    std::mem::size_of::<SOCKADDR_IN>() as i32,
                ) == 0;
                closesocket(s);
                ok
            }
        };
        let l = bind_loopback_exclusive(0).unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(l.local_addr().unwrap().ip().is_loopback());
        assert!(!squat(port), "a SO_REUSEADDR socket bound beside the panel");
        assert!(bind_loopback_exclusive(port).is_err());
        drop(l);
        assert!(bind_loopback_exclusive(port).is_ok());
    }

    #[test]
    fn a_stop_wakes_a_pending_accept_and_drops_the_pipe() {
        let path = std::env::temp_dir().join(format!("agora-stop-{}.sock", std::process::id()));
        let listener = listen(&path).unwrap();
        let stop = AcceptStop::new().unwrap();
        let wake = stop.clone();
        let (ready, waiting) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            assert!(listener.accept_timeout(Duration::ZERO).unwrap().is_none());
            ready.send(()).unwrap();
            assert!(listener
                .accept_until_stop(Duration::from_secs(30), Some(&stop))
                .unwrap()
                .is_none());
        });
        waiting.recv_timeout(Duration::from_secs(10)).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        let start = std::time::Instant::now();
        wake.signal();
        worker.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(!path.exists());
        drop(listen(&path).unwrap());
    }

    #[test]
    fn stop_and_connect_ready_together_leave_no_pending_operation() {
        let path =
            std::env::temp_dir().join(format!("agora-stop-race-{}.sock", std::process::id()));
        let listener = listen(&path).unwrap();
        let stop = AcceptStop::new().unwrap();
        assert!(listener.accept_timeout(Duration::ZERO).unwrap().is_none());
        let client = connect(&path).unwrap();
        stop.signal();
        assert!(listener
            .accept_until_stop(Duration::from_secs(5), Some(&stop))
            .unwrap()
            .is_none());
        drop(listener);
        drop(client);
        drop(listen(&path).unwrap());
    }

    #[test]
    fn an_interrupted_wait_can_time_out_and_accept_the_next_two_clients() {
        let path =
            std::env::temp_dir().join(format!("agora-stop-idle-{}.sock", std::process::id()));
        let listener = listen(&path).unwrap();
        let signal = AcceptStop::new().unwrap();
        assert!(listener
            .accept_until_stop(Duration::from_millis(10), Some(&signal))
            .unwrap()
            .is_none());
        for _ in 0..2 {
            let _client = connect(&path).unwrap();
            let _stream = listener
                .accept_until_stop(Duration::from_secs(5), Some(&signal))
                .unwrap()
                .expect("connected");
        }
    }

    /// W6 (t-582 review): after a connect fails, the pipe's name stays this listener's, so no other process can create the first instance
    /// of it in between and take the clients that come next. Before, the failed instance was closed at once and the name was free
    /// until the next accept made another instance (without `FILE_FLAG_FIRST_PIPE_INSTANCE`).
    #[test]
    fn a_failed_connect_never_leaves_the_pipes_name_free() {
        let path = std::env::temp_dir().join(format!("agora-w6-{}.sock", std::process::id()));
        let l = listen(&path).unwrap();
        // A connect is pending, then a client comes and the connect is made to fail.
        assert!(l
            .accept_timeout(Duration::from_millis(10))
            .unwrap()
            .is_none());
        let client = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_name_text(&path))
            .unwrap();
        FAIL_CONNECT.with(|f| f.set(true));
        let failed = l.accept_timeout(Duration::from_secs(5));
        FAIL_CONNECT.with(|f| f.set(false));
        assert!(failed.is_err(), "the connect was not made to fail");
        drop(client);
        // Another process's first instance of the name: refused while the listener lives.
        let squatter = create_instance(&pipe_name(&path), &Descriptor::owner_only().unwrap(), true);
        let taken = squatter.is_ok();
        drop(squatter);
        drop(l);
        let _ = std::fs::remove_file(&path);
        assert!(!taken, "the pipe's name was free after a failed connect");
    }

    /// t-10710 (ADR-0190 decision 5): a host is handed the ready pipe name (`\\.\pipe\...`) and connects to it as it is, and so do
    /// `agora mesh stdio --socket` and `agora agent report`, which it runs with that name: never hashed into a pipe nobody serves.
    #[test]
    fn a_ready_pipe_name_is_connected_to_as_it_is() {
        let path = std::env::temp_dir().join(format!("agora-t10710-{}.sock", std::process::id()));
        let l = listen(&path).unwrap();
        let ready = pipe_name_text(&path);
        let client = std::thread::spawn(move || {
            let mut c = connect(Path::new(&ready))?;
            std::io::Write::write_all(&mut c, b"ok")?;
            Ok::<_, io::Error>(c)
        });
        let mut s = l
            .accept_timeout(Duration::from_secs(10))
            .unwrap()
            .expect("nobody connected by the ready name");
        let mut got = [0u8; 2];
        std::io::Read::read_exact(&mut s, &mut got).unwrap();
        assert_eq!(&got, b"ok");
        drop(client.join().unwrap().unwrap());
        drop(l);
        let _ = std::fs::remove_file(&path);
        // Any case of the prefix, as Windows takes it; a socket path, or another program's pipe, is never taken for a ready name.
        let ready = pipe_name_text(&path);
        let upper = ready.replacen(r"\\.\pipe\", r"\\.\PIPE\", 1);
        assert_eq!(ready_pipe_name(Path::new(&upper)), Some(wide(&upper)));
        assert_eq!(ready_pipe_name(Path::new(r"\\.\pipe\agora-")), None);
        assert_eq!(ready_pipe_name(Path::new(r"\\.\pipe\other")), None);
        assert!(connect(Path::new(r"\\.\pipe\other")).is_err());
        assert_eq!(ready_pipe_name(&path), None);
    }

    #[test]
    fn only_a_failed_start_in_an_existing_long_folder_names_the_limit() {
        let root = std::env::temp_dir().join(format!("agora-length-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let root = plain_path(root.canonicalize().unwrap());
        let mut dir = root.clone();
        for _ in 0..4 {
            dir.push("ışık İstanbul ".repeat(5) + "x");
        }
        std::fs::create_dir_all(&dir).unwrap();
        let length = dir.to_string_lossy().encode_utf16().count() as i64;
        let check =
            |path: &Path, code| start_path_limit(path, &std::io::Error::from_raw_os_error(code));
        for code in [3, 206, 267] {
            assert_eq!(check(&dir, code), Some((length, 260)));
            assert_eq!(
                check(&dir.canonicalize().unwrap(), code),
                Some((length, 260))
            );
            assert_eq!(check(&dir.join("absent"), code), None);
            assert_eq!(check(&root, code), None);
        }
        assert_eq!(check(&dir, 5), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn verbatim_paths_get_their_ordinary_spelling_only_when_it_means_the_same_file() {
        let p = |s: &str| plain_path(PathBuf::from(s));
        assert_eq!(p(r"\\?\D:\work\repo"), PathBuf::from(r"D:\work\repo"));
        assert_eq!(
            p(r"\\?\UNC\server\share\x"),
            PathBuf::from(r"\\server\share\x")
        );
        assert_eq!(p(r"C:\already\plain"), PathBuf::from(r"C:\already\plain"));
        // Kept verbatim: names the ordinary form would change, a device name, a long path, a volume GUID path.
        assert_eq!(p(r"\\?\C:\dir.\x"), PathBuf::from(r"\\?\C:\dir.\x"));
        assert_eq!(p(r"\\?\C:\a\nul.txt"), PathBuf::from(r"\\?\C:\a\nul.txt"));
        let long = format!(r"\\?\C:\{}", "a".repeat(300));
        assert_eq!(p(&long), PathBuf::from(&long));
        let guid = r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\x";
        assert_eq!(p(guid), PathBuf::from(guid));
    }

    #[test]
    fn a_private_file_is_owner_only_from_its_creation_on() {
        let dir = std::env::temp_dir().join(format!("agora-private-create-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A parent that lets everyone change what is below it.
        let out = std::process::Command::new("icacls")
            .arg(&dir)
            .args(["/grant", "*S-1-1-0:(OI)(CI)(M)"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let acl = |p: &Path| {
            let out = std::process::Command::new("icacls")
                .arg(p)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        // Control: a plain exclusive create here carries the parent's grant from the start, which is the window #320 is about.
        let plain = dir.join("plain.tmp");
        let f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&plain)
            .unwrap();
        assert!(
            acl(&plain).contains("Everyone"),
            "the parent is not permissive"
        );
        drop(f);
        // Looked at while the file is still open and empty, before anything else touches it.
        let private = dir.join("private.tmp");
        let f = create_private_new(&private, 0).unwrap();
        let a = acl(&private);
        drop(f);
        assert!(crate::read_private_file(&private, 1024).is_ok());
        assert!(crate::read_private_file(&plain, 1024).is_err());
        assert!(!a.contains("Everyone"), "{a}");
        assert!(!a.contains("(I)"), "inherited entries: {a}");
        assert!(a.contains("SYSTEM"), "{a}");
        // Exclusive: an existing name is never opened.
        assert!(create_private_new(&private, 0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two installs started together: one process has just created the lock file and still holds its creation handle when the other
    /// finds the name and opens it. That open must succeed (it failed with a sharing violation while the creation handle was not
    /// shared), and the file still can be neither renamed nor removed while either handle is open.
    #[test]
    fn a_lock_file_opens_while_another_process_is_still_creating_it() {
        let dir = std::env::temp_dir().join(format!("agora-private-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join(".lock");
        // The share the production path creates with: a change to it fails here.
        let creating = create_private_new(&lock, HELD_CREATE_SHARE).unwrap();
        let mut held = open_private(&dir, &lock, false).unwrap();
        assert!(std::fs::rename(&lock, dir.join(".lock.moved")).is_err());
        assert!(std::fs::remove_file(&lock).is_err());
        drop(creating);
        held.write_all(b"1").unwrap();
        assert!(std::fs::rename(&lock, dir.join(".lock.moved")).is_err());
        assert!(std::fs::remove_file(&lock).is_err());
        // A creation that is not shared still keeps everyone out.
        let tmp = dir.join("key.tmp");
        let alone = create_private_new(&tmp, 0).unwrap();
        let refused = std::fs::OpenOptions::new().read(true).open(&tmp);
        assert_eq!(
            refused.err().and_then(|e| e.raw_os_error()),
            Some(32),
            "a sharing violation"
        );
        drop((alone, held));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn private_files_and_folders_shut_out_a_permissive_parent() {
        let dir = std::env::temp_dir().join(format!("agora-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A parent that lets everyone change what is below it, like a data volume's default ACL lets every user.
        let icacls = |args: &[&str]| {
            let out = std::process::Command::new("icacls")
                .arg(&dir)
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
        };
        icacls(&["/grant", "*S-1-1-0:(OI)(CI)(M)"]);
        let acl = |p: &Path| {
            let out = std::process::Command::new("icacls")
                .arg(p)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let key = dir.join("key.pem");
        crate::write_private(&key, b"one").unwrap();
        crate::write_private(&key, b"two-longer").unwrap();
        assert_eq!(std::fs::read(&key).unwrap(), b"two-longer");
        let adapters = dir.join("adapters");
        std::fs::create_dir_all(&adapters).unwrap();
        crate::restrict_to_owner(&adapters).unwrap();
        std::fs::write(adapters.join("tool.exe"), b"x").unwrap();
        for p in [key.clone(), adapters.clone(), adapters.join("tool.exe")] {
            let a = acl(&p);
            assert!(!a.contains("Everyone"), "{}: {a}", p.display());
            assert!(a.contains("SYSTEM"), "{}: {a}", p.display());
        }
        assert!(std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().contains(".tmp-")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_update_works_while_the_program_moved_aside_by_the_first_still_runs() {
        let dir = std::env::temp_dir().join(format!("agora-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Any long-running program stands in for a node started before the first update.
        let ping = Path::new(r"C:\Windows\System32\PING.EXE");
        let target = dir.join("agora.exe");
        std::fs::copy(ping, &target).unwrap();
        let mut node = std::process::Command::new(&target)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        for n in 1..=3 {
            let new = dir.join(format!("new-{n}.exe"));
            std::fs::copy(ping, &new).unwrap();
            crate::replace_executable(&new, &target).unwrap_or_else(|e| panic!("update {n}: {e}"));
            assert!(target.exists() && !new.exists());
        }
        let _ = node.kill();
        let _ = node.wait();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_checks_environment_has_only_the_listed_names_with_the_nodes_values() {
        std::env::set_var("AGORA_CHECK_ENV_TEST_SECRET", "x");
        let all = check_env(false);
        let names: Vec<&str> = all.iter().map(|(k, _)| k.as_str()).collect();
        assert!(names.contains(&"USERPROFILE"), "{names:?}");
        assert!(names.iter().all(|n| matches!(
            *n,
            "USERPROFILE"
                | "APPDATA"
                | "LOCALAPPDATA"
                | "PATHEXT"
                | "COMSPEC"
                | "CARGO_HOME"
                | "RUSTUP_HOME"
                | "SystemDrive"
                | "windir"
                | "ProgramData"
                | "ProgramFiles"
                | "ProgramFiles(x86)"
                | "ProgramW6432"
                | "TEMP"
                | "TMP"
        )));
        for (k, v) in &all {
            assert_eq!(std::env::var_os(k).as_ref(), Some(v), "{k}");
        }
        // Confined: the node's own temporary folder stays out.
        let confined = check_env(true);
        assert!(confined.iter().all(|(k, _)| k != "TEMP" && k != "TMP"));
        assert!(confined.iter().any(|(k, _)| k == "USERPROFILE"));
    }

    #[test]
    fn a_canonical_folder_is_one_cmd_can_start_in() {
        let dir = std::env::temp_dir();
        let canon = crate::canonicalize_plain(&dir).unwrap();
        assert!(!canon.to_string_lossy().starts_with(r"\\?\"), "{canon:?}");
        let out = std::process::Command::new("cmd")
            .args(["/c", "cd"])
            .current_dir(&canon)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.trim()
                .eq_ignore_ascii_case(canon.to_string_lossy().trim_end_matches('\\')),
            "cmd started in {text:?}, not {canon:?}"
        );
    }

    fn path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("agora-pipe-{}-{name}.sock", std::process::id()))
    }

    /// #1150 G1: a count reported together with a cancelled operation is kept, not dropped. No real operation runs: the result is
    /// written into the `OVERLAPPED`, where `GetOverlappedResult` reads the status and the count. So this tells the old code, which
    /// took a count only from a call that succeeded, from the new.
    #[test]
    fn a_count_reported_with_a_cancelled_operation_is_kept() {
        const STATUS_CANCELLED: usize = 0xC000_0120;
        let p = path("finish-count");
        let _l = listen(&p).unwrap();
        let s = connect(&p).unwrap();
        let finish_cancelled = |count: usize| {
            let event = Event::new().unwrap();
            let mut ov = overlapped(&event);
            ov.Internal = STATUS_CANCELLED;
            ov.InternalHigh = count;
            // A limit of 1 ms on an event nobody sets: `finish` takes its time-out path, cancels, and reads the result.
            s.finish(
                std::ptr::addr_of_mut!(ov),
                &event,
                Some(Duration::from_millis(1)),
            )
            .unwrap()
        };
        assert_eq!(finish_cancelled(7), Some(7), "the count is kept");
        assert_eq!(finish_cancelled(0), None, "no count: the time ran out");
        s.shutdown().unwrap();
        assert_eq!(finish_cancelled(0), Some(0), "after shutdown: the end");
    }

    #[test]
    fn every_spelling_of_one_socket_path_reaches_one_listener() {
        let p = path("spelling");
        let l = listen(&p).unwrap();
        let text = p.to_string_lossy().into_owned();
        let parent = p.parent().unwrap();
        let spellings = [
            PathBuf::from(text.replace('\\', "/")),
            parent.join("x").join("..").join(p.file_name().unwrap()),
            PathBuf::from(format!(r"\\?\{text}")),
            PathBuf::from(text.to_uppercase()),
        ];
        // Pipe names compare without case, like the paths.
        let name = |p: &Path| String::from_utf16_lossy(&pipe_name(p)).to_lowercase();
        for s in &spellings {
            assert_eq!(name(s), name(&p), "{}", s.display());
            let client = connect(s);
            assert!(client.is_ok(), "{}", s.display());
            // Frees the instance for the next client.
            l.accept().unwrap();
            drop(client);
        }
        // Relative to the current folder: the same pipe as the absolute spelling there.
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(
            pipe_name(Path::new("n.sock")),
            pipe_name(&cwd.join("n.sock"))
        );
        // Two different socket files still get two pipes.
        assert_ne!(pipe_name(&p), pipe_name(&path("other")));
        drop(l);
    }

    #[test]
    fn many_clients_connecting_at_once_all_get_through() {
        // #974: a pipe has one pending instance; clients that found it busy waited once, so when several connected at once
        // (the node routing six terminal subscriptions together) all but about two failed with os error 231.
        let p = path("many");
        let l = listen(&p).unwrap();
        const N: usize = 8;
        let server = std::thread::spawn(move || {
            for _ in 0..N {
                let s = l.accept().unwrap();
                // What a real accept loop does between two accepts (hand the connection off, ...).
                std::thread::sleep(Duration::from_millis(100));
                drop(s);
            }
            l
        });
        let go = Arc::new(std::sync::Barrier::new(N));
        let clients: Vec<_> = (0..N)
            .map(|_| {
                let p = p.clone();
                let go = Arc::clone(&go);
                std::thread::spawn(move || {
                    go.wait();
                    connect(&p).map_err(|e| e.to_string())
                })
            })
            .collect();
        // Every client keeps its connection until the server has taken all of them (one that left first is skipped by accept).
        let results: Vec<_> = clients.into_iter().map(|c| c.join().unwrap()).collect();
        let failed: Vec<_> = results.iter().filter_map(|r| r.as_ref().err()).collect();
        assert!(
            failed.is_empty(),
            "{} of {N} failed: {failed:?}",
            failed.len()
        );
        let _l = server.join().unwrap();
    }

    #[test]
    fn a_client_waits_for_a_free_instance_only_up_to_the_limit() {
        // #974: the bound of that wait. The one pending instance is taken by a client the server never accepts, so the next
        // client finds every instance busy for good and fails with os error 231 after `CONNECT_BUSY_LIMIT`, not sooner or later.
        let p = path("bound");
        let _l = listen(&p).unwrap();
        let _first = connect(&p).unwrap();
        let t0 = std::time::Instant::now();
        let second = connect(&p);
        let waited = t0.elapsed();
        assert_eq!(
            second.err().and_then(|e| e.raw_os_error()),
            Some(ERROR_PIPE_BUSY as i32)
        );
        assert!(
            waited >= CONNECT_BUSY_LIMIT && waited < CONNECT_BUSY_LIMIT + Duration::from_secs(2),
            "{waited:?}"
        );
    }

    #[test]
    fn a_client_with_a_deadline_stops_waiting_for_a_free_instance_at_it() {
        // t-12343: the one pending instance is taken by a client the server never accepts; a client with a deadline 300 ms ahead
        // fails with os error 231 at that deadline, not after `CONNECT_BUSY_LIMIT`.
        let p = path("deadline");
        let _l = listen(&p).unwrap();
        let _first = connect(&p).unwrap();
        let t0 = std::time::Instant::now();
        let second = connect_until(&p, t0 + Duration::from_millis(300));
        let waited = t0.elapsed();
        assert_eq!(
            second.err().and_then(|e| e.raw_os_error()),
            Some(ERROR_PIPE_BUSY as i32)
        );
        assert!(
            waited >= Duration::from_millis(250) && waited < Duration::from_millis(1500),
            "{waited:?}"
        );
        // A deadline already past still tries once and fails at once.
        let t0 = std::time::Instant::now();
        assert!(connect_until(&p, t0).is_err());
        assert!(t0.elapsed() < Duration::from_millis(500));
        // A free instance is taken whatever the deadline: a new listener has its first instance at once, so a past deadline connects.
        let q = path("deadline-free");
        let _m = listen(&q).unwrap();
        assert!(connect_until(&q, std::time::Instant::now()).is_ok());
    }

    #[test]
    fn a_client_and_a_server_talk_both_ways_and_a_second_listener_is_refused() {
        let p = path("talk");
        let l = listen(&p).unwrap();
        assert_eq!(
            listen(&p).err().map(|e| e.kind()),
            Some(io::ErrorKind::AddrInUse)
        );
        let server = std::thread::spawn(move || {
            let mut s = l.accept().unwrap();
            let mut b = [0u8; 5];
            s.read_exact_pipe(&mut b);
            assert_eq!(&b, b"hello");
            s.write_all(b"world").unwrap();
            l
        });
        let mut c = connect(&p).unwrap();
        c.write_all(b"hello").unwrap();
        let mut b = [0u8; 5];
        c.read_exact_pipe(&mut b);
        assert_eq!(&b, b"world");
        let _l = server.join().unwrap();
    }

    impl Stream {
        fn read_exact_pipe(&mut self, mut buf: &mut [u8]) {
            while !buf.is_empty() {
                let n = Read::read(self, buf).unwrap();
                assert!(n > 0, "the pipe ended early");
                buf = &mut buf[n..];
            }
        }
    }

    impl Read for Stream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            Stream::read(self, buf)
        }
    }

    impl Write for Stream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            Stream::write(self, buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn accept_without_a_client_says_would_block_and_a_waiting_read_times_out_and_shutdown_wakes_it()
    {
        let p = path("modes");
        let l = listen(&p).unwrap();
        l.set_nonblocking(true);
        assert_eq!(
            l.accept().err().map(|e| e.kind()),
            Some(io::ErrorKind::WouldBlock)
        );
        // The same pending connect is picked up when the client arrives.
        let c = connect(&p).unwrap();
        let mut s = loop {
            match l.accept() {
                Ok(s) => break s,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("{e}"),
            }
        };
        s.set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let mut b = [0u8; 4];
        assert_eq!(
            Read::read(&mut s, &mut b).err().map(|e| e.kind()),
            Some(io::ErrorKind::TimedOut)
        );
        // A read waiting in one thread does not stop a write from another thread, and shutdown ends the read.
        s.set_read_timeout(None).unwrap();
        let reader = s.try_clone().unwrap();
        let t = std::thread::spawn(move || {
            let mut r = reader;
            let mut b = [0u8; 4];
            Read::read(&mut r, &mut b).unwrap()
        });
        std::thread::sleep(Duration::from_millis(200));
        let mut w = s.try_clone().unwrap();
        w.write_all(b"ping").unwrap();
        let mut got = [0u8; 4];
        let mut c = c;
        c.read_exact_pipe(&mut got);
        assert_eq!(&got, b"ping");
        s.shutdown().unwrap();
        assert_eq!(t.join().unwrap(), 0);
    }

    /// A peer that never reads: the server's write cannot finish, so only `shutdown` can end it (F1041, Codex review).
    fn unread_pair(name: &str) -> (Listener, Stream, Stream) {
        let p = path(name);
        let l = listen(&p).unwrap();
        let c = connect(&p).unwrap();
        let s = l.accept().unwrap();
        (l, c, s)
    }

    /// t-13368: a wait for bytes that a client's write of no bytes ends is one look too many, not one after another; and `shutdown` ends
    /// a wait, before it and in it.
    #[test]
    fn a_wait_for_bytes_does_not_spin_on_an_empty_write_and_ends_at_shutdown() {
        let (_l, c, s) = unread_pair("waitread");
        let wake = Wake::new().unwrap();
        let mut n = 0u32;
        let event = Event::new().unwrap();
        let mut ov = overlapped(&event);
        // SAFETY: a write of no bytes from a live buffer; `ov` and the event live until it has ended below.
        unsafe {
            let ovp = std::ptr::addr_of_mut!(ov);
            if WriteFile(c.handle.0, [0u8; 1].as_ptr().cast(), 0, &mut n, ovp) == 0 {
                assert_eq!(GetLastError(), ERROR_IO_PENDING);
            }
        }
        let mut waits = 0;
        let end = std::time::Instant::now() + Duration::from_millis(500);
        while std::time::Instant::now() < end {
            let _ = s.wait_read(&wake, Duration::from_millis(100)).unwrap();
            waits += 1;
        }
        assert!(waits < 20, "{waits} waits in half a second");
        let waiting = s.clone();
        let ended = std::thread::spawn(move || {
            let wake = Wake::new().unwrap();
            waiting.wait_read(&wake, Duration::from_secs(60)).unwrap()
        });
        std::thread::sleep(Duration::from_millis(100));
        s.shutdown().unwrap();
        let ended = within_10s(move || ended.join().unwrap());
        assert_eq!(ended, Some(crate::WakeWait::Readable));
        assert_eq!(
            s.wait_read(&wake, Duration::from_secs(60)).unwrap(),
            crate::WakeWait::Readable
        );
        // The empty write may still be pending: it ends with its own handle, before `ov` goes.
        // SAFETY: cancel, then wait for its end.
        unsafe {
            let ovp = std::ptr::addr_of_mut!(ov);
            CancelIoEx(c.handle.0, ovp);
            GetOverlappedResult(c.handle.0, ovp, &mut n, 1);
        }
    }

    /// Runs `f` on its own thread and gives its result, or `None` when it has not returned after 10 s (it would wait for ever).
    fn within_10s<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(Duration::from_secs(10)).ok()
    }

    #[test]
    fn shutdown_ends_a_write_the_peer_never_reads() {
        let (_l, _c, s) = unread_pair("unread-write");
        let writer = s.try_clone().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // Far more than the pipe's 64 KiB buffer: this write waits for a reader that never comes.
            let _ = tx.send(writer.write(&vec![0u8; 4 << 20]));
        });
        assert!(
            rx.recv_timeout(Duration::from_millis(300)).is_err(),
            "the write did not wait"
        );
        s.shutdown().unwrap();
        let got = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("shutdown did not end the write");
        assert!(!matches!(got, Ok(n) if n == 4 << 20), "{got:?}");
    }

    #[test]
    fn a_write_or_read_submitted_just_after_shutdown_does_not_wait_for_ever() {
        // The race: the writer passed the `closed` check, `shutdown` cancelled the handle's I/O (nothing was pending yet), and only
        // then is the write submitted. Calling the part after the check, after `shutdown`, is that order made certain.
        let (_l, _c, s) = unread_pair("late-write");
        s.shutdown().unwrap();
        let writer = s.try_clone().unwrap();
        let got = within_10s(move || writer.write_unchecked(&vec![0u8; 4 << 20]))
            .expect("a write submitted after shutdown waited for ever");
        assert!(!matches!(got, Ok(n) if n == 4 << 20), "{got:?}");
        // The same for a read with no timeout on a peer that never writes.
        let (_l2, _c2, s2) = unread_pair("late-read");
        s2.shutdown().unwrap();
        let reader = s2.try_clone().unwrap();
        let got = within_10s(move || {
            let mut b = [0u8; 4];
            reader.read_unchecked(&mut b)
        })
        .expect("a read submitted after shutdown waited for ever");
        assert_eq!(got.unwrap(), 0);
    }

    #[test]
    fn a_closed_peer_reads_as_the_end_of_the_stream() {
        let p = path("eof");
        let l = listen(&p).unwrap();
        let c = connect(&p).unwrap();
        let mut s = l.accept().unwrap();
        drop(c);
        let mut b = [0u8; 4];
        assert_eq!(Read::read(&mut s, &mut b).unwrap(), 0);
    }

    #[test]
    fn a_client_that_leaves_before_accept_does_not_stop_the_next_one() {
        let p = path("early");
        let l = listen(&p).unwrap();
        // Connects and leaves before the server accepts (it holds the only free instance until then).
        drop(connect(&p).unwrap());
        let client = {
            let p = p.clone();
            std::thread::spawn(move || {
                let mut c = connect(&p).unwrap();
                c.write_all(b"hi").unwrap();
                let mut b = [0u8; 2];
                c.read_exact_pipe(&mut b);
                b
            })
        };
        let mut s = l.accept().unwrap();
        let mut b = [0u8; 2];
        s.read_exact_pipe(&mut b);
        assert_eq!(&b, b"hi");
        s.write_all(b"ok").unwrap();
        assert_eq!(&client.join().unwrap(), b"ok");
    }

    /// The `.cmd` npm writes for a global package (npm 10), naming `rel` below `node_modules`.
    fn npm_shim(rel: &str) -> String {
        format!(
            "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\r\n\
             IF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n)\r\n\r\n\
             endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\node_modules\\{rel}\" %*\r\n"
        )
    }

    /// Follow-ups, t-598: a private folder made where its parent passes `Everyone` write on (a temp folder with other tools' grants) is
    /// private from its creation: its ACL is the owner-only one, with nothing inherited from the parent. A folder already there is
    /// made private as before.
    #[test]
    fn a_private_folder_is_private_from_its_creation() {
        let root = std::env::temp_dir().join(format!("agora-privdir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let icacls = |args: &[&std::ffi::OsStr]| {
            let out = std::process::Command::new("icacls")
                .args(args)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        icacls(&[
            root.as_os_str(),
            "/grant".as_ref(),
            "*S-1-1-0:(OI)(CI)(M)".as_ref(),
        ]);
        // The creation itself, before any later change: already owner-only.
        let created = root.join("created");
        create_dir_owner_only(&created).unwrap();
        let created_acl = icacls(&[created.as_os_str()]);
        assert!(
            !created_acl.contains("Everyone") && !created_acl.contains("(I)"),
            "{created_acl}"
        );
        let made = root.join("a").join("b");
        crate::ensure_private_dir(&made).unwrap();
        let acl = icacls(&[made.as_os_str()]);
        let other = root.join("there");
        std::fs::create_dir_all(&other).unwrap();
        assert!(icacls(&[other.as_os_str()]).contains("Everyone"));
        crate::ensure_private_dir(&other).unwrap();
        let other_acl = icacls(&[other.as_os_str()]);
        let _ = std::fs::remove_dir_all(&root);
        assert!(!acl.contains("Everyone") && !acl.contains("(I)"), "{acl}");
        assert!(acl.contains("SYSTEM"), "{acl}");
        assert!(!other_acl.contains("Everyone"), "{other_acl}");
    }

    /// `folder_access` reads, and changes nothing: a folder open to Everyone (inherited from its parent) is open to others, the same
    /// folder after `ensure_private_dir` is its user's only, a missing one is missing; reading leaves the access list as it was.
    #[test]
    fn a_folder_open_to_everyone_is_told_and_a_closed_one_is_not() {
        use crate::FolderAccess;
        let root = std::env::temp_dir().join(format!("agora-access-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let grant = std::process::Command::new("icacls")
            .arg(&root)
            .args(["/grant", "*S-1-1-0:(OI)(CI)(RX)"])
            .output()
            .unwrap();
        assert!(grant.status.success(), "{grant:?}");
        let open = root.join("open");
        std::fs::create_dir_all(&open).unwrap();
        let first = crate::folder_access(&open);
        let again = crate::folder_access(&open);
        crate::ensure_private_dir(&open).unwrap();
        let closed = crate::folder_access(&open);
        let missing = crate::folder_access(&root.join("missing"));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(first.unwrap(), FolderAccess::OpenToOthers);
        assert_eq!(
            again.unwrap(),
            FolderAccess::OpenToOthers,
            "reading closed nothing"
        );
        assert_eq!(closed.unwrap(), FolderAccess::OwnerOnly);
        assert_eq!(missing.unwrap(), FolderAccess::Missing);
    }

    /// Option A of the program folder's cost (agent-113): an npm shim's package is read strictly from its `"%dp0%\node_modules\...`
    /// paths: one package, plain or scoped, with plain components; anything else names none.
    #[test]
    fn an_npm_shim_names_its_one_package_strictly() {
        let one = |rel: &str| npm_shim_packages(&npm_shim(rel));
        assert_eq!(
            one(r"agent-browser\bin\agent-browser.js"),
            Some(vec!["agent-browser".into()])
        );
        assert_eq!(
            one(r"@anthropic-ai\claude-code\cli.js"),
            Some(vec![r"@anthropic-ai\claude-code".into()])
        );
        for bad in [
            r"..\..\secret\x.js",
            r"pkg\..",
            r"@scope",
            r"@scope\..\x.js",
            r"%HOME%\x.js",
            r"C:\x\y.js",
            r"pkg",
            r"\x.js",
            r"p*g\x.js",
        ] {
            assert_eq!(one(bad), None, "{bad}");
        }
        // Two different packages in one shim: none.
        let two = format!("{}{}", npm_shim(r"a\x.js"), npm_shim(r"b\y.js"));
        assert_eq!(npm_shim_packages(&two).map(|v| v.len()), Some(2));
        // No such path at all: an empty list (not an npm shim).
        assert_eq!(
            npm_shim_packages("@echo off\r\nnode x.js\r\n"),
            Some(vec![])
        );
    }

    /// The package folder is given only when it is a real folder in the shim's own `node_modules` (no link or junction on the way) and
    /// the shim is a `.cmd`; never for two packages or none.
    #[test]
    fn an_npm_package_is_a_real_folder_in_the_shims_own_node_modules() {
        let root = std::env::temp_dir().join(format!("agora-npm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (npm, elsewhere) = (root.join("npm"), root.join("elsewhere"));
        for d in [
            npm.join("node_modules").join("plain").join("bin"),
            npm.join("node_modules").join("@s").join("pkg"),
            elsewhere.join("target"),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        let shim = |name: &str, body: &str| {
            let p = npm.join(name);
            std::fs::write(&p, body).unwrap();
            p
        };
        let junction = |link: &Path, target: &Path| {
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        };
        let plain = shim("plain.cmd", &npm_shim(r"plain\bin\x.js"));
        assert_eq!(
            npm_package(&plain),
            Some(npm.join("node_modules").join("plain"))
        );
        let scoped = shim("scoped.cmd", &npm_shim(r"@s\pkg\cli.js"));
        assert_eq!(
            npm_package(&scoped),
            Some(npm.join("node_modules").join("@s").join("pkg"))
        );
        // The same text in a file that is not a `.cmd`: none.
        let ps = shim("plain.ps1", &npm_shim(r"plain\bin\x.js"));
        assert_eq!(npm_package(&ps), None);
        // A package that is not there, two packages, or none: none.
        assert_eq!(
            npm_package(&shim("gone.cmd", &npm_shim(r"gone\x.js"))),
            None
        );
        let two = format!("{}{}", npm_shim(r"plain\x.js"), npm_shim(r"@s\pkg\y.js"));
        assert_eq!(npm_package(&shim("two.cmd", &two)), None);
        assert_eq!(npm_package(&shim("none.cmd", "@echo off\r\n")), None);
        // A package that is a junction (`npm link`), or below a scope that is one: none, wherever it leads.
        junction(
            &npm.join("node_modules").join("linked"),
            &elsewhere.join("target"),
        );
        assert_eq!(
            npm_package(&shim("linked.cmd", &npm_shim(r"linked\x.js"))),
            None
        );
        junction(&npm.join("node_modules").join("@j"), &elsewhere);
        assert_eq!(
            npm_package(&shim("j.cmd", &npm_shim(r"@j\target\x.js"))),
            None
        );
        let _ = std::process::Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&root)
            .output();
    }

    #[test]
    fn a_bare_name_installed_as_a_cmd_shim_is_started_by_its_full_path() {
        let root = std::env::temp_dir().join(format!("agora-program-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let name = format!("agoratool{}", std::process::id());
        std::fs::write(
            a.join(format!("{name}.cmd")),
            "@echo off\r\necho got %1\r\n",
        )
        .unwrap();
        std::fs::write(b.join(format!("{name}.bat")), "@echo off\r\nexit /b 9\r\n").unwrap();
        let path = std::env::join_paths([&a, &b]).unwrap();

        // The first folder wins, as in a shell; std alone would not find it at all.
        let found = program_path(&name, Some(path.as_os_str()));
        assert_eq!(found, a.join(format!("{name}.cmd")));
        // Started through std, which quotes for cmd.exe: the argument is not a second command.
        let out = std::process::Command::new(&found)
            .arg("x&echo INJECTED")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{text}");
        assert!(text.contains("got"), "{text}");
        assert!(!text.lines().any(|l| l.trim() == "INJECTED"), "{text}");

        // A `<name>.exe` anywhere keeps the name as it is: what starts today starts the same.
        std::fs::write(b.join(format!("{name}.exe")), b"").unwrap();
        assert_eq!(
            program_path(&name, Some(path.as_os_str())),
            PathBuf::from(&name)
        );

        // Names std already handles, and names found nowhere, are unchanged.
        for n in [
            "",
            "npx.cmd",
            r"C:\tools\npx",
            "tools/npx",
            "c:npx",
            "definitely-not-installed-xyz",
        ] {
            assert_eq!(
                program_path(n, Some(path.as_os_str())),
                PathBuf::from(n),
                "{n}"
            );
        }
        // The file a confinement opens the folder of (`crate::program_file`): the `.exe` where one is, else the shim; nothing for a name
        // with a path, an extension or found nowhere.
        assert_eq!(
            crate::program_file(&name, Some(path.as_os_str())),
            Some(b.join(format!("{name}.exe")))
        );
        std::fs::remove_file(b.join(format!("{name}.exe"))).unwrap();
        assert_eq!(
            crate::program_file(&name, Some(path.as_os_str())),
            Some(a.join(format!("{name}.cmd")))
        );
        for n in [
            "",
            "npx.cmd",
            r"C:\tools\npx",
            "definitely-not-installed-xyz",
        ] {
            assert_eq!(crate::program_file(n, Some(path.as_os_str())), None, "{n}");
        }
        // A relative PATH entry (a current folder) is never searched.
        let dirs = search_dirs(Some(std::ffi::OsStr::new(r"relative;.;C:\abs")));
        assert!(dirs.iter().all(|d| d.is_absolute()), "{dirs:?}");
        assert_eq!(dirs[0], PathBuf::from(r"C:\abs"));
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// ADR-0136 on Windows: the CPU split, the order of the drives, and this machine's own figures.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod machine_tests {
    use super::*;

    #[test]
    fn busy_cpu_is_kernel_and_user_less_idle() {
        // Kernel time includes the idle time.
        assert_eq!(cpu_ticks(800, 900, 100), (200, 1000));
        assert_eq!(cpu_ticks(0, 0, 0), (0, 0));
        // A counter read out of step never goes below zero.
        assert_eq!(cpu_ticks(1000, 900, 50), (0, 950));
    }

    #[test]
    fn the_system_drive_comes_first_then_those_holding_marks_then_by_letter() {
        let v = |s: &str| format!(r"\\?\Volume{{{s}}}\");
        let drives = vec![
            (r"D:\".to_string(), v("d")),
            (r"C:\".to_string(), v("c")),
            (r"F:\".to_string(), v("f")),
            (r"E:\".to_string(), v("e")),
        ];
        let marks = [Some(v("e")), None, Some(v("c")), Some(v("e"))];
        assert_eq!(
            order_drives(&drives, r"C:\", &marks),
            vec![
                (r"C:\".to_string(), vec![2]),
                (r"E:\".to_string(), vec![0, 3]),
                (r"D:\".to_string(), vec![]),
                (r"F:\".to_string(), vec![]),
            ]
        );
        // The system drive's letter is compared without case; at most 8 drives.
        let many: Vec<(String, String)> = (b'C'..=b'L')
            .map(|c| (format!(r"{}:\", c as char), v(&(c as char).to_string())))
            .collect();
        let ordered = order_drives(&many, r"c:\", &[]);
        assert_eq!(ordered.len(), 8);
        assert_eq!(ordered[0].0, r"C:\");
    }

    #[test]
    fn this_machine_reports_its_figures() {
        let m = machine_stats().unwrap();
        assert!(
            m.cpu_count >= 1 && m.cpu_total_ticks >= m.cpu_busy_ticks && m.memory_total_bytes > 0
        );
        assert!(m.memory_available_bytes <= m.memory_total_bytes);
        let here = std::env::temp_dir();
        let d = disks(&[here.as_path(), Path::new(r"Z:\no\such\place")]).unwrap();
        assert!(!d.is_empty() && d.iter().all(|x| x.total_bytes >= x.free_bytes));
        assert!(d.len() <= 8);
        // The temp folder is on one of them; a mark on no drive is on none.
        assert_eq!(d.iter().filter(|x| x.holds.contains(&0)).count(), 1);
        assert!(d.iter().all(|x| !x.holds.contains(&1)));
        // The system drive first.
        let system = format!(
            r"{}\",
            std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
        );
        assert!(d[0].mount.eq_ignore_ascii_case(&system), "{d:?}");
    }
}

/// M2.6 (review finding 1): who serves a pipe this process connected to, and whether a process runs as this user.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod server_identity_tests {
    #[test]
    fn a_pipe_names_its_server_and_that_server_is_this_user() {
        let dir = std::env::temp_dir().join(format!("agora-srv-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.sock");
        let listener = crate::local_listen(&path).unwrap();
        let client = crate::local_connect(&path).unwrap();
        let _served = listener.accept().unwrap();
        let server = client.server().unwrap();
        assert_eq!(server.pid, std::process::id());
        assert!(server.same_user);
    }

    #[test]
    fn the_system_process_is_not_this_user() {
        assert!(crate::winconfine::process_runs_as_this_user(
            std::process::id()
        ));
        // The System process (pid 4) runs as SYSTEM; its token cannot be read here, which counts as another user.
        assert!(!crate::winconfine::process_runs_as_this_user(4));
        // No such process.
        assert!(!crate::winconfine::process_runs_as_this_user(0xFFFF_FFF0));
    }
}

/// Standard base64 (RFC 4648, with padding), for PowerShell's `-EncodedCommand`. Here rather than a crate: this is its one use.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            out.push(if i <= chunk.len() {
                char::from(ALPHABET[((n >> shift) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

/// See [`crate::StatusLineShell::chain_command`]: PowerShell reads a `-Command` argument's quoting again, so the script goes as
/// `-EncodedCommand` (its UTF-16LE bytes in base64), which PowerShell runs exactly as written.
pub(crate) fn status_line_powershell(exe: &Path, script: &str) -> std::process::Command {
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut cmd = std::process::Command::new(exe);
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-EncodedCommand",
        &base64(&utf16),
    ]);
    cmd
}

/// See [`crate::hook_shell`]: whether Codex 0.174.0 would find PowerShell for its hooks (`shell_detect.rs`): `pwsh` on `PATH` or
/// `C:\Program Files\PowerShell\7\pwsh.exe`, then `powershell` on `PATH` or `C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe`
/// (its literal fallbacks, kept as written).
pub(crate) fn hook_powershell_found() -> bool {
    let on_path = |program: &str| {
        std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path)
                .filter(|dir| dir.is_absolute())
                .any(|dir| dir.join(program).is_file())
        })
    };
    on_path("pwsh.exe")
        || Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe").is_file()
        || on_path("powershell.exe")
        || Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe").is_file()
}

/// See [`crate::status_line_shell`]: as a tool that prefers Git Bash finds it. The override, when set, must be an absolute path to a
/// `bash` or `sh` program that is there, or the tool's choice is not known (`None`). Else Git for Windows in its standard folders or
/// beside the `git.exe` on `PATH`; else `pwsh` (on `PATH`, then its usual folders), then Windows PowerShell.
pub(crate) fn status_line_shell(
    bash_override: Option<&std::ffi::OsStr>,
) -> Option<crate::StatusLineShell> {
    use crate::StatusLineShell;
    if let Some(value) = bash_override.filter(|v| !v.is_empty()) {
        let path = Path::new(value);
        let bash_name = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            ["bash.exe", "sh.exe", "bash", "sh"]
                .iter()
                .any(|known| n.eq_ignore_ascii_case(known))
        });
        return (path.is_absolute() && bash_name && path.is_file())
            .then(|| StatusLineShell::GitBash(path.to_path_buf()));
    }
    let standard_bash = [
        r"C:\Program Files\Git\bin\bash.exe",
        r"C:\Program Files (x86)\Git\bin\bash.exe",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.is_file());
    let bash = standard_bash.or_else(|| {
        let path = std::env::var_os("PATH")?;
        let git = path_candidates(&path, "git.exe").find(|p| p.is_file())?;
        let p = git.parent()?.parent()?.join(r"bin\bash.exe");
        p.is_file().then_some(p)
    });
    if let Some(bash) = bash {
        return Some(StatusLineShell::GitBash(bash));
    }
    find_powershell().map(StatusLineShell::PowerShell)
}

fn path_candidates<'a>(
    path: &'a std::ffi::OsStr,
    program: &'static str,
) -> impl Iterator<Item = PathBuf> + 'a {
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(move |dir| dir.join(program))
}

pub(crate) fn find_powershell() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let usual = [
        ("ProgramFiles", r"PowerShell\7\pwsh.exe"),
        ("LOCALAPPDATA", r"Microsoft\WindowsApps\pwsh.exe"),
        ("USERPROFILE", r".dotnet\tools\pwsh.exe"),
    ]
    .into_iter()
    .filter_map(|(var, rel)| Some(PathBuf::from(std::env::var_os(var)?).join(rel)))
    .filter(|p| p.is_absolute());
    choose_powershell(
        path_candidates(&path, "pwsh.exe").chain(usual),
        || Some(system_dir()?.join(r"WindowsPowerShell\v1.0\powershell.exe")),
        Path::is_file,
    )
}

fn choose_powershell(
    mut modern: impl Iterator<Item = PathBuf>,
    windows_powershell: impl FnOnce() -> Option<PathBuf>,
    is_file: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    modern
        .find(|p| is_file(p))
        .or_else(|| windows_powershell().filter(|p| is_file(p)))
}

pub(crate) fn interactive_powershell(
    confined: bool,
    find: impl FnOnce() -> Option<PathBuf>,
) -> Option<Vec<String>> {
    if confined {
        return None;
    }
    Some(vec![find()?.to_str()?.to_owned(), "-NoLogo".into()])
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod status_line_tests {
    use super::*;

    #[test]
    fn interactive_shell_prefers_pwsh_then_windows_powershell() {
        let modern = PathBuf::from(r"C:\Tools\pwsh.exe");
        let legacy = PathBuf::from(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        let launch = |found: &[&Path]| {
            interactive_powershell(false, || {
                choose_powershell(
                    [modern.clone()].into_iter(),
                    || Some(legacy.clone()),
                    |p| found.contains(&p),
                )
            })
        };
        assert_eq!(
            launch(&[&modern, &legacy]),
            Some(vec![modern.to_str().unwrap().into(), "-NoLogo".into()])
        );
        assert_eq!(
            launch(&[&legacy]),
            Some(vec![legacy.to_str().unwrap().into(), "-NoLogo".into()])
        );
        assert_eq!(launch(&[]), None);
        assert_eq!(
            interactive_powershell(true, || panic!("a confined Shell must keep ComSpec")),
            None
        );
    }

    /// RFC 4648's own vectors, and PowerShell's UTF-16LE form of a script.
    #[test]
    fn base64_matches_the_rfc_vectors() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), coded, "{plain}");
        }
        // PowerShell's own form: UTF-16LE, not UTF-8. The second vector is .NET's
        // `[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes(...))` of a non-ASCII script.
        for (script, coded) in [
            ("echo", "ZQBjAGgAbwA="),
            ("ç; $x 'ş'", "5wA7ACAAJAB4ACAAJwBfAScA"),
        ] {
            let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
            assert_eq!(base64(&utf16), coded, "{script}");
        }
    }

    /// An override that is not an absolute path to a bash or sh program that exists leaves the tool's choice unknown.
    #[test]
    fn a_bash_override_must_name_a_real_bash() {
        let dir = std::env::temp_dir().join(format!("agora-sl-shell {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bash = dir.join("bash.exe");
        let other = dir.join("cmd.exe");
        std::fs::write(&bash, b"MZ").unwrap();
        std::fs::write(&other, b"MZ").unwrap();
        assert_eq!(
            status_line_shell(Some(bash.as_os_str())),
            Some(crate::StatusLineShell::GitBash(bash.clone()))
        );
        let missing = dir.join("sh.exe");
        for bad in [
            other.as_os_str(),
            std::ffi::OsStr::new(r"bin\bash.exe"),
            missing.as_os_str(),
        ] {
            assert_eq!(status_line_shell(Some(bad)), None, "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The person's script reaches PowerShell unchanged: quotes, `$`, `;` and a line break, decoded back by PowerShell itself.
    #[test]
    fn a_chained_script_reaches_powershell_as_written() {
        let Some(crate::StatusLineShell::PowerShell(exe)) = status_line_shell(None)
            .filter(|s| matches!(s, crate::StatusLineShell::PowerShell(_)))
            .or_else(|| {
                let p = system_dir()?.join(r"WindowsPowerShell\v1.0\powershell.exe");
                p.is_file().then_some(crate::StatusLineShell::PowerShell(p))
            })
        else {
            return;
        };
        let script = "$x = 'it''s \"quoted\"; $y'\nWrite-Output $x";
        let out = status_line_powershell(&exe, script).output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "it's \"quoted\"; $y"
        );
    }
}

/// ADR-0133 decision 4: the system folder (`C:\\Windows\\System32`), as the system says it.
pub(crate) fn system_dir() -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = [0u16; 260];
    // SAFETY: the buffer and its length in u16 units are passed as the API asks; it writes at most that many and returns the count.
    let n = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            buf.as_mut_ptr(),
            buf.len() as u32,
        )
    } as usize;
    (n > 0 && n < buf.len())
        .then(|| std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}

/// M2.6: the stop request a detached process hears on Windows (`terminate_process` sets its stop event), as `SIGTERM` on Unix.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod stop_request_tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// F518611: a file another handle has open is told apart from one nobody has open and from one that is not there.
    #[test]
    fn a_file_another_handle_has_open_is_held_open_elsewhere() {
        let path = std::env::temp_dir().join(format!("agora-held-{}.db", std::process::id()));
        std::fs::write(&path, b"x").unwrap();
        assert!(!super::held_open_elsewhere(&path).unwrap());
        // Rust's own open shares deleting: a rename still works, so it does not count.
        let shared = std::fs::File::open(&path).unwrap();
        assert!(!super::held_open_elsewhere(&path).unwrap());
        drop(shared);
        // SQLite's shares reading and writing only: a rename is refused while it is open.
        let sqlite_like = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0x1 | 0x2)
                .open(&path)
                .unwrap()
        };
        assert!(super::held_open_elsewhere(&path).unwrap());
        drop(sqlite_like);
        assert!(!super::held_open_elsewhere(&path).unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(!super::held_open_elsewhere(&path).unwrap());
        assert!(!super::held_open_elsewhere(&path.join("x")).unwrap());
    }

    /// t-13371: the node asks to hear the end of the session first, and a child it starts afterwards (an agent, the holder) does not
    /// inherit that: it starts at the default level. The child is this test binary again, which only prints its own level.
    #[test]
    fn a_process_that_hears_the_session_end_first_does_not_pass_it_to_its_children() {
        if std::env::var_os("AGORA_TEST_PRINT_SHUTDOWN_LEVEL").is_some() {
            println!("level={:#x}", super::shutdown_level());
            return;
        }
        assert_eq!(super::shutdown_level(), 0x280, "the default before");
        super::hear_session_end_first().unwrap();
        assert_eq!(super::shutdown_level(), super::SESSION_END_FIRST_LEVEL);
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::stop_request_tests::a_process_that_hears_the_session_end_first_does_not_pass_it_to_its_children",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("AGORA_TEST_PRINT_SHUTDOWN_LEVEL", "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("level=0x280"), "{text}");
        // The supervisor's: ended last, after the node it holds in its job.
        super::end_with_session_last().unwrap();
        assert_eq!(super::shutdown_level(), super::SESSION_END_LAST_LEVEL);
    }

    const ROLE: &str = "AGORA_STOP_REQUEST_TEST_ROLE";

    /// Not a test: run by the test below in a fresh process. Catches stop requests, says so, and ends with code 7 once one came.
    #[test]
    fn stop_request_helper() {
        if std::env::var(ROLE).is_err() {
            return;
        }
        crate::catch_stop_requests().unwrap();
        println!("CATCHING");
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end {
            if crate::stop_requested() {
                std::process::exit(7);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::process::exit(1);
    }

    #[test]
    fn a_process_that_catches_stop_requests_is_asked_not_killed() {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::stop_request_tests::stop_request_helper",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(ROLE, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        while !line.contains("CATCHING") {
            line.clear();
            assert!(out.read_line(&mut line).unwrap() > 0, "the helper ended");
        }
        crate::terminate_process(child.id()).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            assert!(Instant::now() < end, "the request was not heard");
            std::thread::sleep(Duration::from_millis(20));
        };
        // 7: it heard the request and ended by itself (TerminateProcess would have given 1).
        assert_eq!(status.code(), Some(7));
    }

    const KEY_ROLE: &str = "AGORA_TEST_KEY_HELPER";

    /// A process alone in a console of its own, as [`a_console_key_is_a_stop_request`] starts it, that sends that console the keys.
    #[test]
    fn console_key_helper() {
        use windows_sys::Win32::System::Console::{
            GenerateConsoleCtrlEvent, SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_C_EVENT,
        };
        let Ok(role) = std::env::var(KEY_ROLE) else {
            return;
        };
        // A starter that had Ctrl-C turned off (a detached one) hands that on.
        // SAFETY: plain call; this process takes Ctrl-C again.
        unsafe { SetConsoleCtrlHandler(None, 0) };
        let once = role.ends_with("once");
        if once {
            crate::catch_stop_requests_once().unwrap();
        } else {
            crate::catch_stop_requests().unwrap();
        }
        let key = || {
            let kind = if role.starts_with("break") {
                CTRL_BREAK_EVENT
            } else {
                CTRL_C_EVENT
            };
            // SAFETY: plain call; group 0 is every process of this console: this one alone.
            assert_ne!(unsafe { GenerateConsoleCtrlEvent(kind, 0) }, 0);
        };
        assert!(!crate::stop_requested());
        key();
        let end = Instant::now() + Duration::from_secs(10);
        while !crate::stop_requested() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(crate::stop_requested(), "the key was not heard");
        // The same press again (a held key, or the one the supervisor passed on) changes nothing.
        key();
        std::thread::sleep(Duration::from_millis(300));
        println!("ASKED");
        std::thread::sleep(Duration::from_millis(1000));
        key();
        std::thread::sleep(Duration::from_secs(5));
        std::process::exit(7);
    }

    /// t-19321: Ctrl-C and Ctrl-Break are a stop request the process ends cleanly on. A second press ends a process that stops on the first
    /// one at once, as Windows ends it without a handler; a supervisor goes on passing them on.
    #[test]
    fn a_console_key_is_a_stop_request() {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        const BY_KEY: u32 = 0xC000_013A;
        let helpers = ["c-once", "break-once", "c-each"].map(|role| {
            let child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "windows::stop_request_tests::console_key_helper",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(KEY_ROLE, role)
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            (role, child)
        });
        for (role, child) in helpers {
            let out = child.wait_with_output().unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            let wrong = String::from_utf8_lossy(&out.stderr);
            assert!(said.contains("ASKED"), "{role}: {said} {wrong}");
            let expected = if role.ends_with("once") {
                BY_KEY as i32
            } else {
                7
            };
            assert_eq!(out.status.code(), Some(expected), "{role}: {wrong}");
        }
    }
}

/// A UDP socket bound to `addr` that carries IPv6 only (`IPV6_V6ONLY` set before the bind; Windows' default, set anyway so it never
/// depends on one), so a port an IPv4 socket of this process already holds can be bound for IPv6 too (M7.5 step 3, the IPv6
/// discovery socket beside the IPv4 one). Made the way the standard library makes its own sockets (overlapped, not inherited by child
/// processes) and handed over as a standard `UdpSocket`.
pub(crate) fn bind_udp_v6only(addr: std::net::SocketAddrV6) -> io::Result<std::net::UdpSocket> {
    use std::os::windows::io::FromRawSocket;
    use windows_sys::Win32::Networking::WinSock::{
        bind, closesocket, setsockopt, WSAGetLastError, WSASocketW, AF_INET6, IN6_ADDR, IN6_ADDR_0,
        INVALID_SOCKET, IPPROTO_IPV6, IPPROTO_UDP, IPV6_V6ONLY, SOCKADDR, SOCKADDR_IN6,
        SOCKADDR_IN6_0, SOCK_DGRAM, WSA_FLAG_NO_HANDLE_INHERIT, WSA_FLAG_OVERLAPPED,
    };
    winsock_started()?;
    let last = || io::Error::from_raw_os_error(unsafe { WSAGetLastError() });
    // SAFETY: no protocol info is passed; the flags are the ones the standard library uses for its own sockets.
    let s = unsafe {
        WSASocketW(
            i32::from(AF_INET6),
            SOCK_DGRAM,
            IPPROTO_UDP,
            null(),
            0,
            WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT,
        )
    };
    if s == INVALID_SOCKET {
        return Err(last());
    }
    // From here the socket is closed on every error path.
    let fail = |e: io::Error| {
        // SAFETY: `s` is a socket this function made and has not handed out.
        unsafe { closesocket(s) };
        Err(e)
    };
    let on: i32 = 1;
    // SAFETY: an int option of the size given, on the socket just made.
    if unsafe {
        setsockopt(
            s,
            IPPROTO_IPV6,
            IPV6_V6ONLY,
            (&on as *const i32).cast(),
            std::mem::size_of::<i32>() as i32,
        )
    } != 0
    {
        return fail(last());
    }
    let sa = SOCKADDR_IN6 {
        sin6_family: AF_INET6,
        sin6_port: addr.port().to_be(),
        sin6_flowinfo: addr.flowinfo(),
        sin6_addr: IN6_ADDR {
            u: IN6_ADDR_0 {
                Byte: addr.ip().octets(),
            },
        },
        Anonymous: SOCKADDR_IN6_0 {
            sin6_scope_id: addr.scope_id(),
        },
    };
    // SAFETY: a SOCKADDR_IN6 of the length given, alive for the call.
    if unsafe {
        bind(
            s,
            (&sa as *const SOCKADDR_IN6).cast::<SOCKADDR>(),
            std::mem::size_of::<SOCKADDR_IN6>() as i32,
        )
    } != 0
    {
        return fail(last());
    }
    // SAFETY: a valid, bound socket this function owns; the `UdpSocket` takes it over and closes it when dropped.
    Ok(unsafe { std::net::UdpSocket::from_raw_socket(s as u64) })
}

/// See `crate::send_refused_by_privacy`: `WSAEACCES` (10013, the firewall or a policy refused it). `WSAEHOSTUNREACH` (10065) and
/// `WSAENETUNREACH` (10051) are routing errors on Windows (an interface that is down or has no route), not a refusal, as in
/// `crate::connect_refused_by_system`.
pub(crate) fn send_refused_by_privacy(e: &std::io::Error) -> bool {
    e.raw_os_error() == Some(10013)
}

#[cfg(test)]
mod refused_tests {
    /// Review of b3580ada9: `WSAEACCES` (10013, a firewall or policy) is the system's refusal of a dial; `WSAEHOSTUNREACH` (10065) is
    /// what a machine that is off answers, and `WSAECONNREFUSED` (10061) a hub that is not listening.
    #[test]
    fn a_dial_the_system_refused_is_told_apart_from_a_hub_that_is_not_there() {
        let raw = std::io::Error::from_raw_os_error;
        assert!(crate::connect_refused_by_system(&raw(10013)));
        assert!(!crate::connect_refused_by_system(&raw(10065)));
        assert!(!crate::connect_refused_by_system(&raw(10061)));
    }

    /// A discovery send: only `WSAEACCES` (10013) is the system refusing it; `WSAEHOSTUNREACH` (10065) and `WSAENETUNREACH` (10051) are
    /// routing errors (a down or routeless interface), which discovery must not tell as "the system refused your search".
    #[test]
    fn a_send_the_system_refused_is_told_apart_from_a_routing_error() {
        let raw = std::io::Error::from_raw_os_error;
        assert!(crate::send_refused_by_privacy(&raw(10013)));
        assert!(!crate::send_refused_by_privacy(&raw(10065)));
        assert!(!crate::send_refused_by_privacy(&raw(10051)));
    }
}

/// See `crate::firewall_reach`: Windows Firewall's stored rules (the local store and the group-policy one) and the three profiles'
/// switches, read from the registry (no administrator needed), weighed for `program` on `ports`.
pub(crate) fn firewall_reach(
    program: &Path,
    ports: &[(u8, u16)],
) -> io::Result<crate::firewall::Reach> {
    use crate::firewall::{normalize_path, parse_rule, reach, ProfileState};
    const POLICY: &str =
        r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
    // A group policy's own store and switches, where a policy set them.
    const GPO: &str = r"SOFTWARE\Policies\Microsoft\WindowsFirewall";
    let parse = |texts: Vec<String>| {
        texts
            .iter()
            .filter_map(|t| parse_rule(t))
            .collect::<Vec<_>>()
    };
    // The local store must be readable; the group-policy store exists only where a policy set rules.
    let local = parse(registry_strings(&format!(r"{POLICY}\FirewallRules"))?);
    let policy = parse(registry_strings(&format!(r"{GPO}\FirewallRules")).unwrap_or_default());
    // A switch a policy sets wins over the local one; one set by neither keeps Windows' default. The local store names the private
    // profile `StandardProfile`, a policy `PrivateProfile`.
    let state = |local: &str, gpo: &str| {
        let (local, gpo) = (format!(r"{POLICY}\{local}"), format!(r"{GPO}\{gpo}"));
        let dword =
            |value: &str| registry_dword(&gpo, value).or_else(|| registry_dword(&local, value));
        ProfileState {
            on: dword("EnableFirewall").is_none_or(|v| v != 0),
            no_exceptions: dword("DoNotAllowExceptions").is_some_and(|v| v != 0),
            default_allow: dword("DefaultInboundAction") == Some(0),
            local_rules: registry_dword(&gpo, "AllowLocalPolicyMerge").is_none_or(|v| v != 0),
        }
    };
    let profiles = [
        state("DomainProfile", "DomainProfile"),
        state("StandardProfile", "PrivateProfile"),
        state("PublicProfile", "PublicProfile"),
    ];
    let env = |name: &str| std::env::var(name).ok();
    let program = normalize_path(&program.to_string_lossy(), &env);
    Ok(reach(&local, &policy, profiles, &program, ports, &env))
}

/// The string values of `HKEY_LOCAL_MACHINE\<subkey>` (64-bit view), whatever their names.
fn registry_strings(subkey: &str) -> io::Result<Vec<String>> {
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        KEY_WOW64_64KEY, REG_SZ,
    };
    let name = wide(subkey);
    let mut key: HKEY = null_mut();
    // SAFETY: a NUL-terminated name and an out pointer.
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            name.as_ptr(),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(rc as i32));
    }
    let mut out = Vec::new();
    let mut value_name = vec![0u16; 1024];
    let mut data: Vec<u8> = vec![0; 8192];
    let mut index = 0u32;
    let result = loop {
        let mut name_len = value_name.len() as u32;
        let mut data_len = data.len() as u32;
        let mut kind = 0u32;
        // SAFETY: both buffers are writable for the lengths given; the key is open.
        let rc = unsafe {
            RegEnumValueW(
                key,
                index,
                value_name.as_mut_ptr(),
                &mut name_len,
                null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut data_len,
            )
        };
        if rc == ERROR_NO_MORE_ITEMS {
            break Ok(out);
        }
        if rc == ERROR_MORE_DATA {
            // A longer name or value: grow and ask for the same index again (bounded: a rule string is a few KiB).
            if data.len() >= 1 << 20 || value_name.len() >= 1 << 15 {
                index += 1;
                continue;
            }
            data.resize((data_len as usize).max(data.len() * 2), 0);
            value_name.resize(value_name.len() * 2, 0);
            continue;
        }
        if rc != ERROR_SUCCESS {
            break Err(io::Error::from_raw_os_error(rc as i32));
        }
        if kind == REG_SZ {
            let units: Vec<u16> = data[..data_len as usize]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .take_while(|&u| u != 0)
                .collect();
            out.push(String::from_utf16_lossy(&units));
        }
        index += 1;
    };
    // SAFETY: opened above, closed once.
    unsafe { RegCloseKey(key) };
    result
}

/// A DWORD value of `HKEY_LOCAL_MACHINE\<subkey>` (64-bit view), or `None` when it or the key is not there.
fn registry_dword(subkey: &str, value: &str) -> Option<u32> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        KEY_WOW64_64KEY, REG_DWORD,
    };
    let name = wide(subkey);
    let mut key: HKEY = null_mut();
    // SAFETY: a NUL-terminated name and an out pointer.
    if unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            name.as_ptr(),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut key,
        )
    } != ERROR_SUCCESS
    {
        return None;
    }
    let value = wide(value);
    let (mut kind, mut data, mut len) = (0u32, 0u32, 4u32);
    // SAFETY: `data` is 4 writable bytes, `len` says so; the key is open.
    let rc = unsafe {
        RegQueryValueExW(
            key,
            value.as_ptr(),
            null(),
            &mut kind,
            (&mut data as *mut u32).cast(),
            &mut len,
        )
    };
    // SAFETY: opened above, closed once.
    unsafe { RegCloseKey(key) };
    (rc == ERROR_SUCCESS && kind == REG_DWORD && len == 4).then_some(data)
}

/// ADR-0048 Amendment F: the desktop app's program, from its per-user install (`local` is `%LOCALAPPDATA%`: `Agora`), then from one for
/// every user (`program_files` is `%ProgramFiles%`: `Agora`). The installer names the program for the app (`Agora.exe`) or for its package
/// (`agora-desktop.exe`). Not `%LOCALAPPDATA%\Programs\Agora`: that is where install.ps1 puts the command-line program, whose `agora.exe`
/// is `Agora.exe` on a disk that ignores case. A program is the app only when it has a version resource, as the app's installer writes
/// and the command-line program does not, so the command-line program is never started as the app.
pub(crate) fn find_desktop_app(
    local: Option<PathBuf>,
    program_files: Option<PathBuf>,
) -> Option<PathBuf> {
    desktop_app_candidates(local, program_files)
        .into_iter()
        .find(|p| p.is_file() && has_version_resource(p))
}

/// Whether a program has a version resource (a `VS_FIXEDFILEINFO` with the structure's own signature), as the desktop app's installer
/// writes one and the command-line program has none.
fn has_version_resource(app: &Path) -> bool {
    fixed_file_info(app).is_some_and(|info| info.dwSignature == 0xFEEF_04BD)
}

fn desktop_app_candidates(local: Option<PathBuf>, program_files: Option<PathBuf>) -> Vec<PathBuf> {
    let folders = local
        .iter()
        .map(|l| l.join("Agora"))
        .chain(program_files.iter().map(|p| p.join("Agora")))
        .filter(|d| d.is_absolute());
    folders
        .flat_map(|d| [d.join("Agora.exe"), d.join("agora-desktop.exe")])
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod desktop_app_tests {
    use super::{desktop_app_candidates, find_desktop_app};
    use std::path::PathBuf;

    #[test]
    fn the_per_user_install_comes_before_the_one_for_every_user() {
        let local = PathBuf::from(r"C:\Users\u\AppData\Local");
        let all = PathBuf::from(r"C:\Program Files");
        assert_eq!(
            desktop_app_candidates(Some(local.clone()), Some(all.clone())),
            vec![
                local.join(r"Agora\Agora.exe"),
                local.join(r"Agora\agora-desktop.exe"),
                all.join(r"Agora\Agora.exe"),
                all.join(r"Agora\agora-desktop.exe"),
            ]
        );
        // A relative folder from the environment is never searched.
        assert!(desktop_app_candidates(Some(PathBuf::from("rel")), None).is_empty());
    }

    #[test]
    fn an_installed_program_is_found() {
        let local = std::env::temp_dir().join(format!("agora-desktop-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&local);
        assert_eq!(find_desktop_app(Some(local.clone()), None), None);
        std::fs::create_dir_all(local.join("Agora")).unwrap();
        // A program with a version resource, as the app's installer writes (any system program has one).
        let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
        std::fs::copy(
            system.join(r"System32\whoami.exe"),
            local.join(r"Agora\agora-desktop.exe"),
        )
        .unwrap();
        assert_eq!(
            find_desktop_app(Some(local.clone()), None),
            Some(local.join(r"Agora\agora-desktop.exe"))
        );
        let _ = std::fs::remove_dir_all(&local);
    }

    /// The command-line program that install.ps1 puts in `%LOCALAPPDATA%\Programs\agora` is `Programs\Agora\Agora.exe` on a disk that
    /// ignores case, and a program with no version resource (as that one has none) is never taken for the app, wherever it is.
    #[test]
    fn the_command_line_program_is_not_taken_for_the_app() {
        let base = std::env::temp_dir().join(format!("agora-desktop-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (local, all) = (base.join("local"), base.join("all"));
        let me = std::env::current_exe().unwrap();
        assert!(
            !super::has_version_resource(&me),
            "this test program has no version resource"
        );
        std::fs::create_dir_all(local.join(r"Programs\agora")).unwrap();
        std::fs::copy(&me, local.join(r"Programs\agora\agora.exe")).unwrap();
        assert_eq!(find_desktop_app(Some(local.clone()), None), None);
        std::fs::create_dir_all(all.join("Agora")).unwrap();
        std::fs::copy(&me, all.join(r"Agora\Agora.exe")).unwrap();
        assert_eq!(
            find_desktop_app(Some(local.clone()), Some(all.clone())),
            None
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// t-4396 on Windows: the installed desktop app's version, from its program's version resource. The product version in its
/// `VS_FIXEDFILEINFO` ([`crate::fixed_file_version`] says which ones count) is what Tauri writes from the release's `X.Y.Z`. Nothing on
/// any doubt (no resource, a resource over 1 MiB, a short or misplaced block), and `agora update` then words its link as before.
pub(crate) fn desktop_app_version(app: &Path) -> Option<String> {
    let info = fixed_file_info(app)?;
    crate::fixed_file_version(
        info.dwSignature,
        info.dwProductVersionMS,
        info.dwProductVersionLS,
    )
}

/// A program's `VS_FIXEDFILEINFO`, from its version resource; `None` when it has none, or on any doubt (a resource over 1 MiB, a short
/// or misplaced block).
fn fixed_file_info(
    app: &Path,
) -> Option<windows_sys::Win32::Storage::FileSystem::VS_FIXEDFILEINFO> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };
    let name: Vec<u16> = app
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut ignored = 0u32;
    // SAFETY: a NUL-terminated path, and an out parameter that lives for the call.
    let size = unsafe { GetFileVersionInfoSizeW(name.as_ptr(), &mut ignored) };
    if size == 0 || size > 1 << 20 {
        return None;
    }
    let mut block = vec![0u8; size as usize];
    // SAFETY: `block` holds `size` bytes, as the call is told.
    if unsafe { GetFileVersionInfoW(name.as_ptr(), 0, size, block.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let root = wide("\\");
    let mut at: *mut std::ffi::c_void = std::ptr::null_mut();
    let mut len = 0u32;
    // SAFETY: `block` is the resource the call above filled; `at` and `len` live for the call.
    if unsafe { VerQueryValueW(block.as_ptr().cast(), root.as_ptr(), &mut at, &mut len) } == 0 {
        return None;
    }
    // The structure must lie whole inside `block`, where VerQueryValueW points.
    let start = (at as usize).checked_sub(block.as_ptr() as usize)?;
    let wanted = std::mem::size_of::<VS_FIXEDFILEINFO>();
    if at.is_null() || (len as usize) < wanted || start.checked_add(wanted)? > block.len() {
        return None;
    }
    // SAFETY: `wanted` bytes at `start` lie inside `block` (checked just above); read unaligned, as the block gives no alignment.
    let info: VS_FIXEDFILEINFO =
        unsafe { std::ptr::read_unaligned(block.as_ptr().add(start).cast()) };
    Some(info)
}

#[cfg(test)]
mod desktop_app_version_tests {
    /// On a machine with the desktop app installed (WHITE, by hand): `AGORA_DESKTOP_EXE` names its program, else the NSIS
    /// installer's place for this user; `AGORA_DESKTOP_VERSION` is the version it must read, else this crate's (`cargo test -p agora-platform
    /// desktop_app_version -- --ignored`).
    #[test]
    #[ignore = "needs the installed desktop app"]
    fn the_installed_desktop_app_says_its_version() {
        let exe = std::env::var_os("AGORA_DESKTOP_EXE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
                    .join(r"Agora\agora-desktop.exe")
            });
        // By default the version of this checkout, which a machine on the release it was built from has installed.
        let want = std::env::var("AGORA_DESKTOP_VERSION")
            .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string());
        assert_eq!(
            super::desktop_app_version(&exe).as_deref(),
            Some(want.as_str()),
            "{}",
            exe.display()
        );
    }

    /// A program with no version resource (this test's own) gives nothing.
    #[test]
    fn a_program_without_a_version_resource_says_none() {
        let me = std::env::current_exe().unwrap_or_default();
        assert_eq!(super::desktop_app_version(&me), None);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod beneath_tests {
    use std::io::Read;
    use std::path::{Path, PathBuf};

    use crate::{link_dir, open_read_beneath_no_follow, open_read_no_follow};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agora-beneath-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn text(mut f: std::fs::File) -> String {
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        s
    }

    /// The file beneath the folder is read; a junction at any folder of `rel` is refused, where [`open_read_no_follow`] on the joined
    /// path goes through it; so is the file as a symbolic link (when this account may make one), and a name naming a stream.
    #[test]
    fn a_junction_at_any_folder_beneath_the_folder_is_refused() {
        let base = temp("walk");
        let (dir, outside) = (base.join("kept"), base.join("outside"));
        for at in [&dir, &outside] {
            std::fs::create_dir_all(at.join("a").join("b")).unwrap();
        }
        std::fs::write(dir.join(r"a\b\f"), "inside").unwrap();
        std::fs::write(outside.join(r"a\b\f"), "outside").unwrap();
        assert_eq!(
            text(open_read_beneath_no_follow(&dir, Path::new("a/b/f")).unwrap()),
            "inside"
        );

        // The first folder, then the second, swapped for a junction to the same tree outside.
        for swapped in ["a", r"a\b"] {
            let real = dir.join(format!("{swapped}.real"));
            std::fs::rename(dir.join(swapped), &real).unwrap();
            link_dir(&outside.join(swapped), &dir.join(swapped)).unwrap();
            assert_eq!(
                text(open_read_no_follow(&dir.join(r"a\b\f")).unwrap()),
                "outside",
                "a no-follow open of the joined path goes through {swapped}"
            );
            assert!(
                open_read_beneath_no_follow(&dir, Path::new("a/b/f")).is_err(),
                "{swapped} is a junction"
            );
            std::fs::remove_dir(dir.join(swapped)).unwrap();
            std::fs::rename(&real, dir.join(swapped)).unwrap();
        }
        assert_eq!(
            text(open_read_beneath_no_follow(&dir, Path::new("a/b/f")).unwrap()),
            "inside"
        );
        // Names are matched as Windows matches them, whatever their case.
        assert_eq!(
            text(open_read_beneath_no_follow(&dir, Path::new("A/B/F")).unwrap()),
            "inside"
        );
        // Two walks at once (a hub serving two nodes): the held folders and the file are shared for reading.
        let (one, two) = (
            open_read_beneath_no_follow(&dir, Path::new("a/b/f")).unwrap(),
            open_read_beneath_no_follow(&dir, Path::new("a/b/f")).unwrap(),
        );
        assert_eq!((text(one), text(two)), ("inside".into(), "inside".into()));

        // The folder itself is opened as it is named: a junction to it is followed.
        let named = base.join("named");
        link_dir(&dir, &named).unwrap();
        assert_eq!(
            text(open_read_beneath_no_follow(&named, Path::new("a/b/f")).unwrap()),
            "inside"
        );
        std::fs::remove_dir(&named).unwrap();

        // A name with a stream (`f:s`) is not a plain name.
        std::fs::write(dir.join(r"a\b\f:s"), "stream").unwrap();
        assert_eq!(
            open_read_beneath_no_follow(&dir, Path::new("a/b/f:s"))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
        // Only plain names.
        for rel in [
            "",
            r"C:\Windows\win.ini",
            r"..\outside\a\b\f",
            r"a\..\a\b\f",
            r".\a\b\f",
        ] {
            assert_eq!(
                open_read_beneath_no_follow(&dir, Path::new(rel))
                    .unwrap_err()
                    .kind(),
                std::io::ErrorKind::InvalidInput,
                "{rel:?}"
            );
        }
        // A folder named as the file is not a file: it is refused rather than opened.
        assert!(open_read_beneath_no_follow(&dir, Path::new("a/b")).is_err());

        // The file itself a symbolic link (needs a privilege or developer mode; skipped without it).
        std::fs::remove_file(dir.join(r"a\b\f")).unwrap();
        match std::os::windows::fs::symlink_file(outside.join(r"a\b\f"), dir.join(r"a\b\f")) {
            Ok(()) => assert!(open_read_beneath_no_follow(&dir, Path::new("a/b/f")).is_err()),
            Err(e) => {
                eprintln!("no symbolic link made ({e}); the file-link case is not checked here")
            }
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// The folders on the way are held while the file is opened: none can be renamed until the handle is taken. Checked through the
    /// walk's own holding step: a held folder refuses a rename.
    #[test]
    fn a_held_folder_cannot_be_renamed() {
        let base = temp("held");
        std::fs::create_dir_all(base.join("a")).unwrap();
        let root = super::open_dir_held(&base).unwrap();
        let held = super::open_beneath(&root, std::ffi::OsStr::new("a"), true).unwrap();
        // A second walk holds the same folder beside the first.
        let again = super::open_beneath(&root, std::ffi::OsStr::new("a"), true).unwrap();
        assert!(std::fs::rename(base.join("a"), base.join("moved")).is_err());
        drop((held, again));
        std::fs::rename(base.join("a"), base.join("moved")).unwrap();
        drop(root);
        std::fs::remove_dir_all(&base).unwrap();
    }
}

/// The name a replaced browser launcher is set aside under: `<launcher>.aside-<pid>-<seq>`.
const ASIDE: &str = ".aside-";

static ASIDE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The end of the note's name beside the launcher ([`FileFacts`]): `<launcher>.same`.
const SAME: &str = ".same";

/// What tells whether a file is still the one that was compared, read without opening its content: which file it is, its size, when
/// it was written and when anything of it last changed. Windows sets that last time itself at every write, and a program that puts the
/// written time back does not put this one back with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct FileFacts {
    volume: u64,
    id: u128,
    len: u64,
    written: i64,
    changed: i64,
}

impl FileFacts {
    /// An error for a link, a folder, and a volume that gives no file id (FAT, some network shares).
    pub(crate) fn of(path: &Path) -> io::Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            FileBasicInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_DIRECTORY,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let file = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let (volume, id) = volume_file_id(&file)?;
        // SAFETY: an all-zero structure is a valid out-buffer.
        let mut basic: FILE_BASIC_INFO = unsafe { std::mem::zeroed() };
        // SAFETY: a live file handle with a correctly sized out-buffer.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle() as HANDLE,
                FileBasicInfo,
                (&mut basic as *mut FILE_BASIC_INFO).cast(),
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if basic.FileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Self {
            volume,
            id,
            len: file.metadata()?.len(),
            written: basic.LastWriteTime,
            changed: basic.ChangeTime,
        })
    }

    /// The same file with the same content, whatever was done to its access meanwhile.
    fn same_but_for_access(&self, other: &Self) -> bool {
        Self {
            changed: other.changed,
            ..*self
        } == *other
    }

    fn line(&self) -> String {
        format!(
            "{:x} {:x} {} {} {}\n",
            self.volume, self.id, self.len, self.written, self.changed
        )
    }
}

/// The note that `program` and `launcher`, as they are now, hold the same bytes.
fn same_note(program: &FileFacts, launcher: &FileFacts) -> String {
    format!("1\n{}{}", program.line(), launcher.line())
}

/// ADR-0196 (t-11514): puts the node's own program at `path` as the browser launcher, at each node start. A launcher holding the same
/// bytes as `program` is kept as it is, so one a program runs now is left alone. The bytes are compared, never the size and the
/// written time alone, unless the note beside the launcher says that these two files, unchanged since, were found the same: comparing
/// 55 MB twice took part of every start, and about 500 ms of the first one after a copy. No note, one that cannot be read, or
/// anything that differs from it means the whole comparison. The note stands in the launcher's own folder: who could write a false
/// one could as well put another file in the launcher's place. `was`: the launcher's facts from before the caller made that folder
/// private, which gives the launcher its access again and so moves its change time at every start.
pub(crate) fn place_browser_launcher(
    program: &Path,
    path: &Path,
    was: io::Result<FileFacts>,
) -> io::Result<()> {
    sweep_aside(path);
    let mut note = path.as_os_str().to_owned();
    note.push(SAME);
    let note = PathBuf::from(note);
    let before = FileFacts::of(program);
    let noted = matches!((&before, &was, FileFacts::of(path)), (Ok(p), Ok(l), Ok(now))
        if l.same_but_for_access(&now)
            && std::fs::read_to_string(&note).is_ok_and(|n| n == same_note(p, l)));
    if !noted && !same_bytes(program, path)? {
        copy_browser_launcher(program, path)?;
        // On the disk before the note is: after a power cut the note must not vouch for a copy that never got there.
        if let Err(e) = std::fs::File::options()
            .write(true)
            .open(path)
            .and_then(|f| f.sync_all())
        {
            // Operational log, not UI text. The launcher is in place; the next start compares it.
            crate::log_line(format_args!(
                "open-url: the launcher's copy is not noted: {e}"
            ));
            return Ok(());
        }
    }
    // Only for the program as it was before the bytes were read, and still is. A note that cannot be written costs the next start the
    // comparison, nothing else.
    if let (Ok(p), Ok(now), Ok(l)) = (before, FileFacts::of(program), FileFacts::of(path)) {
        if p == now {
            let _ = crate::write_private(&note, same_note(&p, &l).as_bytes());
        }
    }
    Ok(())
}

fn copy_browser_launcher(program: &Path, path: &Path) -> io::Result<()> {
    match crate::install_launcher(program, program, path) {
        // Only Windows' refusal to replace an image in use (access denied, or a sharing violation) sets the old one aside; any other
        // failure leaves the start without a launcher, as before. Between the rename and the new copy the name is missing for a
        // moment: a program that opens an address at that instant of a node start finds no launcher.
        Err(e)
            if path.is_file()
                && [
                    ERROR_ACCESS_DENIED,
                    windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION,
                ]
                .iter()
                .any(|&code| e.raw_os_error() == Some(code as i32)) =>
        {
            let mut aside = path.as_os_str().to_owned();
            aside.push(format!(
                "{ASIDE}{}-{}",
                std::process::id(),
                ASIDE_SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::rename(path, &aside)?;
            crate::install_launcher(program, program, path)
        }
        other => other,
    }
}

/// Removes the copies [`place_browser_launcher`] set aside beside `path`; one still running stays (its removal fails) for a later start.
fn sweep_aside(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    let prefix = format!("{name}{ASIDE}");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(&prefix))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Whether `b` is a file holding exactly the bytes of `a`; `false` where `b` is missing.
fn same_bytes(a: &Path, b: &Path) -> io::Result<bool> {
    use std::io::Read;
    let mut right = match std::fs::File::open(b) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let mut left = std::fs::File::open(a)?;
    let (l, r) = (left.metadata()?, right.metadata()?);
    if !r.is_file() || l.len() != r.len() {
        return Ok(false);
    }
    let (mut x, mut y) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = left.read(&mut x)?;
        if n == 0 {
            // The same length: the other is at its end too, unless it grew meanwhile.
            return Ok(right.read(&mut y[..1])? == 0);
        }
        if right.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod browser_launcher_tests {
    use super::{place_browser_launcher, same_bytes, FileFacts};
    use std::os::windows::fs::MetadataExt;
    use std::path::Path;

    fn created(p: &Path) -> u64 {
        std::fs::metadata(p).unwrap().creation_time()
    }

    fn set_aside(root: &Path) -> usize {
        std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("agora-browser.exe.aside-")
            })
            .count()
    }

    #[test]
    fn an_unchanged_launcher_is_kept_and_a_running_one_is_set_aside_for_a_newer_node() {
        let root = std::env::temp_dir().join(format!("agora-browser-place-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let system = Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32");
        // Two programs of different bytes stand for two versions of the node; the first one waits when it runs.
        let old = root.join("old.exe");
        std::fs::copy(system.join("ping.exe"), &old).unwrap();
        let new = root.join("new.exe");
        std::fs::copy(system.join("whoami.exe"), &new).unwrap();
        let launcher = root.join("agora-browser.exe");

        place_browser_launcher(&old, &launcher, FileFacts::of(&launcher)).unwrap();
        assert!(same_bytes(&old, &launcher).unwrap());
        let first = created(&launcher);
        std::thread::sleep(std::time::Duration::from_millis(50));
        place_browser_launcher(&old, &launcher, FileFacts::of(&launcher)).unwrap();
        assert_eq!(
            created(&launcher),
            first,
            "an unchanged launcher is not written again"
        );

        // The launcher runs (a program opening an address), and the node is updated meanwhile.
        let mut running = std::process::Command::new(&launcher)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        // Without setting it aside, Windows refuses to replace the running image.
        assert!(
            crate::install_launcher(&new, &new, &launcher).is_err(),
            "a running launcher cannot be replaced in place"
        );
        place_browser_launcher(&new, &launcher, FileFacts::of(&launcher)).unwrap();
        assert!(
            same_bytes(&new, &launcher).unwrap(),
            "the newer node's launcher is in place"
        );
        assert_eq!(set_aside(&root), 1, "the running launcher was set aside");
        assert!(running.try_wait().unwrap().is_none(), "and keeps running");

        // A later start while it still runs keeps it aside; once it has ended, the next start removes it.
        place_browser_launcher(&new, &launcher, FileFacts::of(&launcher)).unwrap();
        assert_eq!(set_aside(&root), 1);
        running.kill().unwrap();
        running.wait().unwrap();
        place_browser_launcher(&new, &launcher, FileFacts::of(&launcher)).unwrap();
        assert_eq!(
            set_aside(&root),
            0,
            "a set-aside copy no program runs is removed"
        );
        assert!(same_bytes(&new, &launcher).unwrap());
        let _ = std::fs::remove_dir_all(root);
    }

    /// The check at a node's start reads neither file while both are the ones it compared: a launcher nobody may read just then is no
    /// obstacle. Whatever changed in one of them, or in the note, brings the comparison back.
    #[test]
    fn a_launcher_found_the_same_is_not_read_again_until_something_changed() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!("agora-browser-same-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (program, bin) = (root.join("agora.exe"), root.join("bin"));
        let launcher = bin.join("agora-browser.exe");
        let note = bin.join("agora-browser.exe.same");
        std::fs::write(&program, vec![7u8; 200_000]).unwrap();
        // As a node's start does it: the folder is made private each time, which gives the launcher its access again.
        let place = || crate::BrowserLauncher::install(&root, &program);
        // Whether a start reads the launcher: with it held by a program that shares it with nobody, a reader is refused.
        let reads = || {
            let _held = std::fs::File::options()
                .read(true)
                .share_mode(0)
                .open(&launcher)
                .unwrap();
            place().is_err()
        };
        // One byte changed, with the size and the written time as they were.
        let change = |p: &Path, byte: u8| {
            use std::os::windows::fs::FileExt;
            let f = std::fs::File::options()
                .read(true)
                .write(true)
                .open(p)
                .unwrap();
            let t = f.metadata().unwrap().modified().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(30));
            f.seek_write(&[byte], 150_000).unwrap();
            f.set_modified(t).unwrap();
            assert_eq!(f.metadata().unwrap().modified().unwrap(), t);
        };

        place().unwrap();
        assert!(!reads(), "not even at the first start after the copy");
        assert!(!reads());

        change(&launcher, 8);
        assert!(reads(), "a changed launcher is compared");
        place().unwrap();
        assert!(same_bytes(&program, &launcher).unwrap(), "and replaced");
        assert!(!reads());

        change(&program, 9);
        assert!(reads(), "a changed program is compared");
        place().unwrap();
        assert!(same_bytes(&program, &launcher).unwrap());

        // Another file with the same bytes in the launcher's place, no note, a note cut short: compared, kept, and noted again.
        let copy = root.join("copy");
        std::fs::copy(&launcher, &copy).unwrap();
        std::fs::rename(&copy, &launcher).unwrap();
        assert!(reads());
        place().unwrap();
        assert!(!reads());
        std::fs::remove_file(&note).unwrap();
        assert!(reads());
        place().unwrap();
        let whole = std::fs::read(&note).unwrap();
        std::fs::write(&note, &whole[..whole.len() - 3]).unwrap();
        assert!(reads());
        place().unwrap();
        assert!(!reads());

        std::fs::remove_file(&launcher).unwrap();
        place().unwrap();
        assert!(
            same_bytes(&program, &launcher).unwrap(),
            "a missing launcher comes back"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn same_bytes_compares_every_byte() {
        let root = std::env::temp_dir().join(format!("agora-same-bytes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::write(&a, vec![7u8; 200_000]).unwrap();
        assert!(!same_bytes(&a, &b).unwrap(), "missing");
        let mut other = vec![7u8; 200_000];
        other[150_000] = 8;
        std::fs::write(&b, &other).unwrap();
        // The same size and the same time, one byte different.
        let t = std::fs::metadata(&a).unwrap().modified().unwrap();
        std::fs::File::options()
            .write(true)
            .open(&b)
            .unwrap()
            .set_modified(t)
            .unwrap();
        assert!(!same_bytes(&a, &b).unwrap());
        std::fs::write(&b, vec![7u8; 200_000]).unwrap();
        assert!(same_bytes(&a, &b).unwrap());
        std::fs::write(&b, vec![7u8; 200_001]).unwrap();
        assert!(!same_bytes(&a, &b).unwrap());
        let _ = std::fs::remove_dir_all(root);
    }
}
