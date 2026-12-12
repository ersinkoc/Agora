//! ADR-0091 Amendment A: plan windows read from a command the tool offers (`[quota.command]`, Antigravity's `agy usage --json`).
//!
//! The command is the kind's own program, named by its manifest only. It runs only while an agent of the kind runs on this machine, at
//! most once every [`EVERY`] for the kind (not per agent), off the supervision loop: without a shell, with no standard input, its
//! errors dropped, in the person's home, with the node's environment as an agent of a kind without accounts gets it (no run's report
//! socket or token, no markers of a Claude Code session the node was started in). It is killed after [`TIMEOUT`]; more than [`MAX_OUTPUT`] on its output, a failed exit or a timeout is no reading, and nothing is tried
//! sooner. Only the allow-listed numbers leave it ([`agora_adapters::usage::quota_from_command`]): its output is never kept, logged or
//! sent. The readings go through the same `QuotaGate` as a file's, with `source = "command"`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_adapters::manifest::QuotaCommand;
use agora_adapters::usage::QuotaRaw;

/// At most one run per kind in this time.
pub const EVERY: Duration = Duration::from_secs(5 * 60);
/// A run is killed after this.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// The most output read; more is a failed reading.
pub const MAX_OUTPUT: usize = 64 * 1024;

/// What one run gives: the windows read, or none (a failed, timed-out or oversized run).
pub type Run = Box<dyn Fn(&QuotaCommand) -> Vec<QuotaRaw> + Send + Sync>;

/// The kinds' runs: when each last began, which are running now, and the windows read since the supervision loop last took them.
pub struct QuotaCommands {
    run: Arc<Run>,
    began: Mutex<HashMap<String, Instant>>,
    running: Arc<Mutex<HashSet<String>>>,
    read: Arc<Mutex<Vec<(String, QuotaRaw)>>>,
}

impl QuotaCommands {
    /// Runs the commands as the node does ([`run_command`]: the program found as `agora doctor` finds it, in `home`).
    pub fn new(home: Option<PathBuf>) -> Self {
        let agora_home = agora_adapters::package::agora_home();
        Self::with_run(Box::new(move |c| {
            home.as_deref()
                .map(|h| run_command(c, h, &agora_home))
                .unwrap_or_default()
        }))
    }

    /// With a run of the caller's (tests).
    pub fn with_run(run: Run) -> Self {
        Self {
            run: Arc::new(run),
            began: Mutex::new(HashMap::new()),
            running: Arc::new(Mutex::new(HashSet::new())),
            read: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// The supervision loop's look at `now`, with the command of each kind that has an agent running (`kinds`, one per kind): a kind
    /// whose last run began [`EVERY`] or more ago, and is not still running, runs again on a thread of its own. Returns how many began.
    pub fn look(&self, now: Instant, kinds: &[(String, QuotaCommand)]) -> usize {
        let mut began = self.began.lock().unwrap_or_else(|e| e.into_inner());
        let mut n = 0;
        for (kind, command) in kinds {
            if began
                .get(kind)
                .is_some_and(|at| now.saturating_duration_since(*at) < EVERY)
            {
                continue;
            }
            if !self
                .running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(kind.clone())
            {
                continue;
            }
            began.insert(kind.clone(), now);
            n += 1;
            let (run, running, read) = (
                Arc::clone(&self.run),
                Arc::clone(&self.running),
                Arc::clone(&self.read),
            );
            let key = kind.clone();
            let (kind, command) = (kind.clone(), command.clone());
            let spawned = std::thread::Builder::new()
                .name("quota-command".into())
                .spawn(move || {
                    let windows = run(&command);
                    read.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .extend(windows.into_iter().map(|w| (kind.clone(), w)));
                    running
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&kind);
                });
            if spawned.is_err() {
                // No thread: no reading this time; tried again after EVERY.
                self.running
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&key);
            }
        }
        n
    }

