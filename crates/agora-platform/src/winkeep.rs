//! ADR-0160 Amendment C (t-11636): a confined Windows agent the holder starts, so that it outlives its node.
//!
//! The node makes the agent's grants and its token from the holder's own primary token ([`crate::winconfine::Confinement::token_from`]);
//! the holder makes a kill-on-close job under a new random name ([`new_kept_job`]) and the agent's process inside it, suspended
//! ([`start_suspended`]); the node checks the suspended process through the process and job handles the holder gave it
//! ([`check_kept_start`], decision 2) before the holder resumes it on `Keep`.
//!
//! The node's kept start and its take-up call this (on since t-11636 step D, 2026-12-21). It is built behind
//! `AGORA_WINDOWS_CONFINEMENT=1`, as the rest of Windows confinement is; step 0's probe (2026-12-20) and step D's real node restart
//! ran it on WHITE.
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
use crate::{KeptTakeUp, KeptTakeUpRefusal};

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
    start_in_job(
        StartAs::Token(token),
        job.handle.0,
        command_line,
        environment,
        cwd,
        stdio,
    )
}

pub(crate) enum StartAs<'a> {
    Token(HANDLE),
    Caller(&'a [u16]),
}

/// Both starts use the same job list, explicit handle list and suspended launch.
/// The caller keeps the job alive until the returned process is resumed or dropped.
pub(crate) fn start_in_job(
    identity: StartAs<'_>,
    job: HANDLE,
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
            // A stream that is none (no handle: the holder has no standard error) is not inherited; the child gets none there, as a
            // child of the standard library's `Stdio::inherit` does.
            let mut list = Vec::new();
            for h in [input, output, error] {
                if !h.is_null() && h != INVALID_HANDLE_VALUE && !list.contains(&h) {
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
    let jobs = [job];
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
        let flags = EXTENDED_STARTUPINFO_PRESENT
            | CREATE_UNICODE_ENVIRONMENT
            | CREATE_SUSPENDED
            | if matches!(stdio, KeptStdio::Pipes { .. }) {
                windows_sys::Win32::System::Threading::CREATE_NO_WINDOW
            } else {
                0
            };
        let inherit = i32::from(!inherited.is_empty());
        let cwd = cwd.map_or(null(), <[u16]>::as_ptr);
        // SAFETY: the buffers and attribute list live through either call. The kept
        // agent always uses its supplied token. Git uses a resolved executable.
        let made = unsafe {
            match identity {
                StartAs::Token(token) => CreateProcessAsUserW(
                    token,
                    null(),
                    command_line.as_mut_ptr(),
                    null(),
                    null(),
                    inherit,
                    flags,
                    environment.as_ptr().cast(),
                    cwd,
                    &si.StartupInfo,
                    &mut pi,
                ),
                StartAs::Caller(exe) => windows_sys::Win32::System::Threading::CreateProcessW(
                    exe.as_ptr(),
                    command_line.as_mut_ptr(),
                    null(),
                    null(),
                    inherit,
                    flags,
                    environment.as_ptr().cast(),
                    cwd,
                    &si.StartupInfo,
                    &mut pi,
                ),
            }
        };
        if made == 0 {
            return Err(last_error());
        }
        Ok(Suspended {
            process: Handle(pi.hProcess),
            thread: Handle(pi.hThread),
            pid: pi.dwProcessId,
            job,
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
    token_checks(&theirs, &mine, planned)?;
    // SAFETY: a process handle with PROCESS_QUERY_LIMITED_INFORMATION.
    match threads(unsafe { GetProcessId(process) })? {
        Threads::One => {}
        Threads::Impersonating => return Err(R::Impersonating),
        Threads::NotOne => return Err(R::Threads),
    }
    check_job_limits(process, job)?;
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

/// Decision 2's checks of the token (shared by the suspended start's check and the take-up's, slice 5): `theirs` holds exactly the
/// `planned` restricting SIDs, Low integrity, no privilege but `SeChangeNotifyPrivilege`, and otherwise `mine`: the user, the logon
/// session, the Terminal Services session and the normal groups; and it is a primary token. The take-up passes the process's own list as
/// `planned`: it judged that list against what the node would make now first (`agent_of`).
fn token_checks(theirs: &Facts, mine: &Facts, planned: &[String]) -> Result<(), KeptStartRefusal> {
    use KeptStartRefusal as R;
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
    Ok(())
}

/// Decision 2's checks of the job: `process` is in `job`, and the job is kill-on-close with no breakaway (shared with the take-up, slice 5).
fn check_job_limits(process: HANDLE, job: HANDLE) -> Result<(), KeptStartRefusal> {
    use KeptStartRefusal as R;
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
    Ok(())
}

impl From<KeptStartRefusal> for KeptTakeUpRefusal {
    fn from(r: KeptStartRefusal) -> Self {
        use KeptStartRefusal as S;
        match r {
            S::RestrictingSids => Self::RestrictingSids,
            S::Integrity => Self::Integrity,
            S::Privileges => Self::Privileges,
            S::User => Self::User,
            S::Logon => Self::Logon,
            S::Session => Self::Session,
            S::Groups => Self::Groups,
            S::NotPrimary => Self::NotPrimary,
            S::NotInJob => Self::NotInJob,
            S::JobLimits => Self::JobLimits,
            S::StartTime => Self::StartTime,
            // Not asked of a running process (one thread, one member, no impersonation): only reading can fail here.
            S::Unreadable | S::Impersonating | S::Threads | S::JobMembers => Self::Unreadable,
        }
    }
}

impl From<crate::winconfine::KeptLedgerRefusal> for KeptTakeUpRefusal {
    fn from(r: crate::winconfine::KeptLedgerRefusal) -> Self {
        use crate::winconfine::KeptLedgerRefusal as L;
        match r {
            L::NoLedger => Self::NoLedger,
            L::Wider => Self::Wider,
            L::Unreadable => Self::Unreadable,
        }
    }
}

/// t-11636 slice 5 (ADR-0160 Amendment C decision 5): decision 2's check on a kept agent a node takes up, on its running process, without
/// the hook grant. `pid` is the agent's process as the holder `(pid, start time)` lists it, `job` the kept job's name the session ledger
/// recorded, `profile` the confinement the node would give this agent now.
/// - **The token**, as decision 2 reads it: Low, no privilege but `SeChangeNotifyPrivilege`, a primary token, and the node's own user,
///   logon session, Terminal Services session and normal groups.
/// - **The restricting SIDs, compared with what the node would make now:** `Everyone`, `Users`, this machine's program readers SID as the
///   node reads it now (or none), and one agent SID. That SID is random per run, so it cannot be made again: it is accepted when an ACL
///   ledger in the node's ledger folder names it with this holder as its owner (the node wrote it and handed it to this holder), and every
///   entry of that ledger is one the node would make now ([`crate::winconfine::kept_ledgers_in`]).
/// - **The job**, opened by its recorded name with `JOB_OBJECT_QUERY` and closed again: the process is in it, and it is kill-on-close with
///   no breakaway.
/// - **The start time**, read first and again last through the same process handle.
///
/// Not asked of a running process, unlike a suspended start: one thread, a job holding only this process (its children are in it), and
/// no impersonating thread (a running program's threads may impersonate a token of its own; the process's token is what is checked).
pub fn kept_take_up_check(
    pid: u32,
    holder: (u32, u64),
    job: &str,
    profile: &crate::Sandbox,
) -> Result<KeptTakeUp, KeptTakeUpRefusal> {
    take_up_check_in(
        &crate::winconfine::kept_ledger_dir(),
        pid,
        holder,
        job,
        profile,
    )
}

fn take_up_check_in(
    ledgers: &std::path::Path,
    pid: u32,
    holder: (u32, u64),
    job: &str,
    profile: &crate::Sandbox,
) -> Result<KeptTakeUp, KeptTakeUpRefusal> {
    use windows_sys::Win32::System::JobObjects::OpenJobObjectW;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };
    use KeptTakeUpRefusal as R;
    /// `JOB_OBJECT_QUERY` (winnt.h).
    const JOB_OBJECT_QUERY: u32 = 0x0004;
    if pid == holder.0 || pid == std::process::id() {
        return Err(R::Unreadable);
    }
    // SAFETY: a plain open, not inherited; closed by `Handle`.
    let process = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if process.is_null() {
        return Err(R::Unreadable);
    }
    let process = Handle(process);
    let started = crate::conpty::created_of(process.0).ok_or(R::Unreadable)?;
    let theirs = Facts::of(process.0)?;
    // SAFETY: the pseudo handle of this process needs no closing.
    let mine = Facts::of(unsafe { GetCurrentProcess() })?;
    let readers = crate::winconfine::readers_sid_now(profile).map_err(|_| R::Unreadable)?;
    let own: Vec<&str> = std::iter::once(mine.user.as_str())
        .chain(mine.groups.iter().map(String::as_str))
        .collect();
    let agent =
        agent_of(&theirs.restricting, readers.as_deref(), &own).ok_or(R::RestrictingSids)?;
    // The restricting list was judged by `agent_of` just above against what the node would make now; `planned` is the process's own
    // list here on purpose, so `token_checks` checks the rest of decision 2 (level, privileges, user, logon, session, groups, kind).
    token_checks(&theirs, &mine, &theirs.restricting)?;
    let found = crate::winconfine::kept_ledgers_in(ledgers, &agent, holder, profile)?;
    // Query only, not inherited.
    // SAFETY: a NUL-terminated name; closed by `Handle`.
    let job = unsafe { OpenJobObjectW(JOB_OBJECT_QUERY, 0, wide(job).as_ptr()) };
    if job.is_null() {
        return Err(R::NotInJob);
    }
    let job = Handle(job);
    check_job_limits(process.0, job.0)?;
    if crate::conpty::created_of(process.0) != Some(started) {
        return Err(R::StartTime);
    }
    Ok(KeptTakeUp {
        // One form with `kept_jobs_sids` and `kept_ledgers_owned_by` (agent-249's S3 of 5a r2).
        sid: crate::winconfine::sid_key(&agent),
        ledgers: found,
    })
}

/// The agent SID of a kept agent's restricting list (sorted, as [`Facts`] reads it): `Everyone` and `Users` once each, `readers` (this
/// machine's program readers SID now) at most once, and exactly one SID left, of an agent SID's shape and none of `own` (the node's own
/// user and groups, its logon SID among them: the shape alone also fits a user's SID, agent-249's S2 of 5a). Anything else is `None`.
fn agent_of(restricting: &[String], readers: Option<&str>, own: &[&str]) -> Option<String> {
    use crate::winconfine::{EVERYONE, USERS};
    let count = |sid: &str| restricting.iter().filter(|s| s.as_str() == sid).count();
    if count(EVERYONE) != 1 || count(USERS) != 1 || readers.is_some_and(|r| count(r) > 1) {
        return None;
    }
    let rest: Vec<&String> = restricting
        .iter()
        .filter(|s| s.as_str() != EVERYONE && s.as_str() != USERS && Some(s.as_str()) != readers)
        .collect();
    match rest.as_slice() {
        [one]
            if crate::winconfine::agent_sid_shape(one)
                && !own.iter().any(|o| o.eq_ignore_ascii_case(one)) =>
        {
            Some((*one).clone())
        }
        _ => None,
    }
}

/// t-11636 slice 5 (agent-249's M3 of the slice 5 plan): every restricting SID of every process in the kept jobs named `jobs`, read
/// through each job's process list and each process's token, the process checked to be in that job still. Each as
/// `winconfine::sid_key`, the form [`kept_ledgers_owned_by`] gives too. A job whose name is gone is
/// over and adds nothing. `None` when anything else cannot be read (a job, a list, a process that is still there, a token): the caller
/// then takes nothing back, since a ledger it cannot prove unused may be the grants of a live agent's child.
pub fn kept_jobs_sids(jobs: &[&str]) -> Option<std::collections::BTreeSet<String>> {
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_PATH_NOT_FOUND,
    };
    use windows_sys::Win32::System::JobObjects::OpenJobObjectW;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    /// `JOB_OBJECT_QUERY` (winnt.h).
    const JOB_OBJECT_QUERY: u32 = 0x0004;
    let mut sids = std::collections::BTreeSet::new();
    for name in jobs {
        // SAFETY: a NUL-terminated name; closed by `Handle`.
        let job = unsafe { OpenJobObjectW(JOB_OBJECT_QUERY, 0, wide(name).as_ptr()) };
        if job.is_null() {
            match last_error().raw_os_error().map(|c| c as u32) {
                Some(ERROR_FILE_NOT_FOUND) | Some(ERROR_PATH_NOT_FOUND) => continue,
                _ => return None,
            }
        }
        let job = Handle(job);
        for pid in crate::conpty::job_pids(job.0)? {
            // SAFETY: a plain open, not inherited; closed by `Handle`.
            let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            if process.is_null() {
                // Ended since the list was read: it holds no grant any more.
                if last_error().raw_os_error().map(|c| c as u32) == Some(ERROR_INVALID_PARAMETER) {
                    continue;
                }
                return None;
            }
            let process = Handle(process);
            let mut inside = 0i32;
            // SAFETY: live handles and an out pointer.
            if unsafe { IsProcessInJob(process.0, job.0, &mut inside) } == 0 {
                return None;
            }
            // The pid went to another process since the list was read: not this job's.
            if inside == 0 {
                continue;
            }
            sids.extend(
                Facts::of(process.0)
                    .ok()?
                    .restricting
                    .iter()
                    .map(|s| crate::winconfine::sid_key(s)),
            );
        }
    }
    Some(sids)
}

/// t-11636 slice 5: [`crate::winconfine::take_back_kept_ledger`] for the node, once it has proven the kept agent's job over.
pub fn take_back_kept_ledger(path: &std::path::Path, holder: (u32, u64)) -> io::Result<bool> {
    crate::winconfine::take_back_kept_ledger(path, holder)
}

/// t-11636 slice 5 (agent-249's M3): the ACL ledgers the holder `(pid, start time)` owns, each with the agent SID it names (its file
/// name's SID part, in the form [`kept_jobs_sids`] gives). A folder that cannot be read lists nothing.
pub fn kept_ledgers_owned_by(holder: (u32, u64)) -> Vec<(String, std::path::PathBuf)> {
    crate::winconfine::ledgers_owned_by(&crate::winconfine::kept_ledger_dir(), holder)
}

/// t-11636 slice 5b (agent-249's condition 1 of the 5b design): the agent SID of the process `pid`, read from its token's restricting list
/// as [`kept_take_up_check`] reads it (`Everyone` and `Users` once each, this machine's program readers SID now at most once, and one
/// SID of an agent SID's shape that is none of the node's own), in the form [`KeptTakeUp::sid`] gives. Nothing else is checked: this
/// is only which SID the agent's mesh endpoint is made again for, since its token holds that SID whether or not the rest checks out.
/// `None` for anything else, the holder's or this process's own pid, or a process or token that cannot be read.
pub fn kept_agent_sid(pid: u32, holder: u32, profile: &crate::Sandbox) -> Option<String> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    if pid == holder || pid == std::process::id() {
        return None;
    }
    // SAFETY: a plain open, not inherited; closed by `Handle`.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let process = Handle(process);
    let theirs = Facts::of(process.0).ok()?;
    // SAFETY: the pseudo handle of this process needs no closing.
    let mine = Facts::of(unsafe { GetCurrentProcess() }).ok()?;
    let readers = crate::winconfine::readers_sid_now(profile).ok()?;
    let own: Vec<&str> = std::iter::once(mine.user.as_str())
        .chain(mine.groups.iter().map(String::as_str))
        .collect();
    agent_of(&theirs.restricting, readers.as_deref(), &own)
        .map(|sid| crate::winconfine::sid_key(&sid))
}

/// t-11636 slice 5b: whether the kept job named `job` is over, as [`KeptConfinement::end`] reads it (agent-249's M2 of the slice 5
/// plan): `true` only when the name is gone or the job under it is plausibly ours with no process left; `false` while a process is
/// in it; any other answer is an error of its kind, and the caller takes nothing back.
pub fn kept_job_ended(job: &str) -> io::Result<bool> {
    match crate::winconfine::kept_job_state(job) {
        crate::winconfine::KeptJobState::Ended => Ok(true),
        crate::winconfine::KeptJobState::Running => Ok(false),
        crate::winconfine::KeptJobState::Unknown(kind) => Err(io::Error::new(kind, "kept job")),
    }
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

/// t-11636 slice 3 (ADR-0160 Amendment D decision 6): a token the node put in this process's table for one kept start, checked to be a
/// primary token before anything uses it. Owned from then on, and closed once, when dropped: after the process exists, or when the start
/// fails or is refused. A value that fails the check is not owned, and nothing it names is closed (it may name a handle this process
/// holds for something else).
pub struct KeptToken(crate::winconfine::Token);

impl std::fmt::Debug for KeptToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeptToken")
    }
}

impl KeptToken {
    /// The token `value` names in this process, if it is one and primary.
    pub fn import(value: u64) -> io::Result<Self> {
        use windows_sys::Win32::Security::{TokenPrimary, TokenType, TOKEN_TYPE};
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "token");
        let v = usize::try_from(value).map_err(|_| invalid())?;
        if v == 0 || v as HANDLE == INVALID_HANDLE_VALUE {
            return Err(invalid());
        }
        let mut kind: TOKEN_TYPE = 0;
        let mut got = 0u32;
        // SAFETY: reads the type of the object `v` names, if it is a token this process may query; any other value fails the call.
        let ok = unsafe {
            GetTokenInformation(
                v as HANDLE,
                TokenType,
                (&mut kind as *mut TOKEN_TYPE).cast(),
                std::mem::size_of::<TOKEN_TYPE>() as u32,
                &mut got,
            )
        } != 0;
        if !ok || kind != TokenPrimary {
            return Err(invalid());
        }
        Ok(Self(crate::winconfine::Token(v as HANDLE)))
    }
}

