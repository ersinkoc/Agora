//! Timed Git readers (t-17218). A launcher can exit even before its next instruction
//! after CreateProcess. The reader must already belong to its job at that point.

use crate::conpty::Handle;
use crate::winkeep::{start_in_job, KeptStdio, StartAs};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::ExitStatusExt;
use std::process::{Child, Command, ExitStatus};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, TerminateProcess, WaitForSingleObject, INFINITE,
};

enum Process {
    Plain(Child),
    Timed(Arc<Handle>),
}

// Another process started at the same time may have inherited the writer.
// It must not be able to keep a read blocked after the Git launcher exits.
struct Output {
    pipe: crate::QuietPipe<io::PipeReader>,
    process: Arc<Handle>,
}

impl io::Read for Output {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        // Keep bursts moving but back off while Git is walking a large folder.
        // Each read that finds data starts the next burst at the shortest wait.
        let mut idle = 1;
        let mut exited = false;
        loop {
            match self.pipe.take(buf)? {
                crate::Taken::Bytes(n) => return Ok(n),
                crate::Taken::Closed => return Ok(0),
                crate::Taken::Nothing if exited => return Ok(0),
                crate::Taken::Nothing => {}
            }
            // SAFETY: this reader owns a reference to the launcher's handle.
            // Recheck the pipe after exit: bytes may have arrived after the peek.
            match unsafe { WaitForSingleObject(self.process.0, idle) } {
                WAIT_OBJECT_0 => exited = true,
                WAIT_TIMEOUT => idle = (idle * 2).min(16),
                _ => return Err(io::Error::last_os_error()),
            }
        }
    }
}

/// Git with a separately readable output stream.
pub struct GitReader {
    process: Process,
    pub stdout: Option<Box<dyn io::Read + Send>>,
}

impl From<Child> for GitReader {
    fn from(mut child: Child) -> Self {
        Self {
            stdout: child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn io::Read + Send>),
            process: Process::Plain(child),
        }
    }
}

impl GitReader {
    /// Like Child::try_wait, including for a process held in a timed reader's job.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        match &mut self.process {
            Process::Plain(child) => child.try_wait(),
            Process::Timed(process) => {
                // SAFETY: this reader owns the process handle. Once signalled it stays signalled.
                match unsafe { WaitForSingleObject(process.0, 0) } {
                    WAIT_OBJECT_0 => self.wait().map(Some),
                    WAIT_TIMEOUT => Ok(None),
                    _ => Err(io::Error::last_os_error()),
                }
            }
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        match &mut self.process {
            Process::Plain(child) => child.wait(),
            Process::Timed(process) => {
                let mut code = 0;
                // SAFETY: this reader owns the process handle and code is writable.
                unsafe {
                    if WaitForSingleObject(process.0, INFINITE) != WAIT_OBJECT_0
                        || GetExitCodeProcess(process.0, &mut code) == 0
                    {
                        return Err(io::Error::last_os_error());
                    }
                }
                Ok(ExitStatus::from_raw(code))
            }
        }
    }

    pub fn kill(&mut self) -> io::Result<()> {
        match &mut self.process {
            Process::Plain(child) => child.kill(),
            Process::Timed(process) => {
                // SAFETY: this is the owned handle, never a PID lookup.
                if unsafe { TerminateProcess(process.0, 1) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            }
        }
    }
}

