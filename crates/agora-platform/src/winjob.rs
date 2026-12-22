//! ADR-0197 §5 step 3 on Windows (t-11956): a job's tree in its job object, at a lower priority and under a memory cap, and how it ended.
//!
//! - **Priority:** the job object's `JOB_OBJECT_LIMIT_PRIORITY_CLASS` at `BELOW_NORMAL_PRIORITY_CLASS` (ADR-0197 §5), which every process
//!   in the job takes and none can raise; the first process also gets the very low memory and I/O priorities, which the processes it
//!   starts inherit (measured in the tests below).
//! - **Memory:** `JOB_OBJECT_LIMIT_JOB_MEMORY`, the committed memory of the whole tree. Windows does not end a process at the cap: an
//!   allocation over it fails, and the program usually ends with an error of its own. A completion port on the job hears the system's
//!   memory-limit messages, so the job can be told as ended at its cap.
//! - Both are set while the first process is still suspended, so they are in force from its first instruction.

use std::io;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_MORE_DATA, HANDLE, INVALID_HANDLE_VALUE, NTSTATUS,
};
use windows_sys::Win32::System::JobObjects::{
    JobObjectAssociateCompletionPortInformation, JobObjectBasicAccountingInformation,
    JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
    JobObjectLimitViolationInformation, QueryInformationJobObject, SetInformationJobObject,
    JOBOBJECT_ASSOCIATE_COMPLETION_PORT, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOBOBJECT_LIMIT_VIOLATION_INFORMATION, JOB_OBJECT_LIMIT_JOB_MEMORY,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PRIORITY_CLASS,
};
use windows_sys::Win32::System::Threading::{
    ProcessMemoryPriority, SetProcessInformation, BELOW_NORMAL_PRIORITY_CLASS,
    MEMORY_PRIORITY_INFORMATION, MEMORY_PRIORITY_VERY_LOW,
};
use windows_sys::Win32::System::IO::{
    CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED,
};

/// The job messages a memory cap posts (winnt.h `JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT`, `JOB_OBJECT_MSG_JOB_MEMORY_LIMIT`).
const JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT: u32 = 9;
const JOB_OBJECT_MSG_JOB_MEMORY_LIMIT: u32 = 10;

/// `ProcessIoPriority` (the native process information class) and its very low value.
const PROCESS_IO_PRIORITY: i32 = 33;
const IO_PRIORITY_VERY_LOW: u32 = 0;

#[link(name = "ntdll")]
extern "system" {
    /// The native call that sets a process's I/O priority; Win32 sets it only for the calling process (`PROCESS_MODE_BACKGROUND_BEGIN`).
    fn NtSetInformationProcess(
        process: HANDLE,
        class: i32,
        information: *const core::ffi::c_void,
        length: u32,
    ) -> NTSTATUS;
    #[cfg(test)]
    fn NtQueryInformationProcess(
        process: HANDLE,
        class: i32,
        information: *mut core::ffi::c_void,
        length: u32,
        returned: *mut u32,
    ) -> NTSTATUS;
}

/// What a tree's job is given beyond kill-on-close.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct JobLimits {
    /// [`crate::PipedStart::background`].
    pub(crate) background: bool,
    /// [`crate::PipedStart::memory_max`].
    pub(crate) memory_max: Option<u64>,
}

/// The completion port that hears a capped job's memory-limit messages, and whether one came.
#[derive(Debug)]
pub(crate) struct MemoryWatch {
    port: HANDLE,
    over: AtomicBool,
}

// SAFETY: a port handle is an opaque id any thread may use; the flag is atomic.
unsafe impl Send for MemoryWatch {}
unsafe impl Sync for MemoryWatch {}

impl Drop for MemoryWatch {
    fn drop(&mut self) {
        // SAFETY: owned and closed once.
        unsafe { CloseHandle(self.port) };
    }
}

impl MemoryWatch {
    /// Whether the system said the job (or a process in it) reached its memory cap, from the messages queued so far; once heard, it
    /// stays heard.
    pub(crate) fn heard(&self) -> bool {
        loop {
            let (mut message, mut key, mut overlapped): (u32, usize, *mut OVERLAPPED) =
                (0, 0, null_mut());
            // SAFETY: a live port and out pointers; a zero wait takes only what is queued.
            if unsafe {
                GetQueuedCompletionStatus(self.port, &mut message, &mut key, &mut overlapped, 0)
            } == 0
            {
                break;
            }
            if message == JOB_OBJECT_MSG_JOB_MEMORY_LIMIT
                || message == JOB_OBJECT_MSG_PROCESS_MEMORY_LIMIT
            {
                self.over.store(true, Ordering::Relaxed);
            }
        }
        self.over.load(Ordering::Relaxed)
    }
}