/// t-11636 slice 3: a kept start the holder made (decision 1 of Amendment C), its agent created suspended in a new kept job, waiting
/// for the node's check and `Keep`. Dropped before [`Self::resume`], it ends with its job (`TerminateJobObject`): an unkept start never
/// runs, whatever handles to the job others still hold.
pub struct SuspendedStart {
    suspended: Option<Suspended>,
    console: Option<crate::conpty::KeptConsole>,
    /// Pipes: the holder's ends of the agent's input and output.
    pipes: Option<(
        std::os::windows::io::OwnedHandle,
        std::os::windows::io::OwnedHandle,
    )>,
    job: Option<KeptJob>,
    pid: u32,
}

/// What a kept start is once it runs.
pub enum Resumed {
    Terminal(crate::conpty::HeldTerminal),
    Process(crate::winhold::HeldProcess),
}

impl SuspendedStart {
    /// A terminal agent: `config`'s program on a new pseudo-console, its command line, environment and folder made as every held
    /// terminal's (`conpty::command_line`, `held_environment`, `wide_cwd`), its job given the request's limits. `token` is closed once
    /// the process exists, or the start failed.
    pub fn terminal(config: &crate::PtyConfig, token: KeptToken) -> io::Result<Self> {
        let mut command_line = crate::conpty::command_line(config)?;
        let environment = crate::conpty::held_environment(config);
        let cwd = crate::conpty::wide_cwd(config);
        let job = new_kept_job()?;
        set_limits(&job, &crate::conpty::terminal_limits(config))?;
        let console = crate::conpty::KeptConsole::new(config)?;
        let suspended = {
            let _turn = crate::conpty::console_start();
            start_suspended(
                (token.0).0,
                &job,
                &mut command_line,
                &environment,
                cwd.as_deref(),
                KeptStdio::Console(console.hpc()),
            )?
        };
        drop(token);
        let pid = suspended.pid;
        Ok(Self {
            suspended: Some(suspended),
            console: Some(console),
            pipes: None,
            job: Some(job),
            pid,
        })
    }

