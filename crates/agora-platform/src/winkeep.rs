//! ADR-0160 Amendment C (t-11636): a confined Windows agent the holder starts, so that it outlives its node.
//!
//! The node makes the agent's grants and its token from the holder's own primary token ([`crate::winconfine::Confinement::token_from`]);
//! the holder makes a kill-on-close job under a new random name ([`new_kept_job`]) and the agent's process inside it, suspended
//! ([`start_suspended`]); the node checks the suspended process through the process and job handles the holder gave it
//! ([`check_kept_start`], decision 2) before the holder resumes it on `Keep`.
//!
//! Dormant: nothing calls this yet outside its tests. It is built behind `AGORA_WINDOWS_CONFINEMENT=1`, as the rest of Windows
//! confinement is, and step 0's probe (2026-12-20) ran the same sequence on WHITE.
#![allow(dead_code)]

use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    GetHandleInformation, GetLastError, SetHandleInformation, ERROR_NO_TOKEN, HANDLE,
    HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, LUID,
};
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, LookupPrivilegeValueW,
    TokenGroups, TokenIntegrityLevel, TokenPrivileges, TokenRestrictedSids, TokenSessionId,
    TokenStatistics, TokenUser, TOKEN_GROUPS, TOKEN_INFORMATION_CLASS, TOKEN_MANDATORY_LABEL,
    TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_STATISTICS, TOKEN_USER,
};
use windows_sys::Win32::System::Console::HPCON;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows_sys::Win32::System::JobObjects::{
    IsProcessInJob, JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessAsUserW, DeleteProcThreadAttributeList, GetCurrentProcess, GetProcessId,
    InitializeProcThreadAttributeList, OpenProcessToken, OpenThread, OpenThreadToken, ResumeThread,
    UpdateProcThreadAttribute, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    THREAD_QUERY_LIMITED_INFORMATION,
};

use crate::conpty::Handle;

/// `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`.
const ATTR_PSEUDOCONSOLE: usize = 0x0002_0016;
/// The integrity RID of a Low token.
const LOW: u32 = 0x1000;

fn last_error() -> io::Error {
    // SAFETY: plain call.
    io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A kill-on-close job under a name nobody had (decision 1): 128 random bits in this session's namespace. The name is recorded for the
/// node's take-up and its readings (decision 5).
#[derive(Debug)]
pub(crate) struct KeptJob {
    pub(crate) handle: Handle,
    pub(crate) name: String,
}

/// A new [`KeptJob`]. A name that exists already is refused, never joined: the caller tries no other name, since 128 random bits that
/// collide mean someone else chose it.
pub(crate) fn new_kept_job() -> io::Result<KeptJob> {
    let n = crate::winconfine::random_numbers()?;
    kept_job_named(&format!(
        "Local\\agora-keep-{:08x}{:08x}{:08x}{:08x}",
        n[0], n[1], n[2], n[3]
    ))
}

fn kept_job_named(name: &str) -> io::Result<KeptJob> {
    // The user may query it by name, and nothing more; the handle made here keeps full access, and no child inherits it.
    let handle = crate::conpty::create_named_job(&wide(name))
        .ok_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists))?;
    // SAFETY: an all-zero limit structure means "no limits".
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    // Kill-on-close, and no breakaway: every process in it ends with the last handle, the holder's.
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `info` is the structure the class names, with its size.
    if unsafe {
        SetInformationJobObject(
            handle.0,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(last_error());
    }
    Ok(KeptJob {
        handle,
        name: name.to_string(),
    })
}

/// What the agent's process is given to read and write: the holder's pseudo-console (a terminal agent), or three pipe ends (an adapter).
#[derive(Debug, Clone, Copy)]
pub(crate) enum KeptStdio {
    Console(HPCON),
    Pipes {
        input: HANDLE,
        output: HANDLE,
        error: HANDLE,
    },
}

/// A process created suspended in its job. Dropped before [`Self::resume`], it ends with its job: a start nobody kept never runs.
#[derive(Debug)]
pub(crate) struct Suspended {
    pub(crate) process: Handle,
    thread: Handle,
    pub(crate) pid: u32,
    job: HANDLE,
    resumed: bool,
}

