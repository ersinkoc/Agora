//! t-10811: what a start costs the node on Linux, in a process shaped like the live node (memory touched, threads): how long the
//! start takes (for a fork, the time the child holds copies of every descriptor of the process, until its `exec`), and how long
//! another thread's own 1 MiB mapping waits meanwhile (a fork copies the page tables with the memory map locked). A flow check's start
//! (confined, its error piped, bound to its starter) by the fork path and through the start step (the real binary), against a plain
//! `posix_spawn`. Measurement only, ignored:
//! `cargo test --release -p agora --test fork_window -- --ignored --nocapture --test-threads=1`
//! (`FW_SIZES`: MiB touched, default 30,120; `FW_THREADS`: threads parked, default 75; `FW_STARTS`: starts a row, default 300).
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_platform::{start_piped_forked, start_piped_through_step, PipedStart, Sandbox};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

fn env_or<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// A flow check's start (agora-node `flow_checks::start`): `/bin/true`, confined to its folder, its error piped, bound to its starter.
fn check(dir: &Path) -> PipedStart {
    PipedStart {
        program: "/bin/true".into(),
        args: Vec::new(),
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        cwd: Some(dir.to_path_buf()),
        sandbox: agora_platform::sandbox_supported().then(|| Sandbox {
            read: ["/usr", "/bin", "/lib", "/lib64", "/etc"]
                .map(PathBuf::from)
                .to_vec(),
            write: vec![dir.to_path_buf()],
            ..Default::default()
        }),
        pass: None,
        pipe_stderr: true,
        end_with_parent: true,
        background: false,
        scope: None,
        memory_max: None,
    }
}

#[test]
#[ignore = "a measurement: run by hand with --ignored --nocapture"]
fn a_starts_cost_at_the_nodes_shape() {
    let dir = std::env::temp_dir().join(format!("agora-forkwin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();
    let agora = Path::new(env!("CARGO_BIN_EXE_agora"));
    let threads: usize = env_or("FW_THREADS", 75);
    let starts: usize = env_or("FW_STARTS", 300);
    let stop = Arc::new(AtomicBool::new(false));
    // Parked threads, as the node's (each with its own stack mapping).
    let parked: Vec<_> = (0..threads)
        .map(|_| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(50));
                }
            })
        })
        .collect();
    let mut held: Vec<Vec<u8>> = Vec::new();
    for mb in std::env::var("FW_SIZES")
        .unwrap_or_else(|_| "30,120".into())
        .split(',')
        .map(|s| s.parse::<usize>().unwrap())
    {
        // Grow to `mb` MiB touched, in 1 MiB pieces (a heap of many allocations).
        while held.len() < mb {
            let mut v = vec![0u8; 1 << 20];
            for i in (0..v.len()).step_by(4096) {
                v[i] = 1;
            }
            held.push(v);
        }
        for row in ["posix_spawn", "flow check, forked", "flow check, step"] {
            // Another thread mapping and touching 1 MiB at a time (the allocator's mmap) meanwhile.
            let probe_stop = Arc::new(AtomicBool::new(false));
            let waits = Arc::new(Mutex::new(Vec::<f64>::new()));
            let probe = {
                let (s, w) = (probe_stop.clone(), waits.clone());
                std::thread::spawn(move || {
                    while !s.load(Ordering::Relaxed) {
                        let t = Instant::now();
                        let mut v = vec![0u8; 1 << 20];
                        for i in (0..v.len()).step_by(4096) {
                            v[i] = 1;
                        }
                        drop(std::hint::black_box(v));
                        w.lock().unwrap().push(t.elapsed().as_secs_f64() * 1e3);
                        std::thread::sleep(Duration::from_micros(200));
                    }
                })
            };
            let mut ms = Vec::with_capacity(starts);
            for _ in 0..starts {
                let t = Instant::now();
                // std's spawn returns once the child has run `exec` (or failed it); the step's start once the step accepted the plan
                // and the program runs.
                let mut child = match row {
                    "posix_spawn" => Command::new("/bin/true")
                        .stdin(Stdio::null())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped())
                        .spawn()
                        .unwrap(),
                    "flow check, forked" => start_piped_forked(&check(&dir)).unwrap(),
                    _ => start_piped_through_step(&check(&dir), agora).unwrap(),
                };
                ms.push(t.elapsed().as_secs_f64() * 1e3);
                drop(child.stdin.take());
                child.wait().unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
            probe_stop.store(true, Ordering::Relaxed);
            probe.join().unwrap();
            let mut w = waits.lock().unwrap().clone();
            let max = w.iter().copied().fold(0.0, f64::max);
            println!(
                "FW {mb} MiB, {} threads, {row:<20} start p50 {:.2} p99 {:.2} ms | another thread's 1 MiB map p50 {:.3} p99 {:.3} max {:.2} ms",
                threads + 2,
                pct(&mut ms, 0.5),
                pct(&mut ms, 0.99),
                pct(&mut w, 0.5),
                pct(&mut w, 0.99),
                max
            );
        }
    }
    stop.store(true, Ordering::Relaxed);
    for t in parked {
        t.join().unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}
