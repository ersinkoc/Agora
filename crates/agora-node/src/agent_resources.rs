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

/// ADR-0197 section 1: an agent's figures are said again this long after the last time even when nothing moved, so a window can tell a
/// current reading from a stale one.
pub const SAY_AGAIN_MS: u64 = 60_000;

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
    /// The figures of the latest reading, said or not (`machine_load` answers from them).
    latest: Option<v1::AgentResources>,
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
        a.latest = Some(now.clone());
        let due = match &a.said {
            None => true,
            Some(said) => {
                let since = now_ms.saturating_sub(said.at_ms);
                (since >= READ_EVERY_MS && moved(said, &now)) || since >= SAY_AGAIN_MS
            }
        };
        due.then(|| {
            a.said = Some(now.clone());
            now
        })
    }

    /// Forgets what was said, so the next reading of each agent is said again: when a hub link starts agreeing on the word (the figures
    /// read meanwhile went nowhere).
    pub fn unsay(&mut self) {
        for a in self.agents.values_mut() {
            a.said = None;
        }
    }

    /// The latest figures of each agent read at least twice, said or not.
    pub fn latest(&self) -> impl Iterator<Item = &v1::AgentResources> {
        self.agents.values().filter_map(|a| a.latest.as_ref())
    }

    /// Forgets every agent not in `running` (one that stopped: a new run starts from nothing).
    pub fn keep_only(&mut self, running: &[&str]) {
        self.agents.retain(|id, _| running.contains(&id.as_str()));
    }
}

/// ADR-0197 section 5 step 2 (t-11275): what `machine_load` answers from, as the node's supervision tick last wrote it: the machine's
/// last reading (ADR-0136) and each running agent's latest figures. Never a reading of its own.
#[derive(Debug, Default, Clone)]
pub struct LoadView {
    pub machine: Option<MachineLoad>,
    pub agents: Vec<v1::AgentResources>,
}

/// The machine's figures `machine_load` gives (ADR-0136's reading, at most 30 s old), with the 1-minute load average where the system
/// keeps one (Linux).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MachineLoad {
    pub cpus: u32,
    pub cpu_busy_permille: u32,
    pub memory_total_bytes: u64,
    pub memory_available_bytes: u64,
    pub load_avg_1m: Option<f64>,
    pub at_ms: u64,
}

/// `machine_load` answers nothing from a machine reading older than this (2 minutes; the tick writes one every 10 s).
pub const LOAD_STALE_MS: u64 = 120_000;

/// `machine_load`'s advisory words: the machine's CPU at or over this share is `cpu`.
pub const BUSY_CPU_PERMILLE: u32 = 850;
/// ... and memory available under this share of the total is `memory`.
pub const BUSY_MEMORY_FREE_PERMILLE: u64 = 150;