    /// An agent on pipes: `argv` in `cwd` with exactly `env` (and a default `TERM`, as a terminal's), its standard error the holder's
    /// own where it has one and nothing otherwise.
    pub fn pipes(
        argv: &[String],
        cwd: Option<&std::path::Path>,
        env: &[(String, String)],
        token: KeptToken,
    ) -> io::Result<Self> {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        let mut config = crate::PtyConfig::new(argv.to_vec());
        config.cwd = cwd.map(std::path::Path::to_path_buf);
        config.env = env.to_vec();
        if config.argv.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "argv is empty"));
        }
        let mut command_line = crate::conpty::command_line(&config)?;
        let environment = crate::conpty::held_environment(&config);
        let wide_cwd = crate::conpty::wide_cwd(&config);
        let job = new_kept_job()?;
        let (in_read, in_write) = pipe()?;
        let (out_read, out_write) = pipe()?;
        // The holder's own standard error, as `HeldProcess::start` gives its programs (`Stdio::inherit`): none when it has none.
        // SAFETY: plain call.
        let error = unsafe {
            windows_sys::Win32::System::Console::GetStdHandle(
                windows_sys::Win32::System::Console::STD_ERROR_HANDLE,
            )
        };
        let suspended = start_suspended(
            (token.0).0,
            &job,
            &mut command_line,
            &environment,
            wide_cwd.as_deref(),
            KeptStdio::Pipes {
                input: in_read.0,
                output: out_write.0,
                error,
            },
        )?;
        drop(token);
        // The child has its copies; the holder keeps only its own ends.
        drop((in_read, out_write));
        let pid = suspended.pid;
        let own = |h: Handle| {
            let raw = h.0;
            std::mem::forget(h);
            // SAFETY: a handle this process owns, given up by `h` just above, so it is closed once, by the owned handle.
            unsafe { OwnedHandle::from_raw_handle(raw.cast()) }
        };
        Ok(Self {
            suspended: Some(suspended),
            console: None,
            pipes: Some((own(in_write), own(out_read))),
            job: Some(job),
            pid,
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The kept job's name, recorded for the node's readings and take-up (Amendment C decision 5).
    pub fn job_name(&self) -> &str {
        self.job.as_ref().map_or("", |j| j.name.as_str())
    }

    /// Amendment D decision 5: the process and the job duplicated into the node `peer`, with the least access its check needs (the
    /// process: query and wait; the job: query), never the right to end either; and for a terminal, its two pipe ends as a reference.
    /// Until [`ExportedKept::delivered`], dropping the export closes all of them in the node again.
    pub fn export_to<'a>(&self, peer: &'a crate::ProcessWatch) -> io::Result<ExportedKept<'a>> {
        use windows_sys::Win32::System::Threading::{
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        };
        let (Some(s), Some(job)) = (self.suspended.as_ref(), self.job.as_ref()) else {
            return Err(io::Error::other("not suspended"));
        };
        let theirs = peer.process();
        let mut export = ExportedKept {
            peer,
            values: Vec::new(),
            process: 0,
            job: 0,
            terminal: None,
        };
        export.process = theirs.duplicate_into_with(
            s.process.0,
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
        )? as u64;
        export.values.push(export.process as usize);
        export.job = theirs.duplicate_into_with(job.handle.0, JOB_OBJECT_QUERY)? as u64;
        export.values.push(export.job as usize);
        if let Some(console) = self.console.as_ref() {
            export.terminal = Some(console.terminal()?.export_to(peer)?);
        }
        Ok(export)
    }

    /// Lets the agent run (the node's `Keep`): its thread must have been suspended exactly once ([`Suspended::resume`]); on any failure
    /// the start ends with its job. From here on it is an ordinary held agent, whose job ends with the holder.
    pub fn resume(mut self) -> io::Result<Resumed> {
        let suspended = self
            .suspended
            .take()
            .ok_or_else(|| io::Error::other("not suspended"))?;
        let job = self.job.take().ok_or_else(|| io::Error::other("no job"))?;
        // A failed resume ends the process here (the drop of `suspended`), while `job` still holds the job.
        let process = suspended.resume()?;
        let job = job.handle;
        if let Some(console) = self.console.take() {
            return console
                .into_held(process, job, self.pid)
                .map(Resumed::Terminal);
        }
        let (stdin, stdout) = self
            .pipes
            .take()
            .ok_or_else(|| io::Error::other("no pipes"))?;
        Ok(Resumed::Process(crate::winhold::HeldProcess::from_kept(
            process, self.pid, job, stdin, stdout,
        )))
    }
}

impl Drop for SuspendedStart {
    fn drop(&mut self) {
        // The process first (ended with its job, which `job` still holds), then the console and the pipes, then the job's handle.
        drop(self.suspended.take());
        drop(self.console.take());
        drop(self.pipes.take());
        drop(self.job.take());
    }
}

/// Test-only, for the holder's tests (never called outside them): a primary token of this process only, restricted as the node makes
/// one for a confined agent (a new agent SID, `Everyone` and `Users`, at Low), left in this process's table as a value for `StartKept`
/// to name.
#[doc(hidden)]
pub fn token_for_tests() -> io::Result<u64> {
    let agent = crate::winconfine::random_sid_string()?;
    // SAFETY: the pseudo handle of this process.
    let token = crate::winconfine::restricted_token_from(
        unsafe { GetCurrentProcess() },
        &crate::winconfine::Sid::from_string(&agent)?,
        None,
    )?;
    let value = token.0 as u64;
    std::mem::forget(token);
    Ok(value)
}

/// Test-only. An open slot may since have been reused. Compare with a live copy of the
/// original object when testing that a particular handle was closed.
#[doc(hidden)]
pub fn same_object_for_tests(value: u64, original: u64) -> bool {
    // SAFETY: comparison only. A closed value or a different object does not match.
    unsafe {
        windows_sys::Win32::Foundation::CompareObjectHandles(value as HANDLE, original as HANDLE)
            != 0
    }
}

/// Test-only: whether a handle number in this process's table is occupied.
#[doc(hidden)]
pub fn handle_is_open_for_tests(value: u64) -> bool {
    let Ok(v) = usize::try_from(value) else {
        return false;
    };
    let mut flags = 0u32;
    // SAFETY: reads the handle table only; a value that is no handle fails.
    unsafe { GetHandleInformation(v as HANDLE, &mut flags) != 0 }
}

/// A kept start's handles duplicated into the node for one frame ([`SuspendedStart::export_to`]).
pub struct ExportedKept<'a> {
    peer: &'a crate::ProcessWatch,
    /// What to close in the node if the frame never goes; empty once delivered.
    values: Vec<usize>,
    process: u64,
    job: u64,
    terminal: Option<crate::conpty::ExportedTerminal<'a>>,
}

impl ExportedKept<'_> {
    pub fn process(&self) -> u64 {
        self.process
    }

    pub fn job(&self) -> u64 {
        self.job
    }

    /// The terminal reference for the frame, or nothing (pipes).
    pub fn terminal(&self) -> Vec<u8> {
        self.terminal
            .as_ref()
            .map_or_else(Vec::new, |t| t.bytes().to_vec())
    }

    /// The frame went out: the node owns every duplicate now.
    pub fn delivered(mut self) {
        self.values.clear();
        if let Some(t) = self.terminal.take() {
            t.delivered();
        }
    }
}

