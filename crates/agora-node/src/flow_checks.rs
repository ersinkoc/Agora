//! ADR-0169 decision 4 (t-6004 S4a): running one of an enabled flow's checks on this machine. This is the part after the node took
//! the request (S4b: its policy, the owner's statement it keeps, the step read from the signed TOML, the task's holder and checkout, a
//! run id once, one check per agent); it never sees the request, only the check the signed flow declares and where to run it.
//!
//! - The `argv` alone, no shell, in a folder of the agent's checkout that never leads out of it, through a link either.
//! - A clean environment: `PATH` and `HOME` as the node has them, what the system itself needs ([`agora_platform::system_env`]) and
//!   the flow's own variables. No input.
//! - The agent's own confinement when the agent is confined; where that cannot be enforced, the check does not run.
//! - A time limit: past it the whole process tree is ended and the output dropped. The tree is ended after a normal exit too, so
//!   nothing it started stays behind.
//! - All output is read (a full pipe never stops the check), and the last [`KEPT_OUTPUT`] bytes are kept: the declared metric is
//!   read from them, and their last [`MAX_TAIL`] bytes, with the node's known secret values replaced first, are the untrusted tail.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How much of a check's output is kept (ADR-0169 decision 4: output capped at 64 KiB). Older output is dropped as more comes.
pub const KEPT_OUTPUT: usize = 64 * 1024;
/// The longest tail a result carries (`FlowCheckResult.output_tail`).
pub const MAX_TAIL: usize = 4 * 1024;
/// The longest a check may run (docs/specs/flows.md: `timeout_s` at most 3600).
pub const MAX_TIMEOUT: Duration = Duration::from_secs(3600);

/// How a declared metric is compared (`metric = { after = "...", at_least = N }` or `at_most`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bound {
    AtLeast(f64),
    AtMost(f64),
}

/// A metric the flow declares: the number that follows the last `after` text in the output, within `bound`.
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    pub after: String,
    pub bound: Bound,
}

/// One `check` step as the signed flow declares it (docs/specs/flows.md), already validated by the flow's parser.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    /// The program and its arguments: 1 to 64 strings, no shell.
    pub argv: Vec<String>,
    /// Relative to the checkout; never leaves it.
    pub dir: String,
    pub timeout: Duration,
    /// The flow's own variables, added to the clean environment.
    pub env: Vec<(String, String)>,
    pub metric: Option<Metric>,
}

/// Where a check runs: the task holder's checkout, the agent's own confinement when it has one, and the node's `PATH` and `HOME`.
pub struct Place<'a> {
    pub checkout: &'a Path,
    pub sandbox: Option<&'a agora_platform::Sandbox>,
    pub path: Option<std::ffi::OsString>,
    pub home: Option<std::ffi::OsString>,
}

/// A check that ran to its end.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// Exit status 0 or, with a metric, the metric within its bound.
    pub outcome: bool,
    /// The metric as read, when the flow declares one and the output had it.
    pub metric: Option<f64>,
    /// The exit code, or minus the signal that ended it.
    pub exit_status: i32,
    /// At most [`MAX_TAIL`] bytes of the output's end, redacted, without control characters but newlines and tabs. Untrusted text.
    pub tail: String,
}

/// Why a check did not run (`flow.check_refused` `reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The folder is not one of the checkout's (outside it, through a link, or missing).
    Checkout,
    /// The agent is confined and this machine cannot confine the check the same way.
    Confinement,
    /// The program could not be started (not found, not runnable).
    Start,
}

impl Refused {
    pub fn reason(self) -> &'static str {
        match self {
            Refused::Checkout => "checkout",
            Refused::Confinement => "confinement",
            Refused::Start => "start",
        }
    }
}

/// How a check ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Ended {
    Ran(Outcome),
    Refused(Refused),
    /// Past its time limit; ended, its output dropped (`flow.check_timeout` `limit_s`).
    Timeout {
        limit_s: u64,
    },
    /// Ended because its flow was stopped, replaced or expired; nothing is answered.
    Stopped,
}

