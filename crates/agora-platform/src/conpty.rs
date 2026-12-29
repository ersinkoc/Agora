//! Windows terminals (ADR-0045): ConPTY. The child runs attached to a pseudo-console fed by two anonymous pipes, inside a job object
//! that kills the whole process tree when it is closed (the Windows counterpart of the Unix process group).
//!
//! There is no foreground process group on Windows: [`Pty::foreground_pid`] is the shell's newest direct child, followed down through
//! shells (ADR-0094 Amendment A, `winproc::foreground`), or the child itself when nothing runs in it.

use std::ffi::{c_void, OsString};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{
    CloseHandle, DuplicateHandle, GetLastError, DUPLICATE_SAME_ACCESS, ERROR_BROKEN_PIPE,
    ERROR_OPERATION_ABORTED, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileType, ReadFile, WriteFile, FILE_READ_DATA, FILE_TYPE_PIPE, FILE_WRITE_DATA,
};
use windows_sys::Win32::System::Console::{
    ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, SetConsoleCtrlHandler, COORD,
    HPCON,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_LIMIT_PROCESS_TIME,
};
use windows_sys::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows_sys::Win32::System::Threading::{
    CreateProcessAsUserW, CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess,
    GetCurrentThread, GetExitCodeProcess, InitializeProcThreadAttributeList, ResumeThread,
    TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject, CREATE_SUSPENDED,
    CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT, INFINITE, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOEXW,
};
use windows_sys::Win32::System::IO::{CancelIoEx, CancelSynchronousIo};

use crate::winconfine::Confinement;
use crate::{ExitStatus, Pty, PtyConfig, PtyControl, PtyControlOps};

const CHUNK: usize = 16 * 1024;
const QUEUE: usize = 64;
/// `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`.
const ATTR_PSEUDOCONSOLE: usize = 0x0002_0016;

fn last_error() -> io::Error {
    // SAFETY: plain call.
    io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[derive(Debug)]
pub(crate) struct Handle(pub(crate) HANDLE);

// SAFETY: a handle is an opaque id the system lets any thread use.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: owned and closed once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn pipe() -> io::Result<(Handle, Handle)> {
    let (mut r, mut w): (HANDLE, HANDLE) = (null_mut(), null_mut());
    // SAFETY: valid out pointers; default attributes (not inheritable) and buffer size.
    if unsafe { CreatePipe(&mut r, &mut w, null(), 0) } == 0 {
        return Err(last_error());
    }
    Ok((Handle(r), Handle(w)))
}

/// One argument as the C runtime's command-line parser reads it back (the rules of `CommandLineToArgvW`).
pub(crate) fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\x0b', '"']) {
        return arg.to_string();
    }
    let mut out = String::from('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            c => {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                out.push(c);
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// Whether `program` names a batch file, which `CreateProcess` runs through `cmd.exe` (a name's trailing dots and spaces are ignored).
fn is_batch(program: &str) -> bool {
    let p = program.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    p.ends_with(".bat") || p.ends_with(".cmd")
}

/// The full path of the batch file `program` names, found before `cmd.exe` is started: given a bare name, `cmd.exe` would look in its
/// own current folder first, which is the agent's project folder, so a `.cmd` planted there would run instead. As the standard
/// library resolves a program: a path with a folder in it is taken relative to this process's folder (as `CreateProcess` took it), a
/// bare name is looked up in the child's `PATH` when `env` sets one, then this program's folder, the system folders and this process's
/// `PATH`, never in a current folder. `InvalidInput` for a NUL in the name, `NotFound` when no such file exists.
fn resolve_batch(program: &str, env: &[(String, String)]) -> io::Result<std::path::PathBuf> {
    use std::path::Path;
    if program.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if program.contains(['\\', '/', ':']) {
        let p = std::path::absolute(Path::new(program))?;
        return if p.is_file() {
            Ok(p)
        } else {
            Err(io::ErrorKind::NotFound.into())
        };
    }
    crate::windows::search_dirs(child_path(env))
        .into_iter()
        .map(|d| d.join(program))
        .find(|p| p.is_file())
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// The child's own `PATH`, when its environment sets one.
fn child_path(env: &[(String, String)]) -> Option<&std::ffi::OsStr> {
    env.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
        .map(|(_, path)| std::ffi::OsStr::new(path.as_str()))
}

/// The command line for a batch file. `cmd.exe` reads it, not the C runtime, so [`quote_arg`]'s `\"` would end the quoting and a `&`
/// or `|` after it would run another command (CVE-2024-24576). Built as the standard library builds it since Rust 1.77.2: the script
/// (a full path, from [`resolve_batch`]) run by `cmd.exe /e:ON /v:OFF /d /c "..."`, any argument with an ASCII symbol or a control
/// character quoted, `"` doubled, `%` broken up so no variable expands, in the script's path too. `InvalidInput` for a line break or
/// NUL in an argument ([`crate::batch_argument_refused`]), or a script path `cmd.exe` cannot carry.
fn batch_command_line(script: &std::path::Path, args: &[String]) -> io::Result<String> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    let script = script.to_str().ok_or_else(invalid)?;
    if script.contains(['"', '\0']) || script.ends_with('\\') {
        return Err(invalid());
    }
    // `%cd:~,%` is an empty piece of the built-in `cd`: it splits `%VAR%` so `cmd.exe` expands nothing (see the arguments below).
    let script = script.replace('%', "%%cd:~,%");
    let cmd = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| OsString::from(r"C:\Windows")),
    )
    .join(r"System32\cmd.exe");
    let mut line = format!(
        "\"{}\" /e:ON /v:OFF /d /c \"\"{script}\"",
        cmd.to_string_lossy()
    );
    for arg in args {
        if arg.contains(['\r', '\n', '\0']) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::BatchArgumentRefused,
            ));
        }
        line.push(' ');
        let quote = arg.is_empty()
            || arg.ends_with('\\')
            || arg.chars().any(|c| {
                c.is_control()
                    || (c.is_ascii() && !(c.is_ascii_alphanumeric() || r"#$*+-./:?@\_".contains(c)))
            });
        if quote {
            line.push('"');
        }
        let mut backslashes = 0;
        for c in arg.chars() {
            if c == '\\' {
                backslashes += 1;
            } else {
                if c == '"' {
                    line.push_str(&"\\".repeat(backslashes));
                    line.push('"');
                } else if c == '%' {
                    // `%cd:~,%` is an empty piece of the built-in `cd`: it splits `%VAR%` so `cmd.exe` expands nothing.
                    line.push_str("%%cd:~,");
                }
                backslashes = 0;
            }
            line.push(c);
        }
        if quote {
            line.push_str(&"\\".repeat(backslashes));
            line.push('"');
        }
    }
    line.push('"');
    Ok(line)
}

/// The environment block for a new process: this process's own (less `remove`) with `extra` over it, or, with `clear_env` (the holder,
/// whose own environment is a stale snapshot of whoever started it and is never passed on), exactly `extra`. A default `TERM` either way.
/// `vars_os`, not `vars`: Windows allows variables that are not valid Unicode, and `vars` panics on them.
fn environment(extra: &[(String, String)], remove: &[String], clear_env: bool) -> Vec<u16> {
    let mut vars: Vec<(OsString, OsString)> = if clear_env {
        Vec::new()
    } else {
        std::env::vars_os()
            .filter(|(k, _)| !crate::env_removed(k, remove))
            .collect()
    };
    let mut set = |k: &str, v: &str| {
        vars.retain(|(have, _)| !have.eq_ignore_ascii_case(k));
        vars.push((k.into(), v.into()));
    };
    if !extra.iter().any(|(k, _)| k.eq_ignore_ascii_case("TERM")) {
        set("TERM", "xterm-256color");
    }
    for (k, v) in extra {
        set(k, v);
    }
    let mut block: Vec<u16> = Vec::new();
    for (k, v) in vars {
        block.extend(k.encode_wide());
        block.push(u16::from(b'='));
        block.extend(v.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

struct Inner {
    input: Mutex<Handle>,
    /// The pseudo-console, `None` once closed: a resize after that must not reach the freed handle (W1, t-582 review). A resize holds
    /// the lock for its call, so the console is never closed under it.
    console: Mutex<Option<HPCON>>,
    process: Handle,
    job: Option<Handle>,
    pid: u32,
    /// t-6640: what the waiter and the readers of this terminal's output share (see [`OutputGate`]). The readers must not hold `Inner`.
    output_gone: Arc<OutputGate>,
    /// ADR-0050 Amendment D (t-10581): the run's hook settings grant; ends the job and takes the grant back when dropped, before the
    /// folder permissions are.
    _hook_grant: Option<crate::winconfine::HookGrantLive>,
    /// Last, so the process and job are closed before the folder permissions are taken back.
    _confinement: Option<Confinement>,
}

// SAFETY: the pseudo-console handle is an opaque id, used only under `console`'s lock; every use of it is a thread-safe system call.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

impl Inner {
    /// The console, taken out so that it is closed once and never used again.
    fn take_console(&self) -> Option<HPCON> {
        self.console
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    fn close_console(&self) {
        if let Some(hpc) = self.take_console() {
            // SAFETY: taken out of `console` above, so this is its only close and nothing uses it after. Outside the lock: older
            // Windows waits here until the output is drained, which the reader thread does, and a resize must not wait for that.
            unsafe { ClosePseudoConsole(hpc) };
        }
    }

    /// Only for a process that is over: its code can be 259, the value `STILL_ACTIVE` would mean for a live one.
    fn exit_code(&self) -> Option<i32> {
        let mut code = 0u32;
        // SAFETY: a live process handle.
        let ok = unsafe { GetExitCodeProcess(self.process.0, &mut code) };
        (ok != 0).then_some(code as i32)
    }

    fn exited(&self) -> bool {
        // SAFETY: a live process handle.
        unsafe { WaitForSingleObject(self.process.0, 0) == WAIT_OBJECT_0 }
    }

    /// t-6743: ends what hangs under this terminal's process by its parent links and is in no job of ours: a program installed from
    /// the Microsoft Store starts in its package's own job and what it starts in none, so ending the terminal's job misses them
    /// (docs/design/resource-limits.md). One walk at the kill, nothing during the terminal's life. What has lost its parent link by
    /// then (its parent ended) stays out of reach, as before.
    ///
    /// Only a process that is certainly a descendant is ended: each candidate's handle is opened first and kept until the end, so its
    /// id cannot be reused meanwhile; the list is read again with the handle open, and the process must still be listed under that
    /// parent; and both creation times are read from handles, the child's no earlier than its parent's. Where a time cannot be read
    /// the process is left alone (fail closed), as a wrongly ended process costs more than a missed one.
    fn end_escaped(&self, job: HANDLE) {
        use windows_sys::Win32::System::JobObjects::IsProcessInJob;
        use windows_sys::Win32::System::Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
        };
        // When the process behind this handle was created, from the handle (so it is the one that is open, never a reused id's).
        let born = |h: HANDLE| -> Option<u64> {
            // SAFETY: all-zero FILETIMEs are valid out-buffers; a live process handle.
            let (mut created, mut exited, mut kernel, mut user) = unsafe { std::mem::zeroed() };
            // SAFETY: a live process handle and four out values.
            let ok =
                unsafe { GetProcessTimes(h, &mut created, &mut exited, &mut kernel, &mut user) };
            let c: windows_sys::Win32::Foundation::FILETIME = created;
            (ok != 0).then(|| (u64::from(c.dwHighDateTime) << 32) | u64::from(c.dwLowDateTime))
        };
        let Some(root_born) = born(self.process.0) else {
            return;
        };
        // (id, creation time, the open handle) of each certain descendant.
        let mut tree: Vec<(u32, u64, Handle)> = Vec::new();
        let mut next = vec![(self.pid, root_born)];
        while let Some((parent, parent_born)) = next.pop() {
            let listed = crate::winproc::children(parent).unwrap_or_default();
            let mut open: Vec<(u32, Handle)> = Vec::new();
            for child in listed {
                if tree.iter().any(|(pid, _, _)| *pid == child) {
                    continue;
                }
                // SAFETY: plain call; the handle is closed by `Handle`.
                let h = Handle(unsafe {
                    OpenProcess(
                        PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                        0,
                        child,
                    )
                });
                if !h.0.is_null() {
                    open.push((child, h));
                }
            }
            // With the handles open no id can change hands: a process still listed under `parent` is one.
            let again = crate::winproc::children(parent).unwrap_or_default();
            for (child, h) in open {
                let Some(child_born) = born(h.0) else {
                    continue;
                };
                if again.contains(&child) && child_born >= parent_born {
                    next.push((child, child_born));
                    tree.push((child, child_born, h));
                }
            }
        }
        for (_, _, h) in &tree {
            let mut ours = 0;
            // SAFETY: a live process handle, the terminal's live job (`kill` holds it) and an out value; a process that is in no job
            // of ours would outlive the job's end, so it is ended here.
            unsafe {
                if IsProcessInJob(h.0, job, &mut ours) != 0 && ours == 0 {
                    TerminateProcess(h.0, 1);
                }
            }
        }
    }
}

impl PtyControlOps for Inner {
    fn write_input(&self, bytes: &[u8]) -> io::Result<()> {
        let input = self
            .input
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?;
        let mut rest = bytes;
        while !rest.is_empty() {
            let mut n = 0u32;
            let len = u32::try_from(rest.len()).unwrap_or(u32::MAX);
            // SAFETY: `rest` is valid for `len` bytes; a synchronous pipe handle, so no OVERLAPPED.
            if unsafe { WriteFile(input.0, rest.as_ptr().cast(), len, &mut n, null_mut()) } == 0 {
                return Err(last_error());
            }
            rest = &rest[n as usize..];
        }
        Ok(())
    }

    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let size = COORD {
            X: i16::try_from(cols).unwrap_or(i16::MAX),
            Y: i16::try_from(rows).unwrap_or(i16::MAX),
        };
        let console = self
            .console
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(hpc) = *console else {
            // The agent ended or was hung up: there is no terminal to resize.
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        };
        // SAFETY: a live pseudo-console: it is closed only after being taken out under this lock, which is held for the call.
        let hr = unsafe { ResizePseudoConsole(hpc, size) };
        if hr == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(hr))
        }
    }

    fn kill(&self) -> io::Result<()> {
        // SAFETY: live handles; ending the job ends every process in it.
        unsafe {
            match &self.job {
                // Also once the agent's own process exited: what it left in the job is ended too (W4, t-582 review).
                Some(j) => {
                    self.end_escaped(j.0);
                    TerminateJobObject(j.0, 1);
                }
                None if !self.exited() => {
                    TerminateProcess(self.process.0, 1);
                }
                None => {}
            }
        }
        Ok(())
    }

    fn foreground_pid(&self) -> io::Result<u32> {
        crate::winproc::foreground(self.pid)
    }

    fn pid(&self) -> u32 {
        self.pid
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(hpc) = self.take_console() {
            // Closed elsewhere so a console that waits for its output to drain cannot block whoever dropped this.
            let hpc = hpc as usize;
            let _ = std::thread::Builder::new().spawn(move || {
                // SAFETY: the console was not closed before; this is the only close.
                unsafe { ClosePseudoConsole(hpc as HPCON) };
            });
        }
    }
}

struct ConPty {
    inner: Arc<Inner>,
    output: Receiver<Vec<u8>>,
}

pub(crate) fn spawn(config: &PtyConfig) -> io::Result<Box<dyn Pty>> {
    let (inner, out_read) = start_terminal(config, false)?;
    let (tx, output) = sync_channel::<Vec<u8>>(QUEUE);
    let (read_handle, gone) = (out_read, Arc::clone(&inner.output_gone));
    std::thread::Builder::new()
        .name("agora-pty-reader".into())
        .spawn(move || {
            // Captures the whole handle (which is `Send`), not just its raw pointer field.
            let read_handle = read_handle;
            let _seat = ReaderSeat::take(&gone);
            let mut buf = vec![0u8; CHUNK];
            loop {
                // t-6640: a terminal that is over (`gone`) is never read with a blocking read again: a reader that was away from its
                // read when the waiter cancelled (the queue full, say) would wait for a pipe that never closes.
                if gone.gone.load(Ordering::Acquire) {
                    send_dry(&gone, read_handle.0, &tx);
                    break;
                }
                let mut n = 0u32;
                // SAFETY: `buf` is valid for CHUNK bytes; a synchronous pipe handle.
                let ok = unsafe {
                    ReadFile(
                        read_handle.0,
                        buf.as_mut_ptr().cast(),
                        CHUNK as u32,
                        &mut n,
                        null_mut(),
                    )
                };
                // t-6640: the waiter cancelled this read because the terminal is over (see `watch_exit`): what is left in the pipe, then
                // the end, though a copy of the pipe some other child holds keeps it from closing.
                if ok == 0 && unsafe { GetLastError() } == ERROR_OPERATION_ABORTED {
                    // A read that completes as it is cancelled may have taken bytes: they go first.
                    if n > 0 && tx.send(buf[..n as usize].to_vec()).is_err() {
                        break;
                    }
                    if send_dry(&gone, read_handle.0, &tx) {
                        break;
                    }
                    continue;
                }
                if ok == 0 || n == 0 || tx.send(buf[..n as usize].to_vec()).is_err() {
                    break;
                }
            }
        })?;
    watch_exit(&inner, true)?;
    Ok(Box::new(ConPty { inner, output }))
}

/// The pseudo-console, its process and job, and the read end of its output: everything of a terminal but the reading. Shared by
/// [`spawn`] and [`HeldTerminal::start`].
/// Lets what a terminal starts take Ctrl-C, whatever this process inherited. A process started with `CREATE_NEW_PROCESS_GROUP` has Ctrl-C
/// turned off, and passes that on to everything it starts: every detached start does that ([`crate::winproc::DETACHED_FLAGS`]: the
/// node under its supervisor, the front door's node, the holder), so a `ping` or a build in an agent's terminal never stopped at the
/// Ctrl-C typed into it (measured on Windows 11: `0x03` into the pseudo-console stopped `ping -t` only after this). A detached process
/// has no console of its own, so this changes nothing for it; asked before every start (one cheap call), so nothing that turned it
/// off again in between can keep it from an agent. Called with [`ctrl_c_flag`] held, up to the process's creation.
fn let_ctrl_c_reach_agents() {
    // SAFETY: plain call; with no handler, FALSE restores normal Ctrl-C processing for this process and what it starts.
    unsafe { SetConsoleCtrlHandler(None, 0) };
}

