//! t-5867: the node's terminal pipeline under the load agent-230's review named, before changing anything there: the terminal's lock
//! held across the emulator's feed and the subscribers (`terminal.rs`), each control subscriber's copy of every chunk
//! (`control/server.rs`), a resize that calls the platform under that lock, and the startup rule's looks, which read the screen under
//! the supervisor's lock and the terminal's (`supervisor/config.rs`, `look`).
//!
//! A real node on this machine (its control socket, its supervisor, real shells). One shell is the probe: a key is written to it with
//! `terminal.input` on the control socket, and timed until its echo arrives on a subscription of the same connection, as a local
//! window or the terminal client sees it. Phases add load one at a time, each held while the probe's keys are timed:
//! 1. nothing else;
//! 2. flooding terminals (each writes about 0.5 MB/s of lines), each watched by subscribers that read everything;
//! 3. plus attach churn: new connections subscribing to a flooding terminal with a full history, until the repaint, then leaving;
//! 4. plus resize churn: every flooding terminal resized between two sizes, one resize every 5 ms;
//! 5. plus agents started and stopped, two at a time (a kind with no startup rule);
//! 6. instead of those, agents of a kind with `[[ready]]`, `[[typed]]` and `input_box` rules, started, prompted in their startup
//!    window (the rule's looks run) and stopped;
//! 7. those alone, every other load ended.
//!
//! Budget: keystroke → echo, client and node on the same machine, ≤ 16 ms p95 (`docs/design/performance.md`).

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use agora_node::control::{Client, KIND_TERM_DATA, KIND_TERM_RESIZE, KIND_TERM_SNAPSHOT};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok, command_request::Command as Cmd};

/// One phase's keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Phase {
    pub name: String,
    pub keys: usize,
    pub echo_p50_ms: f64,
    pub echo_p95_ms: f64,
    pub echo_p99_ms: f64,
    pub echo_max_ms: f64,
    /// Keys whose echo did not come within 2 s.
    pub lost: usize,
    /// What the load did meanwhile, per second: subscriptions made and repainted, resizes answered, agents started and prompted.
    pub attaches_per_s: f64,
    pub resizes_per_s: f64,
    pub starts_per_s: f64,
    /// Bytes per second all flooding terminals' subscribers read.
    pub subscribers_mb_s: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PipelineReport {
    pub commit: String,
    pub floods: usize,
    pub subscribers_per_flood: usize,
    pub phases: Vec<Phase>,
}

const SHELL: &str =
    "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n";

/// A kind the startup rule applies to: its box is `> ` under a `BOOT-FOOTER` line (the rules of `agora-node/tests/mesh_notice.rs`),
/// and `cat` echoes what is typed into it.
const PROMPTED: &str = "kind = \"prompted\"\ndisplay_name = \"Prompted\"\nversion = \"1\"\nmin_engine = 1\n\
input_box = '^>[^\\S\\n]*((?s:.*))$'\n\
[process]\nlaunch = [\"sh\", \"-c\", \"printf 'BOOT-FOOTER\\\\n> '; exec cat\"]\n\
[[rules]]\nid = \"idle\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>'\nall = [{ contains = \"BOOT-FOOTER\" }]\n\
[[ready]]\nid = \"empty\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>[^\\S\\n]*$'\nall = [{ contains = \"BOOT-FOOTER\" }]\n\
[[typed]]\nid = \"typed\"\nstate = \"idle\"\npriority = 1\nregion = \"bottom_non_empty_lines(12)\"\nregex = '^>[^\\S\\n]*\\S'\nall = [{ contains = \"BOOT-FOOTER\" }]\n";

/// About 0.5 MB/s of 64-column lines, in bursts every 100 ms.
const FLOOD: &[u8] = b"while :; do yes 0123456789abcdef0123456789abcdef0123456789abcdef012345678 | head -n 1000; sleep 0.1; done\n";

fn err(e: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

fn git(dir: &Path, args: &[&str]) -> std::io::Result<()> {
    let ok = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "bench")
        .env("GIT_AUTHOR_EMAIL", "bench@example.com")
        .env("GIT_COMMITTER_NAME", "bench")
        .env("GIT_COMMITTER_EMAIL", "bench@example.com")
        .status()?
        .success();
    ok.then_some(())
        .ok_or_else(|| err(format!("git {args:?} failed")))
}

fn subscribe(terminal_id: &str, history_lines: u32) -> Cmd {
    Cmd::TerminalSubscribe(v1::TerminalSubscribe {
        terminal_id: terminal_id.into(),
        format: "terminal.raw".into(),
        history_lines,
    })
}