/// Puts `limits` on `job`, which holds `process`, still suspended. A priority or a cap that cannot be set fails the start (it is the
/// promise); the memory and I/O priorities of the first process are tried and their failure tolerated, as Linux tolerates a refused I/O
/// class. Answers the cap's watch when there is a cap.
pub(crate) fn apply(
    job: HANDLE,
    process: HANDLE,
    limits: JobLimits,
) -> io::Result<Option<MemoryWatch>> {
    if !limits.background && limits.memory_max.is_none() {
        return Ok(None);
    }
    // SAFETY: an all-zero limit structure means "no limits"; kill-on-close is set again, since this call replaces the whole set.
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if limits.background {
        info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PRIORITY_CLASS;
        info.BasicLimitInformation.PriorityClass = BELOW_NORMAL_PRIORITY_CLASS;
    }
    let watch = match limits.memory_max {
        Some(bytes) => {
            info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
            info.JobMemoryLimit = usize::try_from(bytes).unwrap_or(usize::MAX);
            // SAFETY: a new port, not tied to any file.
            let port = unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, null_mut(), 0, 1) };
            if port.is_null() {
                return Err(io::Error::last_os_error());
            }
            let watch = MemoryWatch {
                port,
                over: AtomicBool::new(false),
            };
            let association = JOBOBJECT_ASSOCIATE_COMPLETION_PORT {
                CompletionKey: job,
                CompletionPort: port,
            };
            // SAFETY: the structure the class names, with its size.
            if unsafe {
                SetInformationJobObject(
                    job,
                    JobObjectAssociateCompletionPortInformation,
                    (&association as *const JOBOBJECT_ASSOCIATE_COMPLETION_PORT).cast(),
                    std::mem::size_of::<JOBOBJECT_ASSOCIATE_COMPLETION_PORT>() as u32,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Some(watch)
        }
        None => None,
    };
    // SAFETY: the structure the class names, with its size.
    if unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if limits.background {
        lower_memory_and_io(process);
    }
    Ok(watch)
}

/// The very low memory and I/O priorities on `process`; a refusal changes nothing else.
fn lower_memory_and_io(process: HANDLE) {
    let memory = MEMORY_PRIORITY_INFORMATION {
        MemoryPriority: MEMORY_PRIORITY_VERY_LOW,
    };
    // SAFETY: the structure the class names, with its size, on a live process handle.
    unsafe {
        SetProcessInformation(
            process,
            ProcessMemoryPriority,
            (&memory as *const MEMORY_PRIORITY_INFORMATION).cast(),
            std::mem::size_of::<MEMORY_PRIORITY_INFORMATION>() as u32,
        )
    };
    let io = IO_PRIORITY_VERY_LOW;
    // SAFETY: a ULONG for the class that takes one, on a live process handle.
    unsafe { NtSetInformationProcess(process, PROCESS_IO_PRIORITY, (&io as *const u32).cast(), 4) };
}

/// The I/O priority of `process` (0 very low, 1 low, 2 normal), or `None` where it cannot be read.
#[cfg(test)]
pub(crate) fn io_priority(process: HANDLE) -> Option<u32> {
    let mut value = 0u32;
    let mut got = 0u32;
    // SAFETY: a ULONG out-buffer for the class that answers one.
    let status = unsafe {
        NtQueryInformationProcess(
            process,
            PROCESS_IO_PRIORITY,
            (&mut value as *mut u32).cast(),
            4,
            &mut got,
        )
    };
    (status >= 0).then_some(value)
}

fn extended(job: HANDLE) -> Option<JOBOBJECT_EXTENDED_LIMIT_INFORMATION> {
    // SAFETY: an all-zero structure is a valid out-buffer.
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the structure the class names, with its size.
    (unsafe {
        QueryInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            null_mut(),
        )
    } != 0)
        .then_some(info)
}

/// The memory cap in force on `job`, read back from the job itself.
pub(crate) fn memory_cap(job: HANDLE) -> Option<u64> {
    extended(job)
        .filter(|i| i.BasicLimitInformation.LimitFlags & JOB_OBJECT_LIMIT_JOB_MEMORY != 0)
        .map(|i| i.JobMemoryLimit as u64)
}