/// The process's Ctrl-C setting is one for all its threads, and a new process takes it as it is at its creation. Held from
/// [`let_ctrl_c_reach_agents`] until the process exists, so nothing that turns it off on another thread can do so in between and leave
/// an agent deaf to Ctrl-C (t-5962: a test that turned it off made a parallel start's `ping` outlast its Interrupt, 3 runs in 20).
fn ctrl_c_flag() -> std::sync::MutexGuard<'static, ()> {
    static FLAG: Mutex<()> = Mutex::new(());
    FLAG.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Starts `config` on a new pseudo-console; `clear_env`: the program gets exactly `config.env` (see [`environment`]).
fn start_terminal(config: &PtyConfig, clear_env: bool) -> io::Result<(Arc<Inner>, Handle)> {
    let (in_read, in_write) = pipe()?;
    let (out_read, out_write) = pipe()?;
    let size = COORD {
        X: i16::try_from(config.cols).unwrap_or(80),
        Y: i16::try_from(config.rows).unwrap_or(24),
    };
    let mut hpc: HPCON = 0;
    // SAFETY: valid pipe ends and out pointer.
    let hr = unsafe { CreatePseudoConsole(size, in_read.0, out_write.0, 0, &mut hpc) };
    if hr != 0 {
        return Err(io::Error::from_raw_os_error(hr));
    }
    // The pseudo-console keeps its own references to these two ends.
    drop(in_read);
    drop(out_write);

    let result = start_process(config, hpc, clear_env);
    let (process, thread, pid, confinement) = match result {
        Ok(p) => p,
        Err(e) => {
            // SAFETY: the console was created above and is closed once.
            unsafe { ClosePseudoConsole(hpc) };
            return Err(e);
        }
    };
    #[cfg(test)]
    std::thread::sleep(JOB_DELAY.with(std::cell::Cell::get));
    // ADR-0197 build note (t-11529): the job is named after this process's pid and creation time, so it is made, named and the process
    // put in it while the process is still suspended (resumed below): no other process can have had that pid and that creation time.
    let job = make_job(config, process.0, pid);
    if job.is_none() {
        // Operational log, not UI text: the agent runs without its limits, and a kill ends only its own process.
        eprintln!("agora-platform: a terminal's process {pid} runs outside a job (its limits are not applied)");
    }
    // ADR-0050 Amendment D (t-10581): a confined run's hook settings file is granted while the process is still suspended and alone
    // in its job. Refused (no job, or the grant cannot be made): the process never ran; it and its job end here, and the caller may
    // start it again without the file (`hook_grant_refused`).
    let hook_request = config
        .sandbox
        .as_ref()
        .and_then(|s| s.hook_settings.as_ref());
    let hook_grant = match (confinement.as_ref(), hook_request) {
        (Some(c), Some(request)) => {
            let granted = match job.as_ref() {
                Some(j) => crate::winconfine::grant_hook_settings(c, request, process.0, j.0),
                None => Err(io::Error::from(io::ErrorKind::Unsupported)),
            };
            match granted {
                Ok(g) => Some(g),
                Err(e) => {
                    // SAFETY: a live process handle; it never ran.
                    unsafe { TerminateProcess(process.0, 1) };
                    // SAFETY: the console was created above and is closed once (no `Inner` owns it yet).
                    unsafe { ClosePseudoConsole(hpc) };
                    return Err(crate::hook_grant_refusal(e));
                }
            }
        }
        _ => None,
    };
    // W2 (t-582 review): the process was created suspended, so it is in its job before it runs anything, and so is all it starts.
    // SAFETY: the process's main thread, as `start_process` returned it.
    if unsafe { ResumeThread(thread.0) } == u32::MAX {
        let e = last_error();
        // SAFETY: a live process handle; it never ran.
        unsafe { TerminateProcess(process.0, 1) };
        // SAFETY: the console was created above and is closed once (no `Inner` owns it yet).
        unsafe { ClosePseudoConsole(hpc) };
        return Err(e);
    }
    drop(thread);
    let inner = Arc::new(Inner {
        input: Mutex::new(in_write),
        console: Mutex::new(Some(hpc)),
        process,
        job,
        pid,
        output_gone: Arc::new(OutputGate::default()),
        _hook_grant: hook_grant,
        _confinement: confinement,
    });
    Ok((inner, out_read))
}

/// ADR-0160 Amendments C and D (t-11636 slice 3): a pseudo-console made for a kept terminal start, before its process runs. Dropped
/// before [`Self::into_held`], it closes the console and both pipe ends.
pub(crate) struct KeptConsole {
    hpc: Option<HPCON>,
    input: Handle,
    output: Handle,
}

impl KeptConsole {
    /// A new pseudo-console of `config`'s size on two new pipes, as every held terminal's.
    pub(crate) fn new(config: &PtyConfig) -> io::Result<Self> {
        let (in_read, in_write) = pipe()?;
        let (out_read, out_write) = pipe()?;
        let size = COORD {
            X: i16::try_from(config.cols).unwrap_or(80),
            Y: i16::try_from(config.rows).unwrap_or(24),
        };
        let mut hpc: HPCON = 0;
        // SAFETY: valid pipe ends and out pointer.
        let hr = unsafe { CreatePseudoConsole(size, in_read.0, out_write.0, 0, &mut hpc) };
        if hr != 0 {
            return Err(io::Error::from_raw_os_error(hr));
        }
        // The pseudo-console keeps its own references to these two ends.
        drop(in_read);
        drop(out_write);
        Ok(Self {
            hpc: Some(hpc),
            input: in_write,
            output: out_read,
        })
    }

    pub(crate) fn hpc(&self) -> HPCON {
        self.hpc.unwrap_or(0)
    }

    /// The two pipe ends as a [`TerminalHandle`], for the node's reference.
    pub(crate) fn terminal(&self) -> io::Result<TerminalHandle> {
        Ok(TerminalHandle {
            input: duplicate_here(self.input.0)?,
            output: duplicate_here(self.output.0)?,
        })
    }

    /// The held terminal of the process `process` (`pid`) that now runs on this console, in `job`: as [`HeldTerminal::start`]'s from
    /// here on. A failure to watch it ends the job explicitly (agent-249): the process runs by then, and the holder's is not the job's
    /// last handle while the node still holds its copy, so closing it would leave the agent running, owned by nobody.
    pub(crate) fn into_held(
        mut self,
        process: Handle,
        job: Handle,
        pid: u32,
    ) -> io::Result<HeldTerminal> {
        let hpc = self.hpc.take();
        let (input, output) = (
            std::mem::replace(&mut self.input, Handle(null_mut())),
            std::mem::replace(&mut self.output, Handle(null_mut())),
        );
        let inner = Arc::new(Inner {
            input: Mutex::new(input),
            console: Mutex::new(hpc),
            process,
            job: Some(job),
            pid,
            output_gone: Arc::new(OutputGate::default()),
            _hook_grant: None,
            _confinement: None,
        });
        if let Err(e) = watch_exit(&inner, true) {
            let _ = inner.kill();
            return Err(e);
        }
        Ok(HeldTerminal {
            inner,
            output: Arc::new(output),
            exit: None,
        })
    }
}

impl Drop for KeptConsole {
    fn drop(&mut self) {
        if let Some(hpc) = self.hpc.take() {
            // SAFETY: made in `new` and closed once (taken out above).
            unsafe { ClosePseudoConsole(hpc) };
        }
    }
}

/// Held for the creation of a process on a pseudo-console (t-5962): the console mode that lets Ctrl-C reach agents is set first.
pub(crate) fn console_start() -> std::sync::MutexGuard<'static, ()> {
    let flag = ctrl_c_flag();
    let_ctrl_c_reach_agents();
    flag
}

#[cfg(test)]
thread_local! {
    /// A test's pause between the process's creation and its job, so a test can show what the process does in that moment.
    static JOB_DELAY: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
    /// t-11529: a test's squatter, which makes the job's name first (an unconfined process of the same user, in the moment between the
    /// process's creation and its job) and keeps its own job under that name here.
    static SQUAT: std::cell::RefCell<Option<Option<Handle>>> = const { std::cell::RefCell::new(None) };
}

/// What one terminal's waiter and the readers of its output share (t-6640).
#[derive(Default)]
struct OutputGate {
    /// Set once the process is over, its console closed and [`OUTPUT_GRACE`] passed: from then on the output pipe is over when it is
    /// empty, whether or not every write end closed (see [`take_dry`]).
    gone: AtomicBool,
    /// The threads of this crate that read the output with a blocking read, as handles of their own that stay open while they are
    /// listed here ([`ReaderSeat`]). Their reads, and no one else's, are cancelled when the output is over: another handle of the same
    /// pipe in this process (a node that is this process, in a test) is no reader of ours, and a cancel by handle would abort its read too.
    readers: Mutex<Vec<usize>>,
}

/// The calling thread, listed in a gate while it reads (so the waiter can cancel its read); unlisted and closed on drop.
struct ReaderSeat {
    gate: Arc<OutputGate>,
    me: Handle,
}

impl ReaderSeat {
    fn take(gate: &Arc<OutputGate>) -> Option<Self> {
        // SAFETY: the pseudo-handle of the calling thread, duplicated into a real one of this process (same access).
        let me = duplicate_here(unsafe { GetCurrentThread() }).ok()?;
        gate.readers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(me.0 as usize);
        Some(Self {
            gate: Arc::clone(gate),
            me,
        })
    }
}

impl Drop for ReaderSeat {
    fn drop(&mut self) {
        // Unlisted before the handle closes (the field drops after this), so the waiter never uses a closed one.
        self.gate
            .readers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|h| *h != self.me.0 as usize);
    }
}

/// How long after the console is closed the output of a terminal may still be on its way (t-6640). Past it, an empty output pipe is the
/// terminal's end even if the pipe never closes.
///
/// The guarantee that no last bytes are lost is measured, not proven: `ClosePseudoConsole` is not documented to return only after
/// conhost wrote everything into the pipe, so 250 ms is a margin. On Windows 11 (WHITE, 26300) 400 rounds of a 300-line tail, half of them
/// with children starting meanwhile, lost no byte (`a_terminals_last_line_is_read_in_every_round*`). A machine slower than that could
/// cut a tail that conhost writes later than this. A pipe that closes within this time (the usual case: tens of milliseconds) never
/// reaches the rule.
const OUTPUT_GRACE: std::time::Duration = std::time::Duration::from_millis(250);

/// When the process is over, close the console: that is what ends the output pipe, so the reader sees the end.
///
/// t-6640: but a child another thread of this process starts while `CreatePseudoConsole` makes the console inherits the console's
/// short-lived inheritable copies of the pipe ends (they are made inside that call, and `std::process::Command` inherits every
/// inheritable handle), and the pipe then stays open until that child ends: the reader never sees the end. So with `watch_output`
/// (the output is read by this crate's reader threads, with a blocking read) the waiter also ends the output: [`OUTPUT_GRACE`] after the
/// console closed, the terminal's output is declared over (`output_gone`) and the reads of this crate's reader threads are cancelled (a
/// few times: a read may not have started yet), and each reader then takes what is left and ends ([`take_dry`]). A pipe that does close
/// sends its end long before; this only ends what would otherwise never end.
fn watch_exit(inner: &Arc<Inner>, watch_output: bool) -> io::Result<()> {
    let waiter = Arc::clone(inner);
    let gate = Arc::clone(&inner.output_gone);
    std::thread::Builder::new()
        .name("agora-pty-waiter".into())
        .spawn(move || {
            // SAFETY: a live process handle (the Arc keeps it open).
            unsafe { WaitForSingleObject(waiter.process.0, INFINITE) };
            waiter.close_console();
            // Let go of the terminal now, as this thread did before the output was watched: what it holds (the process, the job, the
            // folder permissions of a confined agent, which are taken back when the last holder lets go) must not outlive the agent by
            // the grace below.
            drop(waiter);
            if !watch_output {
                return;
            }
            std::thread::sleep(OUTPUT_GRACE);
            gate.gone.store(true, Ordering::Release);
            for pause_ms in [0u64, 20, 100, 400] {
                std::thread::sleep(std::time::Duration::from_millis(pause_ms));
                let readers = gate
                    .readers
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                for h in readers.iter() {
                    // SAFETY: a thread handle that stays open while it is listed (`ReaderSeat`, whose drop unlists it under this lock
                    // first); cancels that thread's synchronous read, if one is in flight.
                    unsafe { CancelSynchronousIo(*h as HANDLE) };
                }
            }
        })?;
    Ok(())
}

/// The one rule for the end of a terminal's output when its pipe does not close (t-6640): reads what is waiting in `pipe`, never
/// blocking, and gives each piece to `sink` (`false` from it stops: the receiver is gone). `Ok(true)`: the output is over, either the pipe
/// broke (every write end closed) or it is empty and `gone` says nothing more can come. `Ok(false)`: empty for now.
fn take_dry(
    gate: &OutputGate,
    pipe: HANDLE,
    mut sink: impl FnMut(&[u8]) -> bool,
) -> io::Result<bool> {
    let mut chunk = vec![0u8; CHUNK];
    loop {
        let mut waiting = 0u32;
        // SAFETY: a live pipe handle; only the count of waiting bytes is asked for.
        let peeked =
            unsafe { PeekNamedPipe(pipe, null_mut(), 0, null_mut(), &mut waiting, null_mut()) };
        if peeked == 0 {
            let error = unsafe { GetLastError() };
            // The waiter's cancel may land on this very call: try again.
            if error == ERROR_OPERATION_ABORTED {
                continue;
            }
            return broken_is_end(error);
        }
        if waiting == 0 {
            return Ok(gate.gone.load(Ordering::Acquire));
        }
        let want = (waiting as usize).min(CHUNK) as u32;
        let mut n = 0u32;
        // SAFETY: `chunk` is valid for CHUNK bytes; at most what is waiting is read, so the call does not block.
        let ok = unsafe { ReadFile(pipe, chunk.as_mut_ptr().cast(), want, &mut n, null_mut()) };
        // A read that completes as it is cancelled may have taken bytes: they are out of the pipe, so they go to the sink first.
        let error = if ok == 0 {
            unsafe { GetLastError() }
        } else {
            0
        };
        if n > 0 && !sink(&chunk[..n as usize]) {
            return Ok(true);
        }
        if ok == 0 {
            if error == ERROR_OPERATION_ABORTED {
                continue;
            }
            return broken_is_end(error);
        }
    }
}

/// [`take_dry`] into the channel of a [`spawn`]ed terminal. `true`: stop reading (the output is over, or the receiver is gone).
fn send_dry(gate: &OutputGate, pipe: HANDLE, tx: &std::sync::mpsc::SyncSender<Vec<u8>>) -> bool {
    let mut open = true;
    let over = take_dry(gate, pipe, |bytes| {
        open = tx.send(bytes.to_vec()).is_ok();
        open
    });
    !open || over.unwrap_or(true)
}

// ----- ADR-0079 M2.6: the holder's terminals, in the shape of the Unix holder's (`unixhold.rs`) -----

/// Duplicates `handle` within this process (same access, not inheritable).
fn duplicate_here(handle: HANDLE) -> io::Result<Handle> {
    let mut copy: HANDLE = null_mut();
    // SAFETY: `handle` is live in this process; this process's pseudo-handle is valid; a valid out pointer.
    let ok = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle,
            GetCurrentProcess(),
            &mut copy,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Handle(copy))
}

/// A held terminal's two pipe ends as one passable thing: this process's duplicates of the input's write end and the output's read end
/// (ADR-0079 decision 3). The pseudo-console itself never leaves the holder (an `HPCON` is not a handle another process can use).
#[derive(Debug)]
pub struct TerminalHandle {
    input: Handle,
    output: Handle,
}

impl TerminalHandle {
    /// The terminal's output to read as a file; its input end is closed.
    pub fn into_file(self) -> io::Result<std::fs::File> {
        use std::os::windows::io::FromRawHandle;
        let Self { input, output } = self;
        drop(input);
        let raw = output.0;
        std::mem::forget(output);
        // SAFETY: an owned pipe handle, given up by `output` just above, so it is closed once, by the file.
        Ok(unsafe { std::fs::File::from_raw_handle(raw.cast()) })
    }