/// `machine_load`'s answer for the caller `me` (ADR-0197 section 5 step 2, the leader's shape of 2026-12-20): the machine's figures, the
/// agents of the caller's own project on this machine (each by id, the caller marked), the other projects' agents as totals only (project
/// isolation: no id or name of another project), and the advisory `busy` words. `project_of` says an agent's project (`None` or empty:
/// unknown, counted with the others: two agents with no project are not one project). `None` before the machine's first
/// reading, and when that reading is older than [`LOAD_STALE_MS`] at `now_ms` (a node whose tick stalled never says "idle" forever).
pub fn load_answer(
    view: &LoadView,
    me: &str,
    now_ms: u64,
    project_of: impl Fn(&str) -> Option<String>,
) -> Option<serde_json::Value> {
    use serde_json::json;
    let m = view
        .machine
        .as_ref()
        .filter(|m| now_ms.saturating_sub(m.at_ms) <= LOAD_STALE_MS)?;
    let known = |agent: &str| project_of(agent).filter(|p| !p.is_empty());
    let mine = known(me);
    let mut agents: Vec<&v1::AgentResources> = Vec::new();
    let (mut others, mut others_cpu, mut others_memory) = (0u32, 0u32, 0u64);
    for a in &view.agents {
        if mine.is_some() && known(&a.agent_id) == mine {
            agents.push(a);
        } else {
            others += 1;
            others_cpu = others_cpu.saturating_add(a.cpu_permille);
            others_memory = others_memory.saturating_add(a.memory_bytes);
        }
    }
    agents.sort_by(|a, b| {
        b.cpu_permille
            .cmp(&a.cpu_permille)
            .then(a.agent_id.cmp(&b.agent_id))
    });
    let mut busy = Vec::new();
    if m.cpu_busy_permille >= BUSY_CPU_PERMILLE {
        busy.push("cpu");
    }
    if m.memory_total_bytes > 0
        && m.memory_available_bytes.saturating_mul(1000)
            < m.memory_total_bytes
                .saturating_mul(BUSY_MEMORY_FREE_PERMILLE)
    {
        busy.push("memory");
    }
    let mut answer = json!({
        "cpus": m.cpus,
        "cpu_busy_permille": m.cpu_busy_permille,
        "memory_total_bytes": m.memory_total_bytes,
        "memory_available_bytes": m.memory_available_bytes,
        "at_ms": m.at_ms,
        "busy": busy,
        "agents": agents.iter().map(|a| json!({
            "agent_id": a.agent_id,
            "you": a.agent_id == me,
            "cpu_permille": a.cpu_permille,
            "memory_bytes": a.memory_bytes,
            "processes": a.processes,
            "outliving": a.outliving,
        })).collect::<Vec<_>>(),
        "others": {"agents": others, "cpu_permille": others_cpu.min(1000), "memory_bytes": others_memory},
    });
    if let Some(load) = m.load_avg_1m.filter(|l| l.is_finite() && *l >= 0.0) {
        answer["load_avg_1m"] = json!((load * 100.0).round() / 100.0);
    }
    Some(answer)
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

    fn load_view() -> LoadView {
        let agent = |id: &str, cpu: u32, memory_bytes: u64| v1::AgentResources {
            agent_id: id.into(),
            cpu_permille: cpu,
            memory_bytes,
            processes: 3,
            ..Default::default()
        };
        LoadView {
            machine: Some(MachineLoad {
                cpus: 8,
                cpu_busy_permille: 400,
                memory_total_bytes: 32 * GIB,
                memory_available_bytes: 16 * GIB,
                load_avg_1m: Some(2.345),
                at_ms: 9_000,
            }),
            agents: vec![
                agent("agent-1", 100, GIB),
                agent("agent-2", 300, 2 * GIB),
                agent("agent-3", 200, 4 * GIB),
                agent("agent-4", 50, GIB),
            ],
        }
    }

    fn project(agent: &str) -> Option<String> {
        match agent {
            "agent-1" | "agent-2" => Some("p".into()),
            "agent-3" => Some("q".into()),
            _ => None,
        }
    }

    /// ADR-0197 step 2 of section 5 (the leader's shape): the caller's own project's agents by id, busiest first, the caller marked;
    /// another project's agents only as totals, never by id; the machine's figures with its load average.
    #[test]
    fn machine_load_names_only_the_callers_project_and_totals_the_rest() {
        let a = load_answer(&load_view(), "agent-1", 9_000, project).unwrap();
        let ids: Vec<&str> = a["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["agent_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["agent-2", "agent-1"]);
        assert_eq!(a["agents"][1]["you"], true);
        assert_eq!(a["agents"][0]["you"], false);
        assert_eq!(a["others"]["agents"], 2);
        assert_eq!(a["others"]["cpu_permille"], 250);
        assert_eq!(a["others"]["memory_bytes"], 5 * GIB);
        assert!(
            !a.to_string().contains("agent-3") && !a.to_string().contains("agent-4"),
            "{a}"
        );
        assert_eq!(
            (a["cpus"].as_u64(), a["load_avg_1m"].as_f64()),
            (Some(8), Some(2.35))
        );
        assert_eq!(a["busy"], serde_json::json!([]));
        // A caller with no known project sees every agent as the others'.
        let lone = load_answer(&load_view(), "agent-9", 9_000, project).unwrap();
        assert_eq!(
            (
                lone["agents"].as_array().unwrap().len(),
                &lone["others"]["agents"]
            ),
            (0, &serde_json::json!(4))
        );
    }

    /// An empty project is unknown on both sides, so two agents with no project never see each other by id.
    #[test]
    fn agents_with_no_project_do_not_see_each_other() {
        let none = |agent: &str| match agent {
            "agent-1" | "agent-2" => Some(String::new()),
            _ => None,
        };
        let a = load_answer(&load_view(), "agent-1", 9_000, none).unwrap();
        let ids: Vec<&str> = a["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["agent_id"].as_str().unwrap())
            .collect();
        assert!(ids.is_empty(), "{ids:?}");
        assert_eq!(a["others"]["agents"], 4);
        assert!(!a.to_string().contains("agent-2"), "{a}");
    }

    /// The advisory words: CPU at 85 % or more is `cpu`, memory available under 15 % is `memory`; no load average where the system keeps
    /// none; nothing before the machine's first reading.
    #[test]
    fn machine_load_says_busy_by_its_thresholds() {
        let mut v = load_view();
        let m = v.machine.as_mut().unwrap();
        m.cpu_busy_permille = 849;
        // A total whose 15 % is whole, so the boundary is exact.
        m.memory_total_bytes = 100 * GIB;
        m.memory_available_bytes = 15 * GIB;
        m.load_avg_1m = None;
        let a = load_answer(&v, "agent-1", 9_000, project).unwrap();
        assert_eq!(a["busy"], serde_json::json!([]));
        assert!(a.get("load_avg_1m").is_none());
        let m = v.machine.as_mut().unwrap();
        m.cpu_busy_permille = 850;
        m.memory_available_bytes = 15 * GIB - 1;
        assert_eq!(
            load_answer(&v, "agent-1", 9_000, project).unwrap()["busy"],
            serde_json::json!(["cpu", "memory"])
        );
        // A reading older than two minutes is not given: a stalled tick answers nothing rather than an old "idle".
        assert!(load_answer(&v, "agent-1", 9_000 + LOAD_STALE_MS, project).is_some());
        assert!(load_answer(&v, "agent-1", 9_001 + LOAD_STALE_MS, project).is_none());
        v.machine = None;
        assert!(load_answer(&v, "agent-1", 9_000, project).is_none());
    }

    /// Every reading's figures are the latest, said or not; an agent read once has none yet.
    #[test]
    fn the_latest_figures_are_kept_whether_said_or_not() {
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, GIB, 1), 0);
        assert_eq!(s.latest().count(), 0);
        s.read("a", 1, reading(1_000, GIB, 1), 10_000);
        assert!(
            s.read("a", 1, reading(2_000, GIB, 2), 20_000).is_none(),
            "steady: not said"
        );
        assert_eq!(s.latest().map(|r| r.processes).collect::<Vec<_>>(), [2]);
    }

    /// What was said before a link agreed is said again once it does.
    #[test]
    fn unsaying_makes_the_next_reading_said() {
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, GIB, 1), 0);
        assert!(s.read("a", 1, reading(1_000, GIB, 1), 10_000).is_some());
        assert!(s.read("a", 1, reading(2_000, GIB, 1), 20_000).is_none());
        s.unsay();
        assert!(s.read("a", 1, reading(3_000, GIB, 1), 30_000).is_some());
    }

    /// A steady agent's figures are said again once a minute, never more often.
    #[test]
    fn a_steady_agent_is_said_again_once_a_minute() {
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, GIB, 1), 0);
        assert!(s.read("a", 1, reading(1_000, GIB, 1), 10_000).is_some());
        for t in (20_000..70_000).step_by(10_000) {
            assert!(s.read("a", 1, reading(t / 10, GIB, 1), t).is_none(), "{t}");
        }
        assert!(
            s.read("a", 1, reading(7_000, GIB, 1), 70_000).is_some(),
            "a minute after the last"
        );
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