    /// The windows read since the last call, each with its kind as the tool.
    pub fn take(&self) -> Vec<(String, QuotaRaw)> {
        std::mem::take(&mut *self.read.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// One run of `c` in `home`: the program found as `agora doctor` finds it (what `agora agent install` made under `agora_home` first,
/// then `PATH`), its arguments as given, never a shell. `[]` when it cannot be found, fails, times out or says too much.
pub fn run_command(c: &QuotaCommand, home: &Path, agora_home: &Path) -> Vec<QuotaRaw> {
    let Some((program, args)) = c.argv.split_first() else {
        return Vec::new();
    };
    let Some(found) = crate::doctor::locate_in(agora_home, program) else {
        return Vec::new();
    };
    let Ok(path) = std::path::absolute(found.path()) else {
        return Vec::new();
    };
    let mut command = std::process::Command::new(path);
    command.args(args).current_dir(home);
    // The node's environment, as an agent of the kind gets it: without what the node never hands on (a run's report socket and token,
    // the markers of a Claude Code session the node itself was started in).
    let mut removed =
        crate::supervisor::inherited_session_markers(std::env::vars_os().map(|(k, _)| k));
    removed.extend(
        [
            crate::supervisor::REPORT_SOCKET_ENV,
            crate::supervisor::REPORT_TOKEN_ENV,
        ]
        .map(String::from),
    );
    for (name, _) in std::env::vars_os() {
        if agora_platform::env_removed(&name, &removed) {
            command.env_remove(name);
        }
    }
    agora_platform::no_console_window(&mut command);
    match crate::doctor::output_within(command, TIMEOUT, MAX_OUTPUT + 1) {
        Ok((exit, out)) if exit.success() && out.len() <= MAX_OUTPUT => {
            agora_adapters::usage::quota_from_command(&out, c)
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn command(program: &str, args: &[&str]) -> QuotaCommand {
        QuotaCommand {
            argv: std::iter::once(program)
                .chain(args.iter().copied())
                .map(str::to_string)
                .collect(),
            select: "w".into(),
            percent: Some("used".into()),
            remaining_fraction: None,
            minutes: Some("len".into()),
            window: None,
            resets: "at".into(),
        }
    }

    fn window(percent: f64) -> QuotaRaw {
        QuotaRaw {
            percent,
            minutes: 300,
            resets_ms: 1,
            line_ms: None,
        }
    }

    /// Waits for what a run's thread puts in, at most a few seconds.
    fn taken(c: &QuotaCommands, want: usize) -> Vec<(String, QuotaRaw)> {
        let end = Instant::now() + Duration::from_secs(5);
        let mut got = Vec::new();
        while got.len() < want && Instant::now() < end {
            got.extend(c.take());
            std::thread::sleep(Duration::from_millis(5));
        }
        got
    }

    /// A kind's command runs once per [`EVERY`] whatever the number of its agents and looks, never while a run of it is still going,
    /// and a kind no longer listed (none of its agents runs) does not run; what a run read is taken once, with the kind as the tool.
    #[test]
    fn a_kinds_command_runs_at_most_once_every_five_minutes_while_its_agents_run() {
        let runs = Arc::new(AtomicUsize::new(0));
        let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate_rx);
        let counted = Arc::clone(&runs);
        let c = QuotaCommands::with_run(Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(5));
            vec![window(40.0)]
        }));
        let kinds = vec![("agy".to_string(), command("agy", &["usage"]))];
        let t0 = Instant::now();
        assert_eq!(c.look(t0, &kinds), 1);
        // Still running, then too soon: neither runs again.
        assert_eq!(c.look(t0 + EVERY, &kinds), 0, "a run of it is still going");
        gate_tx.send(()).unwrap();
        let got = taken(&c, 1);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "agy");
        assert!(c.take().is_empty(), "taken once");
        let end = Instant::now() + Duration::from_secs(5);
        while c.running.lock().unwrap().contains("agy") && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(c.look(t0 + EVERY / 2, &kinds), 0, "too soon");
        assert_eq!(c.look(t0 + EVERY, &[]), 0, "no agent of it runs");
        gate_tx.send(()).unwrap();
        assert_eq!(c.look(t0 + EVERY, &kinds), 1, "its time came");
        assert_eq!(taken(&c, 1).len(), 1);
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    /// The command itself: its output is read by the paths; a failed exit, a timeout, an output over the cap or a program that cannot
    /// be found reads nothing. Only where `sh` scripts run.
    #[cfg(unix)]
    #[test]
    fn a_command_that_fails_times_out_or_says_too_much_reads_nothing() {
        let dir = std::env::temp_dir().join(format!(
            "agora-quota-cmd-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            let p = dir.join(name);
            std::fs::write(&p, format!("{body}\n")).unwrap();
            p.to_string_lossy().into_owned()
        };
        let good = script(
            "good.sh",
            r#"echo noise >&2; echo '{"w":[{"used":12,"len":300,"at":1797000000}],"secret":"S"}'"#,
        );
        let failed = script(
            "failed.sh",
            r#"echo '{"w":[{"used":12,"len":300,"at":1797000000}]}'; exit 3"#,
        );
        let big = script(
            "big.sh",
            &format!(
                "head -c {} /dev/zero | tr '\\0' ' '; echo '{{\"w\":[]}}'",
                MAX_OUTPUT + 10
            ),
        );
        let home = dir.clone();
        let read = |c: &QuotaCommand| run_command(c, &home, &dir.join("no-agora-home"));
        let got = read(&command("sh", &[&good]));
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].minutes, got[0].resets_ms), (300, 1_797_000_000_000));
        assert!(read(&command("sh", &[&failed])).is_empty(), "a failed exit");
        assert!(read(&command("sh", &[&big])).is_empty(), "over the cap");
        assert!(
            read(&command("no-such-program-agora", &[])).is_empty(),
            "not found"
        );
        let slow = script("slow.sh", "sleep 30");
        let began = Instant::now();
        // A shorter limit than TIMEOUT would need another parameter; the kill is `output_within`'s, checked here once at its length.
        assert!(read(&command("sh", &[&slow])).is_empty(), "timed out");
        let took = began.elapsed();
        assert!(
            took >= TIMEOUT && took < TIMEOUT + Duration::from_secs(5),
            "{took:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
