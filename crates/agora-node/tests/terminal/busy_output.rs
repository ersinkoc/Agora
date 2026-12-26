//! F1480 on Windows: exercises the actor's end/stop behavior with a real ConPTY process and a stand-in for an output pipe that stays
//! busy. This is not a real descendant outside the terminal's job: ConPTY's job forbids breakaway and its waiter closes its output.

use super::*;
use agora_platform::{ExitStatus, Pty, PtyControl};
use std::io;
use std::sync::mpsc::{sync_channel, Receiver};

struct BusyOutput {
    process: Box<dyn Pty>,
    output: Receiver<Vec<u8>>,
}

impl Pty for BusyOutput {
    fn output(&self) -> &Receiver<Vec<u8>> {
        &self.output
    }

    fn write_input(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.process.write_input(bytes)
    }

    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        self.process.resize(cols, rows)
    }

    fn pid(&self) -> u32 {
        self.process.pid()
    }

    fn kill(&mut self) -> io::Result<()> {
        self.process.kill()
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.process.try_wait()
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        self.process.wait()
    }

    fn foreground_pid(&self) -> io::Result<u32> {
        self.process.foreground_pid()
    }

    fn control(&self) -> io::Result<PtyControl> {
        self.process.control()
    }
}

pub(super) fn with_busy_descendant(dir: &std::path::Path, exits: bool) -> Option<TerminalHandle> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("STARTED"), b"").unwrap();
    let tail = if exits { "exit /b 3" } else { "pause >nul" };
    let mut cfg = PtyConfig::new(vec![
        "cmd.exe".into(),
        "/D".into(),
        "/Q".into(),
        "/C".into(),
        format!("echo LEADER-DONE&{tail}"),
    ]);
    cfg.cwd = Some(dir.to_path_buf());
    let process = spawn(&cfg).expect("spawn real ConPTY process");

    // Keep the real process's opening output. Both scripts are silent after this marker, so only the test writer supplies later
    // bytes. Process status, input, kill and drop still use the real PTY and its job, independently of this output channel.
    let mut screen = AlacrittyTerminal::new(Size { cols: 80, rows: 24 });
    let mut opening = Vec::new();
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let chunk = process
            .output()
            .recv_timeout(end.saturating_duration_since(Instant::now()))
            .expect("real process prints its opening marker");
        screen.feed(&chunk);
        opening.extend_from_slice(&chunk);
        if lines(&screen)
            .iter()
            .any(|line| line.contains("LEADER-DONE"))
        {
            break;
        }
        assert!(
            Instant::now() < end,
            "real process prints its opening marker"
        );
    }
    let (tx, output) = sync_channel(16);
    tx.send(opening).unwrap();
    let writing = dir.to_path_buf();
    std::thread::spawn(move || {
        // The writer is independent of the job's lifetime. STOP or cleanup closes it even when a broken actor waits for quiet;
        // the time bound and a disconnected receiver also end it if the test fails before it can clean up.
        for _ in 0..300 {
            if !writing.join("STARTED").is_file()
                || writing.join("STOP").exists()
                || tx.send(b"\r\ntick\r\n".to_vec()).is_err()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let h = TerminalHandle::start(
        Box::new(BusyOutput { process, output }),
        TerminalOptions::default(),
    )
    .expect("start actor with busy output");
    wait_for(
        &h,
        "the stand-in writing after the real process's line",
        |s| {
            s.lines
                .iter()
                .position(|line| line.contains("LEADER-DONE"))
                .is_some_and(|at| {
                    s.lines
                        .iter()
                        .skip(at + 1)
                        .any(|line| line.contains("tick"))
                })
        },
    );
    Some(h)
}