/// The figures of `job`'s tree: CPU of every process that was ever in it, its committed memory now (`JobMemory`, which falls when the
/// tree frees memory: `a_jobs_memory_now_falls_when_it_frees`) and at its peak, its processes.
/// The peak is the system's `PeakJobMemoryUsed`, which counts a commit the cap refused (measured on WHITE): over the cap after a job
/// that reached it.
pub(crate) fn usage(job: HANDLE) -> Option<crate::ScopeUsage> {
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
        return None;
    }
    let peak = extended(job)?.PeakJobMemoryUsed as u64;
    // SAFETY: an all-zero structure is a valid out-buffer.
    let mut now: JOBOBJECT_LIMIT_VIOLATION_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the structure the class names, with its size.
    let memory = if unsafe {
        QueryInformationJobObject(
            job,
            JobObjectLimitViolationInformation,
            (&mut now as *mut JOBOBJECT_LIMIT_VIOLATION_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_LIMIT_VIOLATION_INFORMATION>() as u32,
            null_mut(),
        )
    } != 0
    {
        now.JobMemory
    } else {
        peak
    };
    // 100 ns units.
    let cpu =
        u64::try_from(acct.TotalUserTime.saturating_add(acct.TotalKernelTime)).unwrap_or(0) / 10;
    Some(crate::ScopeUsage {
        unit: String::new(),
        cpu_usec: cpu,
        memory_bytes: memory,
        memory_peak_bytes: peak.max(memory),
        pids: pids(job),
    })
}

/// The processes in `job` now. The system fails a list that does not fit (`ERROR_MORE_DATA`, never a cut list), so a tree larger than
/// the first guess is asked again with room for the count it gave, up to [`MAX_PIDS`]; a tree larger than that shows its first
/// [`MAX_PIDS`].
pub(crate) fn pids(job: HANDLE) -> Vec<u32> {
    let mut room = 1024usize;
    loop {
        // u64 units: the structure needs pointer alignment; its header (two u32) is followed by the ids, one usize each.
        let mut buf = vec![0u64; 1 + room];
        // SAFETY: `buf` is large enough for the header and `room` ids, pointer-aligned.
        let ok = unsafe {
            QueryInformationJobObject(
                job,
                JobObjectBasicProcessIdList,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                null_mut(),
            )
        } != 0;
        // SAFETY: the call wrote at least the header of a JOBOBJECT_BASIC_PROCESS_ID_LIST at the start of `buf`, and when it succeeded
        // `NumberOfProcessIdsInList` ids after it.
        let list = unsafe { &*buf.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>() };
        if ok {
            let n = (list.NumberOfProcessIdsInList as usize).min(room);
            // SAFETY: `n` ids were written after the header, within `buf`.
            let ids = unsafe { std::slice::from_raw_parts(list.ProcessIdList.as_ptr(), n) };
            return ids.iter().filter_map(|p| u32::try_from(*p).ok()).collect();
        }
        let wanted = list.NumberOfAssignedProcesses as usize;
        // SAFETY: plain call, right after the failed one.
        let more = unsafe { GetLastError() } == ERROR_MORE_DATA;
        if !more || room >= MAX_PIDS || wanted <= room {
            return Vec::new();
        }
        // A few more, for processes started since.
        room = (wanted + 64).min(MAX_PIDS);
    }
}