fn start(c: &mut Client, kind: &str) -> std::io::Result<(String, String)> {
    let ok = c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: kind.into(),
            ..Default::default()
        }))?
        .map_err(|e| err(e.code))?;
    match ok.result {
        Some(command_ok::Result::AgentStart(s)) => Ok((s.agent_id, s.terminal_id)),
        _ => Err(err("no agent")),
    }
}

fn input(terminal_id: &str, data: &[u8]) -> Cmd {
    Cmd::TerminalInput(v1::TerminalInput {
        terminal_id: terminal_id.into(),
        data: data.to_vec(),
    })
}

/// Reads until the size frame after the repaint on `stream`.
fn repainted(c: &mut Client, stream: u32, within: Duration) -> std::io::Result<()> {
    let end = Instant::now() + within;
    let mut snapshot = false;
    while Instant::now() < end {
        if let Some(f) = c.read_frame(Some(Duration::from_millis(100)))? {
            if f.stream_id != stream {
                continue;
            }
            match f.kind {
                KIND_TERM_SNAPSHOT => snapshot = true,
                KIND_TERM_RESIZE if snapshot => return Ok(()),
                _ => {}
            }
        }
    }
    Err(err("no repaint"))
}

/// Load that runs until its flag is set; its count of what it did, and the bytes it read.
struct Load {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Load {
    fn new() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            threads: Vec::new(),
        }
    }

    fn spawn(&mut self, f: impl FnOnce(Arc<AtomicBool>) + Send + 'static) {
        let stop = Arc::clone(&self.stop);
        self.threads.push(std::thread::spawn(move || f(stop)));
    }

    fn end(self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads {
            let _ = t.join();
        }
    }
}

#[derive(Default)]
struct Counts {
    attaches: AtomicU64,
    resizes: AtomicU64,
    starts: AtomicU64,
    prompted: AtomicU64,
    /// The `agent.start` and `agent.stop` calls' time, summed and the longest (what each can hold the supervisor's lock for).
    start_us: AtomicU64,
    start_max_us: AtomicU64,
    stop_us: AtomicU64,
    stop_max_us: AtomicU64,
    bytes: AtomicU64,
}