pub(crate) fn spawn(cmd: &Command) -> io::Result<(GitReader, Option<crate::ChildTree>)> {
    // All timed reads start git_command(), without env_clear or raw arguments.
    let path = cmd
        .get_envs()
        .find(|(k, _)| k.eq_ignore_ascii_case(std::ffi::OsStr::new("PATH")))
        .and_then(|(_, v)| v);
    let exe = crate::windows::exe_path("git", path).ok_or(io::ErrorKind::NotFound)?;
    let exe: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut parts = crate::winproc::command_parts(cmd)?;
    if cmd.get_program() != "git"
        || parts.cmdline[..parts.cmdline.len() - 1].contains(&0)
        || cmd.get_envs().any(|(k, v)| {
            k.encode_wide()
                .chain(v.into_iter().flat_map(OsStrExt::encode_wide))
                .any(|x| x == 0)
        })
        || cmd
            .get_current_dir()
            .is_some_and(|p| p.as_os_str().encode_wide().any(|x| x == 0))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let job = crate::winhold::new_kill_on_close_job()?;
    let (reader, writer) = io::pipe()?;
    let nul = std::fs::OpenOptions::new().write(true).open("NUL")?;
    let input = std::fs::File::open("NUL")?;
    let child = start_in_job(
        StartAs::Caller(&exe),
        job.raw(),
        &mut parts.cmdline,
        &parts.env,
        parts.cwd.as_deref(),
        KeptStdio::Pipes {
            input: input.as_raw_handle(),
            output: writer.as_raw_handle(),
            error: nul.as_raw_handle(),
        },
    )?;
    #[cfg(test)]
    crate::windows::after_create(child.pid);
    let handle = Arc::new(child.resume()?);
    let stdout = Some(Box::new(Output {
        pipe: crate::QuietPipe::new(reader)?,
        process: handle.clone(),
    }) as Box<dyn io::Read + Send>);
    let process = Process::Timed(handle);
    Ok((
        GitReader { process, stdout },
        Some(crate::ChildTree { job, memory: None }),
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::io::Read;
    use std::process::Stdio;

    fn reader(args: &[&str]) -> (super::GitReader, crate::ChildTree) {
        let mut cmd = crate::git_command();
        cmd.args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "NUL")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "probe.fromenv")
            .env("GIT_CONFIG_VALUE_0", "İzmir ve Iğdır")
            .env_remove("GIT_CONFIG_PARAMETERS")
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let (child, job) = crate::spawn_git_reader(&mut cmd, true).unwrap();
        (child, job.unwrap())
    }

    #[test]
    fn timed_git_reader_sees_eof_on_stdin() {
        let (mut child, job) = reader(&["hash-object", "--stdin"]);
        let (send, receive) = std::sync::mpsc::channel();
        let waiter = std::thread::spawn(move || {
            let _ = send.send(child.wait());
        });
        let result = receive.recv_timeout(std::time::Duration::from_secs(5));
        job.end();
        waiter.join().unwrap();
        assert!(result.unwrap().unwrap().success());
    }

    #[test]
    fn timed_git_reader_does_not_wait_for_an_unrelated_writer() {
        use std::io::Write;
        let (mut child, _job) = reader(&["--version"]);
        assert!(child.wait().unwrap().success());
        let super::Process::Timed(process) = child.process else {
            panic!("expected job")
        };
        // Model another process retaining a copy of the write end even after Git exits.
        let (read, mut held) = std::io::pipe().unwrap();
        held.write_all(b"last bytes").unwrap();
        let mut output = super::Output {
            pipe: crate::QuietPipe::new(read).unwrap(),
            process,
        };
        let mut bytes = Vec::new();
        output.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"last bytes");
        drop(held);
    }

    #[test]
    fn timed_git_reader_keeps_empty_arguments_quotes_unicode_and_environment() {
        let value = r#"Ankara "iki kelime" C:\son\"#;
        let option = format!("probe.fromarg={value}");
        let (mut child, _job) = reader(&[
            "-C",
            "",
            "-c",
            &option,
            "config",
            "--get-regexp",
            "^probe\\.from(arg|env)$",
        ]);
        let mut output = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut output)
            .unwrap();
        assert!(child.wait().unwrap().success());
        assert!(
            output
                .lines()
                .any(|s| s == format!("probe.fromarg {value}")),
            "{output:?}"
        );
        assert!(
            output.lines().any(|s| s == "probe.fromenv İzmir ve Iğdır"),
            "{output:?}"
        );
    }

    #[test]
    fn timed_git_reader_drains_large_output_or_ends_with_the_job() {
        let dir = std::env::temp_dir().join(format!("okuma ğüşİ-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("özellikle uzun.conf");
        let text = "a".repeat(1024 * 1024);
        std::fs::write(&file, format!("[probe]\nline = {text}\n")).unwrap();
        let args = [
            "-C",
            dir.to_str().unwrap(),
            "config",
            "--file",
            "özellikle uzun.conf",
            "--get",
            "probe.line",
        ];
        let (mut first, _job) = reader(&args);
        let mut output = Vec::new();
        first
            .stdout
            .take()
            .unwrap()
            .read_to_end(&mut output)
            .unwrap();
        assert!(first.wait().unwrap().success());
        assert_eq!(output.len(), text.len() + 1);
        assert!(output.starts_with(text.as_bytes()));

        // With the pipe full, the job must still stop Git, including any forwarder.
        let (mut second, job) = reader(&args);
        let mut pipe = second.stdout.take().unwrap();
        pipe.read_exact(&mut [0]).unwrap();
        job.end();
        assert!(!second.wait().unwrap().success());
        // Nothing of the job is left once wait() returns (t-18913: 40 of 40 probes found the job empty), but a process outside it, such
        // as a scanner looking at the new folder, can hold it open for a moment: removing it is tried again for up to two seconds.
        std::fs::remove_file(file).unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while let Err(e) = std::fs::remove_dir(&dir) {
            assert!(
                e.raw_os_error() == Some(32) && std::time::Instant::now() < end,
                "{e:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}