impl Drop for ExportedKept<'_> {
    fn drop(&mut self) {
        for v in self.values.drain(..) {
            let _ = self.peer.process().close_theirs(v);
        }
    }
}

/// t-11636 slice 4a (Amendment C decision 1): the node's token for one kept start, made from the holder's primary token (a restricted
/// copy of another process's token cannot be assigned by that process, T1), and the restricting SIDs decision 2 expects of it. Slice 4b
/// makes it in the agent's confinement; until then only the tests make one ([`Self::for_tests`]).
pub struct HolderToken {
    token: crate::winconfine::Token,
    planned: Vec<String>,
}

impl HolderToken {
    /// Test-only (no production caller in slice 4a): a token for a new agent SID made from `holder`'s primary token, restricted as the
    /// node makes one (the agent SID, `Everyone`, `Users`, at Low).
    #[doc(hidden)]
    pub fn for_tests(holder: &crate::ProcessWatch) -> io::Result<Self> {
        let agent = crate::winconfine::random_sid_string()?;
        let token = crate::winconfine::restricted_token_from(
            holder.process().handle(),
            &crate::winconfine::Sid::from_string(&agent)?,
            None,
        )?;
        Ok(Self {
            token,
            planned: vec![agent, "S-1-1-0".into(), "S-1-5-32-545".into()],
        })
    }

    /// The restricting SIDs decision 2 compares the started process's token with.
    pub fn planned(&self) -> &[String] {
        &self.planned
    }

    /// Amendment D decisions 5 and 7: a copy of the token in `holder`'s table, for one `StartKept` to name. `holder` is the process the
    /// link checked (`started` is its start time from `HelloOk`): the start time is read again through the very handle the copy is made
    /// with, so a holder that ended and whose pid now names another process is never given a token. The copy can be assigned as a
    /// process's primary token and read, nothing more (`TOKEN_ASSIGN_PRIMARY`, `TOKEN_DUPLICATE`, `TOKEN_QUERY`; the kept tests start
    /// a real agent with exactly this copy). Until [`PushedToken::sent`], dropping it closes the copy in the holder again.
    pub fn push<'a>(
        &self,
        holder: &'a crate::ProcessWatch,
        started: u64,
    ) -> io::Result<PushedToken<'a>> {
        let theirs = holder.process();
        if theirs.start_time()? != started || theirs.ended(std::time::Duration::ZERO) {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        let value = theirs.duplicate_into_with(self.token.0, TOKEN_PUSHED)?;
        Ok(PushedToken {
            holder,
            value,
            sent: false,
        })
    }
}

/// t-11636 slice 4b (Amendment C decisions 1 and 4): an agent's confinement made for a kept start. The grants, the ledger and the window
/// station entry are made exactly as for the node's own start (`Confinement::new`); only the token is made again, from the holder's
/// primary token, opened through the handle the link pinned by the holder's start time (read again through that handle first, so a
/// holder that ended and whose pid came back is never used). Until [`Self::keep`], dropping this takes everything back, as a failed
/// start of the node's own does; after it, the grants are the kept agent's until [`Self::end`].
pub struct KeptConfinement {
    confinement: crate::winconfine::Confinement,
    token: HolderToken,
}

// SAFETY: as conpty's `Inner`, which holds the node's own start's `Confinement`: the SIDs, ACLs and handles inside are owned by this
// value and are process-wide (no thread affinity); it is moved between threads, never shared, and has no interior mutability. Its drop
// (agent-249's M3, read in `Confinement::drop`), which the node runs on a thread of its own ("kept-end"), uses no thread token, no
// impersonation, no thread-local and no COM: it takes the ledger's named mutex and releases it within the same call (a mutex is owned
// by the thread that took it), changes security on paths and on window station and desktop handles, and frees its SIDs and token.
unsafe impl Send for KeptConfinement {}

impl std::fmt::Debug for KeptConfinement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeptConfinement")
    }
}

impl KeptConfinement {
    /// `sandbox` and `identity` as for the node's own confined start; `holder` and `holder_start` the link's pinned holder.
    pub fn new(
        sandbox: &crate::Sandbox,
        identity: Option<&str>,
        holder: &crate::ProcessWatch,
        holder_start: u64,
    ) -> io::Result<Self> {
        pinned(holder, holder_start)?;
        Self::made(
            crate::winconfine::Confinement::new(sandbox, identity)?,
            holder,
            holder_start,
        )
    }

    /// [`Self::new`] with the ledger kept in `dir` (tests: a scratch folder in place of the user's).
    #[cfg(test)]
    pub(crate) fn in_ledger_dir(
        sandbox: &crate::Sandbox,
        dir: &std::path::Path,
        identity: Option<&str>,
        holder: &crate::ProcessWatch,
        holder_start: u64,
    ) -> io::Result<Self> {
        pinned(holder, holder_start)?;
        Self::made(
            crate::winconfine::Confinement::in_ledger_dir(sandbox, dir, identity)?,
            holder,
            holder_start,
        )
    }

    fn made(
        mut confinement: crate::winconfine::Confinement,
        holder: &crate::ProcessWatch,
        holder_start: u64,
    ) -> io::Result<Self> {
        // Again right before its token is opened. Not a fix for a race (the watch's handle keeps the pid from being reused): a holder
        // that ended while the grants were made is not given a token.
        pinned(holder, holder_start)?;
        confinement.token_from(holder.process().handle())?;
        let token = HolderToken {
            token: duplicate_token(confinement.token())?,
            planned: confinement.restricting_sids(),
        };
        Ok(Self { confinement, token })
    }

    /// The token to push into the holder ([`HolderToken::push`]) and the restricting SIDs decision 2 expects.
    pub fn token(&self) -> &HolderToken {
        &self.token
    }

    /// The agent's SID as text (the hook settings grant's and the ledger's).
    pub fn sid(&self) -> &str {
        self.confinement.sid_text()
    }

    /// Before `Keep`: the ledger names the holder (`owner`, the link's pinned pid and creation time) as its owner, so no node's recovery
    /// takes the grants back while the holder runs. `None` puts this process back, when the kept start failed after it.
    pub fn set_owner(&self, owner: Option<(u32, u64)>) -> io::Result<()> {
        self.confinement.set_owner(owner)
    }

    /// After `Keep` succeeded: the grants are the kept agent's, and dropping this takes nothing back.
    pub fn keep(&mut self) {
        self.confinement.keep();
    }

    /// The kept agent ended while this node runs: once its job (by its recorded name) is proven over, the grants are released, and
    /// dropping this then takes them back and removes the ledger, as at the end of the node's own start. `WouldBlock` while a process is
    /// left in the job; any other error when it cannot be told (the grants stay, for the recovery at the holder's end).
    pub fn end(&mut self, job_name: &str) -> io::Result<()> {
        match crate::winconfine::kept_job_state(job_name) {
            crate::winconfine::KeptJobState::Ended => {
                self.confinement.release();
                Ok(())
            }
            crate::winconfine::KeptJobState::Running => Err(io::ErrorKind::WouldBlock.into()),
            crate::winconfine::KeptJobState::Unknown(kind) => Err(io::Error::new(kind, "kept job")),
        }
    }

    /// The Git file variables the node's own confined start adds to the agent's environment (conpty's start, from the confinement's
    /// Git file): a kept start's request carries them too, so the agent the holder makes gets the same environment. Empty without one.
    pub fn git_config_env(&self) -> Vec<(String, String)> {
        self.confinement
            .git_config()
            .map(|file| crate::git_config_env(file).to_vec())
            .unwrap_or_default()
    }

    /// ADR-0050 Amendment D for a kept start (agent-249's 4b plan): the hook settings grant of this agent, on the node's checked copies
    /// of the suspended agent and its job (`copies`), recorded for `holder` (the link's pinned pid and start time) and the kept job
    /// `job_name`. The caller keeps the agent suspended until this succeeded; a refusal is told by [`crate::hook_grant_refused`], as for
    /// the node's own start.
    pub fn grant_hook_settings(
        &self,
        request: &crate::HookSettings,
        copies: &KeptCopies,
        holder: (u32, u64),
        job_name: &str,
    ) -> io::Result<KeptGrant> {
        crate::winconfine::grant_hook_settings_kept(
            self.sid(),
            request,
            copies.process.0,
            copies.job.0,
            holder,
            job_name,
        )
        .map(KeptGrant)
        .map_err(crate::hook_grant_refusal)
    }
}

/// The hook settings grant of a kept start ([`KeptConfinement::grant_hook_settings`]). Dropping it changes nothing: the grant is the kept
/// agent's until [`Self::take_back`] proves its job over, or the sweep at the holder's end takes it back.
pub struct KeptGrant(crate::winconfine::KeptStartGrant);

// SAFETY: as `KeptConfinement`: owned, process-wide handles and paths, moved between threads, never shared. `KeptStartGrant` has no
// drop of its own: its fields close their handles and free their paths, with no thread token, thread-local or COM (agent-249's M3).
unsafe impl Send for KeptGrant {}

impl std::fmt::Debug for KeptGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the job's name or the journal's path (agent-249's 4b B+C read, M3).
        f.write_str("KeptGrant")
    }
}