impl Suspended {
    /// Lets the process run (decision 3: the holder, on the node's `Keep`). Its thread must have been suspended exactly once (by its
    /// creation): any other count means something else suspended or resumed it, and the start fails, ending with its job.
    pub(crate) fn resume(mut self) -> io::Result<Handle> {
        // SAFETY: the main thread of the process created suspended below.
        let before = unsafe { ResumeThread(self.thread.0) };
        if before == u32::MAX {
            return Err(last_error());
        }
        if before != 1 {
            return Err(io::Error::other("suspend count"));
        }
        self.resumed = true;
        Ok(std::mem::replace(&mut self.process, Handle(null_mut())))
    }
}

impl Drop for Suspended {
    fn drop(&mut self) {
        if !self.resumed {
            // SAFETY: the job the process was born in, still held by the caller; it holds only this process.
            unsafe { TerminateJobObject(self.job, 1) };
        }
    }
}

/// Decision 1: creates the agent's process with `token` (made by the node from this process's own token) born in `job`
/// (`PROC_THREAD_ATTRIBUTE_JOB_LIST`), suspended, and given exactly `stdio`'s handles (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`; nothing
/// else is inherited). It is never outside a kill-on-close job. A holder that dies takes it with it only while the holder's is the job's
/// last handle: during decision 2's check the node holds a copy of the job, so a holder that dies then leaves the suspended process
/// until the node closes its copy, as it does on every refusal or failed `Keep` (Amendment D decision 7; slice 2 tests it). An unkept
/// start the holder gives up is ended by [`Suspended`]'s drop (`TerminateJobObject`), not by closing a handle.
///
/// `command_line` is changed by the call, as `CreateProcessAsUserW` may. `environment`: a UTF-16 block. `job` must outlive the result.
pub(crate) fn start_suspended(
    token: HANDLE,
    job: &KeptJob,
    command_line: &mut [u16],
    environment: &[u16],
    cwd: Option<&[u16]>,
    stdio: KeptStdio,
) -> io::Result<Suspended> {
    let inherited: Vec<HANDLE> = match stdio {
        KeptStdio::Console(_) => Vec::new(),
        KeptStdio::Pipes {
            input,
            output,
            error,
        } => {
            let mut list = vec![input];
            for h in [output, error] {
                if !list.contains(&h) {
                    list.push(h);
                }
            }
            list
        }
    };
    // The handle list names only inheritable handles. They are inheritable for this call alone: the guard sets each back to what it
    // was on every way out, an error included. The inheritable window is process-wide, so the kept starts of this process take it in
    // turn (a poisoned lock only means another start panicked; its guard has set its handles back). A start of this process outside
    // this function that inherits every handle could still take them in between: every start of the holder passes a list of its own
    // (or none), as this one does.
    let _turn = INHERIT_TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _inheritable = Inheritable::set(&inherited)?;
    let attributes = 1 + usize::from(!inherited.is_empty()) + 1;
    let mut size = 0usize;
    // SAFETY: the documented size query: null list.
    unsafe { InitializeProcThreadAttributeList(null_mut(), attributes as u32, 0, &mut size) };
    let mut storage = vec![0u64; size.div_ceil(8)];
    let list = storage.as_mut_ptr().cast::<c_void>();
    // SAFETY: `storage` is at least `size` bytes and outlives the list.
    if unsafe { InitializeProcThreadAttributeList(list, attributes as u32, 0, &mut size) } == 0 {
        return Err(last_error());
    }
    let jobs = [job.handle.0];
    let created = (|| {
        // SAFETY: the attribute values live until the process is created below.
        let mut ok = unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                jobs.as_ptr().cast(),
                std::mem::size_of_val(&jobs),
                null_mut(),
                null(),
            )
        } != 0;
        if let KeptStdio::Console(hpc) = stdio {
            // SAFETY: the attribute value is the console handle itself, as the API wants.
            ok = ok
                && unsafe {
                    UpdateProcThreadAttribute(
                        list,
                        0,
                        ATTR_PSEUDOCONSOLE,
                        hpc as *const c_void,
                        std::mem::size_of::<HPCON>(),
                        null_mut(),
                        null(),
                    )
                } != 0;
        }
        if !inherited.is_empty() {
            // SAFETY: `inherited` lives until the process is created below.
            ok = ok
                && unsafe {
                    UpdateProcThreadAttribute(
                        list,
                        0,
                        PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                        inherited.as_ptr().cast(),
                        std::mem::size_of_val(inherited.as_slice()),
                        null_mut(),
                        null(),
                    )
                } != 0;
        }
        if !ok {
            return Err(last_error());
        }
        // SAFETY: an all-zero STARTUPINFOEXW is the documented starting point.
        let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        si.lpAttributeList = list;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        (
            si.StartupInfo.hStdInput,
            si.StartupInfo.hStdOutput,
            si.StartupInfo.hStdError,
        ) = match stdio {
            // No handles: the child binds to the pseudo-console, not to this process's own streams.
            KeptStdio::Console(_) => (
                INVALID_HANDLE_VALUE,
                INVALID_HANDLE_VALUE,
                INVALID_HANDLE_VALUE,
            ),
            KeptStdio::Pipes {
                input,
                output,
                error,
            } => (input, output, error),
        };
        // SAFETY: an all-zero PROCESS_INFORMATION is a valid out-buffer.
        let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: every pointer is valid for the call; `command_line` is mutable as the API requires.
        let made = unsafe {
            CreateProcessAsUserW(
                token,
                null(),
                command_line.as_mut_ptr(),
                null(),
                null(),
                i32::from(!inherited.is_empty()),
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
                environment.as_ptr().cast(),
                cwd.map_or(null(), <[u16]>::as_ptr),
                &si.StartupInfo,
                &mut pi,
            )
        };
        if made == 0 {
            return Err(last_error());
        }
        Ok(Suspended {
            process: Handle(pi.hProcess),
            thread: Handle(pi.hThread),
            pid: pi.dwProcessId,
            job: job.handle.0,
            resumed: false,
        })
    })();
    // SAFETY: initialised above; the child has its copy by now (or was never made).
    unsafe { DeleteProcThreadAttributeList(list) };
    created
}