/// `keys` keys into the probe, 20 ms apart: each one's time to its echo.
fn probe(
    c: &mut Client,
    terminal_id: &str,
    keys: usize,
) -> std::io::Result<(Vec<Duration>, usize)> {
    let writer = c.writer()?;
    let mut out = Vec::with_capacity(keys);
    let mut lost = 0;
    for i in 0..keys {
        // A character no earlier output contains, cycling through a small set (`footprint`'s keys).
        let ch = b"qwertyuiop"[i % 10];
        let sent = Instant::now();
        writer.send(input(terminal_id, &[ch]))?;
        let end = sent + Duration::from_secs(2);
        let mut got = false;
        while Instant::now() < end {
            let Some(f) = c.read_frame(Some(Duration::from_millis(50)))? else {
                continue;
            };
            if f.stream_id == 3 && f.kind == KIND_TERM_DATA && f.payload.contains(&ch) {
                out.push(sent.elapsed());
                got = true;
                break;
            }
        }
        if !got {
            lost += 1;
        }
        if i % 40 == 39 {
            writer.send(input(terminal_id, &[0x03]))?; // Ctrl-C clears the typed line
            std::thread::sleep(Duration::from_millis(30));
            while c.read_frame(Some(Duration::from_millis(1)))?.is_some() {}
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok((out, lost))
}

fn pct(v: &[Duration], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v[((v.len() as f64 - 1.0) * q).round() as usize].as_secs_f64() * 1000.0
}

/// Measure the pipeline with `floods` flooding terminals, each read by `subscribers` subscribers, timing `keys` keys per phase.
pub fn run(
    commit: &str,
    floods: usize,
    subscribers: usize,
    keys: usize,
) -> std::io::Result<PipelineReport> {
    let dir = std::env::temp_dir().join(format!("agora-pipeline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let out = measure(&dir, commit, floods, subscribers, keys);
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn measure(
    dir: &Path,
    commit: &str,
    floods: usize,
    subscribers: usize,
    keys: usize,
) -> std::io::Result<PipelineReport> {
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    std::fs::write(repo.join("a.txt"), "x")?;
    git(&repo, &["add", "."])?;
    git(&repo, &["commit", "-q", "-m", "init"])?;
    let manifests = dir.join("manifests");
    crate::hide_installed_host(&manifests)?;
    std::fs::write(manifests.join("shell.toml"), SHELL)?;
    std::fs::write(manifests.join("prompted.toml"), PROMPTED)?;
    let socket = dir.join("n.sock");
    let node = agora_node::daemon::Node::start(&agora_node::daemon::NodeConfig {
        resume_all: false,
        node_id: "bench".into(),
        socket: socket.clone(),
        data_dir: dir.join("data"),
        worktree_root: dir.join("worktrees"),
        manifests_dir: manifests,
        projects: vec![repo],
        limits: NodeLimits::default(),
    })
    .map_err(err)?;

    let mut c = Client::connect(&socket)?;
    let (_, probe_tid) = start(&mut c, "shell")?;
    c.call_on(3, subscribe(&probe_tid, 0))?
        .map_err(|e| err(e.code))?;
    repainted(&mut c, 3, Duration::from_secs(10))?;
    std::thread::sleep(Duration::from_millis(500));
    while c.read_frame(Some(Duration::from_millis(10)))?.is_some() {}

    let mut flooding = Vec::new();
    for _ in 0..floods {
        let (_, tid) = start(&mut c, "shell")?;
        flooding.push(tid);
    }
    let flooding = Arc::new(flooding);
    let counts = Arc::new(Counts::default());
    let mut phases = Vec::new();
    let mut loads: Vec<Load> = Vec::new();

    let mut phase = |name: &str, c: &mut Client, counts: &Counts| -> std::io::Result<()> {
        let before = (
            counts.attaches.load(Ordering::Relaxed),
            counts.resizes.load(Ordering::Relaxed),
            counts.starts.load(Ordering::Relaxed),
            counts.bytes.load(Ordering::Relaxed),
        );
        let t0 = Instant::now();
        let (mut v, lost) = probe(c, &probe_tid, keys)?;
        let secs = t0.elapsed().as_secs_f64();
        v.sort();
        let per_s = |now: u64, was: u64| (now - was) as f64 / secs;
        let p = Phase {
            name: name.into(),
            keys: v.len(),
            echo_p50_ms: pct(&v, 0.5),
            echo_p95_ms: pct(&v, 0.95),
            echo_p99_ms: pct(&v, 0.99),
            echo_max_ms: pct(&v, 1.0),
            lost,
            attaches_per_s: per_s(counts.attaches.load(Ordering::Relaxed), before.0),
            resizes_per_s: per_s(counts.resizes.load(Ordering::Relaxed), before.1),
            starts_per_s: per_s(counts.starts.load(Ordering::Relaxed), before.2),
            subscribers_mb_s: per_s(counts.bytes.load(Ordering::Relaxed), before.3) / 1e6,
        };
        eprintln!(
            "{:<34} echo p50 {:>6.2} p95 {:>6.2} p99 {:>6.2} max {:>7.2} ms ({} keys, {} lost) | attaches {:>5.1}/s resizes {:>6.1}/s starts {:>4.1}/s | subscribers read {:>5.1} MB/s",
            p.name, p.echo_p50_ms, p.echo_p95_ms, p.echo_p99_ms, p.echo_max_ms, p.keys, p.lost, p.attaches_per_s, p.resizes_per_s, p.starts_per_s, p.subscribers_mb_s
        );
        phases.push(p);
        Ok(())
    };

    phase("1. the probe alone", &mut c, &counts)?;

    // 2. Flooding terminals and their subscribers.
    let mut load = Load::new();
    for tid in flooding.iter() {
        c.call(input(tid, FLOOD))?.map_err(|e| err(e.code))?;
        for _ in 0..subscribers {
            let (tid, socket, counts) = (tid.clone(), socket.clone(), Arc::clone(&counts));
            load.spawn(move |stop| {
                let Ok(mut sub) = Client::connect(&socket) else {
                    return;
                };
                if !matches!(sub.call_on(3, subscribe(&tid, 0)), Ok(Ok(_))) {
                    return;
                }
                while !stop.load(Ordering::Relaxed) {
                    match sub.read_frame(Some(Duration::from_millis(100))) {
                        Ok(Some(f)) => {
                            counts
                                .bytes
                                .fetch_add(f.payload.len() as u64, Ordering::Relaxed);
                        }
                        Ok(None) => {}
                        Err(_) => return,
                    }
                }
            });
        }
    }
    loads.push(load);
    std::thread::sleep(Duration::from_secs(1));
    phase("2. + flooding terminals", &mut c, &counts)?;

    // 3. Attach churn: two threads, each a new connection per attach, with a full history.
    let mut load = Load::new();
    for t in 0..2 {
        let (flooding, socket, counts) =
            (Arc::clone(&flooding), socket.clone(), Arc::clone(&counts));
        load.spawn(move |stop| {
            let mut n = t;
            while !stop.load(Ordering::Relaxed) {
                let tid = &flooding[n % flooding.len()];
                n += 2;
                let Ok(mut sub) = Client::connect(&socket) else {
                    continue;
                };
                if matches!(sub.call_on(3, subscribe(tid, 2000)), Ok(Ok(_)))
                    && repainted(&mut sub, 3, Duration::from_secs(5)).is_ok()
                {
                    counts.attaches.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
    }
    loads.push(load);
    phase("3. + attach churn", &mut c, &counts)?;

    // 4. Resize churn: one resize every 5 ms, around the flooding terminals, between two sizes.
    let mut load = Load::new();
    {
        let (flooding, socket, counts) =
            (Arc::clone(&flooding), socket.clone(), Arc::clone(&counts));
        load.spawn(move |stop| {
            let Ok(mut rc) = Client::connect(&socket) else {
                return;
            };
            let mut n = 0usize;
            while !stop.load(Ordering::Relaxed) {
                let tid = &flooding[n % flooding.len()];
                let wide = (n / flooding.len()).is_multiple_of(2);
                n += 1;
                let cmd = Cmd::TerminalResize(v1::TerminalResize {
                    terminal_id: tid.clone(),
                    cols: if wide { 120 } else { 100 },
                    rows: if wide { 40 } else { 30 },
                });
                if matches!(rc.call(cmd), Ok(Ok(_))) {
                    counts.resizes.fetch_add(1, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
    }
    loads.push(load);
    phase("4. + resize churn", &mut c, &counts)?;

    // 5. Agents started and stopped, two at a time, of a kind with no startup rule: the start's own cost.
    let churn = |kind: &'static str, prompt: bool| {
        let mut load = Load::new();
        for _ in 0..2 {
            let (socket, counts) = (socket.clone(), Arc::clone(&counts));
            load.spawn(move |stop| {
                let Ok(mut sc) = Client::connect(&socket) else {
                    return;
                };
                while !stop.load(Ordering::Relaxed) {
                    let t0 = Instant::now();
                    let started = start(&mut sc, kind);
                    counts
                        .start_us
                        .fetch_add(t0.elapsed().as_micros() as u64, Ordering::Relaxed);
                    counts
                        .start_max_us
                        .fetch_max(t0.elapsed().as_micros() as u64, Ordering::Relaxed);
                    let Ok((agent, _)) = started else {
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    };
                    // Its box first; then the prompt in its startup window, so the rule's looks run under the locks.
                    std::thread::sleep(Duration::from_millis(200));
                    if prompt {
                        let typed = sc.call(Cmd::AgentPrompt(v1::AgentPrompt {
                            attachment_ids: Vec::new(),
                            agent_id: agent.clone(),
                            text: "hello from the startup bench".into(),
                        }));
                        if matches!(typed, Ok(Ok(_))) {
                            counts.prompted.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    counts.starts.fetch_add(1, Ordering::Relaxed);
                    let t0 = Instant::now();
                    let _ = sc.call(Cmd::AgentStop(v1::AgentStop {
                        agent_id: agent,
                        stop_helpers: false,
                    }));
                    counts
                        .stop_us
                        .fetch_add(t0.elapsed().as_micros() as u64, Ordering::Relaxed);
                    counts
                        .stop_max_us
                        .fetch_max(t0.elapsed().as_micros() as u64, Ordering::Relaxed);
                }
            });
        }
        load
    };
    let starts = churn("shell", false);
    phase("5. + agents started and stopped", &mut c, &counts)?;
    starts.end();

    // 6. The same with the startup rule: agents of a kind with `[[ready]]`, `[[typed]]` and `input_box`, prompted in their window.
    let ruled = churn("prompted", true);
    phase("6. + the startup rule instead", &mut c, &counts)?;

    // 7. The startup rule alone, every other load ended.
    for l in loads.drain(..).rev() {
        l.end();
    }
    phase("7. the startup rule alone", &mut c, &counts)?;
    ruled.end();
    let n = counts.starts.load(Ordering::Relaxed).max(1) as f64;
    eprintln!(
        "prompts the startup rule entered: {} of {} agents started; agent.start mean {:.1} ms max {:.1} ms, agent.stop mean {:.1} ms max {:.1} ms",
        counts.prompted.load(Ordering::Relaxed),
        counts.starts.load(Ordering::Relaxed),
        counts.start_us.load(Ordering::Relaxed) as f64 / n / 1000.0,
        counts.start_max_us.load(Ordering::Relaxed) as f64 / 1000.0,
        counts.stop_us.load(Ordering::Relaxed) as f64 / n / 1000.0,
        counts.stop_max_us.load(Ordering::Relaxed) as f64 / 1000.0,
    );

    for l in loads.into_iter().rev() {
        l.end();
    }
    drop(c);
    drop(node);
    Ok(PipelineReport {
        commit: commit.to_string(),
        floods,
        subscribers_per_flood: subscribers,
        phases,
    })
}