    /// M2.6 (the holder link's `StartedRef`/`TerminalRef`): duplicates the two pipe ends into `peer`, the process the holder admitted
    /// and checked by its start time (ADR-0079 decision 5), and gives the reference the frame carries. The duplicates belong to `peer`
    /// from now on; until [`ExportedTerminal::delivered`] says the frame went out, dropping the export closes them there again, so a
    /// frame that never left (or a link that dropped first) leaves nothing behind in the node.
    pub fn export_to<'a>(&self, peer: &'a crate::ProcessWatch) -> io::Result<ExportedTerminal<'a>> {
        let process = peer.process();
        let input = process.duplicate_into(self.input.0)?;
        let output = match process.duplicate_into(self.output.0) {
            Ok(v) => v,
            Err(e) => {
                let _ = process.close_theirs(input);
                return Err(e);
            }
        };
        let mut bytes = Vec::with_capacity(TERMINAL_REF_LEN);
        bytes.push(TERMINAL_REF_VERSION);
        bytes.extend_from_slice(&(input as u64).to_be_bytes());
        bytes.extend_from_slice(&(output as u64).to_be_bytes());
        Ok(ExportedTerminal {
            peer,
            values: Some([input, output]),
            bytes,
        })
    }

    /// M2.6: the terminal a holder's reference names, in this process. Checked before anything is owned: the exact length and version,
    /// two values that are handles of this process, and both of them pipes. A reference that fails any of that is refused and nothing
    /// of it is closed (its values may name handles this process holds for something else).
    pub fn import(reference: &[u8]) -> io::Result<TerminalHandle> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "terminal reference");
        if reference.len() != TERMINAL_REF_LEN || reference[0] != TERMINAL_REF_VERSION {
            return Err(invalid());
        }
        let value = |at: usize| -> io::Result<HANDLE> {
            let mut raw = [0u8; 8];
            raw.copy_from_slice(&reference[at..at + 8]);
            let v = usize::try_from(u64::from_be_bytes(raw)).map_err(|_| invalid())?;
            // Zero and INVALID_HANDLE_VALUE are never a duplicated handle.
            if v == 0 || v as HANDLE == INVALID_HANDLE_VALUE {
                return Err(invalid());
            }
            Ok(v as HANDLE)
        };
        let (input, output) = (value(1)?, value(9)?);
        // SAFETY: GetFileType only reads the handle's type; a value that is no handle of this process gives FILE_TYPE_UNKNOWN.
        // Each is a pipe end of one way only, the way it is used: the input may be written and not read, the output read and not written.
        // A socket (which GetFileType calls a pipe too), a two-way pipe (the holder link, a mesh endpoint) or the ends the wrong way round
        // are refused. Both checks read only the handle table: a question asked of the pipe itself (GetNamedPipeInfo, PeekNamedPipe,
        // getsockopt) waits behind a read pending on the same pipe, and a node whose link only dropped still reads its own copy of this
        // terminal, so such a check would hold its attach until the agent next wrote.
        let one_way = |h: HANDLE, may: u32, may_not: u32| {
            // SAFETY: GetFileType only reads the handle's type (it answers from the handle's device, never waiting on the pipe).
            let pipe = unsafe { GetFileType(h) == FILE_TYPE_PIPE };
            pipe && granted_access(h).is_some_and(|a| a & may != 0 && a & may_not == 0)
        };
        if input == output
            || !one_way(input, FILE_WRITE_DATA, FILE_READ_DATA)
            || !one_way(output, FILE_READ_DATA, FILE_WRITE_DATA)
        {
            return Err(invalid());
        }
        Ok(TerminalHandle {
            input: Handle(input),
            output: Handle(output),
        })
    }

    #[allow(dead_code)] // M2.6's terminal transfer (`export_to`) duplicates these into the node; until then only the tests do.
    pub(crate) fn input_raw(&self) -> HANDLE {
        self.input.0
    }

    #[allow(dead_code)] // As `input_raw`.
    pub(crate) fn output_raw(&self) -> HANDLE {
        self.output.0
    }
}

/// The access a handle of this process was granted, from the handle table (never asking the object, so never waiting on it); `None`
/// for a value that is no handle here.
fn granted_access(h: HANDLE) -> Option<u32> {
    use windows_sys::Wdk::Foundation::{NtQueryObject, ObjectBasicInformation};
    // PUBLIC_OBJECT_BASIC_INFORMATION: Attributes, GrantedAccess, HandleCount, PointerCount, then ten reserved u32s.
    let mut info = [0u32; 14];
    let mut got = 0u32;
    // SAFETY: `info` is the 56 bytes the class fills, aligned for it; `got` is an out value.
    let status = unsafe {
        NtQueryObject(
            h,
            ObjectBasicInformation,
            info.as_mut_ptr().cast(),
            std::mem::size_of_val(&info) as u32,
            &mut got,
        )
    };
    (status == 0).then_some(info[1])
}

/// The version byte of a terminal reference (M2.6), and its whole length: the version, then the input's and the output's handle values
/// in the node, each a `u64` big-endian. Private to Windows; the holder link carries it as opaque bytes of at most
/// [`crate::TERMINAL_REF_MAX`].
const TERMINAL_REF_VERSION: u8 = 1;
const TERMINAL_REF_LEN: usize = 17;

/// A terminal duplicated into the node for one frame ([`TerminalHandle::export_to`]). Until [`Self::delivered`], dropping it closes
/// the duplicates in the node again.
pub struct ExportedTerminal<'a> {
    peer: &'a crate::ProcessWatch,
    values: Option<[usize; 2]>,
    bytes: Vec<u8>,
}

impl ExportedTerminal<'_> {
    /// The reference to put in the frame.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The frame went out: the node owns the duplicates now.
    pub fn delivered(mut self) {
        self.values = None;
    }
}

impl Drop for ExportedTerminal<'_> {
    fn drop(&mut self) {
        if let Some(values) = self.values.take() {
            for v in values {
                let _ = self.peer.process().close_theirs(v);
            }
        }
    }
}

/// ADR-0079 (decisions 1, 3, 4): a program on a pseudo-console the terminal holder owns. Nothing reads its output until the holder starts
/// a [`TerminalReader`] (no node attached) or [`Self::drain`]s it; a node attached gets duplicates of the two pipe ends
/// ([`Self::handle`]) and reads and writes them itself. The pseudo-console, its size and its end stay here.
pub struct HeldTerminal {
    inner: Arc<Inner>,
    output: Arc<Handle>,
    exit: Option<ExitStatus>,
}

impl HeldTerminal {
    /// Starts the program of `config` on a new pseudo-console, in a kill-on-close job with the request's limits, with exactly
    /// `config.env` (plus a default `TERM`) and nothing of this process's own environment, as on Unix: the node sends the agent's whole
    /// environment.
    pub fn start(config: &PtyConfig) -> io::Result<Self> {
        let (inner, output) = start_terminal(config, true)?;
        watch_exit(&inner, true)?;
        Ok(Self {
            inner,
            output: Arc::new(output),
            exit: None,
        })
    }

    /// Agent terminals already run in a kill-on-close job, just like all other held terminals.
    pub fn start_agent(config: &PtyConfig) -> io::Result<Self> {
        Self::start(config)
    }

    pub fn pid(&self) -> u32 {
        self.inner.pid
    }

    /// Ends the agent (its whole job) and waits for its process, so nothing is left of an agent that never got to a node.
    pub fn kill_and_reap(&mut self) {
        let _ = self.inner.kill();
        // SAFETY: a live process handle (`inner` keeps it open).
        unsafe { WaitForSingleObject(self.inner.process.0, 5_000) };
        let _ = self.try_wait();
    }

    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.inner.resize(cols, rows)
    }

    /// What a signal is on Windows (M2.6): `Interrupt` types Ctrl-C (`0x03`) into the pseudo-console, which raises `CTRL_C_EVENT` in
    /// its console processes; `Hangup` and `Terminate` close the pseudo-console, which sends them `CTRL_CLOSE_EVENT` and ends what does
    /// not end by itself (the holder's grace before `Kill` is its own); `Kill` ends the agent's whole job. Nothing once the agent ended.
    pub fn signal(&self, signal: crate::held::HeldSignal) -> io::Result<()> {
        use crate::held::HeldSignal;
        if self.exit.is_some() || self.inner.exited() {
            return Ok(());
        }
        match signal {
            HeldSignal::Interrupt => self.inner.write_input(&[0x03]),
            HeldSignal::Hangup | HeldSignal::Terminate => {
                self.inner.close_console();
                Ok(())
            }
            HeldSignal::Kill => self.inner.kill(),
        }
    }

    /// The agent's exit status once it ended, kept from then on.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if self.exit.is_none() && self.inner.exited() {
            self.exit = Some(status(self.inner.exit_code().unwrap_or(1)));
        }
        Ok(self.exit)
    }

    /// Duplicates of the two pipe ends, for the node; the holder keeps its own.
    pub fn handle(&self) -> io::Result<TerminalHandle> {
        let input = {
            let held = self
                .inner
                .input
                .lock()
                .map_err(|_| io::Error::other("poisoned"))?;
            duplicate_here(held.0)?
        };
        Ok(TerminalHandle {
            input,
            output: duplicate_here(self.output.0)?,
        })
    }

    /// Starts reading this terminal into a bounded buffer (ADR-0079 decision 4).
    pub fn start_reader(&self) -> io::Result<TerminalReader> {
        TerminalReader::start(
            Arc::clone(&self.output),
            Arc::clone(&self.inner.output_gone),
        )
    }

    /// Reads what is waiting now into `buf`, never blocking. `true` at the end of the terminal (every write end of its output closed,
    /// which the pseudo-console does once its program ended). Only with no reader running.
    pub fn drain(&self, buf: &mut crate::held::HeldBuffer) -> io::Result<bool> {
        take_dry(&self.inner.output_gone, self.output.0, |bytes| {
            buf.push(bytes);
            true
        })
    }

    #[allow(dead_code)] // Types into the terminal without a node; the tests do.
    pub(crate) fn write_input(&self, bytes: &[u8]) -> io::Result<()> {
        self.inner.write_input(bytes)
    }
}

/// A pipe whose writers all closed is the terminal's end (`Ok(true)`); any other failure is an error.
fn broken_is_end(error: u32) -> io::Result<bool> {
    if error == ERROR_BROKEN_PIPE {
        Ok(true)
    } else {
        Err(io::Error::from_raw_os_error(error as i32))
    }
}

impl Drop for HeldTerminal {
    /// ADR-0079 decision 8: a terminal the holder lets go of ends with it, as a dropped [`spawn`] terminal does.
    fn drop(&mut self) {
        let _ = self.inner.kill();
    }
}

/// A held terminal read into a bounded buffer while no node is attached (ADR-0079 decision 4): the oldest bytes go first, so the agent
/// never blocks on a full pipe. [`Self::end`] cancels a read in flight and waits for the thread, so no byte is left in it.
pub struct TerminalReader {
    output: Arc<Handle>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    shared: Arc<Mutex<crate::held::Collected>>,
}

impl TerminalReader {
    fn start(output: Arc<Handle>, gone: Arc<OutputGate>) -> io::Result<Self> {
        use crate::held::{Collected, HeldBuffer};
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(Collected {
            buffer: HeldBuffer::default(),
            ended: false,
        }));
        let (pipe, halt, kept) = (Arc::clone(&output), Arc::clone(&stop), Arc::clone(&shared));
        let thread = std::thread::Builder::new()
            .name("agora-held-reader".into())
            .spawn(move || {
                let mut buf = vec![0u8; CHUNK];
                // Listed while this thread reads, so the waiter can cancel the read when the terminal is over (t-6640).
                let _seat = ReaderSeat::take(&gone);
                while !halt.load(Ordering::Acquire) {
                    // A terminal that is over (`gone`) is never read with a blocking read again: what is left and the end. A reader
                    // that was away from its read when the waiter cancelled (a slow lock, say) would else wait for a pipe that never closes.
                    if gone.gone.load(Ordering::Acquire) && Self::dry(&pipe, &gone, &kept) {
                        return;
                    }
                    let mut n = 0u32;
                    // SAFETY: `buf` is valid for CHUNK bytes; a synchronous pipe handle the Arc keeps open.
                    let ok = unsafe {
                        ReadFile(
                            pipe.0,
                            buf.as_mut_ptr().cast(),
                            CHUNK as u32,
                            &mut n,
                            null_mut(),
                        )
                    };
                    let error = if ok == 0 {
                        unsafe { GetLastError() }
                    } else {
                        0
                    };
                    let Ok(mut held) = kept.lock() else { break };
                    // Kept even when the read completed as it was being cancelled: those bytes are out of the pipe now.
                    held.buffer.push(&buf[..n as usize]);
                    // t-6640: cancelled by the terminal's waiter, not by `end` (see `watch_exit`): the terminal is over, so what is left
                    // and the end.
                    if error == ERROR_OPERATION_ABORTED && !halt.load(Ordering::Acquire) {
                        drop(held);
                        if Self::dry(&pipe, &gone, &kept) {
                            return;
                        }
                        continue;
                    }
                    if ok == 0 || n == 0 {
                        // A cancel (`end`) is not the terminal's end; anything else is (the pipe broken: its writers closed).
                        held.ended |= error != ERROR_OPERATION_ABORTED;
                        break;
                    }
                }
            })?;
        Ok(Self {
            output,
            stop,
            thread: Some(thread),
            shared,
        })
    }

    /// Takes what is left in the pipe of a terminal that is over and says the end (`true`), or says `false` where more may still come.
    fn dry(pipe: &Handle, gone: &OutputGate, kept: &Mutex<crate::held::Collected>) -> bool {
        let over = take_dry(gone, pipe.0, |bytes| {
            kept.lock().map(|mut c| c.buffer.push(bytes)).is_ok()
        });
        // An error of the pipe is the end too (the same as a failed read).
        let over = over.unwrap_or(true);
        if over {
            if let Ok(mut c) = kept.lock() {
                c.ended = true;
            }
        }
        over
    }

    /// Whether the reader saw the terminal's end.
    pub fn ended(&self) -> bool {
        self.shared.lock().map(|c| c.ended).unwrap_or(true)
    }

    /// How many bytes it holds.
    pub fn buffered(&self) -> usize {
        self.shared.lock().map(|c| c.buffer.len()).unwrap_or(0)
    }

    /// Ends the read (waiting for it, so no byte is in flight) and gives what it read.
    pub fn end(mut self) -> crate::held::Collected {
        self.halt();
        let mut kept = self
            .shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::held::Collected {
            buffer: std::mem::take(&mut kept.buffer),
            ended: kept.ended,
        }
    }

    fn halt(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.stop.store(true, Ordering::Release);
            // The thread may be between two reads when the first cancel comes: cancel until it has ended.
            while !thread.is_finished() {
                // SAFETY: a live pipe handle; cancels the reads in flight on it, from any thread.
                unsafe { CancelIoEx(self.output.0, null()) };
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let _ = thread.join();
        }
    }
}

impl Drop for TerminalReader {
    fn drop(&mut self) {
        self.halt();
    }
}

/// The command line of `config`'s program, as every terminal start makes it (a held agent's, and a kept one's: t-11636 slice 3).
pub(crate) fn command_line(config: &PtyConfig) -> io::Result<Vec<u16>> {
    // A bare name installed as a `.cmd` shim (`npx`) becomes its full path; `CreateProcess` alone adds only `.exe`. A bare name found
    // as `<name>.exe` becomes its full path too: `CreateProcess` would search this process's `PATH`, not the child's (W3).
    let first = config.argv.first().map(|p| {
        let path = child_path(&config.env);
        crate::windows::exe_path(p, path)
            .unwrap_or_else(|| crate::windows::program_path(p, path))
            .to_str()
            .map_or_else(|| p.clone(), str::to_string)
    });
    Ok(wide(&match first.as_deref() {
        Some(program) if is_batch(program) => {
            batch_command_line(&resolve_batch(program, &config.env)?, &config.argv[1..])?
        }
        Some(program) => std::iter::once(program)
            .chain(config.argv[1..].iter().map(String::as_str))
            .map(quote_arg)
            .collect::<Vec<_>>()
            .join(" "),
        None => String::new(),
    }))
}

/// `config`'s working folder as the system takes it, not lossily: a folder name need not be valid Unicode.
pub(crate) fn wide_cwd(config: &PtyConfig) -> Option<Vec<u16>> {
    config.cwd.as_ref().map(|c| {
        c.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    })
}

/// The environment block of a terminal start: exactly `config.env` (plus a default `TERM`) without `env_remove`, as every held start.
pub(crate) fn held_environment(config: &PtyConfig) -> Vec<u16> {
    environment(&config.env, &config.env_remove, true)
}

fn start_process(
    config: &PtyConfig,
    hpc: HPCON,
    clear_env: bool,
) -> io::Result<(Handle, Handle, u32, Option<Confinement>)> {
    let mut cmdline = command_line(config)?;
    let confinement = config
        .sandbox
        .as_ref()
        .map(|s| Confinement::new(s, config.identity.as_deref()))
        .transpose()?;
    let env = match confinement.as_ref().and_then(Confinement::git_config) {
        Some(file) => {
            let mut extra = config.env.clone();
            extra.extend(crate::git_config_env(file));
            environment(&extra, &config.env_remove, clear_env)
        }
        None => environment(&config.env, &config.env_remove, clear_env),
    };
    let cwd = wide_cwd(config);

    let mut size = 0usize;
    // SAFETY: the documented size query: null list, one attribute.
    unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size) };
    let mut storage = vec![0u8; size];
    let list = storage.as_mut_ptr().cast::<c_void>();
    // SAFETY: `storage` is `size` bytes and outlives the list.
    if unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut size) } == 0 {
        return Err(last_error());
    }
    // SAFETY: the attribute value is the console handle itself, as the API wants.
    let ok = unsafe {
        UpdateProcThreadAttribute(
            list,
            0,
            ATTR_PSEUDOCONSOLE,
            hpc as *const c_void,
            std::mem::size_of::<HPCON>(),
            null_mut(),
            null(),
        )
    };
    if ok == 0 {
        let e = last_error();
        // SAFETY: initialised above.
        unsafe { DeleteProcThreadAttributeList(list) };
        return Err(e);
    }
    // SAFETY: an all-zero STARTUPINFOEXW is the documented starting point.
    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    si.lpAttributeList = list;
    // This process's own standard streams may be redirected (a test harness, a service). Saying "no handles" makes the child bind to
    // the pseudo-console instead of inheriting them.
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
    si.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
    si.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
    // SAFETY: an all-zero PROCESS_INFORMATION is a valid out-buffer.
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // Suspended: the caller puts it in its job before it runs (W2, t-582 review).
    let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED;
    // Held for the console-mode change and the process's creation only, never a wait (t-5962).
    let flag = ctrl_c_flag();
    let_ctrl_c_reach_agents();
    // SAFETY: every pointer is valid for the call; `cmdline` is mutable as the API requires.
    let created = unsafe {
        match &confinement {
            Some(c) => CreateProcessAsUserW(
                c.token(),
                null(),
                cmdline.as_mut_ptr(),
                null(),
                null(),
                0,
                flags,
                env.as_ptr().cast(),
                cwd.as_ref().map_or(null(), |c| c.as_ptr()),
                &si.StartupInfo,
                &mut pi,
            ),
            None => CreateProcessW(
                null(),
                cmdline.as_mut_ptr(),
                null(),
                null(),
                0,
                flags,
                env.as_ptr().cast(),
                cwd.as_ref().map_or(null(), |c| c.as_ptr()),
                &si.StartupInfo,
                &mut pi,
            ),
        }
    };
    let error = (created == 0).then(last_error);
    drop(flag);
    // SAFETY: initialised above; the child has its copy by now.
    unsafe { DeleteProcThreadAttributeList(list) };
    if let Some(e) = error {
        return Err(e);
    }
    Ok((
        Handle(pi.hProcess),
        Handle(pi.hThread),
        pi.dwProcessId,
        confinement,
    ))
}