/// One kept start at a time makes handles inheritable ([`start_suspended`]).
static INHERIT_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Handles made inheritable for one start, each set back to the inherit flag it had when dropped.
struct Inheritable(Vec<(HANDLE, u32)>);

impl Inheritable {
    fn set(handles: &[HANDLE]) -> io::Result<Self> {
        let mut set = Self(Vec::with_capacity(handles.len()));
        for h in handles {
            let mut flags = 0u32;
            // SAFETY: a live handle of the caller's and an out pointer.
            if unsafe { GetHandleInformation(*h, &mut flags) } == 0 {
                return Err(last_error());
            }
            // SAFETY: a live handle of the caller's.
            if unsafe { SetHandleInformation(*h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
                return Err(last_error());
            }
            set.0.push((*h, flags & HANDLE_FLAG_INHERIT));
        }
        Ok(set)
    }
}

impl Drop for Inheritable {
    fn drop(&mut self) {
        for (h, was) in &self.0 {
            // As it was before this start, so no later start of this process takes a handle it did not offer.
            // SAFETY: a live handle of the caller's.
            unsafe { SetHandleInformation(*h, HANDLE_FLAG_INHERIT, *was) };
        }
    }
}

/// Why the node refuses a suspended start (decision 2). The start then fails, and the holder ends the process with its job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeptStartRefusal {
    /// The process's token or job could not be read.
    Unreadable,
    /// The restricting SIDs are not exactly the planned ones.
    RestrictingSids,
    /// Not Low integrity.
    Integrity,
    /// A privilege beyond what `DISABLE_MAX_PRIVILEGE` leaves (`SeChangeNotifyPrivilege`).
    Privileges,
    /// Another user than the node's.
    User,
    /// Another logon session than the node's.
    Logon,
    /// Another Terminal Services session than the node's.
    Session,
    /// Normal groups other than the node's (the integrity entry aside).
    Groups,
    /// Not a primary token.
    NotPrimary,
    /// A thread of the process impersonates.
    Impersonating,
    /// The process has not exactly the one thread it was created with.
    Threads,
    /// Not in the job the holder handed over.
    NotInJob,
    /// The job is not kill-on-close, or allows breakaway.
    JobLimits,
    /// The job holds another process than this one.
    JobMembers,
    /// The process behind the handle is not the one first read (its start time changed).
    StartTime,
}

