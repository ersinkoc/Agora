//! ADR-0197 section 1 (t-11275): what each running agent uses on its machine, measured by the node off the hot paths and said when it
//! moves (`AgentResources`, capability `agent.resources.v1`).
//!
//! The figures of one reading come from the agent's own scope on Linux (its cgroup, where the processes that left its tree still are) and
//! from what it started beside that scope, else from its own process and all below it; for both the machine's process table is read once a
//! round and walked from each agent (`agora_platform::ProcessTable`, never `process_tree` per agent: t-11228). This module only turns readings
//! into what is said: the CPU share since the previous reading, the highest memory seen, and whether a figure moved enough to say it.
//! It does no I/O.

use std::collections::HashMap;

use agora_protocol::v1;

/// How often the node reads its agents: every this long, all of them in one round (ADR-0197: under 1 % of one core for 50 agents. On
/// Linux, with 20 processes each, 0.42 % in scopes of their own and 0.70 % without: t-19502).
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

/// ADR-0197 section 1: the most children said of an agent, and a child's name at most (bytes); the hub drops every child of a reading
/// that names more, or a name longer or not plain (`agora_hub::projection::resources_kept`).
pub const CHILDREN: usize = 3;
pub const CHILD_NAME: usize = 64;

/// One of an agent's processes other than its own, as the node read it for [`Sampler::read`]: its start time (the system's own unit,
/// compared for equality: a pid with another start is another process), its program name (never its arguments) and its CPU time so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildRow {
    pub pid: u32,
    pub start: u64,
    pub name: String,
    pub cpu_ms: u64,
}

/// What the sampler remembers of one child: when the node first saw it (its age is counted from there: a system's start times are
/// not comparable across systems), its start time once read, and its CPU time at the last reading.
#[derive(Debug, Clone, Copy)]
struct Kid {
    first_ms: u64,
    start: Option<u64>,
    cpu: Option<(u64, u64)>,
}

#[derive(Debug, Default)]
struct Agent {
    /// The previous reading's CPU time and when it was read, for the share since then.
    last: Option<(u64, u64)>,
    peak: u64,
    said: Option<v1::AgentResources>,
    /// The figures of the latest reading, said or not (`machine_load` answers from them).
    latest: Option<v1::AgentResources>,
    /// Its processes other than its own, by pid, for the children's ages and CPU shares.
    kids: HashMap<u32, Kid>,
}

/// The node's readings of its agents, kept between rounds.
#[derive(Debug, Default)]
pub struct Sampler {
    agents: HashMap<String, Agent>,
}

