//! ADR-0197 section 1 (t-11275): what each running agent uses on its machine, measured by the node off the hot paths and said when it
//! moves (`AgentResources`, capability `agent.resources.v1`).
//!
//! The figures of one reading come from the agent's own scope on Linux (its cgroup: a few small files whatever its number of
//! processes, and the processes that left its tree are still there), else from one reading of the machine's process table walked from
//! the agent's own process (`agora_platform::ProcessTable`, never `process_tree` per agent: t-11228). This module only turns readings
//! into what is said: the CPU share since the previous reading, the highest memory seen, and whether a figure moved enough to say it.
//! It does no I/O.

use std::collections::HashMap;

use agora_protocol::v1;

/// How often the node reads its agents: every this long, all of them in one round (ADR-0197: under 1 % of one core for 50 agents, at
/// most 0.09 % on Linux by their scopes).
pub const READ_EVERY_MS: u64 = 10_000;

/// What one reading of an agent found: its CPU time so far and memory, its processes, and how many of them left its process tree (0
/// where that cannot be known).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reading {
    pub cpu_ms: u64,
    pub memory_bytes: u64,
    /// The highest memory the system kept for it (0 where it keeps none; the sampler keeps its own then).
    pub memory_peak_bytes: u64,
    pub processes: u32,
    pub outliving: u32,
}

#[derive(Debug, Default)]
struct Agent {
    /// The previous reading's CPU time and when it was read, for the share since then.
    last: Option<(u64, u64)>,
    peak: u64,
    said: Option<v1::AgentResources>,
}

/// The node's readings of its agents, kept between rounds.
#[derive(Debug, Default)]
pub struct Sampler {
    agents: HashMap<String, Agent>,
}

impl Sampler {
    /// Takes one reading of `agent` at `now_ms` on a machine of `cpus` logical CPUs, and returns what to say when it should be said: the
    /// first figures once a CPU share can be told (the second reading), then whenever a figure moved past its step
    /// ([`moved`]). Nothing is said within [`READ_EVERY_MS`] of the last time.
    pub fn read(
        &mut self,
        agent: &str,
        cpus: u32,
        r: Reading,
        now_ms: u64,
    ) -> Option<v1::AgentResources> {
        let a = self.agents.entry(agent.to_string()).or_default();
        a.peak = a.peak.max(r.memory_bytes).max(r.memory_peak_bytes);
        let last = a.last.replace((r.cpu_ms, now_ms));
        let (cpu_ms, at_ms) = last?;
        let elapsed = now_ms.checked_sub(at_ms).filter(|e| *e > 0)?;
        let used = r.cpu_ms.saturating_sub(cpu_ms);
        let capacity = elapsed.saturating_mul(u64::from(cpus.max(1)));
        let cpu_permille =
            u32::try_from((used.saturating_mul(1000) / capacity).min(1000)).unwrap_or(1000);
        let now = v1::AgentResources {
            agent_id: agent.to_string(),
            cpu_permille,
            memory_bytes: r.memory_bytes,
            memory_peak_bytes: a.peak,
            processes: r.processes,
            outliving: r.outliving,
            children: Vec::new(),
            at_ms: now_ms,
        };
        let due = match &a.said {
            None => true,
            Some(said) => now_ms.saturating_sub(said.at_ms) >= READ_EVERY_MS && moved(said, &now),
        };
        due.then(|| {
            a.said = Some(now.clone());
            now
        })
    }

    /// Forgets every agent not in `running` (one that stopped: a new run starts from nothing).
    pub fn keep_only(&mut self, running: &[&str]) {
        self.agents.retain(|id, _| running.contains(&id.as_str()));
    }
}