/// Decision 2: the node's check of a suspended start, through the process and job handles the holder duplicated into the node (never a
/// process reopened by its pid, nor a job opened by name). `planned`: the restricting SIDs the node's confinement lists
/// ([`crate::winconfine::Confinement::restricting_sids`]). Answers the process's start time, read before the first check and again
/// after the last.
///
/// It runs before the holder resumes the process (`Keep`). A refusal changes nothing here: the node answers the start as failed, and
/// the holder ends the process with its job ([`Suspended`]'s drop).
pub(crate) fn check_kept_start(
    process: HANDLE,
    job: HANDLE,
    planned: &[String],
) -> Result<u64, KeptStartRefusal> {
    use KeptStartRefusal as R;
    let started = crate::conpty::created_of(process).ok_or(R::Unreadable)?;
    let theirs = Facts::of(process)?;
    // SAFETY: the pseudo handle of this process needs no closing.
    let mine = Facts::of(unsafe { GetCurrentProcess() })?;
    let notify = change_notify().ok_or(R::Unreadable)?;
    let mut want: Vec<String> = planned.to_vec();
    want.sort();
    let checks = [
        (theirs.restricting == want, R::RestrictingSids),
        (theirs.integrity == LOW, R::Integrity),
        (
            theirs
                .privileges
                .iter()
                .all(|p| p.LowPart == notify.LowPart && p.HighPart == notify.HighPart),
            R::Privileges,
        ),
        (theirs.user == mine.user, R::User),
        (theirs.logon == mine.logon, R::Logon),
        (theirs.session == mine.session, R::Session),
        (theirs.groups == mine.groups, R::Groups),
        (theirs.primary, R::NotPrimary),
    ];
    if let Some((_, why)) = checks.into_iter().find(|(ok, _)| !ok) {
        return Err(why);
    }
    // SAFETY: a process handle with PROCESS_QUERY_LIMITED_INFORMATION.
    match threads(unsafe { GetProcessId(process) })? {
        Threads::One => {}
        Threads::Impersonating => return Err(R::Impersonating),
        Threads::NotOne => return Err(R::Threads),
    }
    let mut inside = 0i32;
    // SAFETY: live handles and an out pointer.
    if unsafe { IsProcessInJob(process, job, &mut inside) } == 0 {
        return Err(R::Unreadable);
    }
    if inside == 0 {
        return Err(R::NotInJob);
    }
    // SAFETY: an all-zero structure is a valid out-buffer.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the structure the class names, with its size.
    if unsafe {
        QueryInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            null_mut(),
        )
    } == 0
    {
        return Err(R::Unreadable);
    }
    let flags = limits.BasicLimitInformation.LimitFlags;
    if flags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE == 0
        || flags & (JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK) != 0
    {
        return Err(R::JobLimits);
    }
    // SAFETY: an all-zero structure is a valid out-buffer.
    let mut acct: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the structure the class names, with its size.
    if unsafe {
        QueryInformationJobObject(
            job,
            JobObjectBasicAccountingInformation,
            (&mut acct as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
            null_mut(),
        )
    } == 0
    {
        return Err(R::Unreadable);
    }
    if acct.ActiveProcesses != 1 || acct.TotalProcesses != 1 {
        return Err(R::JobMembers);
    }
    if crate::conpty::created_of(process) != Some(started) {
        return Err(R::StartTime);
    }
    Ok(started)
}

/// The LUID of `SeChangeNotifyPrivilege`, the one privilege `DISABLE_MAX_PRIVILEGE` leaves.
fn change_notify() -> Option<LUID> {
    let name = wide("SeChangeNotifyPrivilege");
    // SAFETY: an all-zero LUID is a valid out-buffer.
    let mut luid: LUID = unsafe { std::mem::zeroed() };
    // SAFETY: a NUL-terminated name and an out pointer.
    (unsafe { LookupPrivilegeValueW(null(), name.as_ptr(), &mut luid) } != 0).then_some(luid)
}

/// What decision 2 compares of a process's token.
struct Facts {
    user: String,
    restricting: Vec<String>,
    integrity: u32,
    privileges: Vec<LUID>,
    logon: (u32, i32),
    session: u32,
    /// The normal groups as sorted text, without the integrity entry (`S-1-16-*`), which differs by design.
    groups: Vec<String>,
    primary: bool,
}

