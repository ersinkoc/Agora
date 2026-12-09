//! Where a scenario's CPU goes, by thread (t-4633): `agora-bench run --threads` prints each terminal scenario's CPU per MB split by
//! thread name (the PTY readers, the parsers or the node's terminal actors, the subscribers), over a window of the run in which the
//! bytes are counted too. Read from `/proc/self/task/*/schedstat` (time on a CPU, in nanoseconds); where that does not exist (macOS,
//! Windows) there is no breakdown, and the scenario's result is the same either way.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, Scope, ScopedJoinHandle};
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(false);

/// Turn the breakdown on for the scenarios run from now on (`--threads`).
pub fn enable() {
    ON.store(true, Ordering::Relaxed);
}

/// Nanoseconds on a CPU so far, summed by thread name; empty where the system does not say.
pub fn sample() -> BTreeMap<String, u64> {
    let mut by_name = BTreeMap::new();
    let Ok(dir) = std::fs::read_dir("/proc/self/task") else {
        return by_name;
    };
    for task in dir.flatten() {
        let path = task.path();
        let Ok(name) = std::fs::read_to_string(path.join("comm")) else {
            continue;
        };
        let ns = std::fs::read_to_string(path.join("schedstat"))
            .ok()
            .and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok());
        if let Some(ns) = ns {
            *by_name.entry(name.trim().to_string()).or_insert(0) += ns;
        }
    }
    by_name
}

/// The CPU of each thread name per MB that passed between two samples.
#[derive(Debug, Clone, PartialEq)]
pub struct Breakdown {
    /// MB counted between the samples.
    pub mb: f64,
    /// Seconds between them.
    pub secs: f64,
    /// Milliseconds of CPU per MB, by thread name (threads that used none are left out).
    pub ms_per_mb: Vec<(String, f64)>,
}

impl Breakdown {
    /// From the samples `a` and `b`, taken `secs` apart, with `bytes` counted between them. `None` without samples or bytes.
    pub fn between(
        a: &BTreeMap<String, u64>,
        b: &BTreeMap<String, u64>,
        bytes: u64,
        secs: f64,
    ) -> Option<Self> {
        if b.is_empty() || bytes == 0 {
            return None;
        }
        let mb = bytes as f64 / 1e6;
        let ms_per_mb = b
            .iter()
            .map(|(name, ns)| {
                let used = ns.saturating_sub(a.get(name).copied().unwrap_or(0));
                (name.clone(), used as f64 / 1e6 / mb)
            })
            .filter(|(_, ms)| *ms >= 0.005)
            .collect();
        Some(Self {
            mb,
            secs,
            ms_per_mb,
        })
    }

    /// All threads' milliseconds per MB together.
    pub fn total(&self) -> f64 {
        self.ms_per_mb.iter().map(|(_, ms)| ms).sum()
    }

    /// One line for the scenario `name`.
    pub fn line(&self, name: &str) -> String {
        let parts: Vec<String> = self
            .ms_per_mb
            .iter()
            .map(|(t, ms)| format!("{t} {ms:.2}"))
            .collect();
        format!(
            "{name}: {:.1} MB/s, {:.2} ms of CPU per MB ({})",
            self.mb / self.secs,
            self.total(),
            parts.join(", ")
        )
    }
}

/// When the breakdown is on, samples from half a second after `start` (the terminals are running) to a tenth of a second before
/// `deadline` (none has stopped yet), counting what `bytes` gained meanwhile, and prints the line for `name` to stderr when joined.
pub fn window<'s>(
    s: &'s Scope<'s, '_>,
    name: &'s str,
    start: Instant,
    deadline: Instant,
    bytes: &'s AtomicU64,
) -> Option<ScopedJoinHandle<'s, ()>> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    let from = start + Duration::from_millis(500);
    let to = deadline.checked_sub(Duration::from_millis(100))?;
    if to <= from {
        return None;
    }
    Some(s.spawn(move || {
        thread::sleep(from.saturating_duration_since(Instant::now()));
        let (a, b0, t0) = (sample(), bytes.load(Ordering::Relaxed), Instant::now());
        thread::sleep(to.saturating_duration_since(Instant::now()));
        let (b, b1) = (sample(), bytes.load(Ordering::Relaxed));
        if let Some(d) = Breakdown::between(&a, &b, b1 - b0, t0.elapsed().as_secs_f64()) {
            eprintln!("{}", d.line(name));
        }
    }))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn a_breakdown_divides_each_threads_cpu_by_the_bytes_between_the_samples() {
        let a = BTreeMap::from([("reader".to_string(), 1_000_000), ("parser".to_string(), 0)]);
        let b = BTreeMap::from([
            ("reader".to_string(), 3_000_000),
            ("parser".to_string(), 8_000_000),
            ("idle".to_string(), 1_000),
        ]);
        let d = Breakdown::between(&a, &b, 2_000_000, 0.5).expect("a breakdown");
        assert_eq!(
            d.ms_per_mb,
            vec![("parser".to_string(), 4.0), ("reader".to_string(), 1.0)]
        );
        assert_eq!(d.total(), 5.0);
        assert_eq!(
            d.line("x"),
            "x: 4.0 MB/s, 5.00 ms of CPU per MB (parser 4.00, reader 1.00)"
        );
        assert_eq!(Breakdown::between(&a, &b, 0, 0.5), None);
        assert_eq!(Breakdown::between(&a, &BTreeMap::new(), 5, 0.5), None);
    }
}