/// The most processes [`pids`] lists.
const MAX_PIDS: usize = 16384;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Threading::{
        GetPriorityClass, GetProcessInformation, OpenProcess, PROCESS_QUERY_INFORMATION,
    };

    /// A PowerShell job on pipes, through the start the node's runner uses.
    fn start(
        script: &str,
        background: bool,
        memory_max: Option<u64>,
    ) -> (std::process::Child, crate::ChildTree) {
        let env: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os().collect();
        crate::start_piped_tree(&crate::PipedStart {
            program: "powershell.exe".into(),
            args: ["-NoProfile", "-NonInteractive", "-Command", script]
                .iter()
                .map(Into::into)
                .collect(),
            env,
            cwd: None,
            sandbox: None,
            pass: None,
            pipe_stderr: true,
            end_with_parent: true,
            background,
            scope: None,
            memory_max,
        })
        .unwrap()
    }

    fn wait(child: &mut std::process::Child) -> i32 {
        let mut out = String::new();
        let _ = child.stdout.take().unwrap().read_to_string(&mut out);
        child.wait().unwrap().code().unwrap_or(-1)
    }

    const MIB: u64 = 1024 * 1024;

    #[test]
    fn a_capped_job_over_its_cap_is_told_as_ended_at_it() {
        let (mut child, tree) = start(
            "$ErrorActionPreference = 'Stop'; $b = [byte[]]::new(1GB); $b[0] = 1; exit 0",
            false,
            Some(512 * MIB),
        );
        assert_eq!(tree.memory_cap(), Some(512 * MIB));
        let code = wait(&mut child);
        assert_ne!(code, 0, "the allocation over the cap failed");
        assert!(tree.ended_by_memory());
        let usage = tree.usage().unwrap();
        // Windows' peak counts the commit it refused (measured: 1.13 GB against a 512 MiB cap), so it is no bound of the cap.
        assert!(
            usage.memory_peak_bytes > 512 * MIB && usage.cpu_usec > 0,
            "{usage:?}"
        );
    }

    #[test]
    fn a_capped_job_under_its_cap_is_not() {
        let (mut child, tree) = start(
            "$ErrorActionPreference = 'Stop'; $b = [byte[]]::new(16MB); $b[0] = 1; exit 0",
            false,
            Some(512 * MIB),
        );
        assert_eq!(wait(&mut child), 0);
        assert!(!tree.ended_by_memory());
        assert!(tree.usage().unwrap().memory_peak_bytes > 16 * MIB);
    }

    #[test]
    fn an_uncapped_job_has_no_cap() {
        let (mut child, tree) = start("exit 0", false, None);
        assert_eq!(wait(&mut child), 0);
        assert_eq!(tree.memory_cap(), None);
        assert!(!tree.ended_by_memory());
    }

    #[test]
    fn a_jobs_memory_now_falls_when_it_frees() {
        use std::io::{BufRead, BufReader, Write};
        // It takes 256 MiB, says so and waits; then lets it go, says so and waits.
        let (mut child, tree) = start(
            "$ErrorActionPreference = 'Stop'; $b = [byte[]]::new(256MB); for ($i = 0; $i -lt $b.Length; $i += 4096) { $b[$i] = 1 }; \
             [Console]::Out.WriteLine('big'); [Console]::Out.Flush(); [void][Console]::In.ReadLine(); $b = $null; [GC]::Collect(); [GC]::WaitForPendingFinalizers(); [GC]::Collect(); \
             [Console]::Out.WriteLine('small'); [Console]::Out.Flush(); [void][Console]::In.ReadLine(); exit 0",
            false,
            Some(1024 * MIB),
        );
        let mut input = child.stdin.take().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert_eq!(lines.next().unwrap().unwrap().trim(), "big");
        let big = tree.usage().unwrap();
        writeln!(input).unwrap();
        assert_eq!(lines.next().unwrap().unwrap().trim(), "small");
        let small = tree.usage().unwrap();
        writeln!(input).unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(0));
        eprintln!(
            "memory now: {} MiB held, {} MiB freed; peak {} MiB",
            big.memory_bytes / MIB,
            small.memory_bytes / MIB,
            small.memory_peak_bytes / MIB
        );
        assert!(big.memory_bytes > 256 * MIB, "{big:?}");
        assert!(
            small.memory_bytes + 128 * MIB < big.memory_bytes,
            "{small:?} after {big:?}"
        );
        assert!(small.memory_peak_bytes >= big.memory_bytes);
    }

    /// The priority class, memory priority and I/O priority of a process.
    type Priorities = (u32, u32, Option<u32>);

    fn priorities(pid: u32) -> Priorities {
        // SAFETY: plain call; closed below.
        let p = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid) };
        assert!(!p.is_null());
        // SAFETY: a live handle.
        let class = unsafe { GetPriorityClass(p) };
        let mut memory = MEMORY_PRIORITY_INFORMATION { MemoryPriority: 0 };
        // SAFETY: the structure the class names, with its size.
        unsafe {
            GetProcessInformation(
                p,
                ProcessMemoryPriority,
                (&mut memory as *mut MEMORY_PRIORITY_INFORMATION).cast(),
                std::mem::size_of::<MEMORY_PRIORITY_INFORMATION>() as u32,
            )
        };
        let io = io_priority(p);
        // SAFETY: opened above, closed once.
        unsafe { CloseHandle(p) };
        (class, memory.MemoryPriority, io)
    }

    #[test]
    fn a_background_job_and_what_it_starts_run_below_normal() {
        // The job starts a child of its own (cmd) that waits, so both are read while they run.
        let (mut child, tree) = start("cmd.exe /d /c ping -n 30 127.0.0.1 | Out-Null", true, None);
        let deadline = Instant::now() + Duration::from_secs(20);
        let pids = loop {
            let p = tree.pids();
            if p.len() >= 3 || Instant::now() > deadline {
                break p;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        assert!(
            pids.len() >= 3,
            "powershell, cmd and ping in the job: {pids:?}"
        );
        let seen: Vec<(u32, Priorities)> = pids.iter().map(|p| (*p, priorities(*p))).collect();
        eprintln!("job processes (pid, (class, memory priority, I/O priority)): {seen:?}");
        for (_, (class, memory, io)) in &seen {
            assert_eq!(*class, BELOW_NORMAL_PRIORITY_CLASS);
            assert_eq!(*memory, MEMORY_PRIORITY_VERY_LOW);
            assert_eq!(*io, Some(IO_PRIORITY_VERY_LOW));
        }
        tree.end();
        let _ = child.wait();
    }

    #[test]
    fn a_job_that_is_not_background_keeps_its_starters_priority() {
        // The starter's own priorities (a test run may itself run below normal): the job takes them, nothing lower.
        let starter = priorities(std::process::id());
        let (mut child, tree) = start("Start-Sleep -Seconds 5", false, None);
        assert_eq!(priorities(child.id()), starter);
        tree.end();
        let _ = child.wait();
    }
}