impl Facts {
    fn of(process: HANDLE) -> Result<Self, KeptStartRefusal> {
        let mut token: HANDLE = null_mut();
        // SAFETY: a process handle with PROCESS_QUERY_LIMITED_INFORMATION (or this process's pseudo handle) and an out pointer.
        if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
            return Err(KeptStartRefusal::Unreadable);
        }
        let token = crate::winconfine::Token(token);
        Self::read(token.0).map_err(|_| KeptStartRefusal::Unreadable)
    }

    fn read(token: HANDLE) -> io::Result<Self> {
        let user = {
            let b = info(token, TokenUser)?;
            // SAFETY: GetTokenInformation(TokenUser) wrote a TOKEN_USER at the start of `b`.
            crate::winconfine::sid_text(unsafe { (*b.as_ptr().cast::<TOKEN_USER>()).User.Sid })?
        };
        let mut restricting = groups(token, TokenRestrictedSids)?;
        restricting.sort();
        let mut normal: Vec<String> = groups(token, TokenGroups)?
            .into_iter()
            .filter(|g| !g.starts_with("S-1-16-"))
            .collect();
        normal.sort();
        let integrity = {
            let b = info(token, TokenIntegrityLevel)?;
            // SAFETY: GetTokenInformation(TokenIntegrityLevel) wrote a TOKEN_MANDATORY_LABEL at the start of `b`; its SID's last
            // sub-authority is the level's RID.
            unsafe {
                let sid = (*b.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
                let count = *GetSidSubAuthorityCount(sid);
                if count == 0 {
                    return Err(io::Error::other("integrity label"));
                }
                *GetSidSubAuthority(sid, u32::from(count) - 1)
            }
        };
        let privileges = {
            let b = info(token, TokenPrivileges)?;
            // SAFETY: GetTokenInformation(TokenPrivileges) wrote a TOKEN_PRIVILEGES with `PrivilegeCount` entries at the start of `b`.
            unsafe {
                let p = &*b.as_ptr().cast::<TOKEN_PRIVILEGES>();
                std::slice::from_raw_parts(p.Privileges.as_ptr(), p.PrivilegeCount as usize)
                    .iter()
                    .map(|x| x.Luid)
                    .collect()
            }
        };
        let (logon, primary) = {
            let b = info(token, TokenStatistics)?;
            // SAFETY: GetTokenInformation(TokenStatistics) wrote a TOKEN_STATISTICS at the start of `b`.
            let s = unsafe { &*b.as_ptr().cast::<TOKEN_STATISTICS>() };
            // TokenPrimary is 1.
            (
                (s.AuthenticationId.LowPart, s.AuthenticationId.HighPart),
                s.TokenType == 1,
            )
        };
        let session = {
            let b = info(token, TokenSessionId)?;
            // SAFETY: GetTokenInformation(TokenSessionId) wrote a DWORD at the start of `b`.
            unsafe { *b.as_ptr().cast::<u32>() }
        };
        Ok(Self {
            user,
            restricting,
            integrity,
            privileges,
            logon,
            session,
            groups: normal,
            primary,
        })
    }
}