/// Whether `now` moved enough from what was said to say it again (ADR-0197 section 1): CPU by 5 points (50 permille), memory by a quarter
/// or 256 MiB, the process count by 5, and any change in the processes that outlived the agent's tree.
pub fn moved(said: &v1::AgentResources, now: &v1::AgentResources) -> bool {
    let memory = said.memory_bytes.abs_diff(now.memory_bytes);
    said.cpu_permille.abs_diff(now.cpu_permille) >= 50
        || memory > said.memory_bytes / 4
        || memory > 256 << 20
        || said.processes.abs_diff(now.processes) >= 5
        || said.outliving != now.outliving
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // unwrap is allowed in tests
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    fn reading(cpu_ms: u64, memory_bytes: u64, processes: u32) -> Reading {
        Reading {
            cpu_ms,
            memory_bytes,
            processes,
            ..Reading::default()
        }
    }

    /// The first reading only starts the count; the second says the CPU share since it, of all the machine's CPUs.
    #[test]
    fn the_cpu_share_is_of_all_cpus_since_the_previous_reading() {
        let mut s = Sampler::default();
        assert!(s.read("agent-1", 4, reading(1_000, GIB, 3), 0).is_none());
        // 8 s of CPU time in 10 s on 4 CPUs: 200 permille.
        let said = s
            .read("agent-1", 4, reading(9_000, GIB, 3), 10_000)
            .unwrap();
        assert_eq!(
            (said.cpu_permille, said.memory_bytes, said.processes),
            (200, GIB, 3)
        );
        assert_eq!(said.at_ms, 10_000);
        // More than every CPU (a counter that jumped) is still at most all of them.
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, GIB, 1), 0);
        assert_eq!(
            s.read("a", 1, reading(50_000, GIB, 1), 10_000)
                .unwrap()
                .cpu_permille,
            1000
        );
    }

    /// After the first, figures are said only when one moved past its step, and never twice within a round.
    #[test]
    fn a_figure_is_said_again_only_when_it_moved_past_its_step() {
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, 4 * GIB, 10), 0);
        assert!(s
            .read("a", 1, reading(1_000, 4 * GIB, 10), 10_000)
            .is_some());
        // Steady: 100 permille, the same memory and processes.
        assert!(s
            .read("a", 1, reading(2_000, 4 * GIB, 10), 20_000)
            .is_none());
        // CPU up by 5 points.
        assert!(s
            .read("a", 1, reading(3_500, 4 * GIB, 10), 30_000)
            .is_some());
        // Memory up by 200 MiB of 4 GiB: under both steps; then by 300 MiB: over 256 MiB.
        assert!(s
            .read("a", 1, reading(5_000, 4 * GIB + (200 << 20), 10), 40_000)
            .is_none());
        assert!(s
            .read("a", 1, reading(6_500, 4 * GIB + (300 << 20), 10), 50_000)
            .is_some());
        // Within a round of the last time: not said, whatever moved; a round later it is, since it moved from what was said.
        assert!(s
            .read("a", 1, reading(7_000, 8 * GIB, 30), 55_000)
            .is_none());
        assert!(s
            .read("a", 1, reading(8_500, 8 * GIB, 30), 65_000)
            .is_some());
        // Steady at 150 permille again: nothing; then five more processes.
        assert!(s
            .read("a", 1, reading(10_000, 8 * GIB, 30), 75_000)
            .is_none());
        assert!(s
            .read("a", 1, reading(11_500, 8 * GIB, 35), 85_000)
            .is_some());
    }

    /// A process that outlived the agent's tree is said at once, and the peak is the highest memory seen or kept by the system.
    #[test]
    fn processes_that_outlive_the_agent_and_the_peak_are_said() {
        let mut s = Sampler::default();
        s.read("a", 2, reading(0, 2 * GIB, 4), 0);
        let first = s.read("a", 2, reading(0, 3 * GIB, 4), 10_000).unwrap();
        assert_eq!(first.memory_peak_bytes, 3 * GIB);
        let out = Reading {
            outliving: 1,
            memory_peak_bytes: 5 * GIB,
            ..reading(0, 3 * GIB, 4)
        };
        let said = s.read("a", 2, out, 20_000).unwrap();
        assert_eq!((said.outliving, said.memory_peak_bytes), (1, 5 * GIB));
    }

    /// An agent that stopped is forgotten, so its next run starts from nothing.
    #[test]
    fn a_stopped_agent_is_forgotten() {
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, GIB, 1), 0);
        s.read("b", 1, reading(0, GIB, 1), 0);
        s.keep_only(&["b"]);
        assert!(s.read("a", 1, reading(5_000, GIB, 1), 10_000).is_none());
        assert!(s.read("b", 1, reading(5_000, GIB, 1), 10_000).is_some());
    }
}