impl KeptGrant {
    /// The node's take-back once the kept agent ended while it runs: `WouldBlock` while a process is left in its job (ask again), any
    /// other error when it cannot be told (the grant stays, for the sweep at the holder's end).
    pub fn take_back(&self) -> io::Result<()> {
        self.0.take_back()
    }
}

/// Whether this node may ask its holder for a kept confined start (ADR-0160 Amendments C and D): Windows, with its confinement on.
pub fn holder_keeps_start() -> bool {
    crate::HOLDER_KEEPS_START && crate::winconfine::enabled()
}

/// `NotFound` unless `holder` (the link's pinned holder) still runs and started at `holder_start`, read through its own handle: a holder
/// that ended, and whose pid came back for another process, is never used.
fn pinned(holder: &crate::ProcessWatch, holder_start: u64) -> io::Result<()> {
    let theirs = holder.process();
    if theirs.start_time()? != holder_start || theirs.ended(std::time::Duration::ZERO) {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    Ok(())
}

/// A copy of `token` with the same access, owned by the caller.
fn duplicate_token(token: HANDLE) -> io::Result<crate::winconfine::Token> {
    use windows_sys::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS};
    let mut copy: HANDLE = null_mut();
    // SAFETY: a live token of this process duplicated within it; `copy` receives the new handle.
    if unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            token,
            GetCurrentProcess(),
            &mut copy,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    } == 0
    {
        return Err(last_error());
    }
    Ok(crate::winconfine::Token(copy))
}

/// The access a pushed token copy has: assign as a primary token, duplicate (`CreateProcessAsUserW` makes its own copy) and query.
const TOKEN_PUSHED: u32 = windows_sys::Win32::Security::TOKEN_ASSIGN_PRIMARY
    | windows_sys::Win32::Security::TOKEN_DUPLICATE
    | TOKEN_QUERY;

/// A token copy in the holder's table ([`HolderToken::push`]).
pub struct PushedToken<'a> {
    holder: &'a crate::ProcessWatch,
    value: usize,
    sent: bool,
}

impl PushedToken<'_> {
    /// The value `StartKept` names.
    pub fn value(&self) -> u64 {
        self.value as u64
    }

    /// The whole `StartKept` frame naming it was written: from here on the copy is the holder's, which closes it on every path once it
    /// read the frame (Amendment D decision 7). The node never closes it again: the holder may already have, and the value may name
    /// another of its handles by then.
    pub fn sent(mut self) {
        self.sent = true;
    }
}

impl Drop for PushedToken<'_> {
    fn drop(&mut self) {
        if !self.sent {
            let _ = self.holder.process().close_theirs(self.value);
        }
    }
}

/// t-11636 slice 4a (Amendment D decision 6): the process and the job a `SpawnedKept` names, checked to be what the frame says before
/// anything uses them: the process value is a process whose id is the frame's `pid`, the job value a job that process is in. A value
/// that fails its check is not owned and nothing it names is closed (it may name a handle the node holds for something else); a value
/// that passed is closed (agent-249's read of the plan: close exactly what was verified). Both are closed when this is dropped, which
/// is right after decision 2's check (agent-249's S1 N4: a node-held job copy would keep a dead holder's job alive).
pub struct KeptCopies {
    process: Handle,
    job: Handle,
}

impl std::fmt::Debug for KeptCopies {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeptCopies")
    }
}

impl KeptCopies {
    /// The two values of a `SpawnedKept` for `pid`, from the holder `holder_pid`. `InvalidData` when either fails its check; the process
    /// value is closed then only if it passed. A `pid` that is the holder's or this process's own is refused before any value is read
    /// (agent-249's read of 4a): the node holds handles to both (its watch of the holder), and an import that verified one of them
    /// would close it.
    pub fn import(holder_pid: u32, pid: u32, process: u64, job: u64) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "kept handles");
        let value = |v: u64| {
            usize::try_from(v)
                .ok()
                .filter(|&v| v != 0 && v as HANDLE != INVALID_HANDLE_VALUE)
                .map(|v| v as HANDLE)
        };
        let (Some(p), Some(j)) = (value(process), value(job)) else {
            return Err(invalid());
        };
        if p == j || pid == 0 || pid == holder_pid || pid == std::process::id() {
            return Err(invalid());
        }
        // SAFETY: reads the id of the process `p` names, if it is a process handle this process holds; any other value answers 0.
        if unsafe { GetProcessId(p) } != pid {
            return Err(invalid());
        }
        // Verified: the process value is the frame's process, so it is owned (and closed) from here on.
        let process = Handle(p);
        let mut inside = 0i32;
        // SAFETY: `p` is a process handle (checked above); `j` is only a value: a value that is no job fails the call.
        if unsafe { IsProcessInJob(p, j, &mut inside) } == 0 || inside == 0 {
            drop(process);
            return Err(invalid());
        }
        Ok(Self {
            process,
            job: Handle(j),
        })
    }

    /// Decision 2's check ([`check_kept_start`]) on these two handles: the process's start time, or why it is refused (`PermissionDenied`,
    /// the refusal's name as the message).
    pub fn check(&self, planned: &[String]) -> io::Result<u64> {
        check_kept_start(self.process.0, self.job.0, planned)
            .map_err(|why| io::Error::new(io::ErrorKind::PermissionDenied, format!("{why:?}")))
    }

    /// Test-only: the two values, to tell afterwards whether they were closed.
    #[doc(hidden)]
    pub fn values_for_tests(&self) -> (u64, u64) {
        (self.process.0 as u64, self.job.0 as u64)
    }
}

/// `JOB_OBJECT_QUERY` (winnt.h).
const JOB_OBJECT_QUERY: u32 = 0x0004;