/// One token information class read whole, in pointer-aligned storage.
fn info(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> io::Result<Vec<u64>> {
    let mut needed = 0u32;
    // SAFETY: the documented size query.
    unsafe { GetTokenInformation(token, class, null_mut(), 0, &mut needed) };
    let mut buf = vec![0u64; (needed as usize).max(8).div_ceil(8)];
    // SAFETY: `buf` is at least `needed` bytes, pointer-aligned.
    if unsafe {
        GetTokenInformation(
            token,
            class,
            buf.as_mut_ptr().cast(),
            (buf.len() * 8) as u32,
            &mut needed,
        )
    } == 0
    {
        return Err(last_error());
    }
    Ok(buf)
}

/// The SIDs of a `TOKEN_GROUPS` class, as text.
fn groups(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> io::Result<Vec<String>> {
    let b = info(token, class)?;
    // SAFETY: GetTokenInformation wrote a TOKEN_GROUPS with `GroupCount` entries at the start of `b`.
    let list = unsafe {
        let g = &*b.as_ptr().cast::<TOKEN_GROUPS>();
        std::slice::from_raw_parts(g.Groups.as_ptr(), g.GroupCount as usize)
    };
    list.iter()
        .map(|x| crate::winconfine::sid_text(x.Sid))
        .collect()
}

/// What [`threads`] found.
enum Threads {
    /// Exactly one thread, holding no impersonation token.
    One,
    /// A thread holds an impersonation token, or could not be read.
    Impersonating,
    /// No thread or more than one.
    NotOne,
}

/// The threads of process `pid`: exactly one (the one it was created with, suspended) and none impersonating, or why not. A thread
/// that cannot be opened or read counts as impersonating.
/// The process was born suspended, so none of its own code has run and it made no thread; only a process that may add a thread to it
/// (its creator, the holder, at the node's trust level) could, and it could as well start the program any other way. A thread added
/// after this scan is not seen, as no change after a check is: the check guards against a holder that started the agent other than
/// planned, not against one that works against the node afterwards.
fn threads(pid: u32) -> Result<Threads, KeptStartRefusal> {
    // SAFETY: plain call; the snapshot is closed below.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return Err(KeptStartRefusal::Unreadable);
    }
    let snap = Handle(snap);
    // SAFETY: an all-zero THREADENTRY32 with its size set is the documented starting point.
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
    let mut ids = Vec::new();
    // SAFETY: a live snapshot and a valid entry.
    let mut more = unsafe { Thread32First(snap.0, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            ids.push(entry.th32ThreadID);
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snap.0, &mut entry) } != 0;
    }
    // A process with no thread, or with one added to it, is not the one created suspended as planned.
    let [id] = ids[..] else {
        return Ok(Threads::NotOne);
    };
    // The least access `OpenThreadToken` needs. SAFETY: plain call; the handle is closed below.
    let thread = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, id) };
    if thread.is_null() {
        return Ok(Threads::Impersonating);
    }
    let thread = Handle(thread);
    let mut token: HANDLE = null_mut();
    // SAFETY: a live thread handle and an out pointer; the check runs as this process (OpenAsSelf).
    if unsafe { OpenThreadToken(thread.0, TOKEN_QUERY, 1, &mut token) } != 0 {
        drop(crate::winconfine::Token(token));
        return Ok(Threads::Impersonating);
    }
    // SAFETY: plain call, right after the failed one.
    if unsafe { GetLastError() } != ERROR_NO_TOKEN {
        return Ok(Threads::Impersonating);
    }
    Ok(Threads::One)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::winconfine::{random_sid_string, restricted_token_from, Sid};
    use windows_sys::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS};
    use windows_sys::Win32::System::JobObjects::CreateJobObjectW;
    use windows_sys::Win32::System::Pipes::CreatePipe;

    fn env_block() -> Vec<u16> {
        let mut block: Vec<u16> = Vec::new();
        for (k, v) in std::env::vars() {
            block.extend(format!("{k}={v}").encode_utf16());
            block.push(0);
        }
        block.push(0);
        block
    }

    fn pipes() -> (Handle, Handle) {
        let (mut r, mut w) = (null_mut(), null_mut());
        // SAFETY: out pointers.
        assert_ne!(unsafe { CreatePipe(&mut r, &mut w, null(), 0) }, 0);
        (Handle(r), Handle(w))
    }

    /// The node's side of step 0, in one process: the token from this process's own (the holder's here), the planned list.
    fn token_and_plan() -> (crate::winconfine::Token, Vec<String>) {
        let agent = random_sid_string().unwrap();
        // SAFETY: the pseudo handle of this process.
        let token = restricted_token_from(
            unsafe { GetCurrentProcess() },
            &Sid::from_string(&agent).unwrap(),
            None,
        )
        .unwrap();
        (token, vec![agent, "S-1-1-0".into(), "S-1-5-32-545".into()])
    }

    /// A suspended `cmd.exe` on pipes in a new kept job.
    fn start(token: HANDLE, job: &KeptJob) -> (Suspended, Handle, Handle) {
        let (in_r, in_w) = pipes();
        let (out_r, out_w) = pipes();
        let mut cmd = wide("cmd.exe /d /c exit 7");
        let s = start_suspended(
            token,
            job,
            &mut cmd,
            &env_block(),
            None,
            KeptStdio::Pipes {
                input: in_r.0,
                output: out_w.0,
                error: out_w.0,
            },
        )
        .unwrap();
        (s, in_w, out_r)
    }

    #[test]
    fn a_kept_jobs_name_is_new_and_a_taken_one_is_refused() {
        let a = new_kept_job().unwrap();
        let b = new_kept_job().unwrap();
        assert_ne!(a.name, b.name);
        assert!(a.name.starts_with("Local\\agora-keep-") && a.name.len() == 17 + 32);
        // Someone made the name first: refused, never joined.
        assert_eq!(
            kept_job_named(&a.name).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
    }

    #[test]
    fn a_start_born_suspended_in_its_kept_job_passes_the_check() {
        let (token, plan) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (s, _i, _o) = start(token.0, &job);
        let started = check_kept_start(s.process.0, job.handle.0, &plan).unwrap();
        assert_eq!(crate::conpty::created_of(s.process.0), Some(started));
        // Dropped unresumed: the process never ran, and its job ended it.
        let process = Handle(dup(s.process.0));
        drop(s);
        // SAFETY: a live handle.
        assert_eq!(
            unsafe {
                windows_sys::Win32::System::Threading::WaitForSingleObject(process.0, 10_000)
            },
            0
        );
    }

    fn dup(h: HANDLE) -> HANDLE {
        let mut out = null_mut();
        // SAFETY: a live handle of this process, duplicated within it.
        assert_ne!(
            unsafe {
                DuplicateHandle(
                    GetCurrentProcess(),
                    h,
                    GetCurrentProcess(),
                    &mut out,
                    0,
                    0,
                    DUPLICATE_SAME_ACCESS,
                )
            },
            0
        );
        out
    }

    #[test]
    fn the_check_refuses_another_plan_another_job_and_a_job_that_lets_go() {
        let (token, plan) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (s, _i, _o) = start(token.0, &job);
        // One SID more, or one less, than the token lists.
        let mut more = plan.clone();
        more.push(random_sid_string().unwrap());
        assert_eq!(
            check_kept_start(s.process.0, job.handle.0, &more),
            Err(KeptStartRefusal::RestrictingSids)
        );
        assert_eq!(
            check_kept_start(s.process.0, job.handle.0, &plan[..2]),
            Err(KeptStartRefusal::RestrictingSids)
        );
        // Another kept job than the one the process was born in.
        let other = new_kept_job().unwrap();
        assert_eq!(
            check_kept_start(s.process.0, other.handle.0, &plan),
            Err(KeptStartRefusal::NotInJob)
        );
        // The job lets its processes break away.
        // SAFETY: an all-zero limit structure means "no limits".
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        // SAFETY: the structure the class names, with its size.
        assert_ne!(
            unsafe {
                SetInformationJobObject(
                    job.handle.0,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            },
            0
        );
        assert_eq!(
            check_kept_start(s.process.0, job.handle.0, &plan),
            Err(KeptStartRefusal::JobLimits)
        );
    }

    #[test]
    fn the_check_refuses_a_job_holding_another_process_too() {
        let (token, plan) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (a, _i, _o) = start(token.0, &job);
        let (_b, _j, _p) = start(token.0, &job);
        assert_eq!(
            check_kept_start(a.process.0, job.handle.0, &plan),
            Err(KeptStartRefusal::JobMembers)
        );
    }

    #[test]
    fn the_check_refuses_a_token_that_is_not_low() {
        // This process's own token, unrestricted and at its own level: refused on its restricting list first, then (with that list
        // planned empty) on its integrity.
        let mut own: HANDLE = null_mut();
        // SAFETY: the pseudo handle of this process and an out pointer.
        assert_ne!(
            unsafe {
                OpenProcessToken(
                    GetCurrentProcess(),
                    windows_sys::Win32::Security::TOKEN_DUPLICATE
                        | TOKEN_QUERY
                        | windows_sys::Win32::Security::TOKEN_ASSIGN_PRIMARY,
                    &mut own,
                )
            },
            0
        );
        let own = crate::winconfine::Token(own);
        let job = new_kept_job().unwrap();
        let (s, _i, _o) = start(own.0, &job);
        assert_eq!(
            check_kept_start(s.process.0, job.handle.0, &["S-1-1-0".into()]),
            Err(KeptStartRefusal::RestrictingSids)
        );
        assert_eq!(
            check_kept_start(s.process.0, job.handle.0, &[]),
            Err(KeptStartRefusal::Integrity)
        );
    }

    #[test]
    fn a_plain_job_is_not_a_kept_one() {
        // Made without kill-on-close: the check refuses it even with the process inside.
        let (token, plan) = token_and_plan();
        // SAFETY: plain call.
        let plain = Handle(unsafe { CreateJobObjectW(null(), null()) });
        assert!(!plain.0.is_null());
        let job = KeptJob {
            handle: plain,
            name: String::new(),
        };
        let (s, _i, _o) = start(token.0, &job);
        assert_eq!(
            check_kept_start(s.process.0, job.handle.0, &plan),
            Err(KeptStartRefusal::JobLimits)
        );
    }

    #[test]
    fn a_resumed_start_runs_and_its_job_holds_it() {
        let (token, plan) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (s, _i, _o) = start(token.0, &job);
        check_kept_start(s.process.0, job.handle.0, &plan).unwrap();
        let process = s.resume().unwrap();
        // SAFETY: a live handle.
        assert_eq!(
            unsafe {
                windows_sys::Win32::System::Threading::WaitForSingleObject(process.0, 30_000)
            },
            0
        );
        // It ran under the token (a Low, restricted cmd.exe may fail its own start without a window station entry; it ran either
        // way, and ended in its job).
        let mut code = 0u32;
        // SAFETY: a live handle and an out pointer.
        unsafe { windows_sys::Win32::System::Threading::GetExitCodeProcess(process.0, &mut code) };
        assert_ne!(code, 259, "still active");
    }

    fn inherit_flag(h: HANDLE) -> u32 {
        let mut flags = 0u32;
        // SAFETY: a live handle and an out pointer.
        assert_ne!(unsafe { GetHandleInformation(h, &mut flags) }, 0);
        flags & HANDLE_FLAG_INHERIT
    }

    /// N2 (agent-249): a start sets each handle it passes back to the inherit flag it had, inheritable or not.
    #[test]
    fn a_start_sets_each_handle_back_as_it_was() {
        let (token, _) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (in_r, _in_w) = pipes();
        let (_out_r, out_w) = pipes();
        // SAFETY: a live handle.
        assert_ne!(
            unsafe { SetHandleInformation(in_r.0, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) },
            0
        );
        let mut cmd = wide("cmd.exe /d /c exit 7");
        let s = start_suspended(
            token.0,
            &job,
            &mut cmd,
            &env_block(),
            None,
            KeptStdio::Pipes {
                input: in_r.0,
                output: out_w.0,
                error: out_w.0,
            },
        )
        .unwrap();
        assert_eq!(inherit_flag(in_r.0), HANDLE_FLAG_INHERIT);
        assert_eq!(inherit_flag(out_w.0), 0);
        drop(s);
    }

    /// N6 (agent-249): a thread suspended once more than its creation did is not resumed, and the start ends with its job.
    #[test]
    fn a_start_suspended_twice_is_not_resumed() {
        let (token, _) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (s, _i, _o) = start(token.0, &job);
        // SAFETY: the live thread handle of the suspended start.
        assert_eq!(
            unsafe { windows_sys::Win32::System::Threading::SuspendThread(s.thread.0) },
            1
        );
        let process = Handle(dup(s.process.0));
        assert!(s.resume().is_err());
        // SAFETY: a live handle.
        assert_eq!(
            unsafe {
                windows_sys::Win32::System::Threading::WaitForSingleObject(process.0, 10_000)
            },
            0
        );
    }

    /// N1 (agent-249): a process with more than one thread is not the one created suspended as planned.
    #[test]
    fn a_process_of_many_threads_is_not_one_started_as_planned() {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let other = std::thread::spawn(move || rx.recv());
        assert!(matches!(
            threads(std::process::id()).unwrap(),
            Threads::NotOne
        ));
        drop(tx);
        let _ = other.join();
    }
}