/// A job that ends every process in it when it is closed, with the memory and CPU limits of the request where they are set.
///
/// ADR-0197 build note (t-11529): named after the process it is made for ([`job_name`]), so the node can read a held agent's job
/// without keeping a handle to it. Where the name exists already or cannot be made, the job is unnamed, as before: the node then reads
/// that agent another way.
fn make_job(config: &PtyConfig, process: HANDLE, pid: u32) -> Option<Handle> {
    #[cfg(test)]
    SQUAT.with(|s| {
        let mut s = s.borrow_mut();
        if let (Some(slot), Some(created)) = (s.as_mut(), created_of(process)) {
            let name = job_name(pid, created);
            // SAFETY: a NUL-terminated name; the squatter's job stays open in the slot.
            *slot = Some(Handle(unsafe { CreateJobObjectW(null(), name.as_ptr()) }));
        }
    });
    let named = created_of(process).and_then(|created| create_named_job(&job_name(pid, created)));
    let job = match named {
        Some(job) => job,
        None => {
            // SAFETY: plain call.
            let job = unsafe { CreateJobObjectW(null(), null()) };
            if job.is_null() {
                return None;
            }
            Handle(job)
        }
    };
    let info = terminal_limits(config);
    // SAFETY: `info` is the structure the class names, with its size.
    let set = unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    // SAFETY: live handles.
    let assigned = unsafe { AssignProcessToJobObject(job.0, process) };
    (set != 0 && assigned != 0).then_some(job)
}

/// A terminal's job limits: kill-on-close (no breakaway), and the request's memory and CPU limits where they are set. Every terminal
/// job gets these, a kept one's too (t-11636 slice 3).
pub(crate) fn terminal_limits(config: &PtyConfig) -> JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
    // SAFETY: an all-zero limit structure means "no limits".
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if let Some(bytes) = config.limits.memory_bytes {
        info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        info.ProcessMemoryLimit = usize::try_from(bytes).unwrap_or(usize::MAX);
    }
    if let Some(secs) = config.limits.cpu_seconds {
        info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PROCESS_TIME;
        // In units of 100 ns.
        info.BasicLimitInformation.PerProcessUserTimeLimit =
            i64::try_from(secs.saturating_mul(10_000_000)).unwrap_or(i64::MAX);
    }
    info
}

/// `JOB_OBJECT_QUERY` (winnt.h): what the node's open of a job asks, and all a job's name grants.
const JOB_OBJECT_QUERY: u32 = 0x0004;

/// ADR-0197 build note (t-11529): the name of the job made for process `pid` created at `created` (100 ns units since 1601), in this
/// session's namespace. A pid and a creation time never name two processes, so the name is the process's own, and needs no secret.
fn job_name(pid: u32, created: u64) -> Vec<u16> {
    wide(&format!("Local\\agora-job-{pid}-{created}"))
}

/// The creation time of the process behind `process` (100 ns units since 1601), read from that handle.
pub(crate) fn created_of(process: HANDLE) -> Option<u64> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetProcessTimes;
    // SAFETY: all-zero FILETIMEs are valid out-buffers.
    let (mut created, mut exited, mut kernel, mut user): (FILETIME, FILETIME, FILETIME, FILETIME) =
        unsafe { std::mem::zeroed() };
    // SAFETY: a live process handle and valid out pointers.
    if unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return None;
    }
    Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

/// A new job under `name`, whose DACL lets this user query it and nothing more (the handle made here keeps full access, and no child
/// inherits it). `None` when the name exists already or cannot be made: a name made first by someone else is never used, so nobody can
/// put an agent in a job of theirs.
pub(crate) fn create_named_job(name: &[u16]) -> Option<Handle> {
    use windows_sys::Win32::Foundation::{LocalFree, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    let user = crate::winconfine::current_user_sid_text().ok()?;
    // Protected (no inherited entries): the user alone, query only (0x4, JOB_OBJECT_QUERY).
    let sddl = wide(&format!("D:P(A;;0x{JOB_OBJECT_QUERY:x};;;{user})"));
    let mut sd = null_mut();
    // SAFETY: a NUL-terminated string and an out pointer.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    } == 0
    {
        return None;
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };
    // SAFETY: valid attributes and a NUL-terminated name. GetLastError is read before any other call can change it.
    let (job, existed) = unsafe {
        let job = CreateJobObjectW(&attributes, name.as_ptr());
        (job, GetLastError() == ERROR_ALREADY_EXISTS)
    };
    // SAFETY: allocated by the conversion above; the call above copied what it needed.
    unsafe { LocalFree(sd) };
    if job.is_null() {
        // Refused, as for a name someone else made and allows this user nothing on.
        return None;
    }
    let job = Handle(job);
    // Someone made this name first: their job, never the agent's (the handle is closed here).
    (!existed).then_some(job)
}

/// ADR-0197 section 1 on Windows (t-11529): one reading of an agent's job, through its name ([`job_name`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JobReading {
    /// User and kernel time of every process that was ever in the job, ended ones included, in microseconds.
    pub cpu_usec: u64,
    /// The processes in the job now.
    pub pids: Vec<u32>,
    /// Their working sets, summed (a job has no counter for the memory in use now).
    pub memory_bytes: u64,
}