impl Sampler {
    /// Takes one reading of `agent` at `now_ms` on a machine of `cpus` logical CPUs, and returns what to say when it should be said: the
    /// first figures once a CPU share can be told (the second reading), then whenever a figure moved past its step
    /// ([`moved`]) or the agent began or ceased to be busy ([`crossed`]). Nothing is said within [`READ_EVERY_MS`] of the last time.
    pub fn read(
        &mut self,
        agent: &str,
        cpus: u32,
        r: Reading,
        children: Vec<ChildRow>,
        now_ms: u64,
    ) -> Option<v1::AgentResources> {
        let a = self.agents.entry(agent.to_string()).or_default();
        a.peak = a.peak.max(r.memory_bytes).max(r.memory_peak_bytes);
        // The children first: their ages and CPU times are kept from the very first reading, before a share can be told.
        let kids = children_said(&mut a.kids, cpus, children, now_ms);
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
            children: kids,
            at_ms: now_ms,
        };
        a.latest = Some(now.clone());
        let due = match &a.said {
            None => true,
            Some(said) => {
                let since = now_ms.saturating_sub(said.at_ms);
                (since >= READ_EVERY_MS
                    && (moved(said, &now) || crossed(said.cpu_permille, now.cpu_permille, cpus)))
                    || since >= SAY_AGAIN_MS
            }
        };
        due.then(|| {
            a.said = Some(now.clone());
            now
        })
    }

    /// t-12005: takes what each running job uses (`used`, [`crate::jobs::Runner::used`]) and returns what to say, on the agents' own pace
    /// and steps ([`Self::read`]). A sampler of its own, keyed by the job: one that ended is forgotten.
    pub fn read_jobs(
        &mut self,
        cpus: u32,
        used: &[(
            crate::jobs::JobId,
            agora_core::AgentId,
            crate::jobs::run::Used,
        )],
        now_ms: u64,
    ) -> Vec<v1::JobResources> {
        let key =
            |id: &crate::jobs::JobId| id.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let keys: Vec<String> = used.iter().map(|(id, _, _)| key(id)).collect();
        self.keep_only(&keys.iter().map(String::as_str).collect::<Vec<_>>());
        let mut said = Vec::new();
        for (key, (id, agent, u)) in keys.iter().zip(used) {
            let reading = Reading {
                cpu_ms: u.cpu_ms,
                memory_bytes: u.memory_bytes,
                memory_peak_bytes: u.memory_peak_bytes,
                ..Reading::default()
            };
            if let Some(r) = self.read(key, cpus, reading, Vec::new(), now_ms) {
                said.push(v1::JobResources {
                    job_id: id.to_vec(),
                    agent_id: agent.as_str().to_owned(),
                    cpu_permille: r.cpu_permille,
                    memory_bytes: r.memory_bytes,
                    memory_peak_bytes: r.memory_peak_bytes,
                    at_ms: r.at_ms,
                });
            }
        }
        said
    }

    /// Forgets what was said, so the next reading of each agent is said again: when a hub link starts agreeing on the word (the figures
    /// read meanwhile went nowhere).
    pub fn unsay(&mut self) {
        for a in self.agents.values_mut() {
            a.said = None;
        }
    }

    /// t-11929: which of `members` (the agent's processes other than its own) to read for its children: at most [`CHILDREN`], those the
    /// node has seen longest (the lower pid first among those seen at once). A process not seen before is counted from `now_ms`; one no
    /// longer among `members` is forgotten.
    pub fn oldest_children(
        &mut self,
        agent: &str,
        members: impl IntoIterator<Item = u32>,
        now_ms: u64,
    ) -> Vec<u32> {
        let kids = &mut self.agents.entry(agent.to_string()).or_default().kids;
        let members: std::collections::BTreeSet<u32> = members.into_iter().collect();
        kids.retain(|pid, _| members.contains(pid));
        for pid in &members {
            kids.entry(*pid).or_insert(Kid {
                first_ms: now_ms,
                start: None,
                cpu: None,
            });
        }
        let mut seen: Vec<(u64, u32)> = kids.iter().map(|(pid, k)| (k.first_ms, *pid)).collect();
        seen.sort_unstable();
        seen.into_iter()
            .take(CHILDREN)
            .map(|(_, pid)| pid)
            .collect()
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

/// t-11929: the children said of a reading from `rows` (the ones [`Sampler::oldest_children`] chose, read just now): longest seen first,
/// each with its age since the node first saw it and its share of all `cpus` since its previous reading. A row whose start differs from
/// the one kept is another process on a reused pid: counted from now, with no share. A name is made plain as the hub keeps it (line
/// breaks and tabs become spaces, other control characters a visible escape, at most [`CHILD_NAME`] bytes); an empty one is not said.
fn children_said(
    kids: &mut HashMap<u32, Kid>,
    cpus: u32,
    rows: Vec<ChildRow>,
    now_ms: u64,
) -> Vec<v1::ChildProcess> {
    let mut said: Vec<(u64, u32, v1::ChildProcess)> = Vec::new();
    for row in rows {
        let k = kids.entry(row.pid).or_insert(Kid {
            first_ms: now_ms,
            start: None,
            cpu: None,
        });
        if k.start.is_some_and(|s| s != row.start) {
            *k = Kid {
                first_ms: now_ms,
                start: None,
                cpu: None,
            };
        }
        k.start = Some(row.start);
        let share = k.cpu.filter(|(_, at)| *at < now_ms).map_or(0, |(cpu, at)| {
            let capacity = (now_ms - at).saturating_mul(u64::from(cpus.max(1)));
            let used = row.cpu_ms.saturating_sub(cpu).saturating_mul(1000);
            u32::try_from((used / capacity).min(1000)).unwrap_or(1000)
        });
        k.cpu = Some((row.cpu_ms, now_ms));
        let name = plain_name(&row.name);
        if name.is_empty() {
            continue;
        }
        said.push((
            k.first_ms,
            row.pid,
            v1::ChildProcess {
                name,
                age_s: now_ms.saturating_sub(k.first_ms) / 1000,
                cpu_permille: share,
            },
        ));
    }
    said.sort_by_key(|(first, pid, _)| (*first, *pid));
    said.into_iter().take(CHILDREN).map(|(_, _, c)| c).collect()
}

/// A program's name as the hub keeps it (`resources_kept`): on one line, every hidden or control character as a visible escape, cut to
/// [`CHILD_NAME`] bytes at a character's edge.
fn plain_name(name: &str) -> String {
    let line: String = name
        .chars()
        .map(|c| {
            if c == '\n' || c == '\t' || c == '\r' {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut shown = agora_core::text::visible(line.trim());
    if shown.len() > CHILD_NAME {
        let mut end = CHILD_NAME;
        while !shown.is_char_boundary(end) {
            end -= 1;
        }
        shown.truncate(end);
    }
    shown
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

/// From this much of one core (thousandths) an agent counts as busy for a window (`busyCpu` in the web client's `net/agentLife.ts`, the
/// same line), and below [`QUIET_CORE`] as quiet again: two lines, so one that stands near the first is not said again at every reading.
const BUSY_CORE: u32 = 150;
const QUIET_CORE: u32 = 120;

/// t-19505: whether the agent passed the line between quiet and busy since its figures were last said. On a machine of many cores the
/// steps of [`moved`] are far above it (one full core of 32 is 31 permille), and a window heard of the work only with the minute's word.
/// A share is a whole number of permille and the least that is busy is 2, so quiet stays below that there.
fn crossed(said: u32, now: u32, cpus: u32) -> bool {
    let cpus = cpus.max(1);
    let busy = BUSY_CORE.div_ceil(cpus).max(2);
    let quiet = QUIET_CORE.div_ceil(cpus).min(busy - 1);
    if said >= busy {
        now < quiet
    } else {
        now >= busy
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // unwrap is allowed in tests
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    fn row(pid: u32, start: u64, name: &str, cpu_ms: u64) -> ChildRow {
        ChildRow {
            pid,
            start,
            name: name.to_string(),
            cpu_ms,
        }
    }

    /// t-11929 (ADR-0197 section 1): an agent's children are said with its figures: at most three, those the node has seen longest, each
    /// with its age since the node first saw it, its CPU share since the previous reading and its program name made plain and short
    /// enough for the hub to keep (`resources_kept`). A pid that came back with another start time is another process, counted afresh.
    #[test]
    fn an_agents_longest_running_children_are_said_with_their_age_share_and_plain_name() {
        let mut s = Sampler::default();
        // First reading at 0: two children; nothing is said before a CPU share can be told, but the node has seen them.
        assert_eq!(s.oldest_children("a", [11, 12], 0), [11, 12]);
        let first = vec![row(11, 500, "cargo", 1_000), row(12, 600, "sleep", 0)];
        assert!(s.read("a", 4, reading(1_000, GIB, 3), first, 0).is_none());
        // 10 s later two more came; the oldest three are read, the lower pid first among those seen at once.
        assert_eq!(
            s.oldest_children("a", [14, 13, 12, 11], 10_000),
            [11, 12, 13]
        );
        let long = "a-program-name-that-goes-on-well-past-the-sixty-four-bytes-the-hub-keeps";
        let second = vec![
            row(11, 500, "cargo", 3_000),
            row(12, 600, "sleep", 0),
            row(13, 700, long, 100),
        ];
        let said = s
            .read("a", 4, reading(9_000, GIB, 5), second, 10_000)
            .unwrap();
        let kids: Vec<(String, u64, u32)> = said
            .children
            .iter()
            .map(|c| (c.name.clone(), c.age_s, c.cpu_permille))
            .collect();
        assert_eq!(
            kids,
            [
                // 2 s of CPU in 10 s on 4 CPUs: 50 permille of the machine.
                ("cargo".to_string(), 10, 50),
                ("sleep".to_string(), 10, 0),
                // Seen now: no age and no share yet; the name cut to 64 bytes.
                (long[..CHILD_NAME].to_string(), 0, 0),
            ]
        );
        assert_eq!(said.children, s.latest().next().unwrap().children);
        // 11 ended and its pid came back as another program: counted from now, with no share from the old one's time.
        assert_eq!(s.oldest_children("a", [11, 12, 13], 20_000), [11, 12, 13]);
        let third = vec![
            row(11, 900, "vim\u{1b}[31m", 50_000),
            row(12, 600, "sleep", 0),
            row(13, 700, "", 200),
        ];
        s.read("a", 4, reading(17_000, GIB, 4), third, 20_000);
        let kids: Vec<(String, u64, u32)> = s
            .latest()
            .next()
            .unwrap()
            .children
            .iter()
            .map(|c| (c.name.clone(), c.age_s, c.cpu_permille))
            .collect();
        // An empty name is not said; a control character is written as a visible escape, the form the hub keeps.
        assert_eq!(
            kids,
            [
                ("sleep".to_string(), 20, 0),
                ("vim\\u{1b}[31m".to_string(), 0, 0)
            ]
        );
        // An agent that stopped is forgotten with its children.
        s.keep_only(&[]);
        assert_eq!(s.oldest_children("a", [12], 30_000), [12]);
    }

    /// t-19505: one busy core is said at once on a machine of any size, as is its end; what swings about the line is not said at each reading.
    #[test]
    fn an_agent_that_begins_or_ceases_to_be_busy_is_said_at_once() {
        // The times of the words in ten minutes of readings, each with that share of one core (thousandths).
        let words = |cpus: u32, core: &dyn Fn(u64) -> u64| {
            let (mut s, mut cpu_ms, mut said) = (Sampler::default(), 0, Vec::new());
            for round in 0..=60 {
                cpu_ms += core(round) * READ_EVERY_MS / 1000;
                let at = round * READ_EVERY_MS;
                if s.read("a", cpus, reading(cpu_ms, GIB, 3), Vec::new(), at)
                    .is_some()
                {
                    said.push(round);
                }
            }
            said
        };
        // The first figures, then the minute's word and nothing else.
        let minutes = [1, 7, 13, 19, 25, 31, 37, 43, 49, 55];
        for cpus in [1, 2, 8, 16, 32, 64, 128, 256] {
            assert_eq!(words(cpus, &|_| 5), minutes, "{cpus}: quiet");
            // One core from the 9th to the 13th reading: its end falls on no minute's word.
            let work = words(cpus, &|r| if (9..14).contains(&r) { 1000 } else { 5 });
            assert!(work.contains(&9) && work.contains(&14), "{cpus}: {work:?}");
            assert_eq!(work.len(), minutes.len() + 1, "{cpus}: {work:?}");
        }
        // Between 0.13 and 0.17 of a core in turn: the minute's word may say the lower one, and then the next says the upper.
        let near = words(10, &|r| if r % 2 == 0 { 170 } else { 130 });
        assert!(near.len() <= 2 * minutes.len(), "{near:?}");
        // The lines themselves, with the window's least of 2 permille.
        assert!(!crossed(0, 4, 32) && crossed(0, 5, 32));
        assert!(!crossed(5, 4, 32) && crossed(5, 3, 32));
        assert!(!crossed(0, 1, 256) && crossed(0, 2, 256) && crossed(2, 0, 256));
        assert!(!crossed(0, 149, 1) && crossed(0, 150, 1) && !crossed(150, 120, 1));
        assert!(crossed(150, 119, 0));
    }

    /// t-11929 (agent-249's heavy case): the cost of choosing the children of one agent with 2,000 processes (a build that forked
    /// wide), every round as the node's tick does with a few of them replaced each time.
    /// `cargo test --release -p agora-node --lib -- --ignored --nocapture oldest_children_cost`.
    #[test]
    #[ignore = "a measurement: run by hand in a release build"]
    fn oldest_children_cost() {
        let mut s = Sampler::default();
        let rounds = 200u32;
        let mut members: Vec<u32> = (10_000..12_000).collect();
        s.oldest_children("a", members.iter().copied(), 0);
        let started = std::time::Instant::now();
        for round in 1..=rounds {
            // Ten processes end and ten new ones start between two readings.
            members.drain(..10);
            let next = members.last().copied().unwrap_or(0) + 1;
            members.extend(next..next + 10);
            let picked = s.oldest_children("a", members.iter().copied(), u64::from(round) * 10_000);
            assert_eq!(picked.len(), CHILDREN);
        }
        let per = started.elapsed() / rounds;
        println!(
            "oldest_children: 2000 processes, {:.3} ms a round",
            per.as_secs_f64() * 1000.0
        );
    }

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
        assert!(s
            .read("agent-1", 4, reading(1_000, GIB, 3), Vec::new(), 0)
            .is_none());
        // 8 s of CPU time in 10 s on 4 CPUs: 200 permille.
        let said = s
            .read("agent-1", 4, reading(9_000, GIB, 3), Vec::new(), 10_000)
            .unwrap();
        assert_eq!(
            (said.cpu_permille, said.memory_bytes, said.processes),
            (200, GIB, 3)
        );
        assert_eq!(said.at_ms, 10_000);
        // More than every CPU (a counter that jumped) is still at most all of them.
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, GIB, 1), Vec::new(), 0);
        assert_eq!(
            s.read("a", 1, reading(50_000, GIB, 1), Vec::new(), 10_000)
                .unwrap()
                .cpu_permille,
            1000
        );
    }

    /// t-12005: a job's figures are said from its second reading on, when one moved or once a minute, under its own id and agent; a job
    /// that ended is forgotten, and its next namesake starts from nothing.
    #[test]
    fn a_running_jobs_figures_are_said_on_the_agents_pace() {
        use crate::jobs::run::Used;
        let used = |cpu_ms: u64, memory_bytes: u64| {
            let u = Used {
                cpu_ms,
                memory_bytes,
                memory_peak_bytes: 0,
            };
            [([7; 16], agora_core::AgentId::new("agent-1"), u)]
        };
        let mut s = Sampler::default();
        assert!(s.read_jobs(4, &used(1_000, GIB), 0).is_empty());
        let said = s.read_jobs(4, &used(9_000, 2 * GIB), 10_000);
        assert_eq!(
            said,
            [v1::JobResources {
                job_id: vec![7; 16],
                agent_id: "agent-1".into(),
                cpu_permille: 200,
                memory_bytes: 2 * GIB,
                memory_peak_bytes: 2 * GIB,
                at_ms: 10_000,
            }]
        );
        // The same again is not said before a minute.
        assert!(s.read_jobs(4, &used(17_000, 2 * GIB), 20_000).is_empty());
        assert_eq!(s.read_jobs(4, &used(57_000, 2 * GIB), 70_000).len(), 1);
        assert!(s.read_jobs(4, &[], 80_000).is_empty());
        assert!(s.read_jobs(4, &used(1, GIB), 90_000).is_empty(), "anew");
    }

    /// After the first, figures are said only when one moved past its step, and never twice within a round.
    #[test]
    fn a_figure_is_said_again_only_when_it_moved_past_its_step() {
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, 4 * GIB, 10), Vec::new(), 0);
        assert!(s
            .read("a", 1, reading(1_000, 4 * GIB, 10), Vec::new(), 10_000)
            .is_some());
        // Steady: 100 permille, the same memory and processes.
        assert!(s
            .read("a", 1, reading(2_000, 4 * GIB, 10), Vec::new(), 20_000)
            .is_none());
        // CPU up by 5 points.
        assert!(s
            .read("a", 1, reading(3_500, 4 * GIB, 10), Vec::new(), 30_000)
            .is_some());
        // Memory up by 200 MiB of 4 GiB: under both steps; then by 300 MiB: over 256 MiB.
        assert!(s
            .read(
                "a",
                1,
                reading(5_000, 4 * GIB + (200 << 20), 10),
                Vec::new(),
                40_000
            )
            .is_none());
        assert!(s
            .read(
                "a",
                1,
                reading(6_500, 4 * GIB + (300 << 20), 10),
                Vec::new(),
                50_000
            )
            .is_some());
        // Within a round of the last time: not said, whatever moved; a round later it is, since it moved from what was said.
        assert!(s
            .read("a", 1, reading(7_000, 8 * GIB, 30), Vec::new(), 55_000)
            .is_none());
        assert!(s
            .read("a", 1, reading(8_500, 8 * GIB, 30), Vec::new(), 65_000)
            .is_some());
        // Steady at 150 permille again: nothing; then five more processes.
        assert!(s
            .read("a", 1, reading(10_000, 8 * GIB, 30), Vec::new(), 75_000)
            .is_none());
        assert!(s
            .read("a", 1, reading(11_500, 8 * GIB, 35), Vec::new(), 85_000)
            .is_some());
    }

    /// A process that outlived the agent's tree is said at once, and the peak is the highest memory seen or kept by the system.
    #[test]
    fn processes_that_outlive_the_agent_and_the_peak_are_said() {
        let mut s = Sampler::default();
        s.read("a", 2, reading(0, 2 * GIB, 4), Vec::new(), 0);
        let first = s
            .read("a", 2, reading(0, 3 * GIB, 4), Vec::new(), 10_000)
            .unwrap();
        assert_eq!(first.memory_peak_bytes, 3 * GIB);
        let out = Reading {
            outliving: 1,
            memory_peak_bytes: 5 * GIB,
            ..reading(0, 3 * GIB, 4)
        };
        let said = s.read("a", 2, out, Vec::new(), 20_000).unwrap();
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
        s.read("a", 1, reading(0, GIB, 1), Vec::new(), 0);
        assert_eq!(s.latest().count(), 0);
        s.read("a", 1, reading(1_000, GIB, 1), Vec::new(), 10_000);
        assert!(
            s.read("a", 1, reading(2_000, GIB, 2), Vec::new(), 20_000)
                .is_none(),
            "steady: not said"
        );
        assert_eq!(s.latest().map(|r| r.processes).collect::<Vec<_>>(), [2]);
    }

    /// What was said before a link agreed is said again once it does.
    #[test]
    fn unsaying_makes_the_next_reading_said() {
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, GIB, 1), Vec::new(), 0);
        assert!(s
            .read("a", 1, reading(1_000, GIB, 1), Vec::new(), 10_000)
            .is_some());
        assert!(s
            .read("a", 1, reading(2_000, GIB, 1), Vec::new(), 20_000)
            .is_none());
        s.unsay();
        assert!(s
            .read("a", 1, reading(3_000, GIB, 1), Vec::new(), 30_000)
            .is_some());
    }

    /// A steady agent's figures are said again once a minute, never more often.
    #[test]
    fn a_steady_agent_is_said_again_once_a_minute() {
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, GIB, 1), Vec::new(), 0);
        assert!(s
            .read("a", 1, reading(1_000, GIB, 1), Vec::new(), 10_000)
            .is_some());
        for t in (20_000..70_000).step_by(10_000) {
            assert!(
                s.read("a", 1, reading(t / 10, GIB, 1), Vec::new(), t)
                    .is_none(),
                "{t}"
            );
        }
        assert!(
            s.read("a", 1, reading(7_000, GIB, 1), Vec::new(), 70_000)
                .is_some(),
            "a minute after the last"
        );
    }

    /// An agent that stopped is forgotten, so its next run starts from nothing.
    #[test]
    fn a_stopped_agent_is_forgotten() {
        let mut s = Sampler::default();
        s.read("a", 1, reading(0, GIB, 1), Vec::new(), 0);
        s.read("b", 1, reading(0, GIB, 1), Vec::new(), 0);
        s.keep_only(&["b"]);
        assert!(s
            .read("a", 1, reading(5_000, GIB, 1), Vec::new(), 10_000)
            .is_none());
        assert!(s
            .read("b", 1, reading(5_000, GIB, 1), Vec::new(), 10_000)
            .is_some());
    }
}