/// Sets `info` on the kept job `job` (a terminal's limits; kill-on-close and no breakaway stay, as decision 2 checks).
fn set_limits(job: &KeptJob, info: &JOBOBJECT_EXTENDED_LIMIT_INFORMATION) -> io::Result<()> {
    // SAFETY: `info` is the structure the class names, with its size.
    if unsafe {
        SetInformationJobObject(
            job.handle.0,
            JobObjectExtendedLimitInformation,
            (info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(last_error());
    }
    Ok(())
}

/// A new anonymous pipe: its read end, then its write end, neither inheritable.
fn pipe() -> io::Result<(Handle, Handle)> {
    let (mut r, mut w) = (null_mut(), null_mut());
    // SAFETY: out pointers; no security attributes, so neither end is inheritable.
    if unsafe { windows_sys::Win32::System::Pipes::CreatePipe(&mut r, &mut w, null(), 0) } == 0 {
        return Err(last_error());
    }
    Ok((Handle(r), Handle(w)))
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

    // ----- t-11636 slice 3: the kept start the holder makes -----

    /// The node's side in one process: this process watched as the node, and a token as the node makes it, put in "the holder's"
    /// table (this process's) as a value.
    fn me() -> crate::ProcessWatch {
        let pid = std::process::id();
        crate::ProcessWatch::open(pid, crate::process_start_time(pid).unwrap()).unwrap()
    }

    fn kept_token() -> (KeptToken, Vec<String>) {
        let (token, plan) = token_and_plan();
        let value = token.0 as u64;
        // The value is the import's from now on.
        std::mem::forget(token);
        (KeptToken::import(value).unwrap(), plan)
    }

    fn handle_is_open(h: HANDLE) -> bool {
        let mut flags = 0u32;
        // SAFETY: reads the handle table only.
        unsafe { GetHandleInformation(h, &mut flags) != 0 }
    }

    fn wait(h: HANDLE, ms: u32) -> bool {
        // SAFETY: a handle with SYNCHRONIZE, or a value that fails the wait.
        unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(h, ms) == 0 }
    }

    fn env() -> Vec<(String, String)> {
        std::env::vars().collect()
    }

    /// Decision 6: only a primary token is taken. A pipe, an impersonation token and nonsense are refused, and the value is not
    /// closed (it may be a handle this process holds for something else).
    #[test]
    fn only_a_primary_token_is_imported_and_a_refused_value_is_not_closed() {
        use windows_sys::Win32::Security::{
            DuplicateTokenEx, SecurityImpersonation, TokenImpersonation, TOKEN_ALL_ACCESS,
        };
        let (r, _w) = pipes();
        assert!(KeptToken::import(r.0 as u64).is_err());
        assert!(handle_is_open(r.0), "a refused value is never closed");
        let (token, _) = token_and_plan();
        let mut imp: HANDLE = null_mut();
        // SAFETY: a live token and an out pointer.
        assert_ne!(
            unsafe {
                DuplicateTokenEx(
                    token.0,
                    TOKEN_ALL_ACCESS,
                    null(),
                    SecurityImpersonation,
                    TokenImpersonation,
                    &mut imp,
                )
            },
            0
        );
        let imp = crate::winconfine::Token(imp);
        assert!(KeptToken::import(imp.0 as u64).is_err());
        assert!(handle_is_open(imp.0));
        for v in [0u64, u64::MAX, 0x1234_5678] {
            assert!(KeptToken::import(v).is_err());
        }
        let value = token.0;
        std::mem::forget(token);
        let kept = KeptToken::import(value as u64).unwrap();
        drop(kept);
        assert!(
            !handle_is_open(value),
            "an imported token is closed once, when dropped"
        );
    }

    /// Point 6: the node's copies can query and wait, never end the start; decision 2's check passes on exactly those copies. An
    /// unkept start that is dropped ends (its process is seen to end through the node's copy).
    #[test]
    fn a_kept_start_is_exported_with_least_rights_and_an_unkept_one_ends() {
        use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
        use windows_sys::Win32::System::Threading::TerminateProcess;
        let (token, plan) = kept_token();
        let s = SuspendedStart::pipes(
            &["cmd.exe".into(), "/d".into(), "/c".into(), "exit 4".into()],
            None,
            &env(),
            token,
        )
        .unwrap();
        assert!(kept_job_name_ok(s.job_name()));
        let node = me();
        let export = s.export_to(&node).unwrap();
        assert!(export.terminal().is_empty());
        let (process, job) = (export.process() as HANDLE, export.job() as HANDLE);
        // SAFETY: the node's copies (this process's), duplicated with query and wait access only.
        unsafe {
            assert_eq!(TerminateProcess(process, 1), 0);
            assert_eq!(GetLastError(), ERROR_ACCESS_DENIED);
            assert_eq!(TerminateJobObject(job, 1), 0);
            assert_eq!(GetLastError(), ERROR_ACCESS_DENIED);
        }
        check_kept_start(process, job, &plan).unwrap();
        assert!(!wait(process, 300), "suspended until kept");
        export.delivered();
        drop(s);
        assert!(wait(process, 10_000), "an unkept start ends when dropped");
        // SAFETY: the node's own copies, closed once.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(process);
            windows_sys::Win32::Foundation::CloseHandle(job);
        }
    }

    fn kept_job_name_ok(name: &str) -> bool {
        name.len() == 17 + 32
            && name.starts_with("Local\\agora-keep-")
            && name[17..]
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    /// An export that is not delivered closes the node's copies again (agent-249's point 2, the platform half).
    #[test]
    fn an_undelivered_export_leaves_nothing_in_the_node() {
        let (token, _) = kept_token();
        let s = SuspendedStart::pipes(
            &["cmd.exe".into(), "/d".into(), "/c".into(), "exit 0".into()],
            None,
            &env(),
            token,
        )
        .unwrap();
        let node = me();
        let export = s.export_to(&node).unwrap();
        let (process, job) = (export.process() as HANDLE, export.job() as HANDLE);
        assert!(handle_is_open(process) && handle_is_open(job));
        drop(export);
        assert!(!handle_is_open(process) && !handle_is_open(job));
    }

    /// Point 8: a kept agent on pipes runs only once resumed, and its output comes through the holder's ends.
    #[test]
    fn a_kept_agent_on_pipes_runs_once_resumed() {
        use std::io::Read;
        let (token, _) = kept_token();
        let s = SuspendedStart::pipes(
            &[
                "cmd.exe".into(),
                "/d".into(),
                "/c".into(),
                "echo kept& exit 5".into(),
            ],
            None,
            &env(),
            token,
        )
        .unwrap();
        let Resumed::Process(mut p) = s.resume().unwrap() else {
            panic!("pipes resume as a process");
        };
        let (stdin, mut stdout) = p.take_io().unwrap();
        drop(stdin);
        let mut out = String::new();
        stdout.read_to_string(&mut out).unwrap();
        assert!(out.contains("kept"), "{out:?}");
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let status = loop {
            if let Some(s) = p.try_wait().unwrap() {
                break s;
            }
            assert!(std::time::Instant::now() < end, "it ends");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(status.code, Some(5));
    }

    /// t-11636 slice 5c (agent-249's M3 of the slice 5 plan, and condition 7 of the 5c plan): a kept job's SIDs are read from every
    /// process in it, not from its first one: the kept start runs a child, both are listed, and the agent's SID is read; once the job
    /// is over (its last handle closed, kill-on-close), its name is gone and nothing is read for it. A synthetic agent SID in a token
    /// this test makes and a real job; no ACL changes. Not staged here: a start that ends while its child runs on (cmd's `start`
    /// starts nothing under this test's token); the reading does not depend on which process of the job ended.
    #[test]
    fn a_kept_jobs_sids_are_read_from_every_process_in_it_until_it_ends() {
        use windows_sys::Win32::System::JobObjects::OpenJobObjectW;
        let (token, plan) = kept_token();
        let s = SuspendedStart::pipes(
            &[
                "cmd.exe".into(),
                "/d".into(),
                "/c".into(),
                "cmd.exe /d /c for /l %i in (1,1,29999999) do @rem".into(),
            ],
            None,
            &env(),
            token,
        )
        .unwrap();
        let name = s.job_name().to_string();
        let Resumed::Process(p) = s.resume().unwrap() else {
            panic!("pipes resume as a process");
        };
        let agent = crate::winconfine::sid_key(&plan[0]);
        let pids = || {
            // SAFETY: a NUL-terminated name; closed by `Handle`.
            let job = unsafe { OpenJobObjectW(0x0004, 0, wide(&name).as_ptr()) };
            (!job.is_null())
                .then(|| crate::conpty::job_pids(Handle(job).0))
                .flatten()
                .unwrap_or_default()
        };
        // The start and its child, both `cmd.exe` in the job (a console host may be there too); the SID is read from them.
        let cmds = || {
            pids()
                .into_iter()
                .filter(|pid| {
                    crate::winproc::image_path(*pid).is_ok_and(|i| {
                        i.file_name()
                            .is_some_and(|n| n.eq_ignore_ascii_case("cmd.exe"))
                    })
                })
                .count()
        };
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !pids().contains(&p.pid()) || cmds() < 2 {
            assert!(
                std::time::Instant::now() < end,
                "the child starts in the job"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let sids = kept_jobs_sids(&[&name]).expect("a kept job with its processes is read");
        assert!(sids.contains(&agent), "{sids:?}");
        // The job's last handle goes with the kept process: its processes end with it and the name is gone.
        drop(p);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let now = kept_jobs_sids(&[&name]).expect("a gone job reads as over");
            if !now.contains(&agent) {
                break;
            }
            assert!(std::time::Instant::now() < end, "the job ends");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// N5 (agent-249): a kept terminal agent on a real pseudo-console: nothing is written before it is resumed, its output comes
    /// through the console after, and its exit code is read.
    #[test]
    fn a_kept_terminal_agent_runs_on_its_console_once_resumed() {
        let (token, _) = kept_token();
        let mut config = crate::PtyConfig::new(vec![
            "cmd.exe".into(),
            "/d".into(),
            "/c".into(),
            "echo on-console& exit 3".into(),
        ]);
        config.env = env();
        let s = SuspendedStart::terminal(&config, token).unwrap();
        let node = me();
        let export = s.export_to(&node).unwrap();
        assert_eq!(export.terminal().len(), 17, "a terminal reference");
        let process = export.process() as HANDLE;
        export.delivered();
        assert!(!wait(process, 300), "suspended until kept");
        let Resumed::Terminal(mut t) = s.resume().unwrap() else {
            panic!("a terminal resumes as a terminal");
        };
        let mut seen = crate::held::HeldBuffer::default();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let status = loop {
            let ended = t.drain(&mut seen).unwrap();
            if let Some(s) = t.try_wait().unwrap() {
                if ended || std::time::Instant::now() > end {
                    break s;
                }
            }
            assert!(std::time::Instant::now() < end, "it ends");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let text = String::from_utf8_lossy(&seen.clone().into_vec()).into_owned();
        assert!(text.contains("on-console"), "{text:?}");
        assert_eq!(status.code, Some(3));
        // SAFETY: the node's own copy, closed once.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(process) };
    }

    /// Slice 4a (agent-249's read of 4a): a `SpawnedKept` that names the holder itself (its pid) or this process is refused before any
    /// value is read, so a handle the node holds to either (its watch of the holder) is never closed by an import; the same values for
    /// another process pass, and are closed with the import.
    #[test]
    fn an_import_naming_the_holder_or_this_process_closes_nothing() {
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        let (token, _) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (s, _i, _o) = start(token.0, &job);
        let dup = |h: HANDLE| {
            let mut d: HANDLE = null_mut();
            // SAFETY: duplicates a live handle within this process; `d` receives it.
            let ok = unsafe {
                DuplicateHandle(
                    GetCurrentProcess(),
                    h,
                    GetCurrentProcess(),
                    &mut d,
                    0,
                    0,
                    DUPLICATE_SAME_ACCESS,
                )
            };
            assert_ne!(ok, 0);
            d as u64
        };
        let (p, j) = (dup(s.process.0), dup(job.handle.0));
        // The holder's pid: the agent's process here stands for the holder the node watches.
        assert!(KeptCopies::import(s.pid, s.pid, p, j).is_err());
        assert!(handle_is_open_for_tests(p) && handle_is_open_for_tests(j));
        // This process's own pid, with a handle to this process the node holds.
        // SAFETY: plain call; the handle is closed below.
        let me = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, std::process::id()) };
        assert!(!me.is_null());
        assert!(KeptCopies::import(1, std::process::id(), me as u64, j).is_err());
        assert!(handle_is_open_for_tests(me as u64) && handle_is_open_for_tests(j));
        drop(Handle(me));
        drop(KeptCopies::import(1, s.pid, p, j).unwrap());
        assert!(!handle_is_open_for_tests(p) && !handle_is_open_for_tests(j));
    }

    // ----- t-11636 slice 4b step 1 (agent-249's WHITE run, before any wiring): the hook settings grant of a kept start -----

    /// Whether a thread wearing `token` (the agent's primary token, as an impersonation copy) may open `path` for reading: the access
    /// check the agent's own open meets, without starting a process (a Low restricted program may not start at all without a window
    /// station entry, which WHITE's tests do not make).
    fn reads_as(token: HANDLE, path: &std::path::Path) -> bool {
        use windows_sys::Win32::Security::{
            DuplicateTokenEx, RevertToSelf, SecurityImpersonation, TokenImpersonation,
            TOKEN_IMPERSONATE,
        };
        use windows_sys::Win32::System::Threading::SetThreadToken;
        let mut imp: HANDLE = null_mut();
        // SAFETY: a live token with TOKEN_DUPLICATE and an out pointer.
        let ok = unsafe {
            DuplicateTokenEx(
                token,
                TOKEN_IMPERSONATE | TOKEN_QUERY,
                null(),
                SecurityImpersonation,
                TokenImpersonation,
                &mut imp,
            )
        };
        assert_ne!(ok, 0);
        let imp = Handle(imp);
        let raw = imp.0 as usize;
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            // SAFETY: an impersonation token that outlives this thread (joined below), on this thread only.
            assert_ne!(unsafe { SetThreadToken(null(), raw as HANDLE) }, 0);
            let read = std::fs::read(&path).is_ok();
            // SAFETY: undoes this thread's impersonation.
            unsafe { RevertToSelf() };
            read
        })
        .join()
        .unwrap()
    }

    /// A scratch hooks folder with `settings.json`, and a journal folder, both owner-only.
    fn hook_scratch(tag: &str) -> (std::path::PathBuf, crate::HookSettings) {
        let root =
            std::env::temp_dir().join(format!("agora-kept-grant-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let hooks = root.join("hooks");
        crate::windows::create_dir_owner_only(&hooks).unwrap();
        crate::write_private(&hooks.join("settings.json"), b"{}").unwrap();
        let request = crate::HookSettings {
            root: hooks,
            names: vec!["settings.json".into()],
            journal: root.join("journal"),
        };
        (root, request)
    }

    /// The node's copies of a kept start, as `export_to` makes them (query and wait; query).
    fn node_copies(s: &Suspended, job: &KeptJob) -> (Handle, Handle) {
        use windows_sys::Win32::Foundation::DuplicateHandle;
        use windows_sys::Win32::System::Threading::{
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        };
        let copy = |h: HANDLE, access: u32| {
            let mut d: HANDLE = null_mut();
            // SAFETY: duplicates a live handle within this process with less access; `d` receives it.
            let ok = unsafe {
                DuplicateHandle(
                    GetCurrentProcess(),
                    h,
                    GetCurrentProcess(),
                    &mut d,
                    access,
                    0,
                    0,
                )
            };
            assert_ne!(ok, 0);
            Handle(d)
        };
        (
            copy(
                s.process.0,
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            ),
            copy(job.handle.0, JOB_OBJECT_QUERY),
        )
    }

    fn this_process() -> (u32, u64) {
        // SAFETY: the pseudo handle of this process.
        let start = crate::conpty::created_of(unsafe { GetCurrentProcess() }).unwrap();
        (std::process::id(), start)
    }

    fn wait_exit(process: &Handle) {
        // SAFETY: a live handle.
        assert_eq!(
            unsafe {
                windows_sys::Win32::System::Threading::WaitForSingleObject(process.0, 30_000)
            },
            0
        );
    }

    /// Step 1: a kept start's grant, made on the node's query-only copies, names the holder (here this process, which holds the job)
    /// in a version 2 record; the agent's token reads the settings file only while it is granted; a second node's sweep keeps it while
    /// the holder runs; while a process is in the job the node's take-back waits; once the agent ended (the holder still holding the
    /// job), the job is proven over by its name and the grant is taken back.
    #[test]
    fn a_kept_starts_grant_names_its_holder_and_is_taken_back_once_its_job_is_over() {
        let (root, request) = hook_scratch("over");
        let settings = request.root.join("settings.json");
        let (token, plan) = token_and_plan();
        assert!(
            !reads_as(token.0, &settings),
            "not readable before the grant"
        );
        let job = new_kept_job().unwrap();
        let (s, _i, _o) = start(token.0, &job);
        let (process, job_copy) = node_copies(&s, &job);
        let grant = crate::winconfine::grant_hook_settings_kept(
            &plan[0],
            &request,
            process.0,
            job_copy.0,
            this_process(),
            &job.name,
        )
        .unwrap();
        drop((process, job_copy));
        assert!(reads_as(token.0, &settings), "readable once granted");
        let kept: Vec<_> = crate::winconfine::hook_grants_kept(&request.journal)
            .into_iter()
            .map(|k| (k.sid, k.holder, k.reason))
            .collect();
        assert_eq!(
            kept,
            vec![(plan[0].clone(), Some(std::process::id()), "holder-running")]
        );
        assert_eq!(
            crate::winconfine::sweep_hook_grants(&request.root, &request.journal).unwrap(),
            crate::HookSweep {
                cleaned: 0,
                kept: 1
            },
            "a second node's sweep keeps it while the holder runs"
        );
        assert_eq!(
            crate::winconfine::kept_job_state(&job.name),
            crate::winconfine::KeptJobState::Running
        );
        assert_eq!(
            grant.take_back().unwrap_err().kind(),
            io::ErrorKind::WouldBlock,
            "a process is still in the job"
        );
        let ran = s.resume().unwrap();
        wait_exit(&ran);
        // The agent ended; the holder (this process) still holds the job, so the name is there and the job has no process left.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while crate::winconfine::kept_job_state(&job.name) != crate::winconfine::KeptJobState::Ended
        {
            assert!(std::time::Instant::now() < deadline, "the job empties");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        grant.take_back().unwrap();
        assert!(!reads_as(token.0, &settings), "taken back");
        assert!(crate::winconfine::hook_grants_kept(&request.journal).is_empty());
        drop(job);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Step 1 (agent-249's addition): an agent whose child outlives it keeps its grant until the child has ended.
    #[test]
    fn a_kept_starts_grant_stays_while_a_child_outlives_the_agent() {
        let (root, request) = hook_scratch("child");
        let settings = request.root.join("settings.json");
        let (token, plan) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (in_r, _in_w) = pipes();
        let (_out_r, out_w) = pipes();
        // The agent leaves a child that runs about 3 s, and ends at once.
        let mut cmd = wide("cmd.exe /d /c start \"\" /b ping -n 4 127.0.0.1 & exit 0");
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
        let (process, job_copy) = node_copies(&s, &job);
        let grant = crate::winconfine::grant_hook_settings_kept(
            &plan[0],
            &request,
            process.0,
            job_copy.0,
            this_process(),
            &job.name,
        )
        .unwrap();
        drop((process, job_copy));
        let ran = s.resume().unwrap();
        wait_exit(&ran);
        // The child is in the job (kill-on-close, no breakaway), so the job is not over while it runs and the grant stays.
        let mut waited = false;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            match grant.take_back() {
                Ok(()) => break,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    waited = true;
                    assert!(reads_as(token.0, &settings), "kept while the child runs");
                }
                Err(e) => panic!("{e}"),
            }
            assert!(std::time::Instant::now() < deadline, "the child ends");
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(!reads_as(token.0, &settings));
        assert!(
            waited,
            "the child outlived the agent, and the grant waited for it"
        );
        drop(job);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Step 1: the holder's end takes the grant back through every node's startup sweep, with no take-back by the node (a node that
    /// stopped meanwhile). The holder here is a separate process, ended by the test.
    #[test]
    fn a_kept_starts_grant_is_swept_once_its_holder_is_gone() {
        let (root, request) = hook_scratch("swept");
        let settings = request.root.join("settings.json");
        let (token, plan) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (s, _i, _o) = start(token.0, &job);
        let (process, job_copy) = node_copies(&s, &job);
        let mut holder = std::process::Command::new("ping.exe")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let holder_start = {
            use std::os::windows::io::AsRawHandle;
            crate::conpty::created_of(holder.as_raw_handle() as HANDLE).unwrap()
        };
        let grant = crate::winconfine::grant_hook_settings_kept(
            &plan[0],
            &request,
            process.0,
            job_copy.0,
            (holder.id(), holder_start),
            &job.name,
        )
        .unwrap();
        drop((process, job_copy, grant));
        assert!(
            reads_as(token.0, &settings),
            "a dropped grant changes nothing"
        );
        assert_eq!(
            crate::winconfine::sweep_hook_grants(&request.root, &request.journal)
                .unwrap()
                .kept,
            1
        );
        let _ = holder.kill();
        holder.wait().unwrap();
        drop(s);
        drop(job);
        assert_eq!(
            crate::winconfine::sweep_hook_grants(&request.root, &request.journal).unwrap(),
            crate::HookSweep {
                cleaned: 1,
                kept: 0
            }
        );
        assert!(!reads_as(token.0, &settings));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Step 1 (agent-249's point 1 and 2): what a name tells. Not found: over. A job under the name that the node may not open (a deny
    /// DACL, as a squatter could make one): unknown, kept. One with other limits and no process: unknown, kept. Ours with a process:
    /// running; ours empty: over.
    #[test]
    fn a_kept_jobs_name_tells_over_only_when_it_is_gone_or_ours_and_empty() {
        use crate::winconfine::{kept_job_state, KeptJobState};
        use windows_sys::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
        use windows_sys::Win32::System::JobObjects::CreateJobObjectW;
        let name = |tag: &str| format!("Local\\agora-keep-test-{tag}-{}", std::process::id());
        assert_eq!(kept_job_state(&name("none")), KeptJobState::Ended);
        // Denied: a protected, empty DACL.
        let denied = name("denied");
        let mut sd: *mut c_void = null_mut();
        let sddl = wide("D:P");
        // SAFETY: a NUL-terminated SDDL string and an out pointer; freed with LocalFree below.
        assert_ne!(
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    sddl.as_ptr(),
                    SDDL_REVISION_1,
                    &mut sd,
                    null_mut(),
                )
            },
            0
        );
        let attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let wname = wide(&denied);
        // SAFETY: valid attributes and a NUL-terminated name.
        let squat = Handle(unsafe { CreateJobObjectW(&attrs, wname.as_ptr()) });
        // SAFETY: the descriptor LocalAlloc gave above.
        unsafe { windows_sys::Win32::Foundation::LocalFree(sd) };
        assert!(!squat.0.is_null());
        assert_eq!(
            kept_job_state(&denied),
            KeptJobState::Unknown(io::ErrorKind::PermissionDenied)
        );
        drop(squat);
        // Other limits (none), no process: not ours.
        let other = name("other");
        let wname = wide(&other);
        // SAFETY: no attributes and a NUL-terminated name.
        let plain = Handle(unsafe { CreateJobObjectW(null(), wname.as_ptr()) });
        assert!(!plain.0.is_null());
        assert_eq!(
            kept_job_state(&other),
            KeptJobState::Unknown(io::ErrorKind::InvalidData)
        );
        drop(plain);
        // Ours: running with its suspended process, over once it ended.
        let (token, _) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (s, _i, _o) = start(token.0, &job);
        assert_eq!(kept_job_state(&job.name), KeptJobState::Running);
        drop(s);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while kept_job_state(&job.name) != KeptJobState::Ended {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        drop(job);
        assert_eq!(kept_job_state(&name("none")), KeptJobState::Ended);
    }

    /// Step 1 (agent-249's read of the result, point 2): an install refused by the preflight, after the first object was checked, leaves
    /// nothing: here the grant covers a folder and the file in it, and the file lets `Everyone` write. No journal
    /// record is left, and neither object has an entry for the agent's SID. (A failure while the entries are written rolls back in
    /// reverse through the same code as the node's own start: `hook_acl::apply`, tested by
    /// `rollback_continues_in_reverse_after_a_cleanup_failure`.)
    #[test]
    fn a_kept_starts_grant_refused_by_the_preflight_leaves_nothing() {
        let (root, mut request) = hook_scratch("partway");
        let folder = request.root.join("sub");
        crate::windows::create_dir_owner_only(&folder).unwrap();
        let settings = folder.join("settings.json");
        crate::write_private(&settings, b"{}").unwrap();
        let status = std::process::Command::new("icacls.exe")
            .arg(&settings)
            .args(["/grant", "*S-1-1-0:(M)"])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
        request.names = vec!["sub".into(), "settings.json".into()];
        let (token, plan) = token_and_plan();
        let job = new_kept_job().unwrap();
        let (s, _i, _o) = start(token.0, &job);
        let (process, job_copy) = node_copies(&s, &job);
        let refused = crate::winconfine::grant_hook_settings_kept(
            &plan[0],
            &request,
            process.0,
            job_copy.0,
            this_process(),
            &job.name,
        );
        assert!(refused.is_err());
        assert!(crate::winconfine::hook_grants_kept(&request.journal).is_empty());
        for object in [&folder, &settings] {
            let acl = std::process::Command::new("icacls.exe")
                .arg(object)
                .output()
                .unwrap();
            let acl = String::from_utf8_lossy(&acl.stdout);
            assert!(
                !acl.contains(plan[0].as_str()),
                "no entry for the agent: {acl}"
            );
        }
        drop((process, job_copy, s, job));
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// t-11636 slice 5: which restricting lists name exactly one agent (agent-249's S4 of the slice 5 plan).
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod take_up_sid_tests {
    use super::agent_of;
    use crate::winconfine::{random_sid_string, EVERYONE, USERS};

    fn sorted(sids: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = sids.iter().map(|s| s.to_string()).collect();
        v.sort();
        v
    }

    #[test]
    fn one_agent_sid_beside_everyone_users_and_the_readers_sid_now() {
        let (agent, readers) = (random_sid_string().unwrap(), random_sid_string().unwrap());
        assert_eq!(
            agent_of(&sorted(&[&agent, EVERYONE, USERS]), None, &[]),
            Some(agent.clone())
        );
        assert_eq!(
            agent_of(
                &sorted(&[&agent, &readers, EVERYONE, USERS]),
                Some(&readers),
                &[]
            ),
            Some(agent.clone())
        );
        // No program tree read through the readers SID in this run: the list holds none, which is fine.
        assert_eq!(
            agent_of(&sorted(&[&agent, EVERYONE, USERS]), Some(&readers), &[]),
            Some(agent)
        );
    }

    #[test]
    fn any_other_list_names_no_agent() {
        let (agent, other) = (random_sid_string().unwrap(), random_sid_string().unwrap());
        let refused: Vec<(&str, Vec<String>, Option<&str>)> = vec![
            (
                "an extra SID",
                sorted(&[&agent, &other, EVERYONE, USERS]),
                None,
            ),
            (
                "a readers SID that is not this machine's now",
                sorted(&[&agent, &other, EVERYONE, USERS]),
                Some("S-1-5-21-9-9-9-9"),
            ),
            ("no Users", sorted(&[&agent, EVERYONE]), None),
            ("no Everyone", sorted(&[&agent, USERS]), None),
            (
                "Users twice",
                sorted(&[&agent, EVERYONE, USERS, USERS]),
                None,
            ),
            ("no agent SID", sorted(&[EVERYONE, USERS]), None),
            (
                "only the readers SID",
                sorted(&[&other, EVERYONE, USERS]),
                Some(&other),
            ),
            (
                "a SID of another shape",
                sorted(&["S-1-5-32-544", EVERYONE, USERS]),
                None,
            ),
            ("not restricted at all", Vec::new(), None),
        ];
        for (what, list, readers) in refused {
            assert_eq!(agent_of(&list, readers, &[]), None, "{what}");
        }
    }

    /// agent-249's S1 of 5a: a plain process (unrestricted, Medium) is refused for its restricting list, before the ledger folder is
    /// read (here it does not exist, which would answer `Unreadable`) and before any job is opened.
    #[test]
    fn a_plain_process_is_refused_for_its_list_before_the_ledgers_and_the_job() {
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "ping -n 5 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let dir =
            std::env::temp_dir().join(format!("agora-ktu-plain-{}-missing", std::process::id()));
        let got = super::take_up_check_in(
            &dir,
            child.id(),
            (1, 1),
            "Local\\agora-keep-00000000000000000000000000000000",
            &crate::Sandbox::default(),
        );
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(got, Err(crate::KeptTakeUpRefusal::RestrictingSids));
    }

    /// agent-249's S2 of 5a r2: the refusal of the node's own groups covers its logon SID only if the token's normal groups, as `Facts`
    /// reads them, hold it.
    #[test]
    fn the_nodes_own_groups_hold_its_logon_sid() {
        // SAFETY: the pseudo handle of this process needs no closing.
        let mine = super::Facts::of(unsafe { super::GetCurrentProcess() }).unwrap();
        assert!(
            mine.groups.iter().any(|g| g.starts_with("S-1-5-5-")),
            "{:?}",
            mine.groups
        );
    }

    /// agent-249's S2 of 5a: a list restricted to the node's own user's SID (or one of its groups, the logon SID) has the shape of an
    /// agent SID but is never taken as one.
    #[test]
    fn the_nodes_own_user_or_group_is_never_the_agent() {
        let user = "S-1-5-21-1111111111-2222222222-3333333333-1001";
        let logon = "S-1-5-21-4-5-6-7";
        assert_eq!(
            agent_of(&sorted(&[user, EVERYONE, USERS]), None, &[user, logon]),
            None
        );
        assert_eq!(
            agent_of(&sorted(&[logon, EVERYONE, USERS]), None, &[user, logon]),
            None
        );
        // Compared without case: one spelling of the node's own SID is still its own.
        assert_eq!(
            agent_of(
                &sorted(&[user, EVERYONE, USERS]),
                None,
                &[&user.to_lowercase()]
            ),
            None
        );
        assert_eq!(
            agent_of(&sorted(&[user, EVERYONE, USERS]), None, &[logon]),
            Some(user.to_string())
        );
    }
}