/// The job made for the agent whose process is `pid` ([`make_job`], by the holder or by this process), read once. `None` when the
/// process is gone, the job is unnamed (an older holder, or a name someone else made first), it cannot be opened, or the process is not
/// in it: the caller then reads the agent another way.
///
/// No handle is kept (ADR-0079 decision 8): a job lives until its last handle closes, so a handle kept here would keep a held agent's
/// processes running after its holder ended. Both handles opened here are closed before this returns.
pub(crate) fn read_job(pid: u32) -> Option<JobReading> {
    use windows_sys::Win32::System::JobObjects::{
        IsProcessInJob, JobObjectBasicAccountingInformation, OpenJobObjectW,
        QueryInformationJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };
    // The process first, held for the whole reading: its creation time comes from this handle and the job is checked against it, so a
    // pid given to another process meanwhile can never make another job read as this agent's.
    // SAFETY: a plain open, not inherited; closed by `Handle`.
    let process = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if process.is_null() {
        return None;
    }
    let process = Handle(process);
    let name = job_name(pid, created_of(process.0)?);
    // Query only, not inherited.
    // SAFETY: a NUL-terminated name; closed by `Handle`.
    let job = unsafe { OpenJobObjectW(JOB_OBJECT_QUERY, 0, name.as_ptr()) };
    if job.is_null() {
        return None;
    }
    let job = Handle(job);
    let mut inside = 0;
    // SAFETY: two live handles and an out pointer.
    if unsafe { IsProcessInJob(process.0, job.0, &mut inside) } == 0 || inside == 0 {
        return None;
    }
    // SAFETY: an all-zero structure is a valid out-buffer.
    let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the structure the class names, with its size.
    let ok = unsafe {
        QueryInformationJobObject(
            job.0,
            JobObjectBasicAccountingInformation,
            (&mut accounting as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
            null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }
    let total = accounting
        .TotalUserTime
        .saturating_add(accounting.TotalKernelTime)
        .max(0) as u64;
    let pids = job_pids(job.0)?;
    let memory_bytes = pids.iter().filter_map(|&p| member_memory(p, job.0)).sum();
    // `job` and `process` are closed here, at the end of this reading.
    Some(JobReading {
        cpu_usec: total / 10,
        pids,
        memory_bytes,
    })
}

/// The ids of the processes in `job` now (a handle with `JOB_OBJECT_QUERY`), or `None` when the list cannot be read.
pub(crate) fn job_pids(job: HANDLE) -> Option<Vec<u32>> {
    use windows_sys::Win32::System::JobObjects::{
        JobObjectBasicProcessIdList, QueryInformationJobObject,
    };
    // The list: two counts, then the ids (as `usize`). Grown while the job holds more than it has room for.
    let mut room = 64usize;
    let pids = loop {
        let header = 2 * std::mem::size_of::<u32>();
        let words = header.div_ceil(std::mem::size_of::<usize>()) + room;
        let mut buf = vec![0usize; words];
        let bytes = u32::try_from(words * std::mem::size_of::<usize>()).ok()?;
        // SAFETY: a buffer of `bytes` bytes, aligned for the structure (its first member is a u32, its list `usize`s).
        let ok = unsafe {
            QueryInformationJobObject(
                job,
                JobObjectBasicProcessIdList,
                buf.as_mut_ptr().cast(),
                bytes,
                null_mut(),
            )
        };
        // SAFETY: the buffer starts with the two counts, written by the call (or zero).
        let (assigned, listed) = unsafe {
            let counts = buf.as_ptr().cast::<u32>();
            (*counts as usize, *counts.add(1) as usize)
        };
        // SAFETY: plain call, right after the query.
        if ok == 0 && unsafe { GetLastError() } != windows_sys::Win32::Foundation::ERROR_MORE_DATA {
            return None;
        }
        if ok != 0 && listed >= assigned {
            let first = header.div_ceil(std::mem::size_of::<usize>());
            break buf[first..first + listed.min(room)]
                .iter()
                .filter_map(|&p| u32::try_from(p).ok())
                .collect::<Vec<u32>>();
        }
        // More than there was room for (the call fails with ERROR_MORE_DATA, or lists only part): room for all, and a margin.
        if room >= 1 << 16 {
            return None;
        }
        room = assigned.max(room).saturating_mul(2).min(1 << 16);
    };
    Some(pids)
}

/// The working set of the job's member `pid`, counted only while that process is still in `job` (checked on the handle the size is read
/// through), so a pid given to another process since the list was read never adds that process's memory.
fn member_memory(pid: u32, job: HANDLE) -> Option<u64> {
    use windows_sys::Win32::System::JobObjects::IsProcessInJob;
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: a plain open, not inherited; closed by `Handle`.
    let p = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if p.is_null() {
        return None;
    }
    let p = Handle(p);
    let mut inside = 0;
    // SAFETY: two live handles and an out pointer.
    if unsafe { IsProcessInJob(p.0, job, &mut inside) } == 0 || inside == 0 {
        return None;
    }
    // SAFETY: an all-zero structure is a valid out-buffer.
    let mut mem: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    mem.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: a live handle and the structure with its size set.
    (unsafe { GetProcessMemoryInfo(p.0, &mut mem, mem.cb) } != 0)
        .then_some(mem.WorkingSetSize as u64)
}

fn status(code: i32) -> ExitStatus {
    ExitStatus {
        code: Some(code),
        signal: None,
    }
}

impl Pty for ConPty {
    fn output(&self) -> &Receiver<Vec<u8>> {
        &self.output
    }

    fn write_input(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.inner.write_input(bytes)
    }

    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        self.inner.resize(cols, rows)
    }

    fn pid(&self) -> u32 {
        self.inner.pid
    }

    fn kill(&mut self) -> io::Result<()> {
        self.inner.kill()
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        Ok(if self.inner.exited() {
            self.inner.exit_code().map(status)
        } else {
            None
        })
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        // SAFETY: a live process handle.
        unsafe { WaitForSingleObject(self.inner.process.0, INFINITE) };
        self.inner.exit_code().map(status).ok_or_else(last_error)
    }

    fn foreground_pid(&self) -> io::Result<u32> {
        crate::winproc::foreground(self.inner.pid)
    }

    fn control(&self) -> io::Result<PtyControl> {
        Ok(PtyControl {
            inner: self.inner.clone(),
        })
    }
}

impl Drop for ConPty {
    fn drop(&mut self) {
        let _ = self.inner.kill();
        // The reader then finds nobody listening and ends; the process is not waited for here.
        self.output = sync_channel(1).1;
    }
}

// ----- M2.6: a held agent's terminal in the node -----

/// Writes all of `bytes` to a synchronous pipe handle.
fn write_all_to(handle: HANDLE, bytes: &[u8]) -> io::Result<()> {
    let mut rest = bytes;
    while !rest.is_empty() {
        let mut n = 0u32;
        let len = u32::try_from(rest.len()).unwrap_or(u32::MAX);
        // SAFETY: `rest` is valid for `len` bytes; a synchronous pipe handle, so no OVERLAPPED.
        if unsafe { WriteFile(handle, rest.as_ptr().cast(), len, &mut n, null_mut()) } == 0 {
            return Err(last_error());
        }
        rest = &rest[n as usize..];
    }
    Ok(())
}

/// How many chunks of a held agent's output wait for the node's terminal actor (as on Unix).
const HELD_QUEUE: usize = 64;

/// The end of an agent whose holder is gone: nothing is known of how it ended.
const LOST: ExitStatus = ExitStatus {
    code: None,
    signal: None,
};

/// What a held agent's terminal in the node and its controls share.
struct HeldPtyShared {
    draining: AtomicBool,
    /// The node is stopping and leaves the agent running: nothing ends it from here on, and the output is not read any more.
    detached: AtomicBool,
    /// The reader is asked to stop.
    stop: AtomicBool,
    /// The reader has ended.
    done: AtomicBool,
    /// The node's read end of the agent's output.
    output: Handle,
    /// The reader thread (this process's own duplicate of its handle), for `CancelSynchronousIo`.
    thread: Mutex<Option<Handle>>,
}

impl HeldPtyShared {
    /// Stops the read and waits until the reader has ended, so no read of this node's copy outlives it: a copy that kept reading would
    /// take output meant for the next node. The reader never blocks in a send (it retries while it may) and a read in flight is
    /// cancelled, on the handle and on the thread, until it ends.
    fn stop_reading(&self) {
        use windows_sys::Win32::System::IO::CancelSynchronousIo;
        self.stop.store(true, Ordering::Release);
        while !self.done.load(Ordering::Acquire) {
            // SAFETY: a live pipe handle (owned by `self`); cancels the read in flight on it, from any thread.
            unsafe { CancelIoEx(self.output.0, null()) };
            if let Ok(t) = self.thread.lock() {
                if let Some(t) = t.as_ref() {
                    // SAFETY: this process's duplicate of the reader thread's handle (THREAD_TERMINATE access, as duplicated).
                    unsafe { CancelSynchronousIo(t.0) };
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn detach(&self) {
        self.detached.store(true, Ordering::Release);
        self.stop_reading();
    }

    fn detached(&self) -> bool {
        self.detached.load(Ordering::Acquire)
    }
}

/// M2.6: a held agent's terminal as the node's terminal actor uses it, over the two pipe ends the holder handed over
/// ([`TerminalHandle::import`]). Input and output go through the node's own copies; the pseudo-console stays in the holder, so a resize
/// and every end of the agent go through it ([`crate::HeldControl`]: `Resize` and `Signal` on the link). Detaching or dropping it
/// ends the read first.
pub fn held_pty(
    terminal: TerminalHandle,
    pid: u32,
    control: Arc<dyn crate::HeldControl>,
) -> io::Result<Box<dyn Pty>> {
    let TerminalHandle { input, output } = terminal;
    let shared = Arc::new(HeldPtyShared {
        draining: AtomicBool::new(false),
        detached: AtomicBool::new(false),
        stop: AtomicBool::new(false),
        done: AtomicBool::new(false),
        output,
        thread: Mutex::new(None),
    });
    let (tx, rx) = sync_channel::<Vec<u8>>(HELD_QUEUE);
    let reading = Arc::clone(&shared);
    let reader = std::thread::Builder::new()
        .name("agora-held-pty-reader".into())
        .spawn(move || {
            let mut buf = vec![0u8; CHUNK];
            while !reading.stop.load(Ordering::Acquire) {
                let mut n = 0u32;
                // SAFETY: `buf` is valid for CHUNK bytes; a synchronous pipe handle the Arc keeps open.
                let ok = unsafe {
                    ReadFile(
                        reading.output.0,
                        buf.as_mut_ptr().cast(),
                        CHUNK as u32,
                        &mut n,
                        null_mut(),
                    )
                };
                if ok == 0 || n == 0 {
                    break;
                }
                // Clean handoff drains through disconnection, including the final read if the queue was full.
                // A normal drop disconnects the receiver before joining this thread.
                let mut chunk = buf[..n as usize].to_vec();
                loop {
                    match tx.try_send(chunk) {
                        Ok(()) => break,
                        Err(std::sync::mpsc::TrySendError::Full(back))
                            if !reading.stop.load(Ordering::Acquire)
                                || reading.draining.load(Ordering::Acquire) =>
                        {
                            chunk = back;
                            std::thread::sleep(std::time::Duration::from_millis(1));
                        }
                        Err(_) => {
                            reading.done.store(true, Ordering::Release);
                            return;
                        }
                    }
                }
            }
            reading.done.store(true, Ordering::Release);
        })?;
    {
        use std::os::windows::io::AsRawHandle;
        if let Ok(copy) = duplicate_here(reader.as_raw_handle().cast()) {
            if let Ok(mut t) = shared.thread.lock() {
                *t = Some(copy);
            }
        }
    }
    Ok(Box::new(HeldPty {
        input: Arc::new(Mutex::new(input)),
        pid,
        control,
        output: rx,
        shared,
        reader: Some(reader),
        status: None,
    }))
}

struct HeldPty {
    input: Arc<Mutex<Handle>>,
    pid: u32,
    control: Arc<dyn crate::HeldControl>,
    output: Receiver<Vec<u8>>,
    shared: Arc<HeldPtyShared>,
    reader: Option<std::thread::JoinHandle<()>>,
    status: Option<ExitStatus>,
}

fn kill_through_holder(shared: &HeldPtyShared, control: &dyn crate::HeldControl) -> io::Result<()> {
    if shared.detached() {
        return Ok(());
    }
    control.signal(crate::held::HeldSignal::Kill)
}

impl Pty for HeldPty {
    fn output(&self) -> &Receiver<Vec<u8>> {
        &self.output
    }

    fn write_input(&mut self, bytes: &[u8]) -> io::Result<()> {
        let input = self
            .input
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?;
        write_all_to(input.0, bytes)
    }

    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        self.control.resize(cols, rows)
    }

    fn pid(&self) -> u32 {
        self.pid
    }

    fn kill(&mut self) -> io::Result<()> {
        if self.status.is_some() {
            return Ok(());
        }
        kill_through_holder(&self.shared, self.control.as_ref())
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if self.status.is_none() {
            if self.shared.detached() {
                // The node lets go: this ends the actor, and is not an end of the agent (nothing is reported of it).
                return Ok(Some(LOST));
            }
            self.status = match self.control.exit_status() {
                Ok(s) => s,
                // The holder is gone: the agent's own end cannot be known.
                Err(_) => Some(LOST),
            };
        }
        Ok(self.status)
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            if let Some(s) = self.try_wait()? {
                return Ok(s);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn foreground_pid(&self) -> io::Result<u32> {
        crate::winproc::foreground(self.pid)
    }

    fn control(&self) -> io::Result<PtyControl> {
        Ok(PtyControl {
            inner: Arc::new(HeldPtyControl {
                input: Arc::clone(&self.input),
                pid: self.pid,
                control: Arc::clone(&self.control),
                shared: Arc::clone(&self.shared),
            }),
        })
    }
}

impl Drop for HeldPty {
    fn drop(&mut self) {
        // Ends the read first, so that no read of the node's copy outlives this value. Does not end the agent: that is `kill`, which the
        // terminal's own drop calls first and which does nothing once detached.
        self.output = sync_channel(1).1;
        self.shared.detach();
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
    }
}

/// [`PtyControl`] of a held agent in the node: input on the node's own copy, a resize and a kill through the holder.
struct HeldPtyControl {
    input: Arc<Mutex<Handle>>,
    pid: u32,
    control: Arc<dyn crate::HeldControl>,
    shared: Arc<HeldPtyShared>,
}

impl PtyControlOps for HeldPtyControl {
    fn write_input(&self, bytes: &[u8]) -> io::Result<()> {
        let input = self
            .input
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?;
        write_all_to(input.0, bytes)
    }

    fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.control.resize(cols, rows)
    }

    fn kill(&self) -> io::Result<()> {
        kill_through_holder(&self.shared, self.control.as_ref())
    }

    fn foreground_pid(&self) -> io::Result<u32> {
        crate::winproc::foreground(self.pid)
    }

    fn pid(&self) -> u32 {
        self.pid
    }

    fn detach_draining(&self) {
        self.shared.draining.store(true, Ordering::Release);
        self.shared.detach();
    }

    fn detach(&self) {
        self.shared.detach();
    }

    fn held_child_exited(&self) -> Option<bool> {
        if self.shared.detached() {
            return Some(false);
        }
        Some(matches!(self.control.is_exited(), Ok(true)))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn read_until(pty: &dyn Pty, needle: &str) -> String {
        let mut seen = String::new();
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end && !seen.contains(needle) {
            if let Ok(c) = pty.output().recv_timeout(Duration::from_millis(100)) {
                seen.push_str(&String::from_utf8_lossy(&c));
            }
        }
        seen
    }

    fn cmd(args: &[&str]) -> Box<dyn Pty> {
        let mut argv = vec!["cmd.exe".to_string()];
        argv.extend(args.iter().map(|s| (*s).to_string()));
        spawn(&PtyConfig::new(argv)).expect("spawn")
    }

    /// docs/design/resource-limits.md (the Store limit), a probe in a terminal of its own (its own job, a scratch folder, never a
    /// node's): `cmd` starts `pwsh`, which starts `ping`. For each process under the shell it prints whether it is in the terminal's
    /// job and in any job, then ends the terminal's job and prints who outlived it (and ends those). By default `pwsh` is the Store
    /// alias on `PATH`; `PROBE_PWSH_DIR` (the package's folder) starts the real `pwsh.exe` there instead; `PROBE_CONFINED` confines the
    /// terminal. Needs PowerShell installed from the Microsoft Store. On WHITE (2026-12-04, PowerShell 7.7.0.0): unconfined, `pwsh` is
    /// in its package's job and `ping` in none, both outlive the terminal's job, by the alias and by the real path alike (package
    /// activation, not a flag of ours); confined, neither starts ("not recognized" by the alias, "Access is denied" by the path).
    /// t-3460, `PROBE_ADOPT` (WHITE, 2026-12-06, the same PowerShell): the escaped `pwsh` can be put in a job of ours (it nests under
    /// the package's job), and closing that job ends `pwsh`; but a child it starts afterwards (`ping`) is in no job at all, since the
    /// package's job lets children break away and that wins over the nested job. A process in no job can be put in the terminal's own
    /// job, and the terminal's end then ends it. So a node could keep such a tree only by sweeping it now and then (packaged processes
    /// into a nested job each, job-less ones into the terminal's), and a process that lives and dies between two sweeps stays outside.
    #[test]
    #[ignore = "a probe (Store pwsh job escape): cargo test -p agora-platform --lib -- --ignored store_pwsh_job_probe --nocapture"]
    fn store_pwsh_job_probe() {
        use windows_sys::Win32::System::JobObjects::IsProcessInJob;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };

        // `PROBE_PWSH_DIR`: the package's folder; `cmd` then starts `.\pwsh.exe` there (the real file, no alias, nothing to quote).
        let dir = std::env::var_os("PROBE_PWSH_DIR").map(std::path::PathBuf::from);
        let program = if dir.is_some() { r".\pwsh.exe" } else { "pwsh" };
        // t-3460, `PROBE_ADOPT`: the escaped processes are put in a job of the probe's own after 2 s, before `pwsh` starts `ping`
        // (4 s), so the probe shows whether a child started later lands in that job and whether closing it ends them all.
        let adopt = std::env::var_os("PROBE_ADOPT").is_some();
        let scratch = std::env::temp_dir().join(format!("agora-pwsh-probe-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).unwrap();
        let script: &[&str] = if adopt {
            &["Start-Sleep", "4;", "ping", "-n", "60", "127.0.0.1"]
        } else {
            &["ping", "-n", "60", "127.0.0.1"]
        };
        let argv: Vec<&str> = [
            "cmd.exe",
            "/d",
            "/c",
            program,
            "-NoProfile",
            "-NonInteractive",
            "-Command",
        ]
        .iter()
        .chain(script)
        .copied()
        .collect();
        let mut cfg = PtyConfig::new(argv.iter().map(|s| (*s).to_string()).collect());
        cfg.cwd = Some(dir.unwrap_or_else(|| scratch.clone()));
        // `PROBE_CONFINED`: the terminal is confined (ADR-0050), so the escaped processes' tokens say whether they kept it.
        if std::env::var_os("PROBE_CONFINED").is_some() {
            std::env::set_var("AGORA_WINDOWS_CONFINEMENT", "1");
            cfg.sandbox = Some(crate::Sandbox {
                write: vec![scratch.clone()],
                ..Default::default()
            });
        }
        // Restricted (has restricting SIDs) and the integrity RID of `pid`'s token.
        let token_of = |pid: u32| -> Option<(bool, u32)> {
            use windows_sys::Win32::Security::{
                GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
                IsTokenRestricted, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
            };
            use windows_sys::Win32::System::Threading::OpenProcessToken;
            // SAFETY: plain call; closed by `Handle`.
            let p = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) });
            let mut t = null_mut();
            // SAFETY: a process handle and an out pointer.
            if p.0.is_null() || unsafe { OpenProcessToken(p.0, TOKEN_QUERY, &mut t) } == 0 {
                return None;
            }
            let t = Handle(t);
            let mut buf = vec![0usize; 16];
            let mut n = 0u32;
            // SAFETY: `buf` is pointer-aligned and 128 bytes, more than a label with its SID needs.
            if unsafe {
                GetTokenInformation(
                    t.0,
                    TokenIntegrityLevel,
                    buf.as_mut_ptr().cast(),
                    128,
                    &mut n,
                )
            } == 0
            {
                return None;
            }
            // SAFETY: filled above as a TOKEN_MANDATORY_LABEL whose SID points into `buf`.
            let rid = unsafe {
                let label = &*(buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>());
                let count = *GetSidSubAuthorityCount(label.Label.Sid);
                *GetSidSubAuthority(label.Label.Sid, u32::from(count) - 1)
            };
            // SAFETY: a token handle with query access.
            Some((unsafe { IsTokenRestricted(t.0) } != 0, rid))
        };
        let (inner, out) = start_terminal(&cfg, false).unwrap();
        let job = inner.job.as_ref().expect("the terminal's job").0;
        let seen = Arc::new(Mutex::new(Vec::<u8>::new()));
        let kept = Arc::clone(&seen);
        std::thread::spawn(move || {
            // The whole handle (which is `Send`), not just its raw pointer field.
            let out = out;
            let mut buf = vec![0u8; CHUNK];
            loop {
                let mut n = 0u32;
                // SAFETY: `buf` is valid for CHUNK bytes; drains the console so it never blocks.
                if unsafe {
                    ReadFile(
                        out.0,
                        buf.as_mut_ptr().cast(),
                        CHUNK as u32,
                        &mut n,
                        null_mut(),
                    )
                } == 0
                    || n == 0
                {
                    break;
                }
                kept.lock().unwrap().extend_from_slice(&buf[..n as usize]);
            }
        });
        let walk = |root: u32| {
            let mut tree = Vec::new();
            let mut next = vec![root];
            while let Some(p) = next.pop() {
                for c in crate::winproc::children(p).unwrap_or_default() {
                    tree.push(c);
                    next.push(c);
                }
            }
            tree
        };
        let adopted = if adopt {
            use windows_sys::Win32::System::Threading::{PROCESS_SET_QUOTA, PROCESS_TERMINATE};
            std::thread::sleep(Duration::from_secs(2));
            // SAFETY: plain call; closed by `Handle`.
            let extra = Handle(unsafe { CreateJobObjectW(null(), null()) });
            assert!(!extra.0.is_null());
            // SAFETY: an all-zero limit structure means "no limits".
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: `info` is the structure the class names, with its size.
            let set = unsafe {
                SetInformationJobObject(
                    extra.0,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            assert!(set != 0);
            for pid in walk(inner.pid) {
                // SAFETY: plain call; the handle is closed by `Handle`.
                let h = Handle(unsafe {
                    OpenProcess(
                        PROCESS_SET_QUOTA | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                        0,
                        pid,
                    )
                });
                let mut ours = 0;
                // SAFETY: a process handle (or null, which fails) and an out pointer.
                unsafe { IsProcessInJob(h.0, job, &mut ours) };
                if ours != 0 {
                    continue;
                }
                // SAFETY: live handles (a null process handle fails).
                let assigned = unsafe { AssignProcessToJobObject(extra.0, h.0) } != 0;
                println!(
                    "PROBE adopt {pid} {}: {}",
                    crate::winproc::name(pid).unwrap_or_default(),
                    if assigned {
                        "put in the probe's job".to_string()
                    } else {
                        format!("refused: {}", last_error())
                    }
                );
            }
            std::thread::sleep(Duration::from_secs(5));
            // Second pass: a process in no job (the package's job let it break away) is put in the terminal's own job.
            for pid in walk(inner.pid) {
                // SAFETY: plain call; the handle is closed by `Handle`.
                let h = Handle(unsafe {
                    OpenProcess(
                        PROCESS_SET_QUOTA | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                        0,
                        pid,
                    )
                });
                let mut any = 0;
                // SAFETY: a process handle (or null, which fails) and an out pointer.
                if h.0.is_null()
                    || unsafe { IsProcessInJob(h.0, null_mut(), &mut any) } == 0
                    || any != 0
                {
                    continue;
                }
                // SAFETY: live handles.
                let assigned = unsafe { AssignProcessToJobObject(job, h.0) } != 0;
                println!(
                    "PROBE sweep {pid} {} (in no job): {}",
                    crate::winproc::name(pid).unwrap_or_default(),
                    if assigned {
                        "put in the terminal's job".to_string()
                    } else {
                        format!("refused: {}", last_error())
                    }
                );
            }
            Some(extra)
        } else {
            std::thread::sleep(Duration::from_secs(5));
            None
        };
        let tree = walk(inner.pid);
        println!(
            "PROBE {} processes under the shell {}",
            tree.len(),
            inner.pid
        );
        if tree.is_empty() {
            let text = String::from_utf8_lossy(&seen.lock().unwrap()).into_owned();
            let plain: String = text
                .chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .collect();
            println!("PROBE the terminal said: {}", plain.trim());
        }
        for &pid in &tree {
            // SAFETY: plain call; the handle is closed by `Handle`.
            let h = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) });
            let (mut ours, mut any, mut probes) = (0, 0, 0);
            // SAFETY: a process handle (or null, which fails) and out pointers.
            unsafe {
                IsProcessInJob(h.0, job, &mut ours);
                IsProcessInJob(h.0, null_mut(), &mut any);
                if let Some(a) = &adopted {
                    IsProcessInJob(h.0, a.0, &mut probes);
                }
            }
            println!(
                "PROBE {pid} {}: in the terminal's job {}, in the probe's job {}, in any job {}, token (restricted, integrity) {:?}, image {}",
                crate::winproc::name(pid).unwrap_or_default(),
                ours != 0,
                probes != 0,
                any != 0,
                token_of(pid).map(|(r, i)| (r, format!("{i:#x}"))),
                crate::winproc::image_path(pid).map(|p| p.display().to_string()).unwrap_or_default()
            );
        }
        if let Some(a) = adopted {
            // Closing the probe's job (kill on close) before the terminal's: who does it end?
            drop(a);
            std::thread::sleep(Duration::from_millis(1500));
            for &pid in &tree {
                println!(
                    "PROBE after the probe's job closed: {pid} {} running {}",
                    crate::winproc::name(pid).unwrap_or_default(),
                    crate::winproc::exists(pid)
                );
            }
        }
        inner.kill().unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        for &pid in &tree {
            if crate::winproc::exists(pid) {
                println!(
                    "PROBE outlived the job's end: {pid} {}",
                    crate::winproc::name(pid).unwrap_or_default()
                );
                let _ = crate::winproc::terminate(pid);
            }
        }
        drop(inner);
        let _ = std::fs::remove_dir_all(&scratch);
    }

    /// ADR-0022 on Windows 11 (follow-ups "Performance budgets missed"): keystroke -> echo through the pseudo-console alone, no node,
    /// no web. `cmd` waits at its prompt; `x` and a backspace are typed in turn (the line never grows), each timed from the write to
    /// the first chunk read back, with an uneven pause between them so writes do not lock to a timer phase. `ECHO_TIMER=1` asks for a
    /// 1 ms timer in this process (`timeBeginPeriod`); `ECHO_N` sets the count. Prints percentiles; asserts nothing.
    #[test]
    #[ignore = "a measurement (ADR-0022 echo): cargo test -p agora-platform --lib -- --ignored conpty_echo_latency --nocapture"]
    fn conpty_echo_latency() {
        #[link(name = "winmm")]
        extern "system" {
            fn timeBeginPeriod(period: u32) -> u32;
            fn timeEndPeriod(period: u32) -> u32;
        }
        let fine = std::env::var_os("ECHO_TIMER").is_some();
        if fine {
            // SAFETY: plain call, paired with timeEndPeriod below.
            assert_eq!(unsafe { timeBeginPeriod(1) }, 0);
        }
        let n: usize = std::env::var("ECHO_N")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(400);
        let mut pty = cmd(&["/d", "/q", "/k", "prompt $g"]);
        let _ = read_until(pty.as_ref(), ">");
        std::thread::sleep(Duration::from_millis(500));
        while pty.output().try_recv().is_ok() {}
        let mut times = Vec::with_capacity(n);
        let (mut slow_x, mut slow_bs) = (0, 0);
        for i in 0..n {
            let key: &[u8] = if i % 2 == 0 { b"x" } else { b"\x08" };
            let start = Instant::now();
            pty.write_input(key).unwrap();
            match pty.output().recv_timeout(Duration::from_secs(2)) {
                Ok(_) => {
                    let ms = start.elapsed().as_secs_f64() * 1000.0;
                    if ms > 2.0 {
                        if i % 2 == 0 {
                            slow_x += 1;
                        } else {
                            slow_bs += 1;
                        }
                    }
                    times.push(ms);
                }
                Err(_) => break,
            }
            // `ECHO_GAP` (ms): one fixed pause instead, to see how the delay depends on the time since the last paint.
            let gap = std::env::var("ECHO_GAP")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(5 + (i * 7 % 23) as u64);
            std::thread::sleep(Duration::from_millis(gap));
            while pty.output().try_recv().is_ok() {}
        }
        let _ = pty.kill();
        if fine {
            // SAFETY: pairs the timeBeginPeriod above.
            unsafe { timeEndPeriod(1) };
        }
        println!("ECHO over 2 ms: {slow_x} of the x echoes, {slow_bs} of the backspaces");
        let mut buckets = [0usize; 18];
        for t in &times {
            buckets[(*t as usize).min(17)] += 1;
        }
        println!("ECHO per ms (0..17+): {buckets:?}");
        times.sort_by(|a, b| a.total_cmp(b));
        let at = |p: f64| times[((times.len() - 1) as f64 * p) as usize];
        println!(
            "ECHO timer={} n={}: p50 {:.2} ms, p90 {:.2}, p95 {:.2}, p99 {:.2}, max {:.2}, min {:.2}",
            if fine { "1ms" } else { "default" },
            times.len(),
            at(0.5),
            at(0.9),
            at(0.95),
            at(0.99),
            times[times.len() - 1],
            times[0]
        );
    }

    #[test]
    fn arguments_are_quoted_so_they_read_back_unchanged() {
        assert_eq!(quote_arg("plain"), "plain");
        assert_eq!(quote_arg("with space"), "\"with space\"");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quote_arg("dir\\ name\\"), "\"dir\\ name\\\\\"");
    }

    #[test]
    fn an_argument_to_a_batch_file_runs_no_second_command() {
        // CVE-2024-24576: `cmd.exe` reads a batch file's command line, where the C runtime's `\"` ends the quoting.
        assert!(is_batch(r"C:\tools\Run.CMD. "));
        assert!(!is_batch("cmd.exe"));
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("agora-conpty-bat-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("run.cmd");
        std::fs::write(&script, "@exit /b 5\r\n").unwrap();
        let mut cfg = PtyConfig::new(vec![
            script.display().to_string(),
            "a\"&type nul>injected.txt&\"b".into(),
            r"C:\R&D\dir\".into(),
        ]);
        cfg.cwd = Some(dir.clone());
        let mut p = spawn(&cfg).unwrap();
        assert_eq!(p.wait().unwrap().code, Some(5));
        assert!(!dir.join("injected.txt").exists());
        // A `%VAR%` in an argument is not expanded either, even where the variable holds `"&type nul>x&"`: the script receives the
        // literal text (exit 8) and no second command ran.
        let literal = dir.join("literal.cmd");
        std::fs::write(
            &literal,
            "@if \"%~1\"==\"%%AGORA_CONPTY_T%%\" (exit /b 8)\r\n@exit /b 9\r\n",
        )
        .unwrap();
        let mut cfg = PtyConfig::new(vec![
            literal.display().to_string(),
            "%AGORA_CONPTY_T%".into(),
        ]);
        cfg.env = vec![("AGORA_CONPTY_T".into(), "\"&type nul>x&\"".into())];
        cfg.cwd = Some(dir.clone());
        assert_eq!(spawn(&cfg).unwrap().wait().unwrap().code, Some(8));
        assert!(!dir.join("x").exists());
        // A line break cannot be carried to a batch file: refused, nothing started.
        let mut cfg = PtyConfig::new(vec![script.display().to_string(), "a\r\nb".into()]);
        cfg.cwd = Some(dir.clone());
        let refused = spawn(&cfg).err().unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
        assert!(crate::batch_argument_refused(&refused));
        // Nor a NUL in the script's name.
        let cfg = PtyConfig::new(vec!["a\0b.cmd".into()]);
        assert_eq!(
            spawn(&cfg).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
        // A `%VAR%` in the script's folder is not expanded: the script at that literal path runs.
        let pct = dir.join("p%AGORA_CONPTY_T%q");
        std::fs::create_dir_all(&pct).unwrap();
        std::fs::write(pct.join("run.cmd"), "@exit /b 6\r\n").unwrap();
        let mut cfg = PtyConfig::new(vec![pct.join("run.cmd").display().to_string()]);
        cfg.env = vec![("AGORA_CONPTY_T".into(), "x".into())];
        cfg.cwd = Some(dir.clone());
        assert_eq!(spawn(&cfg).unwrap().wait().unwrap().code, Some(6));
        // A bare name is looked up on PATH, never in the agent's folder, where a planted script of that name sits.
        let tools = dir.join("tools");
        let project = dir.join("project");
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(tools.join("agora-conpty-tool.cmd"), "@exit /b 7\r\n").unwrap();
        std::fs::write(project.join("agora-conpty-tool.cmd"), "@exit /b 9\r\n").unwrap();
        let mut cfg = PtyConfig::new(vec!["agora-conpty-tool.cmd".into()]);
        cfg.env = vec![("PATH".into(), tools.display().to_string())];
        // `cmd.exe` skips its current folder only when this is set, as it may be in the environment the tests run in.
        cfg.env_remove = vec!["NoDefaultCurrentDirectoryInExePath".into()];
        cfg.cwd = Some(project.clone());
        assert_eq!(spawn(&cfg).unwrap().wait().unwrap().code, Some(7));
        // Found nowhere on PATH: not started from the agent's folder either.
        let mut cfg = PtyConfig::new(vec!["agora-conpty-tool.cmd".into()]);
        cfg.env = vec![("PATH".into(), dir.join("empty").display().to_string())];
        cfg.cwd = Some(project);
        assert_eq!(
            spawn(&cfg).err().map(|e| e.kind()),
            Some(io::ErrorKind::NotFound)
        );
        // A bare name with no extension, installed as a `.cmd` shim (`npx`): `CreateProcess` alone would add only `.exe`. It runs the
        // shim on PATH, not one planted in the agent's folder, and its argument is quoted for `cmd.exe`.
        let project = dir.join("project");
        std::fs::write(tools.join("agora-conpty-shim.cmd"), "@exit /b 4\r\n").unwrap();
        std::fs::write(project.join("agora-conpty-shim.cmd"), "@exit /b 9\r\n").unwrap();
        let mut cfg = PtyConfig::new(vec![
            "agora-conpty-shim".into(),
            "a\"&type nul>shim-injected.txt&\"b".into(),
        ]);
        cfg.env = vec![("PATH".into(), tools.display().to_string())];
        cfg.env_remove = vec!["NoDefaultCurrentDirectoryInExePath".into()];
        cfg.cwd = Some(project.clone());
        assert_eq!(spawn(&cfg).unwrap().wait().unwrap().code, Some(4));
        assert!(!project.join("shim-injected.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_program_in_a_console_prints_and_its_exit_code_comes_back() {
        let mut p = cmd(&["/c", "echo agora-conpty-ok & exit 7"]);
        let seen = read_until(&*p, "agora-conpty-ok");
        assert!(
            seen.contains("agora-conpty-ok"),
            "{seen:?} exited={:?}",
            p.try_wait()
        );
        let status = p.wait().unwrap();
        assert_eq!(status.code, Some(7));
        // The output channel ends once the process is over.
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            match p.output().recv_timeout(Duration::from_millis(100)) {
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                _ => assert!(Instant::now() < end, "the output never ended"),
            }
        }
    }

    /// W3 (t-582 review): a bare program name is started from where the child's own `PATH` finds it, as `program_path` finds it,
    /// not from the caller's `PATH` (`CreateProcessW`'s own search; a holder keeps the `PATH` it started with). Before, a program only on
    /// the child's `PATH` was not found at all.
    #[test]
    fn a_bare_name_is_found_on_the_childs_own_path() {
        let dir = std::env::temp_dir().join(format!("agora-w3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let name = format!("agoracmd{}", std::process::id());
        let system =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        std::fs::copy(system.join("cmd.exe"), dir.join(format!("{name}.exe"))).unwrap();
        let path = std::env::join_paths([&dir, &system]).unwrap();
        let mut config = PtyConfig::new(vec![
            name.clone(),
            "/c".into(),
            "echo found-on-child-path".into(),
        ]);
        config.env = vec![("PATH".into(), path.to_string_lossy().into_owned())];
        let seen = spawn(&config).map(|p| {
            let seen = read_until(&*p, "found-on-child-path");
            drop(p);
            seen
        });
        // The copy may still be held for a moment by the process that just ended.
        std::thread::sleep(Duration::from_millis(300));
        let _ = std::fs::remove_dir_all(&dir);
        let seen = seen.expect("the program on the child's PATH was not started");
        assert!(seen.contains("found-on-child-path"), "{seen:?}");
    }

    /// How many processes are in `job` now.
    fn in_job(job: &Handle) -> u32 {
        use windows_sys::Win32::System::JobObjects::{
            JobObjectBasicAccountingInformation, QueryInformationJobObject,
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        };
        // SAFETY: an all-zero accounting structure is a valid out-buffer.
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a live job handle and the structure its class names, with its size.
        let ok = unsafe {
            QueryInformationJobObject(
                job.0,
                JobObjectBasicAccountingInformation,
                (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                null_mut(),
            )
        };
        assert!(ok != 0, "{}", last_error());
        info.ActiveProcesses
    }

    /// W4 (t-582 review): a kill after the agent's own process exited still ends what it left in its job. Before, `kill` returned at
    /// once when the root had exited, and the rest ran on until the job's handle was closed.
    #[test]
    fn a_kill_ends_what_an_exited_process_left_in_its_job() {
        let config = PtyConfig::new(
            ["cmd.exe", "/c", "start /b ping -n 30 127.0.0.1 > nul"]
                .map(String::from)
                .to_vec(),
        );
        let (inner, _out) = start_terminal(&config, false).expect("start");
        let job = inner.job.as_ref().expect("a job");
        let end = Instant::now() + Duration::from_secs(10);
        while !inner.exited() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(inner.exited(), "cmd did not exit");
        assert!(in_job(job) >= 1, "the ping it started is not in the job");
        inner.kill().unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while in_job(job) > 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        let left = in_job(job);
        // Whatever this test left is ended with the job when `inner` is dropped.
        assert_eq!(left, 0, "the kill left {left} process(es) in the job");
    }

    /// W2 (t-582 review): a terminal's process is in its job before it runs, so what it starts at once is in the job too (its limits,
    /// and a kill that ends the whole job). Before, it ran first and joined the job after: a grandchild started in that moment stayed
    /// outside. The test widens that moment to 1.5 s.
    #[test]
    fn what_a_terminals_process_starts_at_once_is_in_its_job() {
        JOB_DELAY.with(|d| d.set(Duration::from_millis(1500)));
        let config = PtyConfig::new(
            [
                "cmd.exe",
                "/c",
                "start /b ping -n 30 127.0.0.1 > nul & ping -n 30 127.0.0.1 > nul",
            ]
            .map(String::from)
            .to_vec(),
        );
        let started = start_terminal(&config, false);
        JOB_DELAY.with(|d| d.set(Duration::ZERO));
        let (inner, _out) = started.expect("start");
        let job = inner.job.as_ref().expect("a job");
        // `cmd` starts both pings as soon as it runs; each runs for half a minute.
        let end = Instant::now() + Duration::from_secs(20);
        while in_job(job) < 3 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        let active = in_job(job);
        let _ = inner.kill();
        // `cmd` and its two pings (the pseudo-console's host is not in the job).
        assert!(active >= 3, "only {active} of the processes are in the job");
    }

    /// W1 (t-582 review): a resize after the console was closed (the agent ended, or the holder hung it up) never reaches the closed
    /// console, whose handle was freed: it says the terminal is gone. Before, it called `ResizePseudoConsole` on the freed handle.
    #[test]
    fn a_resize_after_the_console_closed_never_uses_it() {
        let (inner, _out) =
            start_terminal(&PtyConfig::new(vec!["cmd.exe".into()]), false).expect("start");
        inner.resize(100, 30).expect("a live console resizes");
        inner.close_console();
        // Closing twice, from the exit watcher and a hang-up, closes it once.
        inner.close_console();
        for _ in 0..50 {
            let e = inner
                .resize(90, 20)
                .expect_err("a closed console was resized");
            assert_eq!(e.kind(), io::ErrorKind::BrokenPipe);
        }
        let _ = inner.kill();
    }

    #[test]
    fn input_reaches_the_program_and_resize_and_kill_work() {
        let mut p = cmd(&[]);
        p.write_input(b"echo typed-%OS%-line\r\n").unwrap();
        let seen = read_until(&*p, "typed-Windows_NT-line");
        assert!(
            seen.contains("typed-Windows_NT-line"),
            "{seen:?} exited={:?}",
            p.try_wait()
        );
        p.resize(100, 30).unwrap();
        assert!(p.try_wait().unwrap().is_none());
        let control = p.control().unwrap();
        control.kill().unwrap();
        assert!(p.wait().unwrap().code.is_some());
        assert!(p.try_wait().unwrap().is_some());
    }

    /// ADR-0094 Amendment A on a real pseudoconsole: a program typed into the shell is in front (for the `Pty` and its control alike),
    /// and the shell is again once it ends.
    #[test]
    fn a_program_typed_into_the_shell_is_in_front_until_it_ends() {
        fn front_is(p: &dyn Pty, want: &dyn Fn(u32, &str) -> bool) -> bool {
            let end = Instant::now() + Duration::from_secs(20);
            while Instant::now() < end {
                // Drained, so the console never waits on a full pipe.
                while p.output().try_recv().is_ok() {}
                let a = p.foreground_pid().unwrap();
                let b = p.control().unwrap().foreground_pid().unwrap();
                let name = crate::winproc::name(a).unwrap_or_default();
                if a == b && want(a, &name) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            false
        }
        let mut p = cmd(&[]);
        let shell = p.pid();
        assert!(front_is(&*p, &|pid, _| pid == shell), "the shell first");
        // About 4 s, long enough to be seen and short enough to end on its own.
        p.write_input(b"ping -n 5 127.0.0.1\r").unwrap();
        assert!(
            front_is(&*p, &|pid, name| pid != shell
                && name.eq_ignore_ascii_case("ping")),
            "ping in front"
        );
        assert!(front_is(&*p, &|pid, _| pid == shell), "the shell again");
        p.kill().unwrap();
        p.wait().unwrap();
    }

    #[test]
    fn an_exit_code_of_259_is_an_exit_not_still_running() {
        // 259 is what `GetExitCodeProcess` also answers for a live process (`STILL_ACTIVE`).
        let mut p = cmd(&["/c", "exit 259"]);
        assert_eq!(p.wait().unwrap().code, Some(259));
        assert_eq!(p.try_wait().unwrap().and_then(|s| s.code), Some(259));
    }

    #[test]
    fn a_working_folder_whose_name_is_not_valid_unicode_is_used_as_is() {
        use std::os::windows::ffi::OsStringExt;
        let mut name: Vec<u16> = format!("agora-conpty-{}-", std::process::id())
            .encode_utf16()
            .collect();
        name.push(0xD800);
        let dir = std::env::temp_dir().join(OsString::from_wide(&name));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("marker.txt"), "x").unwrap();
        let mut cfg = PtyConfig::new(vec![
            "cmd.exe".into(),
            "/c".into(),
            "if exist marker.txt (exit 3) else (exit 4)".into(),
        ]);
        cfg.cwd = Some(dir.clone());
        let mut p = spawn(&cfg).unwrap();
        assert_eq!(p.wait().unwrap().code, Some(3));
        drop(p);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn killing_a_terminal_ends_the_programs_it_started_too() {
        let mut p = cmd(&["/c", "ping -n 60 127.0.0.1 >nul"]);
        std::thread::sleep(Duration::from_millis(1500));
        let started = Instant::now();
        p.kill().unwrap();
        p.wait().unwrap();
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// Whether the process with this id is still running (one that cannot be opened has ended).
    fn running(pid: u32) -> bool {
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
        // SAFETY: plain call; the handle is closed by `Handle`.
        let h = Handle(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) });
        // SAFETY: a live handle, checked for null.
        !h.0.is_null() && unsafe { WaitForSingleObject(h.0, 0) } != WAIT_OBJECT_0
    }

    /// t-6743, docs/design/resource-limits.md (the Store limit): a program Store PowerShell starts and detaches
    /// (`Start-Process -WindowStyle Hidden`) is in no job, so ending the terminal's job left it running. Killing the terminal now
    /// ends what hangs under its process tree, in a job of ours or not. Skipped where PowerShell is not installed from the Store.
    #[test]
    fn killing_a_terminal_ends_a_detached_child_of_store_powershell_too() {
        let alias = std::env::var_os("LOCALAPPDATA")
            .map(|d| std::path::PathBuf::from(d).join(r"Microsoft\WindowsApps\pwsh.exe"))
            .filter(|p| p.exists());
        let Some(alias) = alias else {
            eprintln!("skipped: PowerShell is not installed from the Microsoft Store here");
            return;
        };
        let alias = alias.to_string_lossy().into_owned();
        if alias.contains(' ') {
            eprintln!("skipped: the alias path has a space, which this test does not quote");
            return;
        }
        let mut p = cmd(&[
            "/d",
            "/c",
            &alias,
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Process",
            "ping.exe",
            "-ArgumentList",
            "'-n','977','127.0.0.1'",
            "-WindowStyle",
            "Hidden;",
            "Start-Sleep",
            "120",
        ]);
        // The detached ping hangs under the tree by its parent link: wait for it to appear.
        let mut pings = Vec::new();
        let end = Instant::now() + Duration::from_secs(30);
        while pings.is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(500));
            let mut next = vec![p.pid()];
            while let Some(parent) = next.pop() {
                for c in crate::winproc::children(parent).unwrap_or_default() {
                    next.push(c);
                    if crate::process_name(c).is_ok_and(|n| n.eq_ignore_ascii_case("ping")) {
                        pings.push(c);
                    }
                }
            }
        }
        assert!(!pings.is_empty(), "the detached ping did not start");
        p.kill().unwrap();
        p.wait().unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while pings.iter().any(|pid| running(*pid)) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
        }
        let left: Vec<u32> = pings.iter().copied().filter(|pid| running(*pid)).collect();
        // Whatever the verdict, no ping of this test stays behind.
        for pid in &left {
            use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE};
            // SAFETY: plain calls; the handle is closed by `Handle`.
            let h = Handle(unsafe { OpenProcess(PROCESS_TERMINATE, 0, *pid) });
            if !h.0.is_null() {
                // SAFETY: a live handle.
                unsafe { TerminateProcess(h.0, 1) };
            }
        }
        assert!(
            left.is_empty(),
            "the detached ping outlived the terminal: {left:?}"
        );
    }
}

/// M2.6: the holder's terminal in the shape the holder uses on every system (`agora hold`): no reading until a reader starts, a reader
/// whose end leaves nothing in flight, `drain` for an ended agent, the signals, and the passable pipe ends.
/// For the held-terminal tests: `argv` with this process's environment, which a held agent gets only when given (the node gives an
/// agent its whole environment).
#[cfg(test)]
pub(crate) fn held_config(argv: Vec<String>) -> PtyConfig {
    let mut c = PtyConfig::new(argv);
    c.env = std::env::vars().collect();
    c
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod held_tests {
    use super::*;
    use crate::held::{HeldBuffer, HeldSignal};
    use std::time::{Duration, Instant};

    fn config(argv: &[&str]) -> PtyConfig {
        held_config(argv.iter().map(|a| (*a).to_string()).collect())
    }

    /// Waits up to 20 s for the agent's end.
    fn ended(term: &mut HeldTerminal) -> Option<ExitStatus> {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if let Some(s) = term.try_wait().unwrap() {
                return Some(s);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }

    #[test]
    fn a_reader_keeps_the_output_and_its_end_leaves_nothing_in_flight() {
        let term = HeldTerminal::start(&config(&["cmd.exe"])).unwrap();
        let mut seen = String::new();
        let end = Instant::now() + Duration::from_secs(20);
        let mut typed = false;
        while Instant::now() < end && !seen.contains("one-Windows_NT") {
            let reader = term.start_reader().unwrap();
            if !typed {
                term.write_input(b"echo one-%OS%\r\n").unwrap();
                typed = true;
            }
            std::thread::sleep(Duration::from_millis(100));
            let c = reader.end();
            assert!(!c.ended, "a cancelled read is not the terminal's end");
            seen.push_str(&String::from_utf8_lossy(&c.buffer.into_vec()));
        }
        assert!(seen.contains("one-Windows_NT"), "{seen:?}");
    }

    /// The holder's own environment (a stale snapshot of whoever started it) never reaches an agent: only what the node sent, and a
    /// default `TERM`.
    #[test]
    fn a_held_agent_gets_exactly_the_environment_given() {
        std::env::set_var("AGORA_HELD_TERMINAL_LEAK", "from-the-holder");
        let mut c = PtyConfig::new(
            [
                "cmd.exe",
                "/d",
                "/c",
                "echo [%FOO%][%AGORA_HELD_TERMINAL_LEAK%][%TERM%]",
            ]
            .iter()
            .map(|a| (*a).to_string())
            .collect(),
        );
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        c.env = vec![
            ("SystemRoot".into(), root.clone()),
            ("PATH".into(), format!(r"{root}\System32")),
            ("FOO".into(), "bar".into()),
        ];
        let mut term = HeldTerminal::start(&c).unwrap();
        let reader = term.start_reader().unwrap();
        assert!(ended(&mut term).is_some());
        let end = Instant::now() + Duration::from_secs(20);
        while !reader.ended() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        let text = String::from_utf8_lossy(&reader.end().buffer.into_vec()).into_owned();
        assert!(
            text.contains("[bar][%AGORA_HELD_TERMINAL_LEAK%][xterm-256color]"),
            "{text:?}"
        );
    }

    #[test]
    fn a_reader_sees_the_end_of_an_agent_that_ends() {
        let mut term = HeldTerminal::start(&config(&["cmd.exe", "/c", "echo last-%OS%"])).unwrap();
        let reader = term.start_reader().unwrap();
        assert!(ended(&mut term).is_some());
        let end = Instant::now() + Duration::from_secs(20);
        while !reader.ended() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(reader.ended());
        assert!(reader.buffered() > 0);
        let c = reader.end();
        assert!(c.ended);
        let text = String::from_utf8_lossy(&c.buffer.into_vec()).into_owned();
        assert!(text.contains("last-Windows_NT"), "{text:?}");
    }

    /// t-6640 (the 16-thread flake): a thread that starts children with `std::process::Command`, which inherits every inheritable
    /// handle, while another thread makes pseudo-consoles. Five `ping`s a second, each living about 2 s: enough that a start meets one
    /// now and then, few enough that the machine keeps up (a 5 ms rate with 5 s pings, a thousand live processes, starved a test of
    /// its own wait on WHITE; ten a second still slowed another module's kill-and-wait test past its 10 s now and then).
    ///
    /// One at a time: five tests use it, and their pings together slowed other tests' process walks past their waits.
    struct Noise {
        _one_at_a_time: std::sync::MutexGuard<'static, ()>,
        stop: Arc<AtomicBool>,
        kept: Arc<Mutex<Vec<std::process::Child>>>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Noise {
        fn start() -> Self {
            static ONE: Mutex<()> = Mutex::new(());
            let one = ONE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let stop = Arc::new(AtomicBool::new(false));
            let kept: Arc<Mutex<Vec<std::process::Child>>> = Arc::new(Mutex::new(Vec::new()));
            let (halt, mine) = (Arc::clone(&stop), Arc::clone(&kept));
            let thread = std::thread::spawn(move || {
                while !halt.load(Ordering::Acquire) {
                    if let Ok(c) = std::process::Command::new("ping")
                        .args(["-n", "3", "127.0.0.1"])
                        .stdout(std::process::Stdio::null())
                        .spawn()
                    {
                        let mut live = mine.lock().unwrap();
                        // A ping that has ended is let go of now: its handle would else stay open (and its entry in the process list
                        // with it) for the whole test.
                        live.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
                        live.push(c);
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            });
            Self {
                _one_at_a_time: one,
                stop,
                kept,
                thread: Some(thread),
            }
        }
    }

    impl Drop for Noise {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
            for mut c in self.kept.lock().unwrap().drain(..) {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }

    /// t-6640: each terminal's end must be seen at once, though a child another thread starts at the moment the console is made can hold
    /// a copy of its pipe (then the pipe closes only when that child ends: a `ping` lives about 2 s here).
    #[test]
    fn a_terminals_end_is_seen_at_once_though_another_thread_starts_children() {
        let _noise = Noise::start();
        let mut slowest = Duration::ZERO;
        for _ in 0..30 {
            let mut term = HeldTerminal::start(&config(&["cmd.exe", "/c", "exit"])).unwrap();
            let reader = term.start_reader().unwrap();
            assert!(ended(&mut term).is_some());
            let began = Instant::now();
            while !reader.ended() && began.elapsed() < Duration::from_secs(15) {
                std::thread::sleep(Duration::from_millis(5));
            }
            slowest = slowest.max(began.elapsed());
            let _ = reader.end();
        }
        assert!(
            slowest < Duration::from_secs(2),
            "a terminal's end was seen only after {slowest:?}"
        );
    }

    /// t-6640: the end that comes without the pipe closing must not cost the agent's last bytes: 300 numbered lines, then the exit; every
    /// round the last line has to be there. `noise` starts children meanwhile, as above.
    fn tails_are_whole(noise: bool, rounds: usize) {
        let _noise = noise.then(Noise::start);
        let mut slowest = Duration::ZERO;
        for round in 0..rounds {
            let mut term = HeldTerminal::start(&config(&[
                "cmd.exe",
                "/c",
                "for /l %i in (1,1,300) do @echo tail-%i",
            ]))
            .unwrap();
            let reader = term.start_reader().unwrap();
            assert!(ended(&mut term).is_some());
            let began = Instant::now();
            while !reader.ended() && began.elapsed() < Duration::from_secs(15) {
                std::thread::sleep(Duration::from_millis(5));
            }
            slowest = slowest.max(began.elapsed());
            let got = reader.end();
            assert!(got.ended, "round {round}: no end seen");
            let text = String::from_utf8_lossy(&got.buffer.into_vec()).into_owned();
            assert!(
                text.contains("tail-300"),
                "round {round}: the last line is missing: {text:?}"
            );
        }
        assert!(
            slowest < Duration::from_secs(2),
            "an end was seen only after {slowest:?}"
        );
    }

    /// Rounds of the tail tests: 50, as a loaded CI runner keeps up with; `AGORA_TAIL_ROUNDS=200` for the long run by hand.
    fn tail_rounds() -> usize {
        std::env::var("AGORA_TAIL_ROUNDS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(50)
    }

    #[test]
    fn a_terminals_last_line_is_read_in_every_round() {
        tails_are_whole(false, tail_rounds());
    }

    #[test]
    fn a_terminals_last_line_is_read_in_every_round_though_children_start() {
        tails_are_whole(true, tail_rounds());
    }

    /// t-6640: the reader of a terminal started with [`spawn`] (not held) ends its channel the same way, and has the last line too.
    #[test]
    fn a_spawned_terminals_end_and_last_line_come_though_another_thread_starts_children() {
        let _noise = Noise::start();
        for round in 0..30 {
            let mut pty = spawn(&config(&[
                "cmd.exe",
                "/c",
                "for /l %i in (1,1,300) do @echo tail-%i",
            ]))
            .unwrap();
            // From the process's end, as the held tests do: how long it took to start and run is the machine's load, not this rule's.
            pty.wait().unwrap();
            let over = Instant::now();
            let mut text = Vec::new();
            loop {
                match pty.output().recv_timeout(Duration::from_secs(15)) {
                    Ok(bytes) => text.extend(bytes),
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        panic!("round {round}: no end after 15 s")
                    }
                }
            }
            assert!(
                over.elapsed() < Duration::from_secs(2),
                "round {round}: the end was seen only after {:?}",
                over.elapsed()
            );
            let text = String::from_utf8_lossy(&text).into_owned();
            assert!(
                text.contains("tail-300"),
                "round {round}: the last line is missing: {text:?}"
            );
        }
    }

    /// t-6965: a consumer that stops reading while the agent ends. The agent writes more than the output queue and the pipe hold,
    /// nothing is read for a while (the reader thread blocks on the full queue, conhost on the full pipe), then reading goes on: the
    /// agent ends, the end is seen and the last line is there. On Windows before 11 24H2 `ClosePseudoConsole` can wait for an undrained
    /// pipe; this is the test to run there (a by-hand CI run on the `windows-2022` image).
    #[test]
    fn a_terminal_ends_whole_though_its_reader_stalls_while_it_ends() {
        let lines = std::env::var("AGORA_STALL_LINES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30_000u32);
        for stall_ms in [500u64, 3000] {
            let mut pty = spawn(&config(&[
                "cmd.exe",
                "/c",
                &format!("for /l %i in (1,1,{lines}) do @echo stall-line-%i"),
            ]))
            .unwrap();
            // Nothing read: the agent may end meanwhile or wait on the full pipe; both are fine.
            std::thread::sleep(Duration::from_millis(stall_ms));
            let resumed = Instant::now();
            let mut text = Vec::new();
            loop {
                match pty.output().recv_timeout(Duration::from_secs(30)) {
                    Ok(bytes) => text.extend(bytes),
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        let _ = pty.kill();
                        panic!("stall {stall_ms} ms: no end 30 s after reading went on")
                    }
                }
            }
            let to_end = resumed.elapsed();
            let exited = pty.try_wait().unwrap();
            let text = String::from_utf8_lossy(&text).into_owned();
            assert!(
                exited.is_some(),
                "stall {stall_ms} ms: the output ended but the agent runs on"
            );
            assert!(
                text.contains(&format!("stall-line-{lines}")),
                "stall {stall_ms} ms: the last line is missing ({} bytes read, end {to_end:?} after reading went on)",
                text.len()
            );
            eprintln!(
                "stall {stall_ms} ms: {} bytes, end {to_end:?} after reading went on",
                text.len()
            );
        }
    }

    /// t-6640: `drain` (the holder with no reader running) takes the same end.
    #[test]
    fn drain_sees_the_end_though_another_thread_starts_children() {
        let _noise = Noise::start();
        for round in 0..30 {
            let mut term = HeldTerminal::start(&config(&[
                "cmd.exe",
                "/c",
                "for /l %i in (1,1,300) do @echo tail-%i",
            ]))
            .unwrap();
            assert!(ended(&mut term).is_some());
            let mut buf = HeldBuffer::default();
            let began = Instant::now();
            while !term.drain(&mut buf).unwrap() && began.elapsed() < Duration::from_secs(15) {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(
                began.elapsed() < Duration::from_secs(2),
                "round {round}: the end was seen only after {:?}",
                began.elapsed()
            );
            let text = String::from_utf8_lossy(&buf.into_vec()).into_owned();
            assert!(
                text.contains("tail-300"),
                "round {round}: the last line is missing: {text:?}"
            );
        }
    }

    #[test]
    fn drain_takes_what_an_ended_agent_left_without_blocking() {
        let mut term = HeldTerminal::start(&config(&["cmd.exe", "/c", "echo left-%OS%"])).unwrap();
        assert_eq!(ended(&mut term).map(|s| s.code), Some(Some(0)));
        let mut buf = HeldBuffer::default();
        let end = Instant::now() + Duration::from_secs(20);
        let mut eof = false;
        while !eof && Instant::now() < end {
            let before = Instant::now();
            eof = term.drain(&mut buf).unwrap();
            assert!(before.elapsed() < Duration::from_secs(2), "drain blocked");
            if !eof {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        assert!(eof, "the end of the terminal was not seen");
        let text = String::from_utf8_lossy(&buf.into_vec()).into_owned();
        assert!(text.contains("left-Windows_NT"), "{text:?}");
    }

    #[test]
    fn drain_of_a_running_quiet_agent_returns_at_once() {
        let mut term = HeldTerminal::start(&config(&["ping", "-n", "30", "127.0.0.1"])).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let mut buf = HeldBuffer::default();
        let before = Instant::now();
        assert!(!term.drain(&mut buf).unwrap());
        assert!(before.elapsed() < Duration::from_secs(1));
        term.kill_and_reap();
        assert!(term.try_wait().unwrap().is_some());
    }

    /// A detached start (`CREATE_NEW_PROCESS_GROUP`) turns Ctrl-C off for the starter and what it starts; `Interrupt` must reach the
    /// agent anyway. The test turns it off for its own process first, as such a start would have.
    #[test]
    fn interrupt_reaches_the_agent_even_from_a_starter_that_ignores_ctrl_c() {
        // Under the starts' lock, so a terminal another test starts meanwhile is never created between its own turning Ctrl-C on and
        // its creation (t-5962). This test's own start below turns it on again, as every start does.
        {
            let _flag = ctrl_c_flag();
            // SAFETY: plain call; ignore Ctrl-C in this process, as a process in a new process group does.
            unsafe { SetConsoleCtrlHandler(None, 1) };
        }
        let mut term = HeldTerminal::start(&config(&["cmd.exe"])).unwrap();
        // Reads with a holder's reader, ended and started again, until `needle` was read or 20 s passed.
        let read_until = |seen: &mut String, needle: &str| {
            let end = Instant::now() + Duration::from_secs(20);
            while Instant::now() < end && !seen.contains(needle) {
                let reader = term.start_reader().unwrap();
                std::thread::sleep(Duration::from_millis(100));
                seen.push_str(&String::from_utf8_lossy(&reader.end().buffer.into_vec()));
            }
        };
        let mut seen = String::new();
        read_until(&mut seen, ">");
        term.write_input(b"ping -t 127.0.0.1\r\n").unwrap();
        read_until(&mut seen, "Reply from");
        assert!(seen.contains("Reply from"), "ping did not start: {seen:?}");
        term.signal(HeldSignal::Interrupt).unwrap();
        read_until(&mut seen, "Control-C");
        assert!(seen.contains("Control-C"), "{seen:?}");
        let end = Instant::now() + Duration::from_secs(10);
        while !crate::process_children(term.pid())
            .unwrap_or_default()
            .is_empty()
            && Instant::now() < end
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(crate::process_children(term.pid())
            .unwrap_or_default()
            .is_empty());
        term.kill_and_reap();
    }

    #[test]
    fn each_signal_ends_the_program_and_none_reaches_an_ended_one() {
        for signal in [
            HeldSignal::Interrupt,
            HeldSignal::Terminate,
            HeldSignal::Kill,
        ] {
            let mut term = HeldTerminal::start(&config(&["ping", "-t", "127.0.0.1"])).unwrap();
            // The pseudo-console takes a moment before Ctrl-C reaches the program in it.
            let reader = term.start_reader().unwrap();
            let wait = Instant::now() + Duration::from_secs(10);
            while reader.buffered() == 0 && Instant::now() < wait {
                std::thread::sleep(Duration::from_millis(20));
            }
            term.signal(signal).unwrap();
            assert!(ended(&mut term).is_some(), "{signal:?} did not end it");
            drop(reader);
            // Ended: a signal is nothing now.
            term.signal(HeldSignal::Kill).unwrap();
        }
    }

    #[test]
    fn the_passable_ends_read_the_terminal_as_a_file() {
        use std::io::Read;
        let mut term = HeldTerminal::start(&config(&["cmd.exe", "/c", "echo file-%OS%"])).unwrap();
        let mut file = term.handle().unwrap().into_file().unwrap();
        assert!(ended(&mut term).is_some());
        let mut text = Vec::new();
        file.read_to_end(&mut text).unwrap();
        assert!(String::from_utf8_lossy(&text).contains("file-Windows_NT"));
    }
}

/// M2.6: a held terminal handed to the node inside a frame: the reference, its import, and the duplicates closed again when the frame
/// never went out. The "node" is this test process (opened and checked by its start time like any peer).
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod reference_tests {
    use super::*;
    use std::io::Read;
    use std::time::{Duration, Instant};

    fn me() -> crate::ProcessWatch {
        let pid = std::process::id();
        crate::ProcessWatch::open(pid, crate::process_start_time(pid).unwrap()).unwrap()
    }

    fn values(reference: &[u8]) -> [HANDLE; 2] {
        let at = |i: usize| {
            let mut raw = [0u8; 8];
            raw.copy_from_slice(&reference[i..i + 8]);
            u64::from_be_bytes(raw) as usize as HANDLE
        };
        [at(1), at(9)]
    }

    /// Whether `value` (a handle of this process) still names the same object as `original`.
    fn same_object(value: HANDLE, original: HANDLE) -> bool {
        // SAFETY: CompareObjectHandles only compares; a closed or reused value gives FALSE for "not the same".
        unsafe { windows_sys::Win32::Foundation::CompareObjectHandles(value, original) != 0 }
    }

    #[test]
    fn a_reference_imports_as_the_same_terminal() {
        let peer = me();
        let mut term = HeldTerminal::start(&held_config(vec![
            "cmd.exe".into(),
            "/c".into(),
            "echo ref-%OS%".into(),
        ]))
        .unwrap();
        let handle = term.handle().unwrap();
        let export = handle.export_to(&peer).unwrap();
        assert_eq!(export.bytes().len(), TERMINAL_REF_LEN);
        assert!(export.bytes().len() <= crate::TERMINAL_REF_MAX);
        let imported = TerminalHandle::import(export.bytes()).unwrap();
        export.delivered();
        let mut file = imported.into_file().unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while term.try_wait().unwrap().is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut text = Vec::new();
        file.read_to_end(&mut text).unwrap();
        assert!(String::from_utf8_lossy(&text).contains("ref-Windows_NT"));
    }

    #[test]
    fn an_export_that_was_not_delivered_closes_its_duplicates_in_the_node() {
        let peer = me();
        let term = HeldTerminal::start(&held_config(vec!["cmd.exe".into()])).unwrap();
        let handle = term.handle().unwrap();
        let export = handle.export_to(&peer).unwrap();
        let [input, output] = values(export.bytes());
        assert!(same_object(input, handle.input_raw()));
        assert!(same_object(output, handle.output_raw()));
        // The frame never went out (a send failed, the link dropped): nothing is left in the node.
        drop(export);
        assert!(!same_object(input, handle.input_raw()));
        assert!(!same_object(output, handle.output_raw()));
    }

    #[test]
    fn a_delivered_export_leaves_the_duplicates_to_the_node() {
        let peer = me();
        let term = HeldTerminal::start(&held_config(vec!["cmd.exe".into()])).unwrap();
        let handle = term.handle().unwrap();
        let export = handle.export_to(&peer).unwrap();
        let bytes = export.bytes().to_vec();
        export.delivered();
        let [input, output] = values(&bytes);
        assert!(same_object(input, handle.input_raw()));
        assert!(same_object(output, handle.output_raw()));
        // The node owns them: importing and dropping is how it closes them.
        drop(TerminalHandle::import(&bytes).unwrap());
        assert!(!same_object(input, handle.input_raw()));
    }

    /// A node whose link only dropped still reads its copy of the terminal; the terminal it gets again on attaching is the same pipe.
    /// Importing it must not wait behind that pending read (it did, until the agent next wrote: GetNamedPipeInfo waits for it).
    #[test]
    fn an_import_does_not_wait_behind_a_read_pending_on_the_same_pipe() {
        let peer = me();
        let term = HeldTerminal::start(&held_config(vec!["cmd.exe".into()])).unwrap();
        let mut reading = term.handle().unwrap().into_file().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while reading.read(&mut buf).is_ok_and(|n| n > 0) {}
        });
        // cmd.exe has written its prompt and waits for input: the read above is pending, and stays so.
        std::thread::sleep(Duration::from_millis(1500));
        let handle = term.handle().unwrap();
        let export = handle.export_to(&peer).unwrap();
        let bytes = export.bytes().to_vec();
        export.delivered();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(TerminalHandle::import(&bytes).map(drop).is_ok());
        });
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(3)).ok(),
            Some(true),
            "the import waited behind the pending read"
        );
    }

    #[test]
    fn a_bad_reference_is_refused_and_closes_nothing() {
        let file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        let file_value = {
            use std::os::windows::io::AsRawHandle;
            file.as_raw_handle() as usize as u64
        };
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let socket_value = {
            use std::os::windows::io::AsRawSocket;
            socket.as_raw_socket()
        };
        let term = HeldTerminal::start(&held_config(vec!["cmd.exe".into()])).unwrap();
        let handle = term.handle().unwrap();
        let pipe_value = handle.output_raw() as usize as u64;
        let reference = |version: u8, a: u64, b: u64| {
            let mut r = vec![version];
            r.extend_from_slice(&a.to_be_bytes());
            r.extend_from_slice(&b.to_be_bytes());
            r
        };
        let refused = |r: &[u8]| {
            assert_eq!(
                TerminalHandle::import(r).err().map(|e| e.kind()),
                Some(io::ErrorKind::InvalidData),
                "{r:?}"
            )
        };
        refused(&[]);
        refused(&reference(1, pipe_value, pipe_value)[..16]);
        refused(&[reference(1, pipe_value, pipe_value), vec![0]].concat());
        refused(&reference(
            2,
            pipe_value,
            handle.input_raw() as usize as u64,
        ));
        refused(&reference(1, 0, pipe_value));
        refused(&reference(1, u64::MAX, pipe_value));
        // The same handle twice, and a handle that is no pipe (a file this test holds open).
        refused(&reference(1, pipe_value, pipe_value));
        refused(&reference(1, file_value, pipe_value));
        // A socket, which GetFileType also calls a pipe, and the two ends the wrong way round.
        refused(&reference(
            1,
            handle.input_raw() as usize as u64,
            socket_value,
        ));
        refused(&reference(
            1,
            pipe_value,
            handle.input_raw() as usize as u64,
        ));
        // Nothing of a refused reference was closed: the file, the socket and the pipe end still work.
        assert!(file.metadata().is_ok());
        assert!(socket.local_addr().is_ok());
        // SAFETY: only reads the type of a handle this test owns.
        assert_eq!(unsafe { GetFileType(handle.output_raw()) }, FILE_TYPE_PIPE);
    }
}

/// M2.6: a held agent's terminal in the node, over the pipe ends a holder handed over; its resize, kill and end go to the holder (here
/// a recording [`crate::HeldControl`]).
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod held_pty_tests {
    use super::*;
    use crate::held::HeldSignal;
    use std::time::{Duration, Instant};

    #[derive(Default)]
    struct Recorder {
        resized: Mutex<Vec<(u16, u16)>>,
        signals: Mutex<Vec<HeldSignal>>,
        ended: Mutex<Option<ExitStatus>>,
    }

    impl crate::HeldControl for Recorder {
        fn signal(&self, signal: HeldSignal) -> io::Result<()> {
            self.signals.lock().unwrap().push(signal);
            Ok(())
        }
        fn exit_status(&self) -> io::Result<Option<ExitStatus>> {
            Ok(*self.ended.lock().unwrap())
        }
        fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
            self.resized.lock().unwrap().push((cols, rows));
            Ok(())
        }
    }

    fn read_until(pty: &dyn Pty, needle: &str) -> String {
        let mut seen = String::new();
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end && !seen.contains(needle) {
            if let Ok(chunk) = pty.output().recv_timeout(Duration::from_millis(100)) {
                seen.push_str(&String::from_utf8_lossy(&chunk));
            }
        }
        seen
    }

    #[test]
    fn the_node_reads_and_types_through_its_copy_and_asks_the_holder_for_the_rest() {
        let mut term = HeldTerminal::start(&held_config(vec!["cmd.exe".into()])).unwrap();
        let recorder = Arc::new(Recorder::default());
        let mut pty = held_pty(term.handle().unwrap(), term.pid(), recorder.clone()).unwrap();
        pty.write_input(b"echo pty-%OS%\r\n").unwrap();
        let seen = read_until(pty.as_ref(), "pty-Windows_NT");
        assert!(seen.contains("pty-Windows_NT"), "{seen:?}");
        assert_eq!(pty.pid(), term.pid());
        // The pseudo-console stays in the holder: a resize and a kill are asked of it.
        pty.resize(120, 40).unwrap();
        pty.control().unwrap().resize(100, 30).unwrap();
        assert_eq!(
            *recorder.resized.lock().unwrap(),
            vec![(120, 40), (100, 30)]
        );
        pty.kill().unwrap();
        assert_eq!(*recorder.signals.lock().unwrap(), vec![HeldSignal::Kill]);
        // Its end comes from the holder too.
        assert!(pty.try_wait().unwrap().is_none());
        *recorder.ended.lock().unwrap() = Some(ExitStatus {
            code: Some(0),
            signal: None,
        });
        assert_eq!(pty.try_wait().unwrap().unwrap().code, Some(0));
        drop(pty);
        term.kill_and_reap();
    }

    #[test]
    fn a_node_that_lets_go_stops_reading_and_ends_nothing() {
        let mut term = HeldTerminal::start(&held_config(vec!["cmd.exe".into()])).unwrap();
        let recorder = Arc::new(Recorder::default());
        let mut pty = held_pty(term.handle().unwrap(), term.pid(), recorder.clone()).unwrap();
        pty.write_input(b"echo before-%OS%\r\n").unwrap();
        assert!(read_until(pty.as_ref(), "before-Windows_NT").contains("before-Windows_NT"));
        let control = pty.control().unwrap();
        control.detach();
        // Detached: a kill is nothing, and the end is not the agent's.
        pty.kill().unwrap();
        control.kill().unwrap();
        assert!(recorder.signals.lock().unwrap().is_empty());
        assert_eq!(pty.try_wait().unwrap(), Some(LOST));
        drop(control);
        drop(pty);
        // The node's copy reads no more: what the agent writes now is the holder's to read.
        let reader = term.start_reader().unwrap();
        term.write_input(b"echo after-%OS%\r\n").unwrap();
        let mut seen = String::new();
        let end = Instant::now() + Duration::from_secs(20);
        let mut reader = Some(reader);
        while Instant::now() < end && !seen.contains("after-Windows_NT") {
            std::thread::sleep(Duration::from_millis(100));
            seen.push_str(&String::from_utf8_lossy(
                &reader.take().unwrap().end().buffer.into_vec(),
            ));
            reader = Some(term.start_reader().unwrap());
        }
        assert!(seen.contains("after-Windows_NT"), "{seen:?}");
        term.kill_and_reap();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod job_reading_tests {
    //! ADR-0197 build note (t-11529): an agent's job read through its name, the name never taken from someone else, never opened by a
    //! confined agent, and no handle kept by a reading.
    use super::*;
    use std::time::{Duration, Instant};

    /// A name no process has: this test's own pid and a creation time no process has (now, plus a tag).
    fn unused_name(tag: u64) -> Vec<u16> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or_default();
        job_name(std::process::id(), now.wrapping_add(tag))
    }

    fn ended_within(pid: u32, within: Duration) -> bool {
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
        // SAFETY: a plain open; closed by `Handle`.
        let h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if h.is_null() {
            return true;
        }
        let h = Handle(h);
        // SAFETY: a live handle.
        unsafe { WaitForSingleObject(h.0, within.as_millis() as u32) == WAIT_OBJECT_0 }
    }

    #[test]
    fn a_terminals_job_is_read_by_its_name_and_a_reading_keeps_no_handle() {
        let config = PtyConfig::new(vec![
            "cmd.exe".into(),
            "/c".into(),
            "ping -n 60 127.0.0.1 >nul".into(),
        ]);
        let (inner, out) = start_terminal(&config, false).expect("start");
        let deadline = Instant::now() + Duration::from_secs(10);
        let reading = loop {
            let r = read_job(inner.pid).expect("the terminal's job, read by its name");
            if r.pids.len() >= 2 || Instant::now() > deadline {
                break r;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        assert!(reading.pids.contains(&inner.pid), "{reading:?}");
        let ping = *reading
            .pids
            .iter()
            .find(|&&p| p != inner.pid)
            .expect("ping, in the job");
        assert!(reading.memory_bytes > 0, "{reading:?}");
        // Many more readings: each opens the job and must close it again.
        let began = Instant::now();
        for _ in 0..50 {
            assert!(read_job(inner.pid).is_some());
        }
        eprintln!("JOBREAD {:?} per reading", began.elapsed() / 50);
        let name = job_name(
            inner.pid,
            crate::winproc::start_time(inner.pid).expect("cmd runs"),
        );
        // The terminal's end ends its job's processes (it ends the job itself, so this alone would not see a handle a reading kept).
        drop(inner);
        drop(out);
        assert!(
            ended_within(ping, Duration::from_secs(10)),
            "a job handle outlived its reading: ping {ping} still runs"
        );
        // The proof that no reading kept a handle: the name is free again, and a job made under it now is a new one. Any handle kept to
        // the old job keeps it, and its name, alive (red control: a reading that keeps a duplicate fails here).
        // SAFETY: a NUL-terminated name; closed by `Handle`.
        let again = Handle(unsafe { CreateJobObjectW(null(), name.as_ptr()) });
        // SAFETY: plain call, right after the create.
        let existed =
            unsafe { GetLastError() } == windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;
        assert!(!again.0.is_null());
        assert!(!existed, "a reading kept the job's name alive");
    }

    #[test]
    fn a_member_that_ended_keeps_its_cpu_in_the_reading() {
        // An inner cmd burns CPU (about 0.3 s listing System32) and ends; ping stays.
        let config = PtyConfig::new(vec![
            "cmd.exe".into(),
            "/c".into(),
            "cmd /c dir /s /b %SystemRoot%\\System32 >nul & ping -n 60 127.0.0.1 >nul".into(),
        ]);
        let (inner, out) = start_terminal(&config, false).expect("start");
        let deadline = Instant::now() + Duration::from_secs(30);
        let ended = loop {
            let r = read_job(inner.pid).expect("the terminal's job");
            // The inner cmd ended once ping runs (it starts after it): cmd and ping are left.
            let ping = r
                .pids
                .iter()
                .any(|&p| crate::winproc::name(p).is_ok_and(|n| n.eq_ignore_ascii_case("ping")));
            if ping && r.pids.len() == 2 {
                break r;
            }
            assert!(
                Instant::now() < deadline,
                "the inner cmd never ended: {r:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        let members: f64 = ended
            .pids
            .iter()
            .filter_map(|&p| crate::winproc::stats(p).ok())
            .map(|s| s.cpu_seconds)
            .sum();
        let members_usec = (members * 1_000_000.0) as u64;
        assert!(
            ended.cpu_usec > members_usec + 50_000,
            "the ended member's CPU is not in the job's: job {} µs, members now {members_usec} µs",
            ended.cpu_usec
        );
        drop(inner);
        drop(out);
    }

    #[test]
    fn a_start_whose_name_was_made_first_gets_an_unnamed_job_and_reads_as_nothing() {
        SQUAT.with(|s| *s.borrow_mut() = Some(None));
        let config = PtyConfig::new(vec![
            "cmd.exe".into(),
            "/c".into(),
            "ping -n 60 127.0.0.1 >nul".into(),
        ]);
        let started = start_terminal(&config, false);
        let squatter = SQUAT.with(|s| s.borrow_mut().take()).flatten();
        let (inner, out) = started.expect("start");
        let squatter = squatter.expect("the squatter made the name first");
        assert!(!squatter.0.is_null());
        // The agent is in a job all the same (the unnamed one), not in the squatter's.
        let mut in_squat = 1;
        // SAFETY: two live handles and an out pointer.
        assert!(
            unsafe {
                windows_sys::Win32::System::JobObjects::IsProcessInJob(
                    inner.process.0,
                    squatter.0,
                    &mut in_squat,
                )
            } != 0
        );
        assert_eq!(in_squat, 0, "the agent went in the squatter's job");
        assert!(inner.job.is_some(), "the agent runs in a job of its own");
        // The name opens the squatter's job, which the agent is not in: nothing is read, so the caller falls back.
        assert_eq!(read_job(inner.pid), None);
        assert_eq!(crate::agent_job_reading(inner.pid), None);
        drop(inner);
        drop(out);
        drop(squatter);
    }

    #[test]
    fn a_process_without_a_named_job_reads_as_nothing() {
        // This test process is in no job of ours.
        assert_eq!(read_job(std::process::id()), None);
        // Nor does a gone process.
        assert_eq!(read_job(u32::MAX - 3), None);
    }

    #[test]
    fn a_name_someone_else_made_first_is_never_used() {
        // Made first, open to this user: the name exists, so it is not the agent's.
        let name = unused_name(1);
        // SAFETY: a NUL-terminated name; closed by `Handle`.
        let squat = Handle(unsafe { CreateJobObjectW(null(), name.as_ptr()) });
        assert!(!squat.0.is_null());
        assert!(create_named_job(&name).is_none());
        // Made first with a DACL that allows this user nothing: refused, so not used either.
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
        let mut sd = null_mut();
        // SAFETY: a NUL-terminated string and an out pointer.
        assert!(
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    wide("D:P").as_ptr(),
                    SDDL_REVISION_1,
                    &mut sd,
                    null_mut(),
                )
            } != 0
        );
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let closed = unused_name(2);
        // SAFETY: valid attributes and a NUL-terminated name; closed by `Handle`.
        let squat2 = Handle(unsafe { CreateJobObjectW(&attributes, closed.as_ptr()) });
        // SAFETY: allocated by the conversion above.
        unsafe { LocalFree(sd) };
        assert!(!squat2.0.is_null());
        assert!(create_named_job(&closed).is_none());
        // A free name is made.
        assert!(create_named_job(&unused_name(3)).is_some());
    }

    #[test]
    fn a_confined_agent_can_neither_open_a_jobs_name_nor_make_one() {
        use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
        use windows_sys::Win32::System::JobObjects::OpenJobObjectW;
        let name = unused_name(4);
        let job = create_named_job(&name).expect("made");
        // This user may query it.
        // SAFETY: a NUL-terminated name; closed by `Handle`.
        let mine = Handle(unsafe { OpenJobObjectW(JOB_OBJECT_QUERY, 0, name.as_ptr()) });
        assert!(!mine.0.is_null());
        let other = unused_name(5);
        let (opened, open_error, made) = crate::winconfine::as_confined(move || {
            // SAFETY: a NUL-terminated name; closed at once.
            let h = unsafe { OpenJobObjectW(JOB_OBJECT_QUERY, 0, name.as_ptr()) };
            // SAFETY: plain call.
            let error = unsafe { GetLastError() };
            let opened = !h.is_null();
            if opened {
                // SAFETY: opened above, closed once.
                unsafe { CloseHandle(h) };
            }
            // SAFETY: a NUL-terminated name; closed at once.
            let m = unsafe { CreateJobObjectW(null(), other.as_ptr()) };
            let made = !m.is_null();
            if made {
                // SAFETY: made above, closed once.
                unsafe { CloseHandle(m) };
            }
            (opened, error, made)
        })
        .expect("the confined thread");
        assert!(!opened, "a confined agent opened a job's name");
        assert_eq!(open_error, ERROR_ACCESS_DENIED);
        assert!(
            !made,
            "a confined agent made a name in the session's namespace"
        );
        drop(job);
    }
}