/// The folder a check runs in: `dir` below the checkout, both with their links resolved, and still inside the checkout.
pub fn folder(checkout: &Path, dir: &str) -> Result<PathBuf, Refused> {
    let rel = Path::new(dir);
    if rel.is_absolute() || rel.has_root() {
        return Err(Refused::Checkout);
    }
    let root = checkout.canonicalize().map_err(|_| Refused::Checkout)?;
    let at = root
        .join(rel)
        .canonicalize()
        .map_err(|_| Refused::Checkout)?;
    // Compared as the system compares names (on Windows a verbatim and a plain spelling of one folder are the same).
    if !agora_platform::path_within(&at, &root) || !at.is_dir() {
        return Err(Refused::Checkout);
    }
    Ok(at)
}

/// The number that follows the last `after` in `output`, after spaces and tabs: an optional sign, digits, and an optional fraction.
/// `None` when `after` is empty or not there, or no such number follows it.
pub fn read_metric(output: &[u8], after: &str) -> Option<f64> {
    let needle = after.as_bytes();
    if needle.is_empty() || needle.len() > output.len() {
        return None;
    }
    let at = output.windows(needle.len()).rposition(|w| w == needle)? + needle.len();
    let rest = &output[at..];
    let start = rest.iter().position(|b| *b != b' ' && *b != b'\t')?;
    let rest = &rest[start..];
    let mut end = usize::from(matches!(rest.first(), Some(b'+' | b'-')));
    let digits = |from: usize| {
        rest[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let whole = digits(end);
    if whole == 0 {
        return None;
    }
    end += whole;
    if rest.get(end) == Some(&b'.') {
        let frac = digits(end + 1);
        if frac > 0 {
            end += 1 + frac;
        }
    }
    let text = std::str::from_utf8(&rest[..end]).ok()?;
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Whether `value` is within `bound`.
pub fn within(value: f64, bound: Bound) -> bool {
    match bound {
        Bound::AtLeast(b) => value >= b,
        Bound::AtMost(b) => value <= b,
    }
}

/// The tail of what was kept: redacted as a whole first (so a secret that straddles the cut is never half shown), control characters
/// dropped but newlines and tabs, then at most [`MAX_TAIL`] bytes of its end, starting on a character.
pub fn tail(kept: &[u8], redact: &dyn Fn(&str) -> String) -> String {
    let text = redact(&String::from_utf8_lossy(kept));
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    let from = clean.ceil_char_boundary(clean.len().saturating_sub(MAX_TAIL));
    clean[from..].to_string()
}

/// The last `cap` bytes of a stream, kept as it comes.
struct Kept {
    buf: Vec<u8>,
    cap: usize,
}

impl Kept {
    fn push(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
        if self.buf.len() > 2 * self.cap {
            let cut = self.buf.len() - self.cap;
            self.buf.drain(..cut);
        }
    }

    fn last(&self) -> &[u8] {
        &self.buf[self.buf.len().saturating_sub(self.cap)..]
    }
}

/// The command for `check` in `dir`: its words, a clean environment, no input, its output piped; confined as the agent is when
/// `place.sandbox` says so (confined first: on macOS that makes a new command, which keeps the folder and environment but not the
/// streams).
fn command(check: &Check, place: &Place, dir: &Path) -> Result<std::process::Command, Refused> {
    let (program, args) = check.argv.split_first().ok_or(Refused::Start)?;
    let mut cmd = std::process::Command::new(program);
    cmd.args(args).current_dir(dir).env_clear();
    cmd.envs(agora_platform::system_env());
    if let Some(p) = &place.path {
        cmd.env("PATH", p);
    }
    if let Some(h) = &place.home {
        cmd.env("HOME", h);
    }
    cmd.envs(check.env.iter().map(|(k, v)| (k, v)));
    if let Some(sandbox) = place.sandbox {
        let git =
            agora_platform::confine_command(&mut cmd, sandbox).map_err(|_| Refused::Confinement)?;
        if let Some(file) = git {
            cmd.envs(agora_platform::git_config_env(&file));
        }
    }
    agora_platform::no_console_window(&mut cmd);
    agora_platform::keep_only_standard_streams(&mut cmd);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    Ok(cmd)
}

/// Runs `check` at `place` until it ends, its time limit passes or `stop` is set; `redact` replaces the node's known secret values.
/// Blocks: the caller runs it on a thread of its own.
pub fn run(
    check: &Check,
    place: &Place,
    redact: &dyn Fn(&str) -> String,
    stop: &AtomicBool,
) -> Ended {
    let dir = match folder(place.checkout, &check.dir) {
        Ok(d) => d,
        Err(r) => return Ended::Refused(r),
    };
    let mut cmd = match command(check, place, &dir) {
        Ok(c) => c,
        Err(r) => return Ended::Refused(r),
    };
    let Ok((mut child, tree)) = agora_platform::spawn_bounded_child(&mut cmd) else {
        return Ended::Refused(Refused::Start);
    };
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let streams: [Option<Box<dyn Read + Send>>; 2] = [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    ];
    for mut stream in streams.into_iter().flatten() {
        let tx = tx.clone();
        let _ = std::thread::Builder::new()
            .name("agora-flow-check-out".into())
            .spawn(move || {
                let mut chunk = [0u8; 8192];
                while let Ok(n) = stream.read(&mut chunk) {
                    if n == 0 || tx.send(chunk[..n].to_vec()).is_err() {
                        break;
                    }
                }
            });
    }
    drop(tx);
    let mut kept = Kept {
        buf: Vec::new(),
        cap: KEPT_OUTPUT,
    };
    let limit = check.timeout.min(MAX_TIMEOUT);
    let start = Instant::now();
    let status = loop {
        while let Ok(chunk) = rx.try_recv() {
            kept.push(&chunk);
        }
        if stop.load(Ordering::SeqCst) {
            agora_platform::kill_tree(&mut child, &tree);
            return Ended::Stopped;
        }
        match agora_platform::try_wait_tree(&mut child, &tree) {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() >= limit => {
                agora_platform::kill_tree(&mut child, &tree);
                return Ended::Timeout {
                    limit_s: limit.as_secs(),
                };
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => {
                agora_platform::kill_tree(&mut child, &tree);
                return Ended::Refused(Refused::Start);
            }
        }
    };
    // What the readers still hold comes for a moment, never waiting on a pipe something the check started may keep open.
    let until = Instant::now() + Duration::from_millis(500);
    while let Ok(chunk) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        kept.push(&chunk);
    }
    let exit_status = status
        .code()
        .or_else(|| agora_platform::exit_signal(&status).map(|s| -s))
        .unwrap_or(-1);
    let output = kept.last();
    let (outcome, metric) = match &check.metric {
        Some(m) => {
            let value = read_metric(output, &m.after);
            (value.is_some_and(|v| within(v, m.bound)), value)
        }
        None => (status.success(), None),
    };
    Ended::Ran(Outcome {
        outcome,
        metric,
        exit_status,
        tail: tail(output, redact),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn plain(s: &str) -> String {
        s.to_string()
    }

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-flow-check-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        d
    }

    #[test]
    fn a_checks_folder_stays_inside_the_checkout() {
        let d = temp("folder");
        let root = d.canonicalize().unwrap();
        assert_eq!(folder(&d, ".").unwrap(), root);
        assert_eq!(folder(&d, "sub").unwrap(), root.join("sub"));
        assert_eq!(folder(&d, "sub/..").unwrap(), root);
        assert_eq!(folder(&d, ".."), Err(Refused::Checkout));
        assert_eq!(folder(&d, "sub/../.."), Err(Refused::Checkout));
        assert_eq!(folder(&d, "missing"), Err(Refused::Checkout));
        let abs = std::env::temp_dir().display().to_string();
        assert_eq!(folder(&d, &abs), Err(Refused::Checkout));
        std::fs::write(d.join("file"), b"x").unwrap();
        assert_eq!(
            folder(&d, "file"),
            Err(Refused::Checkout),
            "a file is no folder"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_checkout_is_refused() {
        let d = temp("link");
        let outside = temp("link-outside");
        std::os::unix::fs::symlink(&outside, d.join("out")).unwrap();
        std::os::unix::fs::symlink(d.join("sub"), d.join("in")).unwrap();
        assert_eq!(folder(&d, "out"), Err(Refused::Checkout));
        assert_eq!(
            folder(&d, "in").unwrap(),
            d.canonicalize().unwrap().join("sub")
        );
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn the_metric_is_the_number_after_the_last_marker() {
        let out = b"coverage: 12.5%\nmore\ncoverage:   81.25% of lines\n";
        assert_eq!(read_metric(out, "coverage:"), Some(81.25));
        assert_eq!(read_metric(b"score=-3 ok", "score="), Some(-3.0));
        assert_eq!(read_metric(b"score=+7", "score="), Some(7.0));
        assert_eq!(
            read_metric(b"n 42.", "n"),
            Some(42.0),
            "a dot without digits ends the number"
        );
        assert_eq!(read_metric(b"n\t9", "n"), Some(9.0));
        assert_eq!(
            read_metric(b"coverage: 80 then coverage: n/a", "coverage:"),
            None,
            "the last marker counts"
        );
        assert_eq!(read_metric(b"coverage: .5", "coverage:"), None);
        assert_eq!(
            read_metric(b"coverage:\n80", "coverage:"),
            None,
            "only spaces and tabs before the number"
        );
        assert_eq!(read_metric(b"no marker 80", "coverage:"), None);
        assert_eq!(read_metric(b"x 1", ""), None);
        assert_eq!(read_metric(b"", "x"), None);
        assert_eq!(read_metric(b"n -", "n"), None);
    }

    #[test]
    fn a_bound_is_inclusive() {
        assert!(within(80.0, Bound::AtLeast(80.0)));
        assert!(!within(79.99, Bound::AtLeast(80.0)));
        assert!(within(3.0, Bound::AtMost(3.0)));
        assert!(!within(3.5, Bound::AtMost(3.0)));
    }

    #[test]
    fn the_tail_is_redacted_before_it_is_cut() {
        let secret = "s3cr3t-value-0123456789";
        let redact = |s: &str| s.replace(secret, "[redacted]");
        // The secret sits across the 4 KiB cut: cut first, its second half would be shown and never match; redacted first, none is.
        let mut out = String::from(secret);
        out.push_str(&"a".repeat(MAX_TAIL - 10));
        let t = tail(out.as_bytes(), &redact);
        assert!(t.len() <= MAX_TAIL);
        assert!(!t.contains("0123456789"), "{}", &t[..30]);
        assert!(t.starts_with("[redacted]"), "{}", &t[..30]);
        // Short output is kept whole.
        assert_eq!(tail(b"ok\n", &plain), "ok\n");
    }

    #[test]
    fn the_tail_starts_on_a_character_and_drops_control_characters() {
        let out = format!("{}\x1b[31mred\x1b[0m\r\nend\t.", "é".repeat(MAX_TAIL));
        let t = tail(out.as_bytes(), &plain);
        assert!(t.len() <= MAX_TAIL);
        assert!(t.ends_with("[31mred[0m\nend\t."), "{}", &t[t.len() - 30..]);
        assert!(!t.contains('\x1b') && !t.contains('\r'));
        // Invalid bytes become replacement characters, never a cut inside one.
        let t = tail(&[0xff, b'a'], &plain);
        assert_eq!(t, "\u{fffd}a");
    }

    #[test]
    fn kept_output_is_the_last_64_kib() {
        let mut k = Kept {
            buf: Vec::new(),
            cap: KEPT_OUTPUT,
        };
        for i in 0..40u8 {
            k.push(&[i; 8192]);
        }
        assert_eq!(k.last().len(), KEPT_OUTPUT);
        assert!(k.buf.len() <= 2 * KEPT_OUTPUT);
        assert_eq!(k.last()[KEPT_OUTPUT - 1], 39);
        assert_eq!(k.last()[0], 32);
    }

    /// A shell line as a check's argv, for the tests only (a flow's own checks never go through a shell).
    fn sh(line: &str) -> Vec<String> {
        if cfg!(windows) {
            vec!["cmd".into(), "/C".into(), line.into()]
        } else {
            vec!["sh".into(), "-c".into(), line.into()]
        }
    }

    fn check(argv: Vec<String>) -> Check {
        Check {
            argv,
            dir: ".".into(),
            timeout: Duration::from_secs(30),
            env: Vec::new(),
            metric: None,
        }
    }

    fn here(d: &Path) -> Place<'_> {
        Place {
            checkout: d,
            sandbox: None,
            path: std::env::var_os("PATH"),
            home: Some(d.as_os_str().to_owned()),
        }
    }

    fn ran(e: Ended) -> Outcome {
        match e {
            Ended::Ran(o) => o,
            other => panic!("not run: {other:?}"),
        }
    }

    #[test]
    fn the_exit_status_decides_without_a_metric() {
        let d = temp("exit");
        let no = AtomicBool::new(false);
        let o = ran(run(&check(sh("echo fine")), &here(&d), &plain, &no));
        assert!(o.outcome);
        assert_eq!(o.exit_status, 0);
        assert!(o.tail.starts_with("fine"), "{:?}", o.tail);
        let o = ran(run(
            &check(sh("echo broke 1>&2 && exit 3")),
            &here(&d),
            &plain,
            &no,
        ));
        assert!(!o.outcome);
        assert_eq!(o.exit_status, 3);
        assert!(o.tail.contains("broke"), "stderr is read too: {:?}", o.tail);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_metric_decides_when_the_flow_declares_one() {
        let d = temp("metric");
        let no = AtomicBool::new(false);
        let mut c = check(sh("echo coverage: 75 && echo coverage: 82.5 && exit 1"));
        c.metric = Some(Metric {
            after: "coverage:".into(),
            bound: Bound::AtLeast(80.0),
        });
        let o = ran(run(&c, &here(&d), &plain, &no));
        assert!(o.outcome, "the metric decides, not the exit status");
        assert_eq!(o.metric, Some(82.5));
        assert_eq!(o.exit_status, 1);
        c.metric = Some(Metric {
            after: "lines:".into(),
            bound: Bound::AtLeast(0.0),
        });
        let o = ran(run(&c, &here(&d), &plain, &no));
        assert!(!o.outcome, "no number is false");
        assert_eq!(o.metric, None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_check_runs_in_its_folder_with_a_clean_environment() {
        let d = temp("env");
        let no = AtomicBool::new(false);
        let mut c = check(if cfg!(windows) {
            sh("cd && set")
        } else {
            sh("pwd && env")
        });
        c.dir = "sub".into();
        c.env = vec![("FLOW_LEVEL".into(), "two".into())];
        std::env::set_var("AGORA_FLOW_CHECK_TEST_SECRET", "x");
        let o = ran(run(&c, &here(&d), &plain, &no));
        assert!(o.outcome, "{:?}", o.tail);
        let sub = d.canonicalize().unwrap().join("sub");
        let first = o.tail.lines().next().unwrap_or_default().trim().to_string();
        assert_eq!(
            Path::new(&first).canonicalize().ok(),
            sub.canonicalize().ok(),
            "{first}"
        );
        assert!(o.tail.contains("FLOW_LEVEL=two"), "{:?}", o.tail);
        assert!(
            !o.tail.contains("AGORA_FLOW_CHECK_TEST_SECRET"),
            "the node's environment stays out"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_program_that_is_not_there_does_not_start() {
        let d = temp("start");
        let no = AtomicBool::new(false);
        let c = check(vec!["agora-no-such-program-for-a-flow-check".into()]);
        assert_eq!(
            run(&c, &here(&d), &plain, &no),
            Ended::Refused(Refused::Start)
        );
        assert_eq!(
            run(&check(Vec::new()), &here(&d), &plain, &no),
            Ended::Refused(Refused::Start)
        );
        let mut c = check(sh("echo x"));
        c.dir = "..".into();
        assert_eq!(
            run(&c, &here(&d), &plain, &no),
            Ended::Refused(Refused::Checkout)
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_check_past_its_limit_is_ended_with_what_it_started() {
        let d = temp("timeout");
        let no = AtomicBool::new(false);
        let marker = d.join("late");
        let line = if cfg!(windows) {
            format!(
                "ping -n 4 127.0.0.1 >NUL & echo late > \"{}\"",
                marker.display()
            )
        } else {
            format!("(sleep 3; echo late > '{}') & sleep 3", marker.display())
        };
        let mut c = check(sh(&line));
        c.timeout = Duration::from_secs(1);
        let started = Instant::now();
        assert_eq!(
            run(&c, &here(&d), &plain, &no),
            Ended::Timeout { limit_s: 1 }
        );
        assert!(started.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_secs(3));
        assert!(!marker.exists(), "what the check started was ended with it");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_stopped_check_is_ended_and_answers_nothing() {
        let d = temp("stop");
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let c = check(sh(if cfg!(windows) {
            "ping -n 30 127.0.0.1 >NUL"
        } else {
            "sleep 30"
        }));
        let s = stop.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            s.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        assert_eq!(run(&c, &here(&d), &plain, &stop), Ended::Stopped);
        assert!(started.elapsed() < Duration::from_secs(10));
        t.join().unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_confined_agents_check_is_confined_the_same_way_or_not_run() {
        let d = temp("confined");
        let outside = temp("confined-outside");
        let no = AtomicBool::new(false);
        let sb = agora_platform::Sandbox::new(vec!["/".into()], vec![d.clone()]);
        let mut place = here(&d);
        place.sandbox = Some(&sb);
        let line = format!(
            "echo in > '{}' ; echo out > '{}'",
            d.join("in").display(),
            outside.join("out").display()
        );
        let ended = run(&check(sh(&line)), &place, &plain, &no);
        if cfg!(windows) || !agora_platform::sandbox_supported() {
            // Where the agent's confinement cannot be put on the check, it does not run (fails closed).
            assert_eq!(ended, Ended::Refused(Refused::Confinement));
        } else {
            ran(ended);
            assert!(d.join("in").exists(), "the checkout is writable");
            assert!(!outside.join("out").exists(), "nothing outside it is");
        }
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn a_noisy_check_keeps_only_its_last_output_and_never_blocks() {
        let d = temp("noisy");
        let no = AtomicBool::new(false);
        // About 1 MiB of output, then a last line: far more than a pipe holds.
        let line = if cfg!(windows) {
            "for /L %i in (1,1,20000) do @echo 0123456789012345678901234567890123456789012345678 & echo last line".to_string()
        } else {
            "i=0; while [ $i -lt 20000 ]; do echo 0123456789012345678901234567890123456789012345678; i=$((i+1)); done; echo last line".to_string()
        };
        let o = ran(run(&check(sh(&line)), &here(&d), &plain, &no));
        assert!(o.outcome);
        assert!(o.tail.len() <= MAX_TAIL);
        assert!(
            o.tail.trim_end().ends_with("last line"),
            "{:?}",
            &o.tail[o.tail.len().saturating_sub(40)..]
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
