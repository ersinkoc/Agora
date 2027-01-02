//! The node's background work: memory, git watching, resume rounds, workspace cleaning, chat events, and taking up held agents.

use super::*;
use crate::folder_look::Looks;
use crate::folder_place::Place;
use crate::ledger::NotBroughtBack;

/// After a fall in the number of running agents, wait for a stable count.
/// An increase cancels the request. Another fall starts the wait again.
#[derive(Default)]
pub(super) struct IdleMemory {
    running: u32,
    quiet_since: Option<Instant>,
    last: Option<Instant>,
}

impl IdleMemory {
    pub(super) fn due(&mut self, now: Instant, running: u32) -> bool {
        if running != self.running {
            self.quiet_since = (running < self.running).then_some(now);
            self.running = running;
        }
        let Some(since) = self.quiet_since else {
            return false;
        };
        if now.duration_since(since) < Duration::from_secs(30)
            || self
                .last
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(300))
        {
            return false;
        }
        self.last = Some(now);
        self.quiet_since = None;
        true
    }
}

/// How often the memory of running agents is measured between changes in their number.
pub(super) const MEMORY_CHECK: Duration = Duration::from_secs(30);

/// Resident memory of every process at or below `roots` (each running agent's own process tree), counted once each. A process that
/// cannot be read (gone, or not ours to read) counts as nothing. The trees come from one reading of the process table (t-11228).
pub(super) fn agents_memory(roots: &[u32]) -> u64 {
    let Ok(table) = agora_platform::ProcessTable::read() else {
        return 0;
    };
    let mut seen = std::collections::HashSet::new();
    let mut total = 0u64;
    for root in roots {
        let Ok(tree) = table.tree(*root) else {
            continue;
        };
        for p in tree {
            if seen.insert(p.pid) {
                total += agora_platform::process_stats(p.pid).map_or(0, |s| s.rss_bytes);
            }
        }
    }
    total
}

/// ADR-0197 (t-11275): one reading of what each running agent uses, from `roots` (each agent's own process). An agent in a scope of its
/// own (Linux with a user manager) is read from its cgroup, and one on Windows from the job Agora made for it (t-11529); both also hold
/// the processes that left its tree. Any other is read from one
/// reading of the process table walked from its process, each member's CPU time and memory summed; the CPU time with that of the
/// processes below it that ended and were collected, or a build, which is thousands of short programs, would read as next to nothing
/// (t-19502, [`Used`]). An agent whose process cannot be read is left out. A scope counts as the agent's own only
/// when it was named for that agent and the agent alone was started into it ([`own_scope`]): a node that itself runs in an agent's scope
/// (a test, an agent's own node) never reads that scope as each of its agents'.
///
/// What an agent starts in a scope of its own (`systemd-run --user --scope` with a memory limit) is in its tree and not in its scope, and
/// is counted beside it ([`Used`], t-19502), so the process table is read at every round where a scope is. `memos` keeps each scope's
/// last answers, for that and for which of its processes outlived the agent's tree ([`outliving_step`]). The memos of agents not in
/// `roots` are dropped. A process at or below another agent's own counts for that agent alone, unless it stands in this one's scope.
pub(super) fn agent_readings(
    roots: &[(AgentId, u32)],
    memos: &mut std::collections::HashMap<AgentId, ScopeMemo>,
    sampler: &mut crate::agent_resources::Sampler,
    now_ms: u64,
) -> Vec<(
    AgentId,
    crate::agent_resources::Reading,
    Vec<crate::agent_resources::ChildRow>,
)> {
    use crate::agent_resources::Reading;
    // t-11929: an agent's children (its processes other than its own) for the sampler: only the few it will say are read, each by its
    // start time, program name (never arguments) and CPU time; one that ended meanwhile is left out.
    let mut children = |agent: &AgentId, root: u32, members: &mut dyn Iterator<Item = u32>| {
        let members: Vec<u32> = members.filter(|p| *p != root).collect();
        sampler
            .oldest_children(agent.as_str(), members, now_ms)
            .into_iter()
            .filter_map(|pid| {
                let start = agora_platform::process_start_time(pid)?;
                let name = agora_platform::process_name(pid).ok()?;
                let cpu = agora_platform::process_stats(pid).ok()?;
                // The pid-reuse guard: a child that ended between these reads may have left its pid to another process, whose name and
                // CPU time would then be said as this one's. The same start after the reads keeps it (the sampler keys each child by it).
                (agora_platform::process_start_time(pid)? == start).then_some(())?;
                Some(crate::agent_resources::ChildRow {
                    pid,
                    start,
                    name,
                    // Seconds of CPU as the system counts them, to whole milliseconds.
                    cpu_ms: (cpu.cpu_seconds * 1000.0) as u64,
                })
            })
            .collect::<Vec<_>>()
    };
    memos.retain(|agent, _| roots.iter().any(|(a, _)| a == agent));
    let mut table: Option<Option<agora_platform::ProcessTable>> = None;
    let mut out = Vec::with_capacity(roots.len());
    for (agent, root) in roots {
        // The agent's own aggregate: its scope's cgroup (Linux), or the job Agora made for it (Windows, t-11529: read by the job's name,
        // no handle kept). Either holds the processes that left the agent's tree; the peak is the system's where it keeps one (a job's
        // counts commit, not memory in use, so it is left to the sampler).
        let own = agora_platform::agent_scope_usage(*root)
            .filter(|s| own_scope(&s.unit, agent.as_str(), *root, std::process::id()))
            .map(|s| {
                (
                    Some(s.unit),
                    s.pids,
                    s.cpu_usec,
                    s.memory_bytes,
                    s.memory_peak_bytes,
                )
            })
            .or_else(|| {
                agora_platform::agent_job_reading(*root)
                    .map(|j| (None, j.pids, j.cpu_usec, j.memory_bytes, 0))
            });
        if let Some((unit, members, cpu_usec, memory_bytes, memory_peak_bytes)) = own {
            let pids: std::collections::BTreeSet<u32> = members.iter().copied().collect();
            let mut outside = memos
                .get(agent)
                .map(|m| m.outside.clone())
                .unwrap_or_default();
            let mut beside = Beside::default();
            if let Some(unit) = &unit {
                if let Some(Ok(tree)) = table
                    .get_or_insert_with(|| agora_platform::ProcessTable::read().ok())
                    .as_ref()
                    .map(|t| t.tree(*root))
                {
                    beside = beside_scope(own_part(tree, *root, roots), &pids, unit);
                    outside.take(std::mem::take(&mut beside.jobs), |pid| {
                        agora_platform::process_cpu_usec(pid).ok()
                    });
                }
            }
            let (outliving, mut memo) = outliving_step(&pids, memos.get(agent), || {
                let tree: std::collections::BTreeSet<u32> = table
                    .get_or_insert_with(|| agora_platform::ProcessTable::read().ok())
                    .as_ref()?
                    .tree(*root)
                    .ok()?
                    .into_iter()
                    .map(|p| p.pid)
                    .collect();
                (!tree.is_empty()).then_some(tree)
            });
            let beside_cpu = outside.cpu_usec;
            memo.outside = outside;
            memo.walked = memos
                .get(agent)
                .map(|m| m.walked.clone())
                .unwrap_or_default();
            memos.insert(agent.clone(), memo);
            let kids = children(agent, *root, &mut pids.iter().chain(&beside.pids).copied());
            out.push((
                agent.clone(),
                Reading {
                    cpu_ms: cpu_usec.saturating_add(beside_cpu) / 1000,
                    memory_bytes: memory_bytes.saturating_add(beside.memory_bytes),
                    memory_peak_bytes,
                    processes: u32::try_from(pids.len() + beside.pids.len()).unwrap_or(u32::MAX),
                    outliving,
                },
                kids,
            ));
            continue;
        }
        let Some(Ok(tree)) = table
            .get_or_insert_with(|| agora_platform::ProcessTable::read().ok())
            .as_ref()
            .map(|t| t.tree(*root))
        else {
            continue;
        };
        let tree = own_part(tree, *root, roots);
        let mut r = Reading {
            processes: u32::try_from(tree.len()).unwrap_or(u32::MAX),
            ..Reading::default()
        };
        let kids = children(agent, *root, &mut tree.iter().map(|p| p.pid));
        let mut members = Members::new();
        for p in tree {
            if let Ok(s) = agora_platform::process_stats(p.pid) {
                r.memory_bytes = r.memory_bytes.saturating_add(s.rss_bytes);
            }
            if let Ok(used) = agora_platform::process_cpu_usec(p.pid) {
                members.insert(p.pid, used);
            }
        }
        // Another process as the agent's own is another run: counted from its start.
        let walked = &mut memos.entry(agent.clone()).or_default().walked;
        walked.take([((*root, 0), members)].into(), |pid| {
            agora_platform::process_cpu_usec(pid).ok()
        });
        r.cpu_ms = walked.cpu_usec / 1000;
        out.push((agent.clone(), r, kids));
    }
    out
}

/// What a scope's last reading found: the processes it held, those outside the agent's tree at two readings in a row (`confirmed`, what
/// is said), and those outside it at the last reading only (`pending`).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct ScopeMemo {
    pub(super) pids: std::collections::BTreeSet<u32>,
    pub(super) confirmed: std::collections::BTreeSet<u32>,
    pub(super) pending: std::collections::BTreeSet<u32>,
    /// What its processes outside the scope used.
    pub(super) outside: Used,
    /// What all its processes used at the readings where it had no scope of its own.
    pub(super) walked: Used,
}

/// One part of an agent's processes, by its topmost one: the pid and its start, as pids are used again.
pub(super) type PartKey = (u32, u64);

/// The processes of a part, each with its CPU time so far, that of what ended below it and was collected included.
pub(super) type Members = std::collections::BTreeMap<u32, u64>;

/// What an agent's processes used that no scope counts (t-19502): all of them where it has none, else each job that stands outside its
/// scope. Each part is compared with itself and the sum only grows: a job that ended takes its figures with it, and in one sum that fall
/// would hide what the scope and the other jobs used meanwhile. What a job used since its last reading is lost with its end, as is one
/// that ran wholly between two readings. A job beside the scope whose starter ends leaves the tree, and nobody counts it from then on
/// though it runs on (`systemd-run --user --scope ... &` from a shell that then goes); a plain background process stays in the scope's
/// count. A parent is read before its child, so a child that ends between the two is missing in that round and comes whole with its
/// parent: what it used before counts twice, once.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Used {
    parts: std::collections::BTreeMap<PartKey, Members>,
    pub(super) cpu_usec: u64,
}

impl Used {
    /// Takes the parts found now. One not seen before counts from its start. `elsewhere` gives the CPU time of a process that is not in
    /// its part any more, `None` when it ended: an ended one was collected, so its parent holds its time now; one that lives on (its
    /// parent ended before it) took its past along, and that is no fall of the others'. A pid used again by then is a process with less
    /// behind it than the one that ended.
    pub(super) fn take(
        &mut self,
        now: std::collections::BTreeMap<PartKey, Members>,
        elsewhere: impl Fn(u32) -> Option<u64>,
    ) {
        for (key, members) in &now {
            let before: u64 = self.parts.get(key).map_or(0, |last| {
                last.iter()
                    .filter(|(pid, used)| {
                        members.contains_key(pid) || elsewhere(**pid).is_none_or(|u| u < **used)
                    })
                    .map(|(_, used)| used)
                    .sum()
            });
            let sum: u64 = members.values().sum();
            self.cpu_usec = self.cpu_usec.saturating_add(sum.saturating_sub(before));
        }
        self.parts = now;
    }
}

/// The processes of one agent outside its scope, at one reading.
#[derive(Debug, Default)]
pub(super) struct Beside {
    pub(super) pids: Vec<u32>,
    memory_bytes: u64,
    jobs: std::collections::BTreeMap<PartKey, Members>,
}

/// Those of `tree` (parents before children) that stand in another scope than `unit`, whose processes are `inside`. One that is not
/// among those says itself where it stands, as it may have started since they were read, or stand in a group below. One that does not say
/// (it is gone) counts as inside, and a job whose topmost process ended and was not collected yet is over.
pub(super) fn beside_scope(
    tree: Vec<agora_platform::ProcessInfo>,
    inside: &std::collections::BTreeSet<u32>,
    unit: &str,
) -> Beside {
    let mut found = Beside::default();
    let mut job_of: std::collections::HashMap<u32, PartKey> = std::collections::HashMap::new();
    for p in tree {
        if inside.contains(&p.pid) || agora_platform::stands_in_scope(p.pid, unit) != Some(false) {
            continue;
        }
        let Some(job) = job_of
            .get(&p.ppid)
            .copied()
            .or_else(|| Some((p.pid, agora_platform::process_start_time(p.pid)?)))
        else {
            continue;
        };
        job_of.insert(p.pid, job);
        found.pids.push(p.pid);
        found.memory_bytes = found
            .memory_bytes
            .saturating_add(agora_platform::process_stats(p.pid).map_or(0, |s| s.rss_bytes));
        if let Ok(used) = agora_platform::process_cpu_usec(p.pid) {
            found.jobs.entry(job).or_default().insert(p.pid, used);
        }
    }
    found
}

/// `tree` (the one below `root`, parents before children) without the processes at or below another agent's own. Its whole time would
/// come to the process that collects it when it ends; no agent Agora starts stands below another.
pub(super) fn own_part(
    tree: Vec<agora_platform::ProcessInfo>,
    root: u32,
    roots: &[(AgentId, u32)],
) -> Vec<agora_platform::ProcessInfo> {
    let mut others: std::collections::HashSet<u32> = std::collections::HashSet::new();
    tree.into_iter()
        .filter(|p| {
            let other = p.pid != root
                && (others.contains(&p.ppid) || roots.iter().any(|(_, r)| *r == p.pid));
            if other {
                others.insert(p.pid);
            }
            !other
        })
        .collect()
}

/// How many of a scope's processes `pids` outlived the agent's tree, and the memo for the next reading. A process counts only once it
/// was outside the tree at two readings in a row: one the agent started between the table's reading and the scope's is in the scope and
/// not yet in the tree, once. `tree` (the agent's tree now, `None` when it cannot be read) is asked unless the scope holds the very
/// processes `last` did, none of them seen outside once: an exit can leave a process outside the tree without any new one (its parent
/// gone, it is init's now), so a scope that only lost processes is read again too.
pub(super) fn outliving_step(
    pids: &std::collections::BTreeSet<u32>,
    last: Option<&ScopeMemo>,
    tree: impl FnOnce() -> Option<std::collections::BTreeSet<u32>>,
) -> (u32, ScopeMemo) {
    // An exit can move a process out of the tree (its parent gone, it is now init's): only the very same processes as last time, none
    // seen outside once, keep the last answer.
    let steady = last.filter(|m| &m.pids == pids && m.pending.is_empty());
    let mut known = true;
    let (confirmed, pending) = match steady {
        Some(m) => (
            m.confirmed.intersection(pids).copied().collect(),
            Default::default(),
        ),
        None => match tree() {
            // Unread: the last answer stands for the processes still there, and the next reading asks again.
            None => {
                known = false;
                let confirmed = last.map(|m| m.confirmed.intersection(pids).copied().collect());
                (confirmed.unwrap_or_default(), Default::default())
            }
            Some(tree) => {
                let seen: std::collections::BTreeSet<u32> = last
                    .map(|m| m.confirmed.union(&m.pending).copied().collect())
                    .unwrap_or_default();
                let (confirmed, pending) = pids.difference(&tree).partition(|p| seen.contains(p));
                (confirmed, pending)
            }
        },
    };
    let memo = ScopeMemo {
        pids: if known {
            pids.clone()
        } else {
            Default::default()
        },
        confirmed,
        pending,
        outside: Used::default(),
        walked: Used::default(),
    };
    (
        u32::try_from(memo.confirmed.len()).unwrap_or(u32::MAX),
        memo,
    )
}

/// Whether `unit`, the scope that `root` (the own process of `agent`) runs in, is that agent's own: this node (`node_pid`) named it, or an
/// earlier one did whose agent the keeper held through its end (t-19502). Another node's name alone proves nothing: a node that an agent
/// runs has an agent of the same id too, and where that one got no scope it stands in the outer agent's. But so does what started it,
/// and that node itself. So neither this node nor the starter of `root` may stand in the scope, and one that cannot be told counts as
/// standing in it.
pub(super) fn own_scope(unit: &str, agent: &str, root: u32, node_pid: u32) -> bool {
    scope_namer(unit, agent).is_some_and(|namer| {
        namer == node_pid
            || (agora_platform::stands_in_scope(node_pid, unit) == Some(false)
                && agora_platform::starter_stands_in_scope(root, unit) == Some(false))
    })
}

/// The process id of the node that named the scope `unit` for `agent`, `agora-<agent>-<nanos>-<node pid>-<n>.scope`
/// (`supervisor::lifecycle::own_scope_name`), or `None` for any other name.
pub(super) fn scope_namer(unit: &str, agent: &str) -> Option<u32> {
    let rest = unit
        .strip_suffix(".scope")?
        .strip_prefix("agora-")?
        .strip_prefix(agent)?
        .strip_prefix('-')?;
    let parts: Vec<&str> = rest.split('-').collect();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (parts.len() == 3 && parts.iter().all(|p| digits(p)))
        .then(|| parts[1].parse().ok())
        .flatten()
}

/// Whether memory moved enough since the last report to send another: by more than a quarter, or by more than 256 MiB.
pub(super) fn memory_moved(reported: u64, now: u64) -> bool {
    let moved = reported.abs_diff(now);
    moved > reported / 4 || moved > 256 << 20
}

/// t-5165: the longest the status refresh waits on one workspace's git. The refresh goes through the workspaces one after another,
/// so without a bound one changed tracked file of some GiB held up every other workspace's counts for as long as git hashed it.
pub(super) const REFRESH_GIT_TIME: Duration = Duration::from_secs(10);

/// t-15975: what a watcher's whole look into a folder may take beyond the time its git has: finding the repository, and starting and
/// ending git. More is a drive that went away inside the look ([`crate::folder_look`]).
const LOOK_BEYOND_GIT: Duration = Duration::from_secs(5);

type Counted = Result<Option<git::GitStatus>, git::GitError>;

/// Git's time counts from the moment the look runs.
fn count(folder: &Path, bound: &Duration) -> Counted {
    git::status_until(folder, Instant::now() + *bound)
}

/// t-5165: how many rounds a workspace whose counts ran out of time is left alone (about a minute at [`GIT_POLL`]), so its file is
/// not hashed again and again.
pub(super) const SLOW_REST_ROUNDS: u32 = 12;

/// The status refresh's memory per workspace (t-5165): the last counts, and the rounds a slow one still rests.
pub(super) struct StatusRefresh {
    looks: Looks<Duration, Counted>,
    known: std::collections::HashMap<PathBuf, git::GitStatus>,
    resting: std::collections::HashMap<PathBuf, u32>,
    // The launcher is shared by all workspaces. A failed checkout alone never pauses the others.
    next_probe: Option<Instant>,
    paused: Arc<AtomicBool>,
    /// t-17968: whether the last [`Self::check`] read git just now; its last counts, when it rests or fails, are no news of the branch.
    fresh: bool,
}

impl Default for StatusRefresh {
    fn default() -> Self {
        Self {
            looks: Looks::new("git watch", count),
            known: Default::default(),
            resting: Default::default(),
            next_probe: None,
            paused: Default::default(),
            fresh: false,
        }
    }
}

impl StatusRefresh {
    /// Whether the last [`Self::check`] read git just now (t-17968).
    fn fresh(&self) -> bool {
        self.fresh
    }

    fn retry_now(&mut self) {
        if self.paused.load(Ordering::Acquire) {
            self.next_probe = None;
        }
    }

    fn working(&mut self) {
        self.next_probe = Some(Instant::now() + Duration::from_secs(60));
        if self.paused.load(Ordering::Acquire) {
            self.paused.store(false, Ordering::Release);
            crate::log_line!("git watch: Git works again");
        }
    }

    fn check_launcher(&mut self) {
        use crate::doctor::Missed;
        if self.next_probe.is_some_and(|t| Instant::now() < t) {
            return;
        }
        // Give the probe its own time even if status took almost its entire budget.
        match crate::doctor::version_said("git", Duration::from_secs(2)) {
            Ok(_) => self.working(),
            Err(Missed::Spawn(_) | Missed::Failed(_)) => {
                if !self.paused.swap(true, Ordering::AcqRel) {
                    crate::log_line!("git watch: git --version failed, retrying in five minutes");
                }
                self.next_probe = Some(Instant::now() + Duration::from_secs(300));
            }
            Err(Missed::OutputOpen | Missed::NoExit) => {
                // Keep checking repositories but avoid another slow probe for each one this round.
                self.paused.store(false, Ordering::Release);
                self.next_probe = Some(Instant::now() + GIT_POLL);
            }
        }
    }

    /// This round's counts for `path`, git stopped after `bound`. When git runs out of time, or the workspace rests after that,
    /// its last counts stand (none before its first); a git that fails gives none, as before. A folder whose drive goes away meanwhile is one
    /// that ran out of time.
    pub(super) fn check(
        &mut self,
        path: &Path,
        bound: Duration,
        stop: &AtomicBool,
    ) -> Option<git::GitStatus> {
        self.fresh = false;
        if self.paused.load(Ordering::Acquire)
            && self.next_probe.is_some_and(|t| Instant::now() < t)
        {
            return None;
        }
        if let Some(left) = self.resting.get_mut(path) {
            if *left > 0 {
                *left -= 1;
                return self.known.get(path).cloned();
            }
            self.resting.remove(path);
        }
        let limit = bound + LOOK_BEYOND_GIT;
        match self
            .looks
            .look(path, bound, limit, stop)
            .unwrap_or(Ok(None))
        {
            Ok(Some(st)) => {
                self.working();
                self.fresh = true;
                self.known.insert(path.to_path_buf(), st.clone());
                Some(st)
            }
            Ok(None) => {
                self.resting.insert(path.to_path_buf(), SLOW_REST_ROUNDS);
                self.known.get(path).cloned()
            }
            Err(
                git::GitError::Command { .. }
                | git::GitError::Io(_)
                | git::GitError::TimedOut
                | git::GitError::NoRoom { .. },
            ) => {
                // A plain directory is rejected before Git runs. Only probe after a command or I/O error.
                self.check_launcher();
                None
            }
            Err(_) => None,
        }
    }

    /// Whether `path` is left alone since its counts ran out of time.
    fn rests(&self, path: &Path) -> bool {
        self.resting.contains_key(path)
    }

    /// Forgets the workspaces `keep` does not name.
    pub(super) fn retain(&mut self, keep: impl Fn(&Path) -> bool) {
        self.known.retain(|p, _| keep(p));
        self.resting.retain(|p, _| keep(p));
        self.looks.retain(keep);
    }
}

/// ADR-0173 (t-5974): what the held-work watch reads from this node: git through the bounded runner, the leases as an agent's own
/// `workspace_status` is routed, and the project's bound leader. Each answers nothing once the node stops, so a stop never waits
/// for the rest of a round.
struct HeldWorld<'a> {
    looks: Looks<Option<String>, Option<(git::HeldLook, String)>>,
    mesh: &'a crate::mesh_server::MeshServer,
    node: &'a str,
    stop: &'a AtomicBool,
    ready: std::collections::HashSet<PathBuf>,
}

impl crate::held_watch::World for HeldWorld<'_> {
    fn ready(&self, folder: &Path) -> bool {
        self.ready.contains(folder)
    }

    fn look(&mut self, folder: &Path, prefix: Option<&str>) -> Option<(git::HeldLook, String)> {
        // One folder on a drive that is gone would end the looks at every other one.
        if self.stop.load(Ordering::Acquire) {
            return None;
        }
        let limit = REFRESH_GIT_TIME + LOOK_BEYOND_GIT;
        self.looks
            .look(folder, prefix.map(str::to_string), limit, self.stop)
            .flatten()
    }

    fn leases(
        &mut self,
        asker: &AgentId,
        project: &str,
        changed: &[String],
        now_ms: u64,
    ) -> Option<(Vec<String>, bool)> {
        if self.stop.load(Ordering::Acquire) {
            return None;
        }
        self.mesh.held_leases(asker, project, changed, now_ms)
    }

    fn leader(&mut self, project: &str, running: &[crate::held_watch::Running]) -> Option<AgentId> {
        let (node, agent) = self.mesh.bound_leader_of(project)?;
        (node == self.node)
            .then(|| running.iter().find(|r| r.id.as_str() == agent))
            .flatten()
            .map(|r| r.id.clone())
    }
}

/// The held-work watch's look into a folder.
fn held_look(folder: &Path, prefix: &Option<String>) -> Option<(git::HeldLook, String)> {
    git::held_look_until(folder, prefix.as_deref(), Instant::now() + REFRESH_GIT_TIME)
        .ok()
        .flatten()
}

/// ADR-0173 (t-5974): every [`crate::held_watch::TICK`], notes which selected folders are shared and looks at each every 5 minutes
/// for work it holds too long ([`crate::held_watch`]); records `WorkspaceHeldChanged` while the hub agreed on
/// `workspace.held_notice.v1` (`agreement`), and tells a one-machine project's leader, or the folder's agents, in this node's broker.
/// Its own thread: a slow git or hub never delays the status refresh.
pub(super) fn watch_held(
    sup: &Mutex<Supervisor>,
    ev: &EventSink,
    mesh: &crate::mesh_server::MeshServer,
    stop: &AtomicBool,
    node: &str,
    threshold_ms: u64,
    agreement: &crate::quota_routes::HubAgreement,
) {
    use crate::held_watch::{HeldWatch, Out, Running, NOTICE_FROM};
    let mut watch = HeldWatch::new(threshold_ms);
    let mut turns = crate::folder_place::SlowTurns::default();
    let mut world = HeldWorld {
        looks: Looks::new("held", held_look),
        mesh,
        node,
        stop,
        ready: Default::default(),
    };
    while !stop.load(Ordering::Acquire) {
        let (views, places) = {
            let sup = sup.lock().unwrap_or_else(|e| e.into_inner());
            (sup.list(), sup.places())
        };
        world
            .looks
            .retain(|path| views.iter().any(|v| v.running && v.worktree == path));
        let mut running: Vec<Running> = views
            .into_iter()
            .filter(|v| v.running)
            .map(|v| Running {
                id: v.id,
                folder: v.worktree,
                project: v.project,
                directory: v.directory,
            })
            .collect();
        world.ready = watch.held_folders(&places, &mut running, &mut turns, stop);
        if stop.load(Ordering::Acquire) {
            return;
        }
        for out in watch.tick(
            crate::held_watch::now_ms(),
            &running,
            agreement.current(),
            &mut world,
        ) {
            if stop.load(Ordering::Acquire) {
                return;
            }
            match out {
                Out::Event(e) => ev.record(Body::WorkspaceHeldChanged(e)),
                Out::Notice { to, body } => {
                    if let Err(e) = mesh.deliver_remote("hub", NOTICE_FROM, &to, &body, &[]) {
                        crate::log_line!(
                            "held: a notice to {} was not delivered: {}",
                            to.as_str(),
                            e.code.as_str()
                        );
                    }
                }
            }
        }
        crate::daemon::rest(crate::held_watch::tick(), stop);
    }
}

/// Reports each agent workspace's uncommitted changes whenever they change (`GitStatusChanged`), checked every
/// [`GIT_POLL`] on its own thread so slow git calls never delay the supervisor's ticks. The first check of a
/// workspace is reported too, so a client that connects later sees the current state from the event log.
/// `wake` (set when an agent starts) ends the wait between rounds early, so a new folder's changes are counted at once.
/// It also makes every folder's count be said again: a start registers its folder with no count, even one already counted.
/// A folder where nothing moves is read less often ([`crate::git_rest`]); `asked`: the folders whose changes a client asked for.
#[allow(clippy::too_many_arguments)] // the node's shared handles, one caller
pub(super) fn watch_git(
    sup: &Mutex<Supervisor>,
    ev: &EventSink,
    mesh: &crate::mesh_server::MeshServer,
    stop: &AtomicBool,
    wake: &crate::nudge::Nudge,
    asked: &crate::git_rest::Asked,
    paused: Arc<AtomicBool>,
    mut post_commit: Option<crate::github::post_commit::Wake>,
) {
    let mut last: Said = std::collections::HashMap::new();
    let mut refresh = StatusRefresh {
        paused,
        ..Default::default()
    };
    let mut rest = crate::git_rest::Rest::default();
    let mut turns = crate::folder_place::SlowTurns::default();
    wake.sleeps_here();
    while !stop.load(Ordering::Acquire) {
        let (views, mut signs, places) = {
            let sup = sup.lock().unwrap_or_else(|e| e.into_inner());
            let views = sup.list();
            let mut signs = std::collections::HashMap::<PathBuf, Vec<_>>::new();
            for v in views.iter().filter(|v| v.running) {
                signs
                    .entry(v.worktree.clone())
                    .or_default()
                    .push(crate::git_rest::Sign {
                        id: v.id.clone(),
                        state: v.state,
                        terminal: sup.terminal(&v.id).map(|t| (t.seq(), t.inputs())),
                    });
            }
            (views, signs, sup.places())
        };
        rest.retain(|path| views.iter().any(|v| v.running && v.worktree == path));
        last.retain(|(path, _), _| views.iter().any(|v| &v.worktree == path));
        refresh.retain(|path| views.iter().any(|v| v.worktree == path));
        places.retain(|path| views.iter().any(|v| v.worktree == path));
        // Shared sessions have one Git status call per directory. A legacy and a new binding each need their event.
        let mut paths = std::collections::BTreeMap::<&Path, (bool, bool)>::new();
        for v in views.iter().filter(|v| v.running) {
            let modes = paths.entry(&v.worktree).or_default();
            if v.directory {
                modes.0 = true;
            } else {
                modes.1 = true;
            }
        }
        // t-16080: the folders on slow drives last, so no other waits for one.
        let mut paths: Vec<_> = paths.into_iter().collect();
        turns.round(&mut paths, |path| places.slow(path));
        for (path, (directory, legacy)) in paths {
            if stop.load(Ordering::Acquire) {
                return;
            }
            let slow = places.slow(path);
            // Its signs are not taken: it is as due in the next round as it is now.
            let Some(wait) = turns.wait(slow) else {
                continue;
            };
            let signs = signs.remove(path).unwrap_or_default();
            // One whose last read ran out of time counts its own rounds, without starting git.
            if !refresh.rests(path) && !rest.due(path, signs, asked, Instant::now()) {
                continue;
            }
            // t-13863: a folder made again as another project is not counted; the counts it had are taken back.
            let its_agents = views.iter().filter(|v| v.running && v.worktree == path);
            let projects: std::collections::BTreeSet<&str> =
                its_agents.map(|v| v.project.as_str()).collect();
            let began = Instant::now();
            let place = places.watch_for(path, projects, wait);
            if slow.is_some() {
                turns.had(path, began.elapsed());
            }
            let its = matches!(place, Place::Its);
            let st = match place {
                Place::NoAnswer => continue,
                Place::Another => Some(git::GitStatus {
                    files_changed: 0,
                    insertions: 0,
                    deletions: 0,
                    head_commit: String::new(),
                    branch: None,
                }),
                Place::Its | Place::Gone => refresh.check(path, REFRESH_GIT_TIME, stop),
            };
            rest.read(path, st.clone());
            let Some(st) = st else {
                continue;
            };
            // t-17968: a `git switch` in the terminal. Only git's answer of just now about the folder's own place says the branch, and
            // it is looked at before the counts, which a switch on the same commit leaves as they were. A changed branch registers the
            // folder again; the same one, a detached HEAD seen again, a rest or a failed read say nothing.
            if directory && its && refresh.fresh() {
                if let Some(branch) = &st.branch {
                    follow_branch(ev, &mut last, path, branch);
                }
            }
            // Agents see how many files are changed in each other's workspace (`workspace_status`).
            mesh.set_files_changed(path, st.files_changed);
            let now = (
                st.files_changed,
                st.insertions,
                st.deletions,
                st.head_commit.clone(),
            );
            for (enabled, is_directory) in [(directory, true), (legacy, false)] {
                if !enabled {
                    continue;
                }
                let key = (path.to_path_buf(), is_directory);
                if last.get(&key) == Some(&now) {
                    continue;
                }
                last.insert(key, now.clone());
                if is_directory {
                    ev.record(Body::WorkspaceStatusChanged(v1::WorkspaceStatusChanged {
                        workspace_id: format!("directory:{}", path.to_string_lossy()),
                        files_changed: st.files_changed,
                        insertions: st.insertions,
                        deletions: st.deletions,
                        head_commit: st.head_commit.clone(),
                    }));
                } else {
                    ev.git_status_changed(&path.to_string_lossy(), &st);
                }
            }
        }
        let until = Instant::now() + GIT_POLL;
        while Instant::now() < until && !stop.load(Ordering::Acquire) {
            if wake.take() {
                refresh.retry_now();
                rest.wake();
                // A start registers its folder again with no count (#1017), also a folder another agent shares, whose changes are
                // the same: every folder's count is said again, so it follows that registration for the hub and every window.
                last.clear();
                break;
            }
            if post_commit
                .as_mut()
                .is_some_and(|wake| wake.changed(Instant::now()))
            {
                rest.wake();
                break;
            }
            // A start, or the stop (`Node::wake_resting`), that came since the looks above ends this at once.
            let look = post_commit
                .as_ref()
                .map_or(until, |mark| mark.next_look().min(until));
            std::thread::park_timeout(look.saturating_duration_since(Instant::now()));
        }
    }
}

/// What the Git watcher last said of each folder: its count, lines and commit, per workspace kind (selected folder or not).
pub(super) type Said = std::collections::HashMap<(PathBuf, bool), (u32, u32, u32, String)>;

/// t-17968: `branch`, read just now in the selected folder `path`, registers the folder again when it is another than its registration's
/// ([`EventSink::follow_branch`]). The registration carries the count the node last knew of the folder, and an announcement restated
/// from an older copy meanwhile may have put an older one there: so after a registration the count is said again in this same pass,
/// whatever it was. Whether the folder was registered again.
pub(super) fn follow_branch(ev: &EventSink, last: &mut Said, path: &Path, branch: &str) -> bool {
    if !ev.follow_branch(path, branch) {
        return false;
    }
    last.remove(&(path.to_path_buf(), true));
    last.remove(&(path.to_path_buf(), false));
    true
}

/// The agents a node still brings back by itself, in order. Shared: a round that outlives its time goes on with it.
pub(super) type Waiting = Mutex<std::collections::VecDeque<String>>;

/// [`resume_round`] on a thread of its own, waited for at most `limit`. A resume asks for the agent's folder and Git there, which may never
/// answer (a network drive that is gone): that one round is left behind, holds up neither the node's start or stop nor the agents after it,
/// and goes on by itself once the folder answers. Once `stop` is set it is waited for [`STOP_ROUND_WAIT`] more. A thread that cannot be started is no error: the round is run here.
pub(super) fn resume_round_within(
    ctx: &Arc<ControlContext>,
    ledger: &Arc<crate::ledger::Ledger>,
    waiting: &Arc<Waiting>,
    carry_on: bool,
    limit: Duration,
    stop: &AtomicBool,
) {
    let (its_ctx, its_ledger, its_waiting) =
        (Arc::clone(ctx), Arc::clone(ledger), Arc::clone(waiting));
    let (tell, told) = std::sync::mpsc::channel::<()>();
    let round = std::thread::Builder::new()
        .name("agora-resumes".into())
        .spawn(move || {
            // Dropped when the round ends, however it ends.
            let _tell = tell;
            resume_round(&its_ctx, &its_ledger, &its_waiting, carry_on);
        });
    if round.is_err() {
        resume_round(ctx, ledger, waiting, carry_on);
        return;
    }
    if !ended_within(&told, limit, stop) {
        // Operational log, not UI text.
        crate::log_line!(
            "resume: a round that takes long is not waited for ({} s, less at a stop)",
            limit.as_secs()
        );
    }
}

/// Whether the other end of `round` was dropped within `limit`, or within [`STOP_ROUND_WAIT`] of `stop` being set.
pub(super) fn ended_within(
    round: &std::sync::mpsc::Receiver<()>,
    limit: Duration,
    stop: &AtomicBool,
) -> bool {
    let mut until = Instant::now() + limit;
    let mut stopping = false;
    while round.recv_timeout(TICK) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
        if !stopping && stop.load(Ordering::Acquire) {
            stopping = true;
            until = until.min(Instant::now() + STOP_ROUND_WAIT);
        }
        if Instant::now() >= until {
            return false;
        }
    }
    true
}

/// ADR-0062 item 4: resumes waiting agents, in order, until AUTO_RESUME_MAX came back or none wait. A refusal (the agent was resumed or
/// started again by hand meanwhile, or its folder is gone) skips it and leaves it offered.
pub(super) fn resume_round(
    ctx: &ControlContext,
    ledger: &crate::ledger::Ledger,
    waiting: &Waiting,
    carry_on: bool,
) {
    #[cfg(test)]
    if super::startup_drive_tests::resume_probe(ctx) {
        return;
    }
    let mut brought = 0;
    while brought < AUTO_RESUME_MAX {
        let next = waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front();
        let Some(id) = next else {
            return;
        };
        // t-14149: stopped by a person while it waited for its turn here.
        if ledger.get(&id).is_some_and(|e| e.stop_asked) {
            continue;
        }
        // ADR-0060 Amendment A: an agent that was working gets its kind's one "carry on" message with its resume, if the owner's policy
        // allows it and it has not had one for this interruption; the message itself comes from the kind's manifest.
        let carry = carry_on && ledger.wants_continue(&id);
        // #1119 item 3: as a command is, counted while it runs and not begun once the node is stopping (the agent stays offered).
        let Some(_running) = ctx.admit() else {
            return;
        };
        match crate::control::resume_agent(ctx, &id, false, carry, false) {
            Ok(_) => {
                ledger.mark_auto_resumed(&id, now_ms());
                brought += 1;
                crate::log_line!("resume: {id}: brought back");
            }
            Err(e) => {
                // t-13898: a helper refused because its parent does not run waits for that parent to be put back.
                if e.code == agora_protocol::ErrorCode::AgentParentNotRunning {
                    park_helper(ctx, ledger, &id);
                }
                if let (Some(events), Some(why)) = (ctx.events.as_ref(), why_not(&e)) {
                    say_not_brought_back(&ctx.supervisor, events, ledger, &id, why);
                }
                // Operational log: the code and the names of its parameters, never their values (a folder or a session id stays out).
                crate::log_line!(
                    "resume: {id}: refused {} ({})",
                    e.code.as_str(),
                    e.params
                        .keys()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(",")
                )
            }
        }
    }
}

/// The interrupted agents a start brings back by itself, in order, and why it leaves each other one ([`bring_back`]).
pub(super) struct BringBack {
    pub(super) waiting: std::collections::VecDeque<String>,
    pub(super) left: Vec<(String, NotBroughtBack)>,
    /// ADR-0060 Amendment D: whose last state may not be the last one; offered, and only the log says why.
    pub(super) late: Vec<String>,
    /// t-15523: whose end came just before the session's end ([`crate::ledger::END_SELF`] taken back); offered, and only the log says
    /// why.
    pub(super) session: Vec<String>,
}

/// ADR-0060, ADR-0062 item 4: which of `interrupted` (in id order) this start brings back by itself. ADR-0205: and why not the others.
pub(super) fn bring_back(
    interrupted: &[crate::ledger::Entry],
    resume: &super::policy::ResumePolicy,
    resume_all: bool,
    structured: &[String],
    now_ms: u64,
) -> BringBack {
    let mut waiting = std::collections::VecDeque::new();
    let mut left = Vec::new();
    let mut late = Vec::new();
    let mut session = Vec::new();
    let real = real_folders(resume, interrupted, structured);
    for e in interrupted {
        let why = if !auto_wanted(resume, resume_all, e, structured, &real) {
            NotBroughtBack::NotCovered
        } else if e.session_id.is_empty() {
            NotBroughtBack::NoSession
        } else if e.state_late {
            late.push(e.agent_id.clone());
            continue;
        } else if e.never_by_itself() {
            session.push(e.agent_id.clone());
            continue;
        } else if now_ms.saturating_sub(e.auto_resumed_at_ms) < AUTO_RESUME_COOLDOWN_MS {
            NotBroughtBack::Cooldown
        } else if waiting.len() >= AUTO_RESUME_TOTAL {
            NotBroughtBack::OverLimit
        } else {
            waiting.push_back(e.agent_id.clone());
            continue;
        };
        left.push((e.agent_id.clone(), why));
    }
    BringBack {
        waiting,
        left,
        late,
        session,
    }
}

/// ADR-0205: what a refused bring-back says of its agent. Nothing for one that went on, was stopped or removed: nothing failed there.
/// t-16082: one whose folder the start could not ask about, and that turned out not to be covered, is said as the start says it.
fn why_not(e: &agora_protocol::Error) -> Option<NotBroughtBack> {
    if e.code != agora_protocol::ErrorCode::AgentNotInterrupted {
        return Some(NotBroughtBack::Refused(e.code.clone()));
    }
    (e.params.get("reason") == Some(&crate::control::NOT_COVERED.into()))
        .then_some(NotBroughtBack::NotCovered)
}

/// ADR-0205: the node tried to bring `id` back and did not: its interruption is said again with `why`. Not when it runs or is
/// being started meanwhile (a person's Resume went ahead of this one): the supervisor holds an agent before its `AgentStarted` is
/// recorded, so under its lock none can come between the look and this event. Nor when the node is stopping or a stop was asked for.
pub(super) fn say_not_brought_back(
    supervisor: &Mutex<Supervisor>,
    events: &EventSink,
    ledger: &crate::ledger::Ledger,
    id: &str,
    why: NotBroughtBack,
) {
    let said = |e: &crate::ledger::Entry| e.interrupted() && !e.stop_asked;
    // Whether its old process still runs is a look at the system: taken before the supervisor's lock.
    let Some(mut event) = ledger
        .get(id)
        .filter(said)
        .map(|e| e.interrupted_event(false))
    else {
        return;
    };
    let sup = supervisor.lock().unwrap_or_else(|e| e.into_inner());
    let agent = AgentId::new(id);
    let Some(entry) = ledger.get(id).filter(said) else {
        return;
    };
    if sup.live(&agent) || sup.list().iter().any(|v| v.id == agent) {
        return;
    }
    event.resumable = sup.offers_resume(&entry);
    (event.not_brought_back, event.not_brought_back_code) = why.said();
    ledger.set_not_brought_back(id, why);
    events.record(Body::AgentInterrupted(event));
}

/// t-14149: finishes the stops an earlier node was asked for and did not see through (it ended while an agent's process took its time):
/// that process is ended, if it still is the recorded one, and the ledger says the agent was stopped. Returns those, for the events. The
/// holder has ended its own by now, whatever their programs are called ([`take_up_held`]: it knows its children), so their processes are
/// gone here. Any other whose process runs under another name is never ended (ADR-0060) and never hidden: it stays interrupted, listed
/// as still running.
pub(super) fn finish_stops_left(ledger: &crate::ledger::Ledger) -> Vec<crate::ledger::Entry> {
    let mut done = Vec::new();
    for e in ledger.stops_left() {
        let runs_on = e.process().is_some_and(|p| {
            !matches!(agora_platform::kill_process_if_same(&p), Ok(true))
                && !matches!(
                    crate::spawn_record::runs_as(&p, &agora_platform::process_identity),
                    Ok(None)
                )
        });
        // Operational log, not UI text.
        if runs_on {
            crate::log_line!(
                "start: {}: its stop could not be finished, its process still runs",
                e.agent_id
            );
            continue;
        }
        crate::log_line!(
            "start: {}: stopped, as asked before the restart",
            e.agent_id
        );
        ledger.end_stop_left(&e.agent_id, now_ms());
        done.push(e);
    }
    done
}

/// t-13898: `helper`, refused because its parent does not run, waits for that parent ([`crate::parked_helpers`]).
fn park_helper(ctx: &ControlContext, ledger: &crate::ledger::Ledger, helper: &str) {
    let (Some(parked), Some(entry)) = (&ctx.parked_helpers, ledger.get(helper)) else {
        return;
    };
    if entry.parent_agent_id.is_empty() {
        return;
    }
    let parent = AgentId::new(&entry.parent_agent_id);
    parked.park(helper, &entry.parent_agent_id, || {
        ctx.supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .list()
            .iter()
            .any(|v| v.id == parent && v.running)
    });
}

/// ADR-0062 item 4: whether the node brings `e` back by itself: by the owner's `resume` line when there is one (it always wins),
/// otherwise by `agora node run --resume auto`. One whose folder gave no answer (`real`) is wanted: its resume waits for that folder and
/// asks the policy again before it starts anything ([`crate::control::resume_agent`]).
pub(super) fn auto_wanted(
    resume: &super::policy::ResumePolicy,
    resume_all: bool,
    e: &crate::ledger::Entry,
    structured: &[String],
    real: &super::policy::RealFolders,
) -> bool {
    if resume.set {
        resume
            .covers_in(&e.kind, Path::new(&e.folder), structured, real)
            .unwrap_or(true)
    } else {
        resume_all
    }
}

/// What [`auto_wanted`] has to know of the folders of `entries`.
pub(super) fn real_folders(
    resume: &super::policy::ResumePolicy,
    entries: &[crate::ledger::Entry],
    structured: &[String],
) -> super::policy::RealFolders {
    resume.real_folders(
        entries.iter().map(|e| (e.kind.as_str(), e.folder.as_str())),
        structured,
    )
}

/// t-13898: the helpers a parent's put-back readied, kept for the start's next round only if the node would still bring each back by
/// itself now: still interrupted with a session, covered by the owner's resume setting as it reads at this turn, and not in its
/// cooldown.
pub(super) fn still_wanted(
    ledger: &crate::ledger::Ledger,
    ready: Vec<String>,
    resume: &super::policy::ResumePolicy,
    resume_all: bool,
    structured: &[String],
    now_ms: u64,
) -> Vec<String> {
    let ready: Vec<_> = ready.iter().filter_map(|id| ledger.get(id)).collect();
    let real = real_folders(resume, &ready, structured);
    ready
        .into_iter()
        .filter(|e| {
            e.interrupted()
                && !e.stop_asked
                && !e.never_by_itself()
                && !e.session_id.is_empty()
                && auto_wanted(resume, resume_all, e, structured, &real)
                && now_ms.saturating_sub(e.auto_resumed_at_ms) >= AUTO_RESUME_COOLDOWN_MS
        })
        .map(|e| e.agent_id)
        .collect()
}

/// t-6322 (ADR-0167 Amendment B): one round of the resume for mail. What the broker filed for dormant agents is noted; each agent
/// whose grace is over is resumed when the machine's `mesh.wake_resume` covers its items and the bounds allow it, under the same
/// checks as any resume ([`crate::control::resume_agent`] `for_mail`). Each try is a line of the notices' record.
pub(super) fn mail_resume_round(
    ctx: &ControlContext,
    mesh: &crate::mesh_server::MeshServer,
    state: &mut crate::mail_resume::MailResume,
    pauses: &crate::pause_run::PauseRun,
) {
    use crate::mesh_notice::WakeTerminal;
    let now = Instant::now();
    let notices = mesh.notices();
    // Step 2b-2a: dormant agents kept past their time are dropped through the board.
    mesh.sweep_dormants();
    mesh.sweep_paused();
    // t-6452: senders on other machines left untold are told once the hub link carries notices again.
    mesh.retell_gone();
    // t-13886: and those whose unread mail a start deleted.
    // ADR-0211: kept inboxes no resume of the same conversation can take any more go, their senders told just below.
    if let Some(ledger) = ctx.ledger() {
        mesh.tell_kept_unread(ledger, &ctx.node_id, now_ms());
        mesh.drop_kept(ledger, &ctx.node_id, now_ms());
    }
    mesh.tell_lost(now_ms());
    for (agent, arrivals) in mesh.take_dormant_arrivals() {
        // ADR-0210: mail brings no paused agent back; who wrote it hears that it waits.
        if mesh.waits_in_a_pause(&agent) {
            mesh.tell_paused(&agent);
            continue;
        }
        // t-6321's look never waits for the hub: asked now, its answer is kept by the time the grace is over.
        if notices.wake_resume() == WakeTerminal::Leader {
            let _ = mesh.leader_of_dormant(&agent);
        }
        state.note(agent, arrivals, now);
    }
    let held = |agent: &AgentId| {
        pauses.any()
            && mesh
                .dormant_project(agent)
                .is_some_and(|p| pauses.holds_project(&p))
    };
    for due in state.take_due(now, held) {
        if !mesh.is_dormant(&due.agent) || mesh.waits_in_a_pause(&due.agent) {
            state.forget(&due.agent);
            continue;
        }
        // t-6413, a second guard before any resume: the owner's no is kept by the ledger (a person's stop, standby off), and a
        // decline of the run may be held now; either drops it, its senders told it is gone.
        if let Some(ledger) = ctx.ledger() {
            let entry = ledger.get(due.agent.as_str());
            let run = entry.as_ref().and_then(|e| e.run);
            let declined = notices.standby_declined(&due.agent, run);
            if declined {
                ledger.end_by_request(due.agent.as_str(), crate::daemon::now_ms());
            }
            if declined || !entry.is_some_and(|e| e.ended && e.end == crate::ledger::END_SELF) {
                mesh.forget_dormant(&due.agent);
                state.forget(&due.agent);
                continue;
            }
        }
        let line = notices.wake_resume();
        let leader = (line == WakeTerminal::Leader)
            .then(|| mesh.leader_of_dormant(&due.agent))
            .flatten();
        // Point 6: when the node does not resume it for these items, their senders are told it is gone, and why (`ended`: the line
        // does not cover them).
        match crate::mail_resume::covers(line, &due.senders, leader.as_ref()) {
            Ok(true) => {}
            Ok(false) => {
                mesh.tell_gone(&due.agent, "ended");
                continue;
            }
            Err(word) => {
                notices.audit_resume(&due.agent, due.count, &format!("skipped reason={word}"));
                mesh.tell_gone(&due.agent, word);
                continue;
            }
        }
        // Point 5: never while its kind's plan says `critical` or `exhausted` (the same items are looked at again after a newer one).
        if mesh
            .dormant_kind(&due.agent)
            .is_some_and(|kind| notices.plan_limit(&kind, now_ms()).is_some())
        {
            notices.audit_resume(&due.agent, due.count, "skipped reason=plan_limit");
            mesh.tell_gone(&due.agent, "plan_limit");
            continue;
        }
        if let Err(word) = state.bounds(&due.agent, now) {
            notices.audit_resume(&due.agent, due.count, &format!("skipped reason={word}"));
            mesh.tell_gone(&due.agent, word);
            continue;
        }
        // As a command is: counted while it runs, and not begun once the node is stopping (the agent stays dormant).
        let Some(_running) = ctx.admit() else {
            return;
        };
        // t-6413 (F2650): the ledger keeps it, so a node's restart does not reset the bounds. t-6472: kept before the resume starts,
        // as a start grant's start is, so a crash right after it still counts it; one that cannot be kept is not made (it stays
        // dormant, its senders told, as for a bound).
        if let Some(ledger) = ctx.ledger() {
            if ledger
                .note_mail_resume(due.agent.as_str(), crate::daemon::now_ms())
                .is_err()
            {
                notices.audit_resume(&due.agent, due.count, "skipped reason=failed");
                mesh.tell_gone(&due.agent, "failed");
                continue;
            }
        }
        let result = notices.with_mail_resume(&due.agent, Instant::now(), || {
            crate::control::resume_agent_as(ctx, due.agent.as_str(), false, false, true)
        });
        match result {
            Ok((_, fresh)) => {
                state.tried(&due, true, now);
                notices.resumed_for_mail(&due.agent);
                // Why it came back: how many senders' items, and whether it began a new session (its kind had none to continue).
                notices.audit_resume(
                    &due.agent,
                    due.count,
                    &format!(
                        "resumed senders={} fresh={}",
                        due.senders.len(),
                        u8::from(fresh)
                    ),
                );
                crate::log_line!("resume: {}: brought back for mail", due.agent.as_str());
            }
            Err(e) if e.code == agora_protocol::ErrorCode::AgentPausing => state.put_back(due, now),
            Err(e) => {
                state.tried(&due, false, now);
                let word = match e.code {
                    agora_protocol::ErrorCode::AgentFolderChanged
                    | agora_protocol::ErrorCode::AgentSessionMissing
                    | agora_protocol::ErrorCode::AgentParentNotRunning
                    | agora_protocol::ErrorCode::AgentNotInterrupted => "not_resumable",
                    _ => "failed",
                };
                notices.audit_resume(&due.agent, due.count, &format!("skipped reason={word}"));
                mesh.tell_gone(&due.agent, word);
                // t-6413 (F2651, mesh-tools.md "A failed start takes the agent off the mesh"): its kept inbox goes, its mail is
                // refused from now on, and the ledger keeps it off (a resume that failed, not a person's no) through a restart.
                if let Some(ledger) = ctx.ledger() {
                    ledger.end_by_failed_resume(due.agent.as_str(), crate::daemon::now_ms());
                }
                mesh.forget_dormant(&due.agent);
                state.forget(&due.agent);
                // Operational log: the code only, never a folder or a session id.
                crate::log_line!(
                    "resume: {}: for mail refused {}",
                    due.agent.as_str(),
                    e.code.as_str()
                );
            }
        }
    }
}

impl Drop for Node {
    /// A clean stop (ADR-0104 O2). Control commands are refused from the first step on. Every adapter the holder runs is let go first
    /// (a call still waiting on one, in the supervision loop or a command, returns at once and counts as given), then the supervision
    /// loop is waited for, and what the node had read from those adapters and not recorded yet is recorded as the loop would (states,
    /// options, usage and conversation; a request for the person is asked again by the next node from the holder's replay, ADR-0093).
    /// Then the conversation's last batch, the usage still being gathered and the ledger's kept files are written. Waiting for the
    /// supervisor's lock is bounded by [`LOCK_WAIT`], for the readers by [`DRAIN_WAIT`] and for the loop by [`LOOP_WAIT`]; the rest is
    /// local work. Agents the holder runs keep running. With [`Node::stop_keeping_agents`] (what `agora node` does on `SIGTERM`) that
    /// is all, and no other thread is waited for; otherwise the node's other threads are joined and its own agents end with it.
    ///
    /// #1119 item 2: a start or a resume launches its adapter under the supervisor's lock (its `initialize` may take 30 s). When the
    /// lock cannot be had within [`LOCK_WAIT`], what does not need it is written at once (the conversation, the usage, the ledger as it
    /// stands), and the lock is tried again until [`LOCK_RETRY_UNTIL`] after the stop began. Still busy then: `agora node`'s stop lets
    /// nothing go (its held adapters see the link close, as at a kill, and what their readers had not handed over is the holder's to
    /// keep); a node dropped in-process waits for the lock, as its agents must end.
    fn drop(&mut self) {
        // Before the control server ends (it can take up to its poll time): a command that comes meanwhile is refused, not run.
        self.stop.store(true, Ordering::Release);
        self.supervise_wake.notify();
        self.parked_helpers.stop();
        self.wake_resting();
        // Shutdown safety: an agent's end seen from here on is the stop's doing, never an end in the ledger.
        self.ledger.stopping();
        // t-15523: the session's end is certain (Windows): an end by itself in the moments before was most likely its doing, though the
        // node asks to hear first. Written with the ledger below.
        if agora_platform::os_session_ended() {
            let back = self.ledger.take_back_session_ends(crate::daemon::now_ms());
            if !back.is_empty() {
                crate::log_line!(
                    "session end: taken back as interrupted, ended in the moments before: {}",
                    back.join(", ")
                );
                // A session's end leaves seconds: on disk now, not only with the writes below.
                let _ = self.ledger.flush();
            }
        }
        drop(self.server.take());
        if self.crashed {
            self.join_threads();
            // Nothing is said, recorded or stopped: the supervisor, which owns the agents' processes, is never dropped.
            std::mem::forget(Arc::clone(&self.supervisor));
            return;
        }
        // t-12903 (ADR-0197): jobs never outlive the node, nor does anything they started. Told now, waited for at the end.
        self.jobs.stop_all();
        // ADR-0088: forwards never outlive the node; said before the event log is written below.
        for f in self.previews.stop_all() {
            self.events.preview_changed(f);
        }
        // ADR-0039: the lease renewals as they are now, before agents leave the mesh below (the holder keeps them running).
        self.mesh.freeze_lease_renewals();
        // ADR-0079: the inboxes as they are now, for the agents the holder keeps (the writer's next pass may not come).
        self.mesh.flush_inboxes();
        // The one-machine board likewise: a card answered as made since its writer's last pass (t-15228).
        self.mesh.flush_kept_tasks();
        let began = Instant::now();
        // Shutdown safety: `agora node`'s stop may be an OS shutdown's, which may not wait for the whole deadline: the usage, the ledger and
        // the event log are written first, and again below with what the drain adds. The conversation keeps its one last batch after
        // the drain (its held-back words are taken whole only then), as before.
        if self.keep_agents {
            self.events.flush_all_usage();
            let _ = self.ledger.flush_all();
            let _ = self.events.sync();
        }
        // t-15678: a command that claimed a card pastes its prompt still, and the paste its Enter.
        while began.elapsed() < PASTE_WAIT
            && (self.commands.commands_running() > 0 || self.mesh.dispatches().pasting())
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        // An agent that does not read its input keeps no node from ending.
        self.mesh.dispatches().cut_pastes_off();
        let supervisor = Arc::clone(&self.supervisor);
        let mut sup = lock_by(&supervisor, began + LOCK_WAIT);
        let missed = sup.is_none();
        if missed {
            self.write_held();
            sup = lock_by(&supervisor, began + LOCK_RETRY_UNTIL);
        }
        // In-process, the agents must end: the lock is waited for, and the stop has no deadline.
        let waited = sup.is_none() && !self.keep_agents;
        if waited {
            sup = Some(supervisor.lock().unwrap_or_else(|e| e.into_inner()));
        }
        // ADR-0104 O2: what the held adapters said that the supervision loop had not taken (it never ticks once the stop is set). The
        // readers get DRAIN_WAIT from when the lock was had, within LOCK_WAIT + DRAIN_WAIT of the stop's start unless it was waited for.
        let drain = sup.map(|mut s| {
            let mut until = Instant::now() + DRAIN_WAIT;
            if !waited {
                until = until.min(began + LOCK_WAIT + DRAIN_WAIT);
            }
            let drained = s.let_go_held(until);
            (drained, s.list())
        });
        // The loop's own last round and the commands already running go first: their events are older than the drained ones, and a
        // call they waited on a held adapter for has just come back as given. Either may wait on an adapter the node runs itself (a
        // call of up to 10 s), so the stop waits for them only so long; not at all when the lock was never had (they wait for it).
        if drain.is_some() {
            let until = Instant::now() + LOOP_WAIT;
            while Instant::now() < until
                && (self.commands.commands_running() > 0
                    || self.ticker.as_ref().is_some_and(|t| !t.is_finished()))
            {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if let Some(t) = self.ticker.take() {
            if t.is_finished() || !self.keep_agents {
                let _ = t.join();
            }
        }
        if let Some((drained, views)) = &drain {
            if !drained.is_empty() {
                self.events.supervisor_events(drained, views);
                let now = now_ms();
                for e in drained {
                    chat_event(&self.chat, &self.mesh, e, now);
                }
            }
            // Before anything that could take long, as a stop has a deadline (written once already when the lock was busy: again, with
            // what came since).
            self.write_held();
        }
        if self.keep_agents {
            // ADR-0050: a confined agent is the node's own and ends with it; ended here, it takes its permissions back now. After the
            // writes above, as it can take a while (a large worktree); cut short by the stop's deadline, recovery takes them back.
            if drain.is_some() {
                if let Some(mut s) = lock_by(&supervisor, Instant::now() + LOCK_WAIT) {
                    s.end_confined();
                }
            }
            // Nearly always over by now: they ended beside all the above.
            self.wait_jobs(began + JOBS_WAIT);
            // The agents' mesh answered during all of the above: the cards made or changed meanwhile, last. No change is taken after it.
            self.mesh.close_board();
            // The process ends right after: the other threads (a Git or device watcher may wait on a slow command) are not waited for,
            // and as with `crash` the supervisor, which owns the agents' processes, is never dropped, so none is ended.
            std::mem::forget(supervisor);
            return;
        }
        self.join_threads();
        self.wait_jobs(Instant::now() + JOBS_WAIT);
        self.events.node_offline(&self.node_id);
        // The agents end with the node, now (other parts of the node may still hold the supervisor, so its own drop is not relied on).
        // Its hooks go too: they hold the mesh, which (through the helpers) holds the supervisor, so in a process that goes on the
        // agents' mesh endpoints would stay locked and a next node there could not serve them.
        {
            let mut sup = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
            sup.shutdown();
            sup.clear_hooks();
        }
        // The agents' last states. They ended without an end in the ledger: at the next start they are interrupted (ADR-0060). And
        // what the kept agents last reported of their session (#932).
        let _ = self.ledger.flush_all();
    }
}

impl Node {
    /// ADR-0104 O2: the conversation's last batch (its writer ends first, so the two never write at once), then the usage still being
    /// gathered, then the ledger and the kept session files, then the event log synced to disk: none needs the supervisor's
    /// lock, and each is quick local work. Can be called again (with what came since).
    pub(super) fn write_held(&mut self) {
        if let Some(t) = self.transcript_writer.take() {
            if let Some(w) = self.chat.wake() {
                w.notify();
            }
            let _ = t.join();
        }
        crate::transcript::flush(&self.chat);
        self.events.flush_all_usage();
        let _ = self.ledger.flush_all();
        let _ = self.events.sync();
    }

    /// Waits for the jobs told to end at the start of the stop, until `until` at most.
    fn wait_jobs(&self, until: Instant) {
        if !self.jobs.wait_stopped(until) {
            // Operational log, not UI text.
            crate::log_line!("jobs: a running job had not ended when the node did");
        }
    }

    /// Wakes the threads that rest until their next look ([`rest`]), after the stop is set, so none is waited for longer than its work.
    fn wake_resting(&self) {
        for worker in [
            &self.git_watch,
            &self.github_watch,
            &self.mail_resume,
            &self.held_watch,
            &self.preview_notice,
            &self.browser_notice,
            &self.devices_watch,
            &self.preview_watch,
            &self.workspace_clean,
        ]
        .into_iter()
        .flatten()
        {
            worker.thread().unpark();
        }
    }

    /// Joins the node's threads (each ends on the stop flag, set and told here, whoever calls); the transcript writer is woken first.
    pub(super) fn join_threads(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.wake_resting();
        self.supervise_wake.notify();
        for t in [
            self.ticker.take(),
            self.resume_wait.take(),
            self.mail_resume.take(),
            self.git_watch.take(),
            self.held_watch.take(),
            self.github_watch.take(),
            self.github_webhook.take(),
            self.workspace_clean.take(),
            self.preview_notice.take(),
            self.browser_notice.take(),
            self.devices_watch.take(),
            self.preview_watch.take(),
        ]
        .into_iter()
        .flatten()
        {
            let _ = t.join();
        }
        if let Some(t) = self.transcript_writer.take() {
            if let Some(w) = self.chat.wake() {
                w.notify();
            }
            let _ = t.join();
        }
    }

    /// K19 (shutdown safety): listens for the OS's shutdown notice (`agora_platform::watch_os_shutdown`; Linux: logind's delay lock).
    /// From the notice on, an agent's end is the shutdown's doing, as after a stop request ([`crate::ledger::Ledger::stops_when`]), and
    /// while the shutdown waits the node writes what its stop writes first: the agents' inboxes, the one-machine board, the usage, the
    /// ledger and the event log, synced. The node keeps running; the stop request that follows (`SIGTERM`) stops it as before, with the
    /// conversation's last batch. `who` and `why` are the words the OS shows for the hold (`systemd-inhibit --list`). An error where
    /// there is no such notice;
    /// nothing changes then.
    pub fn watch_os_shutdown(&self, who: &str, why: &str) -> io::Result<()> {
        let (ledger, events, mesh) = (
            Arc::clone(&self.ledger),
            Arc::clone(&self.events),
            Arc::clone(&self.mesh),
        );
        // The ledger's check is true while the shutdown is coming, and no longer once it is called off. The one-machine board likewise
        // takes no change in that time, so what is written below is all that was answered as made.
        self.mesh
            .board_closed_while(agora_platform::os_shutdown_coming);
        agora_platform::watch_os_shutdown(
            who,
            why,
            Box::new(move || {
                mesh.flush_inboxes();
                mesh.flush_kept_tasks();
                events.flush_all_usage();
                let _ = ledger.flush_all();
                let _ = events.sync();
            }),
        )
    }
}

/// `m` locked, waiting until `until` at most (`None` when it is still held then). A lock poisoned by a panic is taken as it is, as
/// everywhere in the node.
pub(super) fn lock_by<T>(m: &Mutex<T>, until: Instant) -> Option<std::sync::MutexGuard<'_, T>> {
    loop {
        match m.try_lock() {
            Ok(g) => return Some(g),
            Err(std::sync::TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(std::sync::TryLockError::WouldBlock) => return None,
        }
    }
}

/// ADR-0064: the first pass a minute after the node started, then every hour, or at once when a start was refused for the cap.
pub(super) const WORKSPACE_FIRST: Duration = Duration::from_secs(60);
pub(super) const WORKSPACE_EVERY: Duration = Duration::from_secs(60 * 60);
/// How soon after the node starts, and then how often, empty agent scopes are collected.
pub(super) const SCOPES_FIRST: Duration = Duration::from_secs(60);
pub(super) const SCOPES_EVERY: Duration = Duration::from_secs(10 * 60);

/// ADR-0064: the node's own workspace clean-up (`crate::workspaces`). Who is where comes from the supervisor (agents that run or wait
/// to be restarted) and the session ledger (agents interrupted and still offered count as in use; ended ones with when they ended),
/// asked again for each workspace once it is claimed. Each removal is said to the hub as `WorktreeRemoved`.
pub(super) fn clean_workspaces(
    sup: &Mutex<Supervisor>,
    ev: &EventSink,
    ledger: &crate::ledger::Ledger,
    workspaces: &crate::workspaces::Workspaces,
    root: &Path,
    stop: &AtomicBool,
) {
    let users = || {
        // Not waited for once the node stops: then every workspace counts as in use (nothing is removed).
        let Some(s) = lock_unless(sup, stop) else {
            return crate::workspaces::Users::unknown();
        };
        let busy = s.busy_folders();
        drop(s);
        let mut u = crate::workspaces::Users::from_ledger(&ledger.entries());
        for f in busy {
            u.busy(&f);
        }
        u
    };
    workspaces.sleeps_here();
    let mut next = Instant::now() + WORKSPACE_FIRST;
    // Agents' own scopes the system keeps although nothing runs in them (`agora_platform::collect_empty_scopes`), on the same thread.
    let mut scopes_next = Instant::now() + SCOPES_FIRST;
    while !stop.load(Ordering::Acquire) {
        if Instant::now() >= scopes_next {
            agora_platform::collect_empty_scopes();
            scopes_next = Instant::now() + SCOPES_EVERY;
        }
        if Instant::now() < next && !workspaces.take_wake() {
            // A wake or the stop (`Node::wake_resting`) that came since the looks above ends this at once.
            std::thread::park_timeout(
                next.min(scopes_next)
                    .saturating_duration_since(Instant::now()),
            );
            continue;
        }
        let how = crate::workspaces::Clean {
            by_node: true,
            older_than_ms: None,
            dry_run: false,
            from_window: false,
        };
        for o in workspaces.clean(&users, now_ms(), how, stop) {
            if o.action != crate::workspaces::Action::Removed {
                continue;
            }
            // Said for the place the node made it at (`WorktreeCreated`), and for its canonical spelling when that differs.
            ev.worktree_removed(&o.path, root);
        }
        // t-6763: a start refused for the cap waits for this (`Workspaces::room_after_clean`).
        workspaces.pass_done();
        next = Instant::now() + WORKSPACE_EVERY;
    }
}

/// ADR-0088 Amendment B: every [`crate::preview_notice::EVERY`] (longer after a slow round), while agents run, suggests the ports their
/// processes newly listen on, once each passes the checks an open runs and is not forwarded already. The supervisor's lock is held
/// only to read the running agents, never while the system is read. Ends on `stop`, or when this system cannot tell (a log line).
pub(super) fn notice_ports(
    sup: &Mutex<Supervisor>,
    previews: &crate::preview::Previews,
    suggestions: &crate::preview::Suggestions,
    events: &EventSink,
    stop: &AtomicBool,
) {
    use crate::mesh_server::PreviewSuggest as _;
    use crate::preview_notice::{next_wait, Notice, EVERY};
    let mut notice = Notice::default();
    let mut scan = agora_platform::ListenerScan::new();
    // The agents of the last round: when they change, the sockets no agent held are looked at again (an agent's process can listen
    // before the supervisor has put it in its place, t-6088).
    let mut agents: Vec<(agora_core::AgentId, u32)> = Vec::new();
    // The (agent, port) pairs this node itself suggested and has not withdrawn (never one an agent raised with `preview_suggest`).
    let mut said: std::collections::BTreeSet<(agora_core::AgentId, u16)> =
        std::collections::BTreeSet::new();
    let mut wait = EVERY;
    loop {
        if crate::daemon::rest(wait, stop) {
            return;
        }
        let Some(roots) = lock_unless(sup, stop).map(|s| s.running_roots()) else {
            return;
        };
        if roots.is_empty() {
            // Nothing runs: nothing is remembered, and the next agent starts from a fresh table.
            said.clear();
            notice = Notice::default();
            scan = agora_platform::ListenerScan::new();
            agents.clear();
            wait = EVERY;
            continue;
        }
        if roots != agents {
            scan.forget_unowned();
            agents.clone_from(&roots);
        }
        let began = Instant::now();
        // t-11228: one reading of the process table for every agent's tree.
        let trees = |roots: &[u32]| -> Vec<Vec<u32>> {
            let table = agora_platform::ProcessTable::read().ok();
            roots
                .iter()
                .map(|root| {
                    table
                        .as_ref()
                        .and_then(|t| t.tree(*root).ok())
                        .map(|t| t.into_iter().map(|p| p.pid).collect())
                        .unwrap_or_default()
                })
                .collect()
        };
        let new = notice.round(roots.clone(), |pids| scan.round(pids), trees);
        // A round that looked for a new socket's owner reads the agents' processes' descriptors, rarely and in proportion to them;
        // the wait follows the rounds that did not.
        if !scan.looked() {
            wait = next_wait(wait, began.elapsed());
        }
        match new {
            Ok(new) => {
                // A suggested port that stopped listening is withdrawn once, while its agent still runs (an ended agent's cards are
                // dropped by the window itself).
                for (agent, port) in notice.take_gone() {
                    if said.remove(&(agent.clone(), port)) && roots.iter().any(|(a, _)| *a == agent)
                    {
                        events.preview_suggestion_gone(agent.as_str(), u32::from(port));
                    }
                }
                for (agent, port) in new {
                    // A port already forwarded is dropped first, so it is never probed; then the checks of an open (they may connect
                    // to the port, for up to a second): a refused port is not suggested.
                    if !previews.forwards(port)
                        && previews.refusal(u32::from(port)).is_ok()
                        && suggestions.suggest(&agent, u32::from(port), "").is_ok()
                    {
                        said.insert((agent, port));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
                crate::log_line!(
                    "preview notice: this system cannot tell which ports agents listen on"
                );
                return;
            }
            Err(e) => crate::log_line!("preview notice: listening ports not read: {e}"),
        }
    }
}

/// ADR-0196 (D2): every [`crate::browser_notice::EVERY`] (longer after a slow round), while agents run, says the real browsers that
/// start and end in their process trees (`BrowserSeen`, `BrowserGone`). The supervisor's lock is held only to read the running agents.
/// Ends on `stop`, or when this system cannot read a process's arguments (a log line).
pub(super) fn notice_browsers(
    sup: &Mutex<Supervisor>,
    browsers: &Mutex<crate::browser_notice::Browsers>,
    events: &EventSink,
    stop: &AtomicBool,
) {
    use crate::browser_notice::{Scanner, EVERY};
    let mut scanner = Scanner::default();
    // ADR-0196 D3: a browser's DevTools port is said once it is seen to listen there ([`crate::browser_notice::Ports`]).
    let mut ports = crate::browser_notice::Ports::default();
    let mut wait = EVERY;
    loop {
        if crate::daemon::rest(wait, stop) {
            return;
        }
        let Some(roots) = lock_unless(sup, stop).map(|s| s.running_roots()) else {
            return;
        };
        if roots.is_empty() {
            scanner = Scanner::default();
            ports = crate::browser_notice::Ports::default();
            let ended = browsers.lock().unwrap_or_else(|e| e.into_inner()).clear();
            for (agent, id) in ended {
                events.browser_gone(&agent, &id);
            }
            wait = EVERY;
            continue;
        }
        let began = Instant::now();
        let table = agora_platform::ProcessTable::read().ok();
        let found = scanner.scan(
            &roots,
            |root| {
                table
                    .as_ref()
                    .and_then(|t| t.tree(root).ok())
                    .unwrap_or_default()
            },
            agora_platform::process_start_time,
            agora_platform::browsers::arguments,
        );
        wait = crate::preview_notice::next_wait(wait, began.elapsed());
        match found {
            Ok(mut found) => {
                // A browser's own process and every one it started.
                let below = |pid: u32| -> Vec<u32> {
                    table
                        .as_ref()
                        .and_then(|t| t.tree(pid).ok())
                        .unwrap_or_default()
                        .iter()
                        .map(|p| p.pid)
                        .collect()
                };
                ports.look(&mut found, below);
                let changes = browsers.lock().unwrap_or_else(|e| e.into_inner()).round(
                    found,
                    Instant::now(),
                    events.browsers_renew(),
                );
                for (agent, id) in &changes.gone {
                    events.browser_gone(agent, id);
                }
                for seen in &changes.seen {
                    events.browser_seen(seen);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
                crate::log_line!("browser notice: this system cannot read a process's arguments");
                return;
            }
            Err(e) => crate::log_line!("browser notice: processes not read: {e}"),
        }
    }
}

/// `m` locked, waiting for it as long as `stop` is not set (`None` once it is and the lock is still held).
pub(super) fn lock_unless<'a, T>(
    m: &'a Mutex<T>,
    stop: &AtomicBool,
) -> Option<std::sync::MutexGuard<'a, T>> {
    loop {
        match m.try_lock() {
            Ok(g) => return Some(g),
            Err(std::sync::TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) if !stop.load(Ordering::Acquire) => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(std::sync::TryLockError::WouldBlock) => return None,
        }
    }
}

/// #1119 item 2: how long a node that stops waits at first for the supervisor's lock, which a start or a resume holds while it launches
/// an adapter (up to 30 s). Past it, what does not need the lock is written at once.
pub const LOCK_WAIT: Duration = Duration::from_secs(1);

/// #1119 item 2: until when, from the start of a stop, the supervisor's lock is tried again after [`LOCK_WAIT`] (and what does not need
/// it was written). The readers then still get at least `LOCK_WAIT + DRAIN_WAIT - LOCK_RETRY_UNTIL` (1 s), and the loop [`LOOP_WAIT`]:
/// 4 s in all at most, under `agora node`'s 5 s stop deadline ([`PASTE_WAIT`] is within the first second).
pub const LOCK_RETRY_UNTIL: Duration = Duration::from_secs(2);

/// t-15678: how long a node that stops waits at most for the commands that run and the prompts being pasted, before it lets go of a
/// terminal: a claimed card's prompt is typed whole, with its Enter.
pub const PASTE_WAIT: Duration = Duration::from_millis(500);

/// ADR-0104 O2: how long a node that stops waits at most for its supervision loop's last round, after it let the held adapters go.
pub const LOOP_WAIT: Duration = Duration::from_secs(1);

/// t-12903: until when, from the start of a stop, the node's running jobs are waited for: they are told to end at its start, and end
/// beside the rest of it. About half a second under `agora node`'s 5 s stop deadline, which counts from the signal: the control server
/// has ended by the time this one starts. Nothing is lost when the deadline cuts it short: all is written before the wait.
pub const JOBS_WAIT: Duration = Duration::from_millis(4500);

/// ADR-0104 O2: how long a node that stops waits at most for the readers of the adapters the holder runs to hand over what they read.
/// A read of a holder that does not answer waits up to the link's frame time (5 s); the stop does not. Lines the holder hands such a
/// reader after the wait count as given there and are lost, as with a kill. Under `agora node`'s whole stop deadline
/// (`crates/agora/src/main.rs`).
pub const DRAIN_WAIT: Duration = Duration::from_secs(2);

/// What an adapter's event changes in its conversation (and the mesh's view of it), as the supervision loop and a clean stop's drain
/// (ADR-0104 O2) both record it. Approval requests, ends and restarts are the loop's own.
pub(crate) fn chat_event(
    chat: &crate::chat::ChatBoard,
    mesh: &crate::mesh_server::MeshServer,
    e: &SupervisorEvent,
    now: u64,
) {
    match e {
        // What a chat agent says goes to its transcript (ADR-0038).
        SupervisorEvent::Adapter {
            agent,
            event: AdapterEvent::Chat { item, cuts, .. },
        } => {
            // Other agents see the kind of this item in fixed words (`workspace_status`), never its text.
            if let Some(word) = activity_word(item) {
                mesh.set_activity(agent, word);
            }
            // ADR-0111: the supervisor kept the places only from an adapter that declared `chat.cuts`.
            chat.push_item_cut(agent, item, cuts, now);
        }
        // #908: a queued prompt became the turn: its entry takes the time it went (the wall clock now, not the tick's, which is older
        // than what this tick already said).
        SupervisorEvent::PromptSending { agent, tag } => {
            // t-15701: a prompt that became the turn after this round's look at the queue still has its row.
            if let Some(g) = mesh.dispatches().queued_as(agent, *tag) {
                mesh.dispatches().kept.settled(&g);
            }
            chat.sending(agent, *tag, crate::daemon::now_ms());
        }
        // ADR-0090: a queued prompt went out (or could not), or was lost with its adapter.
        SupervisorEvent::PromptDequeued {
            agent,
            tag,
            sent,
            refused,
        } => {
            if *sent {
                chat.unqueue(agent, *tag, now);
            } else {
                // F519067: a dispatch prompt's task goes back to the board, so its notice keeps no words.
                chat.drop_queued_split(agent, &[*tag], now, |t| {
                    mesh.dispatches().is_queued(agent, t)
                });
            }
            // ADR-0095, t-17766: only when not one word reached the agent is the task given back as Refused; when the adapter
            // or its link ended after the line was written (`refused` false), it stays Unspecified so a person looks first.
            if let Some(g) = mesh.dispatches().dequeued(agent, *tag, *sent) {
                if *refused {
                    mesh.give_back_with_reason(
                        &g,
                        agora_protocol::v1::DispatchFailureReason::Refused,
                    );
                } else {
                    mesh.give_back(&g);
                }
            }
        }
        // ADR-0110 decision 6: a queued prompt whose adapter did not answer in time stays, marked as not confirmed. A dispatch prompt
        // gives its task back as for one that was not sent (today's handling).
        SupervisorEvent::PromptUnconfirmed {
            agent,
            tag,
            kind,
            waited_ms,
        } => {
            chat.unconfirmed(agent, *tag, kind, *waited_ms, now);
            if let Some(g) = mesh.dispatches().dequeued(agent, *tag, false) {
                mesh.give_back(&g);
            }
        }
        SupervisorEvent::PromptsDropped { agent, tags } => {
            // F519067: a dispatch prompt's task goes back to the board, so its notice keeps no words; the person's own keep theirs.
            // t-17752: never reached the agent; give back as Refused so a shared flow asks another agent of the slot.
            chat.drop_queued_split(agent, tags, now, |t| mesh.dispatches().is_queued(agent, t));
            mesh.give_back_dropped(agent, tags);
        }
        SupervisorEvent::OutputDropped { agent, bytes } => {
            chat.output_dropped(agent, *bytes, now);
        }
        // Review of #1103 (B1): a resumed session's replay of its conversation is shown only when this node holds none of it (its file
        // was purged, never written, or the agent never spoke here).
        SupervisorEvent::ReplayedChat { agent, items } => {
            chat.replayed(agent, items, now);
        }
        // Review of #1103, round 3: the transcript writer holds the agent's newest words back only while it is in a turn; leaving one
        // (or ending) closes them.
        SupervisorEvent::StateChanged { agent, state, .. } => {
            chat.set_working(agent, *state == agora_core::AgentState::Working);
        }
        SupervisorEvent::Exited { agent, .. } => {
            chat.set_working(agent, false);
        }
        _ => {}
    }
}

/// ADR-0095 / t-18075 part 2: whether a prompt held for terminal agent `a` may be pasted now, by its live screen: between turns, no
/// notice being typed into it (ADR-0147, review F3), t-15678, no pause that it is to wrap up for (ADR-0210), and no unsent draft,
/// window prompt being typed, or standing node prompt in its box: the prompt then waits as for a turn.
pub(crate) fn takes_held(sup: &Supervisor, a: &AgentId) -> bool {
    !sup.notice_typing(a)
        && !sup.pauses().holds_agent(a.as_str())
        && !sup.box_holds_task(a)
        && sup
            .terminal_readiness(a)
            .is_some_and(|(state, detects)| crate::task_dispatch::between_turns(state, detects))
}

/// ADR-0095: pastes a held dispatch prompt into its terminal agent on a thread of its own (the paste pauses); false when it cannot start
/// (no terminal, or the program turned bracketed paste off since the prompt was held, which is logged). A paste that fails on its
/// thread gives the task back there.
pub(crate) fn deliver_held(
    sup: &Mutex<Supervisor>,
    mesh: &Arc<crate::mesh_server::MeshServer>,
    h: &crate::task_dispatch::Held,
    start: crate::task_dispatch::PasteStart,
) -> bool {
    let control = {
        let s = sup.lock().unwrap_or_else(|e| e.into_inner());
        // ADR-0185 step 09c-2: a give pinned to a run is pasted only into that run, read in the guard that yields the terminal's input.
        if crate::control::run_moved(
            &s,
            &h.given.agent,
            h.given.leader.as_ref().and_then(|tag| tag.run),
        ) {
            // Operational log, not UI text.
            crate::log_line!(
                "task dispatch: {} no longer runs the run task {} was pinned to; the held prompt is dropped and the task given back",
                h.given.agent.as_str(),
                h.given.task_id
            );
            return false;
        }
        s.terminal(&h.given.agent)
            .map(|t| (t.bracketed_paste(), t.input_handle().ok()))
    };
    let c = match control {
        Some((true, Some(c))) => c,
        Some((false, _)) => {
            // Operational log, not UI text.
            crate::log_line!(
                "task dispatch: {} turned bracketed paste off; the held prompt for task {} is dropped and the task given back",
                h.given.agent.as_str(),
                h.given.task_id
            );
            return false;
        }
        _ => return false,
    };
    // On the terminal's input line: never on the tick, and after any prompt queued before it. A full line takes nothing, and the
    // task is given back as for a paste that cannot start.
    let (mesh, h, paste) = (Arc::clone(mesh), h.clone(), mesh.dispatches().paste());
    c.then(h.prompt.len(), move |c| {
        // t-18075 part 2 (small form): if the claim ended while held or waiting in the line, drop the paste.
        // With an anchor, give back as Refused (exact claim: no-op if ended, reopens if board refused the release);
        // without an anchor (plain board), only settle and drop so a re-claim by the same agent keeps the card.
        let still = mesh
            .dispatches()
            .is_running(&h.given.agent, &h.given.task_id, h.given.shared)
            && (h.given.shared || mesh.given_claim_is_current(&h.given, None));
        if !still {
            if !start.take() {
                return;
            }
            if h.given.anchor.is_some() {
                mesh.give_back_with_reason(
                    &h.given,
                    agora_protocol::v1::DispatchFailureReason::Refused,
                );
            } else {
                mesh.dispatches().kept.settled(&h.given);
            }
            drop(paste);
            return;
        }
        mesh.paste_given_if(c, &h, &start);
        drop(paste);
    })
    .is_ok()
}

/// ADR-0147: how often the supervision loop looks at the running agents' unread mesh messages.
pub(super) const NOTICE_LOOK_EVERY: Duration = Duration::from_secs(1);

/// ADR-0175 decision 6 (t-6332): how often the supervision loop tells senders whose mail waits unread past ten minutes
/// ([`crate::mesh_server::MeshServer::tell_overdue`]).
pub(super) const OVERDUE_LOOK_EVERY: Duration = Duration::from_secs(60);

/// ADR-0155 (t-2125 slice 2a-3): how often the team bindings of runs that ended are cleared (a look reads the board's bindings and,
/// only when there are some, each agent's live run).
pub(super) const TEAM_SWEEP_EVERY: Duration = Duration::from_secs(2);

/// ADR-0147: one look at the running agents for a notice of waiting messages. The supervisor's lock is let go before the broker's is
/// taken; each notice the rule gives is delivered on a thread of its own ([`crate::mesh_notice::deliver`]). ADR-0167: the same look
/// takes up the owner's standby requests and drops bindings whose run ended; with the notices off and nothing for standby to do it
/// returns before asking the supervisor anything.
pub(super) fn look_for_notices(
    sup: &Arc<Mutex<Supervisor>>,
    mesh: &Arc<crate::mesh_server::MeshServer>,
    chat: &Arc<crate::chat::ChatBoard>,
    views: &[crate::supervisor::AgentView],
    ledger: &crate::ledger::Ledger,
    pauses: &crate::pause_run::PauseRun,
) {
    // t-6321: the running agents no mail can reach (no mesh tools, nothing connected), said by the broker as `reach = none`.
    // From the views the loop already has, so the supervisor (whose lock the input path shares) is not asked.
    let runs: Vec<(AgentId, bool)> = views
        .iter()
        .filter(|v| v.running)
        .map(|v| (v.id.clone(), v.mesh_tools))
        .collect();
    mesh.look_for_no_route(&runs, std::time::Instant::now());
    let notices = mesh.notices();
    // t-12464: the host kinds' runs this node took up and cannot wake, said by the broker (`host_restarted`) and for `agora doctor`.
    mesh.note_host_restarted(
        views
            .iter()
            .filter(|v| v.running && v.host_restarted)
            .map(|v| v.id.clone())
            .collect(),
    );
    // t-13437: and those nothing can be typed into, their screen being blank.
    mesh.note_blank_screens(
        views
            .iter()
            .filter(|v| v.running && v.blank)
            .map(|v| v.id.clone())
            .collect(),
    );
    // ADR-0190 Amendment E: the senders of a notice that began a turn are told so, once, even if the agent has read its mail by now.
    for v in views.iter().filter(|v| v.running && v.wake_started) {
        if let Some((senders, route)) = notices.take_started(&v.id, v.run_id) {
            mesh.tell_started(&senders, route);
        }
    }
    let tell = notices.policy() != crate::mesh_notice::TellIdle::Off;
    // ADR-0167: when each run was first seen, from the views the loop already has (a standby request older than its run is stale).
    notices.standby_note_runs(
        views.iter().filter(|v| v.running).filter_map(|v| v.run_id),
        now_ms(),
    );
    // ADR-0210: mail wakes no agent that is being paused.
    let running: Vec<&crate::supervisor::AgentView> = views
        .iter()
        .filter(|v| v.running && !pauses.holds_agent(v.id.as_str()))
        .collect();
    // ADR-0167 Amendment A: the machine's `mesh.wake_terminal`. Its cheap question asks the broker only: with no unread item addressed
    // to any running agent, and no new or ended run since the last full look (the reach the window shows), only a periodic refresh of wake estimates is due.
    let wake = notices.wake_terminal();
    let machine_wants = wake != crate::mesh_notice::WakeTerminal::Off && {
        let ids: Vec<AgentId> = running.iter().map(|v| v.id.clone()).collect();
        notices.runs_changed(running.iter().map(|v| (v.id.clone(), v.run_id)))
            || mesh.notice_look_due(&ids)
    };
    // The cheap question first: with the notices off (the default), no standby binding or new request and nothing for the machine's
    // line, the supervisor (whose lock the input path shares) is not asked anything.
    if !tell && !notices.standby_wanted() && !machine_wants {
        return;
    }
    let routes: Vec<_> = {
        let s = sup.lock().unwrap_or_else(|e| e.into_inner());
        running
            .iter()
            .map(|v| {
                (
                    s.notice_route(&v.id),
                    s.first_prompt_entered(&v.id),
                    s.terminal_last_input(&v.id),
                )
            })
            .collect()
    };
    // ADR-0167: the owner's standby requests are taken up, and bindings of runs that ended dropped, whatever `mesh.tell_idle` says.
    let live: std::collections::BTreeMap<AgentId, crate::mesh_standby::Live> = running
        .iter()
        .zip(&routes)
        .filter_map(|(v, (route, _, _))| {
            Some((
                v.id.clone(),
                crate::mesh_standby::Live {
                    run: v.run_id?,
                    structured: matches!(route, Some((crate::mesh_notice::Route::Structured, _))),
                    terminal: matches!(route, Some((route, _)) if route.is_terminal()),
                },
            ))
        })
        .collect();
    for (id, outcome) in notices.standby_look(&live, now_ms()) {
        crate::log_line!("mesh standby: {} {}", id.as_str(), outcome.words());
        // t-6413 (ADR-0167 Amendment B decision 1): the owner's off for an agent kept dormant for mail drops it, and the ledger keeps
        // the no, so neither its mail nor a node's restart brings it back.
        // One that waits in a pause stays Paused: only a stop of it is a no to its going on (ADR-0210).
        if outcome == crate::mesh_standby::Outcome::Off
            && mesh.is_dormant(&id)
            && !mesh.waits_in_a_pause(&id)
        {
            ledger.end_by_request(id.as_str(), now_ms());
            mesh.forget_dormant(&id);
        }
    }
    // Amendment A: the terminal runs the machine's line covers now (not declined by the owner).
    let covered: std::collections::BTreeSet<AgentId> =
        if wake == crate::mesh_notice::WakeTerminal::Off {
            std::collections::BTreeSet::new()
        } else {
            running
                .iter()
                .zip(&routes)
                .filter(|(v, (route, _, _))| {
                    matches!(route, Some((route, _)) if route.is_terminal())
                        && !notices.standby_declined(&v.id, v.run_id)
                })
                .map(|(v, _)| v.id.clone())
                .collect()
        };
    // ADR-0167 point 4: the broker says how each agent is reached (`agents_list`, `workspace_status`), and while any run is enrolled
    // (or covered by the machine's line) the owner's reach file and the log say it too.
    if let Some(enrolled) = notices.standby_changed(&covered) {
        mesh.set_standby(enrolled);
    }
    let reach = if notices.standby_any() || !covered.is_empty() {
        let ids: Vec<AgentId> = running.iter().map(|v| v.id.clone()).collect();
        mesh.reach_of(&ids)
    } else {
        std::collections::BTreeMap::new()
    };
    for (id, word) in notices.standby_reach(reach) {
        crate::log_line!("mesh standby: {} reach {word}", id.as_str());
    }
    // ADR-0167: a run enrolled in standby (or, Amendment A, covered by the machine's line) is looked at whatever `mesh.tell_idle`
    // says.
    if !(tell || notices.standby_any() || !covered.is_empty()) || running.is_empty() {
        mesh.set_wake_rules(Default::default());
        return;
    }
    let now = Instant::now();
    let ids: Vec<AgentId> = running.iter().map(|v| v.id.clone()).collect();
    let mut facts = mesh.unread_of(&ids);
    // t-6321: the covered runs whose direct items can't wake them because no leader is known here, as (count, newest).
    let mut wake_rules = std::collections::BTreeMap::new();
    let mut leader_known = vec![false; running.len()];
    let mut direct_before_filter = vec![None; running.len()];
    let mut no_leader: Vec<Option<(usize, u64)>> = vec![None; running.len()];
    // Amendment A, `leader`: a run the machine's line covers (and the owner did not enroll) is woken only for its project's leader's
    // items. The leader is read before the broker's lock is taken again.
    if wake == crate::mesh_notice::WakeTerminal::Leader {
        let only_line: Vec<usize> = running
            .iter()
            .enumerate()
            .filter(|(_, v)| covered.contains(&v.id) && !notices.standby_enrolled(&v.id, v.run_id))
            .map(|(i, _)| i)
            .collect();
        if !only_line.is_empty() {
            let asked: Vec<AgentId> = only_line.iter().map(|&i| running[i].id.clone()).collect();
            let leaders = mesh.leaders_of(&asked);
            for (&i, leader) in only_line.iter().zip(leaders) {
                if let Some((_, Some(u))) = facts.get_mut(i) {
                    // ADR-0180: the reason matters on a local board too.
                    direct_before_filter[i] = Some((u.direct, u.direct_newest));
                    // ADR-0192: with no leader known, the owner's message to every agent that asked to wake still counts; the
                    // other items addressed to the run are the ones no leader can wake it for.
                    let (direct, newest, oldest) = leader.as_ref().map_or_else(
                        || mesh.unread_wake_broadcasts(&running[i].id),
                        |l| mesh.unread_from_leader(&running[i].id, l),
                    );
                    if leader.is_none()
                        && u.direct > direct
                        && !mesh.leader_just_asked(&running[i].id)
                    {
                        no_leader[i] = Some((u.direct - direct, u.direct_newest));
                    }
                    u.direct = direct;
                    u.direct_newest = newest;
                    u.direct_oldest_at_ms = oldest;
                }
                leader_known[i] = leader.is_some();
                wake_rules.insert(
                    running[i].id.clone(),
                    agora_mesh::broker::WakeRule {
                        leader_only: true,
                        leader,
                        ..Default::default()
                    },
                );
            }
        }
    }
    let seen: Vec<crate::mesh_notice::Seen> = running
        .iter()
        .zip(routes)
        .zip(facts)
        .zip(
            no_leader
                .into_iter()
                .zip(leader_known)
                .zip(direct_before_filter),
        )
        .map(
            |(
                ((v, (route, entered, input_at)), (waiting, unread)),
                ((no_leader, leader_known), direct_before_filter),
            )| {
                crate::mesh_notice::Seen {
                    id: v.id.clone(),
                    run: v.run_id,
                    kind: v.kind.clone(),
                    state: v.state,
                    route: route.map(|(r, _)| r),
                    // In its startup window, or a task's prompt is about to reach it (ADR-0095).
                    starting: route.is_some_and(|(_, starting)| starting)
                        || mesh.dispatches().busy_with(&v.id, now),
                    waiting,
                    unread,
                    // ADR-0147 Amendment C: only an agent another agent started or one running a dispatched task, and only after its
                    // first turn.
                    helper: v.parent.is_some() || mesh.dispatches().runs_dispatched(&v.id),
                    turned: entered,
                    // Only this branch filtered direct mail to the bound leader above.
                    leader_known,
                    direct_before_filter,
                    enrolled: notices.standby_enrolled(&v.id, v.run_id),
                    machine: covered.contains(&v.id),
                    input_at,
                    no_leader,
                }
            },
        )
        .collect();
    let attempts = notices.tick(&seen, now, now_ms());
    notices.describe_wakes(&seen, &mut wake_rules);
    mesh.set_wake_rules(wake_rules);
    for attempt in attempts {
        crate::mesh_notice::deliver(sup, chat, notices, mesh, attempt);
    }
}

/// ADR-0147 Amendment A: the running agents' unread mesh items (count and the oldest one's time) as the hub is told them, in the
/// order given; an agent with none has a count of 0. One look under the broker's lock. With `keyed` (the link agreed on
/// `mesh.unread_keys.v1`, Amendment B), each carries the keys of its newest items.
pub(super) fn unread_now(
    mesh: &crate::mesh_server::MeshServer,
    running: &[&crate::supervisor::AgentView],
    keyed: bool,
) -> Vec<(AgentId, crate::unread_feed::UnreadNow)> {
    let ids: Vec<_> = running.iter().map(|v| v.id.clone()).collect();
    let facts = mesh.unread_of(&ids);
    let reach = if facts
        .iter()
        .any(|(_, u)| u.as_ref().is_some_and(|u| u.direct > 0))
    {
        mesh.reach_of(&ids)
    } else {
        Default::default()
    };
    let at = Instant::now();
    facts
        .into_iter()
        .zip(running)
        .map(|((waiting, unread), view)| {
            let id = &view.id;
            let now = unread.map_or_else(crate::unread_feed::UnreadNow::default, |u| {
                let mut now = crate::unread_feed::UnreadNow::new(u.count, u.oldest_at_ms);
                if u.direct > 0 {
                    now.wake_outcome =
                        mesh.notices()
                            .unread_outcome(id, view.run_id, u.direct_newest);
                    // ADR-0190 Amendment E: the run says itself that a notice began its turn; which one it was is the notices' to say.
                    if view.wake_started && mesh.notices().told_of(id, view.run_id, u.direct_newest)
                    {
                        now.wake_turn = v1::UnreadWakeTurn::Started;
                    }
                }
                if u.direct > 0 && !waiting {
                    use agora_mesh::broker::{REACH_UNREAD, REACH_WAKE};
                    let notices = mesh.notices();
                    now.wake_reason = match reach.get(id).copied() {
                        Some(REACH_UNREAD) if notices.wake_disabled(id, view.run_id) => {
                            v1::UnreadWakeReason::LocalPolicy
                        }
                        Some(REACH_WAKE | REACH_UNREAD) => {
                            notices.unread_reason(id, view.run_id, u.direct, u.direct_newest, at)
                        }
                        _ => Default::default(),
                    };
                }
                if u.count > 0
                    && !waiting
                    && matches!(
                        view.state,
                        agora_core::AgentState::Idle | agora_core::AgentState::Done
                    )
                {
                    now.in_the_way = mesh.notices().unread_box(id, view.run_id, at);
                }
                if keyed {
                    now.with_keys(mesh.unread_keys(&u))
                } else {
                    now
                }
            });
            (id.clone(), now)
        })
        .collect()
}

/// ADR-0147 Amendment A: an agent's unread count as the event says it; content-free (no message id, sender, body or path), with
/// the opaque keys of Amendment B when the link agreed on them.
pub(super) fn unread_changed(id: &AgentId, now: crate::unread_feed::UnreadNow) -> Body {
    Body::AgentUnreadChanged(v1::AgentUnreadChanged {
        agent_id: id.as_str().to_string(),
        count: now.count,
        oldest_at_ms: now.oldest_at_ms,
        keys: now.keys,
        wake_reason: now.wake_reason as i32,
        wake_outcome: now.wake_outcome as i32,
        wake_turn: now.wake_turn as i32,
        r#box: now.in_the_way as i32,
    })
}

/// ADR-0147 Amendment A: one look at the running agents' unread counts; what changed is recorded for the hub, at most once per agent
/// every 5 s and a drop to 0 at once ([`crate::unread_feed::UnreadFeed`]). Only while the hub link agreed on `mesh.unread.v1`;
/// otherwise nothing is recorded and the feed forgets what it told, so a hub that agrees later is told every count that is not 0.
pub(super) fn look_for_unread(
    feed: &mut crate::unread_feed::UnreadFeed,
    mesh: &crate::mesh_server::MeshServer,
    ev: &EventSink,
    views: &[crate::supervisor::AgentView],
    now: Instant,
) {
    if !ev.unread_link() {
        feed.relinked();
        return;
    }
    let running: Vec<&crate::supervisor::AgentView> = views.iter().filter(|v| v.running).collect();
    // Each with its run: a restart or a resume under the same id is told its count again (its `AgentStarted` cleared the hub's).
    let values: Vec<_> = unread_now(mesh, &running, ev.unread_keys_link())
        .into_iter()
        .zip(&running)
        .map(|((id, value), v)| (id, (v.run_id, v.restarts), value))
        .collect();
    for (id, value) in feed.look(now, &values) {
        ev.record(unread_changed(&id, value));
    }
}

/// t-10646: before the looks at the unread counts and reach, each agent whose `AgentStarted` was logged since the last ones is
/// forgotten by both feeds, so its values are told again after that start. A launch logs its start on the control thread once the
/// run is in the supervisor's list, and a look in between told the hub a value it dropped (the agent unknown or stopped there) or
/// that the start then cleared; told only once, it was never told again while it stayed the same.
pub(super) fn forget_started(
    ev: &EventSink,
    unread: &mut crate::unread_feed::UnreadFeed,
    reach: &mut crate::reach_feed::ReachFeed,
) {
    for id in ev.take_started() {
        unread.forget(&id);
        reach.forget(&id);
    }
}

/// ADR-0175 decision 6 (t-6332 node step): an agent's reach as the event says it; words only (no message, sender or count).
pub(super) fn reach_changed(id: &AgentId, now: crate::reach_feed::Reach) -> Body {
    Body::AgentReachChanged(v1::AgentReachChanged {
        agent_id: id.as_str().to_string(),
        reach: now.reach.to_string(),
        reason: now.reason.to_string(),
    })
}

/// ADR-0175 decision 6 (t-6332 node step): one look at how mail reaches the running agents the broker knows; what changed is recorded
/// for the hub, at most once per agent every 5 s ([`crate::reach_feed::ReachFeed`]). Only while the hub link agreed on
/// `mesh.reach.v1`; otherwise nothing is recorded and the feed forgets what it told, so a hub that agrees later is told each.
pub(super) fn look_for_reach(
    feed: &mut crate::reach_feed::ReachFeed,
    mesh: &crate::mesh_server::MeshServer,
    ev: &EventSink,
    views: &[crate::supervisor::AgentView],
    now: Instant,
) {
    if !ev.reach_link() {
        feed.relinked();
        return;
    }
    use crate::reach_feed::{Phase, RESUME};
    let running: Vec<&crate::supervisor::AgentView> = views.iter().filter(|v| v.running).collect();
    let ids: Vec<AgentId> = running.iter().map(|v| v.id.clone()).collect();
    let words = mesh.reach_words_of(&ids);
    // Each with its run: a restart or a resume under the same id is told its reach again (its `AgentStarted` cleared the hub's).
    // t-6402: a dormant agent (from the broker, since a node that started again holds no view of it) with the time it went dormant.
    let mut values: Vec<_> = words
        .running
        .into_iter()
        .filter_map(|(id, reach)| {
            let v = running.iter().find(|v| v.id == id)?;
            Some((id, Phase::Running((v.run_id, v.restarts)), reach))
        })
        .collect();
    values.extend(
        words
            .dormant
            .into_iter()
            .map(|(id, until)| (id, Phase::Dormant(until), RESUME)),
    );
    // Read after sampling the broker: if the resume already finished, its AgentStarted is ahead of us.
    let resuming = mesh.notices().resuming_for_mail(now);
    for (id, reach) in feed.look_during_resume(now, &values, resuming.as_ref()) {
        ev.record(reach_changed(&id, reach));
    }
}

/// ADR-0175 decision 6: an announcement's `NodeOnline` and `AgentStarted`s clear the hub's reach of the agents they name, so each
/// running agent's reach is said again right after them (only to a hub that agreed on it), and (t-6402) each dormant agent's
/// `resume`, since `NodeOnline` clears the producer's stopped agents' too. The feed keeps what it told.
pub(super) fn restate_reach(
    ev: &EventSink,
    mesh: &crate::mesh_server::MeshServer,
    views: &[crate::supervisor::AgentView],
) {
    if !ev.reach_link() {
        return;
    }
    let running: Vec<AgentId> = views
        .iter()
        .filter(|v| v.running)
        .map(|v| v.id.clone())
        .collect();
    let words = mesh.reach_words_of(&running);
    for (id, reach) in words.running {
        ev.restate(reach_changed(&id, reach));
    }
    for (id, _) in words.dormant {
        ev.restate(reach_changed(&id, crate::reach_feed::RESUME));
    }
}

/// ADR-0147 Amendment A: an announcement's `NodeOnline` and `AgentStarted`s clear the hub's counts of the agents they name, so each
/// running agent's count that is not 0 is said again right after them (only to a hub that agreed on them). The feed keeps what it
/// told: at worst it tells a held-back value once more.
pub(super) fn restate_unread(
    ev: &EventSink,
    mesh: &crate::mesh_server::MeshServer,
    views: &[crate::supervisor::AgentView],
) {
    if !ev.unread_link() {
        return;
    }
    let running: Vec<_> = views.iter().filter(|v| v.running).collect();
    for (id, now) in unread_now(mesh, &running, ev.unread_keys_link()) {
        if now.count > 0 {
            ev.restate(unread_changed(&id, now));
        }
    }
}

/// The node's agent kinds: the built-in manifests, then every `*.toml` in `dir` (a file there replaces the built-in kind of the same
/// name or adds one; see `crate::manifests`), and each file that could not be read or parsed with the reason.
/// The node reads them at start and again before it lists or starts agents, so a manifest added later is seen without a restart.
/// `rules` is the signed detection-rule list in use (`crate::manifests::rule_updates::kept`, ADR-0117 Amendment A), laid over the built-in kinds.
pub fn load_manifests(
    dir: &Path,
    rules: Option<&agora_adapters::rules_update::RulesList>,
) -> (Vec<crate::manifests::Loaded>, Vec<(PathBuf, String)>) {
    let (loaded, problems) = crate::manifests::load_with(dir, rules);
    // A file that is not loaded says so, and why (the field it breaks, G005's limits among them), so a kind does not just vanish.
    for (file, why) in &problems {
        match why {
            crate::manifests::Problem::Update { kind, error } => crate::log_line!(
                "manifests: the signed detection-rule list's entry for {kind} is not used ({}); its built-in rules stay",
                error.code()
            ),
            _ => crate::log_line!("manifests: {} is not loaded: {why}", file.display()),
        }
    }
    let problems: Vec<(PathBuf, String)> = problems
        .into_iter()
        .map(|(p, why)| (p, why.to_string()))
        .collect();
    for (kind, file) in crate::manifests::passed_over(dir) {
        crate::log_line!(
            "manifests: {} is an unchanged copy of an older built-in {kind}; the newer built-in one is used and the file is left as it is",
            file.display()
        );
    }
    for (kind, file) in crate::manifests::shadowing(&loaded) {
        // t-15503: an older one is said so, with the step that sets it aside.
        let older = loaded
            .iter()
            .find(|l| l.manifest.kind == kind)
            .zip(
                crate::manifests::BUILT_IN
                    .iter()
                    .filter_map(|(_, t)| agora_adapters::manifest::Manifest::parse(t).ok())
                    .find(|m| m.kind == kind),
            )
            .is_some_and(|(l, b)| crate::manifests::version_older(&l.manifest.version, &b.version));
        if older {
            crate::log_line!(
                "manifests: {} replaces the built-in kind {kind} with an OLDER description; `agora manifests set-aside {kind}` renames it",
                file.display()
            );
        } else {
            crate::log_line!(
                "manifests: {} replaces the built-in kind {kind}; newer built-in features of it (such as plan limits) are not used",
                file.display()
            );
        }
    }
    (loaded, problems)
}

/// The state a ledger entry last knew (its `last_state` word), or `None` for one that is not a state worth showing again.
pub(super) fn ledger_state(word: &str) -> Option<agora_core::AgentState> {
    match word {
        "working" => Some(agora_core::AgentState::Working),
        "blocked" => Some(agora_core::AgentState::Blocked),
        "idle" => Some(agora_core::AgentState::Idle),
        "done" => Some(agora_core::AgentState::Done),
        _ => None,
    }
}

/// t-6584 step 5 (ADR-0160 Amendment A, decision 5): an agent taken up from the holder keeps a confined level only when an earlier node
/// recorded that the holder started it confined (`confined_by`) and its process still checks out as that record says: the process
/// the ledger recorded (pid, start time, boot), the holder's child, `NoNewPrivs` set, and its own namespaces when they were planned
/// ([`agora_platform::confined_as_planned`]). Anything else with a level other than `off` counts as unconfined from now on (the
/// strict side: a policy that wants confined agents treats it as one that is not). The agent runs on either way. The Git file of
/// its launch is taken over when it is the node's own and the process is the one the ledger recorded
/// ([`crate::gitconfig::LaunchFile::take_over`]), so it goes when the agent ends; otherwise it is left where it is.
///
/// t-11636 slice 5b (ADR-0160 Amendment C decisions 4 and 5): a kept agent (`confined_by` [`agora_platform::CONFINED_BY_TOKEN`],
/// Windows) whose SID was read before its take-up (`kept_sid`) keeps a confined level when [`kept_take_up`] passes; its terminal then
/// holds its ledgers, taken back once its job is over (`KeptEnd::TakenUp`). Its endpoint admits that SID either way.
#[allow(clippy::too_many_arguments)]
fn take_up_confinement(
    hub: &std::sync::Arc<crate::holder::HolderHub>,
    sup: &mut Supervisor,
    ledger: &crate::ledger::Ledger,
    cfg: &NodeConfig,
    entry: &crate::ledger::Entry,
    pid: u32,
    holder: (u32, u64),
    kept_sid: Option<&str>,
) -> bool {
    let id = AgentId::new(entry.agent_id.clone());
    let file = taken_launch_file(cfg, entry, pid);
    if confined_take_up(entry, pid, holder.0) {
        sup.take_up_confinement(&id, Some(entry.namespaced), file);
        return true;
    }
    sup.take_up_confinement(&id, None, file);
    if let Some(sid) = kept_sid {
        let recorded = (!entry.git_config.is_empty()).then(|| Path::new(&entry.git_config));
        let ledgers = kept_take_up(
            sid,
            || recorded_process(entry, pid),
            || {
                let profile = sup
                    .kept_take_up_profile(&id, recorded)
                    .ok_or(agora_platform::KeptTakeUpRefusal::Wider)?;
                agora_platform::kept_take_up_check(pid, holder, entry.kept_job.as_str(), &profile)
            },
        );
        if let Some(ledgers) = ledgers {
            let end = crate::kept::KeptEnd::TakenUp {
                ledgers,
                holder,
                job: entry.kept_job.clone(),
            };
            if sup.take_up_kept(&id, end, hub) {
                return true;
            }
        }
    }
    // t-11636 slice 5c: a run in a kept job that does not check out (or was taken up as unconfined before) while the arm is on runs on
    // in that job: it counts as unconfined, and its job's name is kept (terminal and ledger) for the next node start's sweep
    // (agent-249's condition 2), also through later restarts, whose ticks would otherwise write it away.
    if let Some(job) = unconfined_kept_name(kept_arm_on(), entry) {
        if is_kept_record(entry) {
            crate::log_line!(
                "holder: {} is taken up as unconfined: its confinement does not check out",
                entry.agent_id
            );
        }
        sup.note_unconfined_kept(&id, job.clone());
        ledger.set_unconfined_kept(&entry.agent_id, job, now_ms());
        return false;
    }
    counted_unconfined(ledger, entry);
    false
}

/// t-11636 slice 5c: the kept job a taken-up run that counts as unconfined still runs in, while the arm is on (`on`): any record naming
/// one, a kept start's that failed its check and one an earlier node already took up as unconfined (no word, the name only) alike.
/// A record that passes its check as confined never gets here: `take_up_confinement` returns before it calls this (control flow, not a test;
/// agent-249's read of 4343cd701).
fn unconfined_kept_name(
    on: bool,
    entry: &crate::ledger::Entry,
) -> Option<&crate::kept::KeptJobName> {
    (on && !entry.kept_job.is_empty()).then_some(&entry.kept_job)
}

/// t-11636 slice 5: whether `entry` records a kept start (Windows): its word, a level other than `off`, and its kept job's name.
fn is_kept_record(entry: &crate::ledger::Entry) -> bool {
    entry.confined_by == agora_platform::CONFINED_BY_TOKEN
        && entry.confinement.as_deref().is_some_and(|l| l != "off")
        && !entry.kept_job.is_empty()
}

/// t-11636 slice 5b: whether the kept take-up's arm runs: kept starts are on ([`crate::supervisor::kept_start_on`]) and this system's
/// holder keeps them ([`agora_platform::holder_keeps_start`]). Off, no token is read and a kept agent is taken up as before.
fn kept_arm_on() -> bool {
    crate::supervisor::kept_start_on() && agora_platform::holder_keeps_start()
}

/// t-11636 slice 5b (agent-249's condition 1 of the 5b design): the SID a kept agent's endpoint is made again for, read by `read` only
/// when the arm is on (`on`), `entry` records a kept start (its word, a level other than `off`, a job's name) and `recorded` says the
/// holder's process is the one the ledger recorded; else `None` and no token is read (a fresh identity, as before).
fn kept_sid_to_read(
    on: bool,
    entry: &crate::ledger::Entry,
    recorded: impl FnOnce() -> bool,
    read: impl FnOnce() -> Option<String>,
) -> Option<String> {
    if !(on && is_kept_record(entry) && recorded()) {
        return None;
    }
    read()
}

/// t-11636 slice 5b (decision 5): a kept agent's check after its take-up: `check` (the platform's, on the profile the node gives it now)
/// passes for the SID read before (`sid`), and `recorded` still holds after it, so both reads were of the very process the ledger
/// recorded. Its ledgers, or `None`: it counts as unconfined, and its endpoint stays the one made for `sid`.
fn kept_take_up(
    sid: &str,
    recorded: impl Fn() -> bool,
    check: impl FnOnce() -> Result<agora_platform::KeptTakeUp, agora_platform::KeptTakeUpRefusal>,
) -> Option<Vec<PathBuf>> {
    if !recorded() {
        return None;
    }
    let got = check().ok()?;
    (got.sid == sid && recorded()).then_some(got.ledgers)
}

/// t-11636 slice 5c (agent-249's M3 of the slice 5 plan): the ACL ledgers of the live holder to take back at a node start: those whose
/// agent SID no process in any of the holder's kept jobs holds (`live`). Nothing when `refused` (the node cannot tell every kept agent
/// and its job: see [`sweep_kept_ledgers`]) or when `live` could not be read.
///
/// Why a SID that no kept job holds is held by no process at all (agent-249's condition 1 of the 5c plan): an agent SID is random per
/// run and only ever put in the restricted token the node makes for that run (ADR-0050 decision 5), and a kept start runs in its own
/// kept job, made kill-on-close with neither `JOB_OBJECT_LIMIT_BREAKAWAY_OK` nor `JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`
/// (`winkeep::kept_job_named`; decision 2's check refuses a job with either, and so does `kept_take_up_check`), so a child it starts
/// stays in the job: `CREATE_BREAKAWAY_FROM_JOB` is refused there. The job lets the user only query it, so the agent cannot change its
/// limits. A restart of a taken-up agent under the same SID is a kept start again (its new job's name recorded by the tick), or the
/// node's own start, which ends with the node before any later node start can sweep. Not stopped: the node's own user, who can build a
/// token with any SID and could act as the node anyway (the build note of slice 5b).
fn sweep_choice(
    owned: Vec<(String, PathBuf)>,
    refused: bool,
    live: Option<&std::collections::BTreeSet<String>>,
) -> Vec<PathBuf> {
    let Some(live) = live.filter(|_| !refused) else {
        return Vec::new();
    };
    owned
        .into_iter()
        .filter(|(sid, _)| !live.contains(sid))
        .map(|(_, path)| path)
        .collect()
}

/// What [`sweep_kept_ledgers`] did.
#[derive(Debug, Default, PartialEq, Eq)]
struct Swept {
    /// Ledgers taken back (or found gone or another owner's: nothing of them was left for this node).
    taken: usize,
    /// Why the sweep took nothing back, when it did not run.
    refused: Option<&'static str>,
    /// The first error a take-back gave (the others are counted with it, never retried).
    failed: Option<(std::io::ErrorKind, usize)>,
}

/// t-11636 slice 5c: the sweep of the live holder's ACL ledgers at a node start ([`take_up_held`], its only caller: a session reopen
/// never sweeps). Nothing is read while the arm is off (`on`). `refusal` says why the node cannot tell every kept agent of the holder
/// (agent-249's (a) and (b)), and then nothing is read either. Otherwise `owned` lists the holder's ledgers, `sids` reads the SIDs of
/// every process in the jobs `protect` names (`None`: one could not be read, so nothing is taken back), and each ledger
/// [`sweep_choice`] picks is taken back once through `take_back`. Errors are counted, never retried in this run.
fn sweep_kept_ledgers(
    on: bool,
    refusal: Option<&'static str>,
    protect: &[String],
    owned: impl FnOnce() -> Vec<(String, PathBuf)>,
    sids: impl FnOnce(&[&str]) -> Option<std::collections::BTreeSet<String>>,
    mut take_back: impl FnMut(&Path) -> std::io::Result<bool>,
) -> Swept {
    let mut swept = Swept::default();
    if !on {
        return swept;
    }
    if let Some(why) = refusal {
        swept.refused = Some(why);
        return swept;
    }
    let owned = owned();
    if owned.is_empty() {
        return swept;
    }
    let names: Vec<&str> = protect.iter().map(String::as_str).collect();
    let live = sids(&names);
    if live.is_none() {
        swept.refused = Some("unreadable");
    }
    for path in sweep_choice(owned, false, live.as_ref()) {
        match take_back(&path) {
            Ok(_) => swept.taken += 1,
            Err(e) => match &mut swept.failed {
                Some((_, n)) => *n += 1,
                None => swept.failed = Some((e.kind(), 1)),
            },
        }
    }
    swept
}

/// t-6584 step 5: whether the run the holder reports as `pid` is the very process the ledger recorded for `entry` (pid, start time,
/// boot), read now.
fn recorded_process(entry: &crate::ledger::Entry, pid: u32) -> bool {
    entry.process().is_some_and(|p| {
        p.pid == pid
            && agora_platform::process_identity(pid)
                .is_ok_and(|now| (now.started, &now.boot) == (p.started, &p.boot))
    })
}

/// ADR-0079 Amendment A: an entry of the ledger's second copy, which may be a few minutes old, stands only for the very process it names;
/// one of the ledger itself needs no such proof here.
fn as_the_copy_says(entry: &crate::ledger::Entry, pid: u32) -> bool {
    !entry.from_copy || recorded_process(entry, pid)
}

/// Why a run the holder reported is not taken up and so ended ([`take_up_held`]): fixed words for the operational log, asked in the
/// order the take-up asks. `spawned`: the spawn record names its process.
fn why_not_taken(
    entry: Option<&crate::ledger::Entry>,
    running: bool,
    theirs: bool,
    spawned: bool,
    pid: u32,
) -> &'static str {
    match entry {
        _ if !running => "not running",
        None => "not in the list",
        Some(e) if e.stop_asked => "stop asked",
        Some(e) if !e.interrupted() => "ended before",
        Some(e) if !theirs && !spawned && e.holder_pid != 0 => "another keeper",
        Some(e) if !theirs && !spawned => {
            if e.process().is_some() {
                "another process"
            } else {
                "no process"
            }
        }
        Some(e) if !spawned && !as_the_copy_says(e, pid) => {
            if e.process().is_some() {
                "another process"
            } else {
                "no process"
            }
        }
        Some(_) => "no session",
    }
}

/// Operational log, not UI text: an agent of the holder that this start ends, and why; no path and no command.
fn say_not_taken(id: &str, why: &str) {
    crate::log_line!("holder: {id} is not taken up and is ended: {why}");
}

/// ADR-0190 Amendment D decision 1: the host protocol version the ledger recorded for the run the holder reports as `pid`, only when
/// that is the very process it was recorded for ([`recorded_process`]); `None` for another one, and for a run not in host mode.
fn recorded_mode(entry: &crate::ledger::Entry, pid: u32) -> Option<u32> {
    Some(entry.host_protocol).filter(|p| *p != 0 && recorded_process(entry, pid))
}

/// t-6584 steps 5 and 6: whether a taken-up run keeps a confined level (see [`take_up_confinement`]): recorded as started confined
/// through the start step, at a level other than `off`, and the process the ledger recorded both before and after the confinement
/// check (which reads its own start time before and after too), so both checks are of the same process.
fn confined_take_up(entry: &crate::ledger::Entry, pid: u32, holder: u32) -> bool {
    entry.confined_by == agora_platform::CONFINED_BY
        && entry.confinement.as_deref().is_some_and(|l| l != "off")
        && !test_take_up_unconfined()
        && recorded_process(entry, pid)
        && agora_platform::confined_as_planned(pid, holder, entry.namespaced)
        && recorded_process(entry, pid)
}

/// t-6584 step 5: the Git file of `entry`'s launch, taken over only for the very process its launch started (agent-246: another run's
/// entry naming it takes nothing) and only when it is the node's own ([`crate::gitconfig::LaunchFile::take_over`]).
fn taken_launch_file(
    cfg: &NodeConfig,
    entry: &crate::ledger::Entry,
    pid: u32,
) -> Option<crate::gitconfig::LaunchFile> {
    (entry.confined_by == agora_platform::CONFINED_BY
        && !entry.git_config.is_empty()
        && recorded_process(entry, pid))
    .then(|| crate::gitconfig::LaunchFile::take_over(&cfg.data_dir, Path::new(&entry.git_config)))
    .flatten()
}

/// t-6584 step 5: a taken-up run whose confinement does not check out counts as unconfined from now on, when its record said
/// otherwise.
fn counted_unconfined(ledger: &crate::ledger::Ledger, entry: &crate::ledger::Entry) {
    // A record of either system's word counts: it said the agent was confined.
    let recorded = !entry.confined_by.is_empty();
    let confined_level = entry.confinement.as_deref().is_some_and(|l| l != "off");
    if recorded || confined_level {
        crate::log_line!(
            "holder: {} is taken up as unconfined: its confinement does not check out",
            entry.agent_id
        );
        ledger.set_unconfined(&entry.agent_id, now_ms());
    }
}

/// t-9709: whether the adapter session `entry` keeps may be taken up for the process the holder reports now, whose run is `held_run`:
/// only when it was written for the entry's run and that run is that process (a held run's id is its process's, ADR-0109), never one
/// an earlier run left. An entry without the key is one only a node from before wrote (a new run clears the key with the session),
/// taken up as then; one whose key does not read is not. None at all (a new run's, not written yet) is never taken up.
fn session_of_this_run(entry: &crate::ledger::Entry, held_run: Option<[u8; 16]>) -> bool {
    !entry.adapter_session.is_empty()
        && match entry.adapter_run {
            crate::ledger::AdapterRun::Absent => true,
            crate::ledger::AdapterRun::Malformed => false,
            crate::ledger::AdapterRun::Bound(r) => entry.run == Some(r) && held_run == Some(r),
        }
}

/// t-9709: writes a held adapter's [`crate::supervisor::HeldAdapterSnapshot`] to the ledger in one write
/// ([`crate::ledger::Ledger::record_held_adapter`]). A write that fails is logged; the supervision tick writes the same again. `true`
/// when it was written.
pub(crate) fn record_held_adapter(
    ledger: &crate::ledger::Ledger,
    id: &AgentId,
    snap: crate::supervisor::HeldAdapterSnapshot,
) -> bool {
    let record = crate::ledger::HeldAdapterRecord {
        run: snap.run,
        holder: snap.holder,
        process: snap.process,
        // What the tick writes for an adapter too (#925's spawn times are only for terminal agents that find their session in a
        // file, `session_file_targets`); a pipe take-up compares no such time.
        since_ms: 0,
        session: &snap.session,
        capabilities: &snap.capabilities,
        launched_level: snap.launched_level,
        next_level: snap.next_level,
        held: snap.held.as_ref().map(|(ns, git)| (*ns, git.as_deref())),
    };
    let written = ledger.record_held_adapter(id.as_str(), &record, now_ms());
    if !written {
        // Operational log, not UI text.
        crate::log_line!(
            "holder: {} could not be recorded at its start; the next supervision tick writes it",
            id.as_str()
        );
    }
    written
}

/// A test seam, compiled into a debug build only (a release build has neither the variable's name nor the code that reads it): with
/// `AGORA_TEST_TAKE_UP_UNCONFINED` set, no taken-up agent's confinement checks out (`crates/agora/tests/node_start_step.rs`).
#[cfg(debug_assertions)]
fn test_take_up_unconfined() -> bool {
    std::env::var_os("AGORA_TEST_TAKE_UP_UNCONFINED").is_some()
}

/// The seam described above: never in a release build.
#[cfg(not(debug_assertions))]
fn test_take_up_unconfined() -> bool {
    false
}

/// A test seam, compiled into a debug build only: with `AGORA_TEST_END_AFTER_TAKE_UPS` naming a file, the node writes how many agents
/// it took up into it and ends at once, before the ledger says so (`crates/agora/tests/node_start_step.rs`).
#[cfg(debug_assertions)]
fn test_end_after_take_ups(taken_up: usize) {
    if let Some(file) = std::env::var_os("AGORA_TEST_END_AFTER_TAKE_UPS") {
        let _ = std::fs::write(file, taken_up.to_string());
        // Not an abort: where the system collects crash reports, that kept the dead node, and with it the data folder's lock, for a
        // second, and the next node found the folder taken. An exit code this soon also keeps the supervisor from starting it again.
        std::process::exit(1);
    }
}

/// The project a kept run is taken up in: the one the node recorded when it started the run, for a folder the person picked as for a
/// worktree the node made. It is never worked out again here (t-13820): that reads the folder's whole Git history, one run after
/// another before the control socket is there, and a Git that is slow, has no room or meets a half-written file would end a run that is
/// fine. Nor may what a run (or another in its repository) writes meanwhile move it to another project (T8b). A project that changed is
/// seen when the agent is started again, whose check stays as strict as it was.
/// Nor is it asked whether the folder is there (t-13863): a running node ends no agent for that, a drive that is not mounted yet answers
/// like a deleted folder, and one that hangs would hold up the start. Only a record that names no project is looked up now; `None` when
/// that finds none: the run is ended, as no rule about who may see it could be asked.
fn project_of_held(
    entry: &crate::ledger::Entry,
    folder: &std::path::Path,
    node_id: &str,
) -> Option<agora_core::ProjectId> {
    if let Some(project) = entry.recorded_project() {
        return Some(project);
    }
    let found = if entry.directory {
        // A folder outside any repository is its own project, named by its path on this machine.
        let own = agora_core::ProjectId::directory(node_id, &entry.folder);
        if own.to_string() == entry.project_id {
            return Some(own);
        }
        crate::directory::inspect(&entry.folder, node_id, false)
            .ok()
            .map(|(_, p)| p)
    } else {
        git::discover_checkout(folder).ok().map(|c| c.project)
    };
    if found.is_none() {
        // Operational log, not UI text.
        crate::log_line!(
            "holder: {} is ended: its record names no project and its folder gives none",
            entry.agent_id
        );
    }
    found
}

/// Says in the node's log which kept agent held up the start for a second or longer, when its turn is over (t-13820).
struct TakeUpTurn(String, std::time::Instant);

impl Drop for TakeUpTurn {
    fn drop(&mut self) {
        let took = self.1.elapsed();
        if took >= Duration::from_secs(1) {
            crate::log_line!(
                "start: {} took {:.1} s to take up",
                self.0,
                took.as_secs_f32()
            );
        }
    }
}

/// ADR-0079 decisions 4 and 9: attaches to the node's holder if one runs, and puts back every agent it kept running that the ledger
/// says it holds (the same holder, by pid and start time). Whatever is not put back is **ended through the holder**, never left
/// attached and unread: the attach made the holder stop reading each terminal and forget its buffer, and the node drops what it does
/// not take, so a running agent left like that would block on a full terminal for good. That is an agent that ended while no node was
/// there (released; its entry stays interrupted, offered for resume), one the ledger does not know or names another holder, one whose
/// project is not known, and one that could not be taken up. When one cannot be ended the holder is not used for new agents.
/// Every agent is taken up in the project the ledger recorded for it ([`project_of_held`]).
/// t-6472 follow-up: a terminal agent whose entry names no holder (its node went before a supervision tick wrote one) is this holder's
/// too when the node's spawn record (`spawned`) or the ledger's process names the very process the holder reports for it
/// ([`crate::spawn_record::spawned_as`]); the holder is written then.
/// Returns the agents taken up, each with the session id the ledger knew, for the events that say them up again.
/// t-11636 slice 5c: the only caller of the sweep of the holder's ACL ledgers (`sweep_kept_ledgers`), at a node start, before this
/// node has a holder of its own (`Supervisor::set_holder` comes after), so no kept start of its own can run meanwhile. A second caller
/// needs agent-249's review of the sweep again (follow-ups).
pub(super) fn take_up_held(
    hub: &std::sync::Arc<crate::holder::HolderHub>,
    greeting: crate::holder::Greeting,
    sup: &mut Supervisor,
    ledger: &crate::ledger::Ledger,
    cfg: &NodeConfig,
    spawned: &[crate::spawn_record::Spawned],
) -> Vec<(AgentId, Option<String>)> {
    let mut taken_up = Vec::new();
    // ADR-0079 Amendment B decision 4: each holder is judged alone; the ledger says which one has an agent.
    for (session, held, pipes) in hub.attach_greeted(greeting) {
        taken_up.extend(take_up_of(
            hub, sup, ledger, cfg, spawned, &session, held, pipes,
        ));
    }
    taken_up
}

/// Finish taking up a terminal that Attach reported running.
pub(super) fn reclaim_terminal(
    ledger: &crate::ledger::Ledger,
    id: &str,
    holder: (u32, u64),
    exited: impl FnOnce() -> bool,
) -> bool {
    // Only a confirmed exit leaves the interruption in place. A failed ledger match
    // alone says nothing about whether this process is still running.
    if exited() {
        return false;
    }
    ledger.reclaim(id, holder, now_ms());
    true
}

/// [`take_up_held`] for the agents of one holder.
#[allow(clippy::too_many_arguments)]
fn take_up_of(
    hub: &std::sync::Arc<crate::holder::HolderHub>,
    sup: &mut Supervisor,
    ledger: &crate::ledger::Ledger,
    cfg: &NodeConfig,
    spawned: &[crate::spawn_record::Spawned],
    session: &std::sync::Arc<crate::holder::HolderSession>,
    held: Vec<crate::holder_link::Held>,
    pipes: Vec<crate::holder_link::HeldPipe>,
) -> Vec<(AgentId, Option<String>)> {
    use crate::holder_link::AgentState as Held;
    let mut taken_up = Vec::new();
    let mut ended = Vec::new();
    // t-11636 slice 5c: a taken-up agent whose record says it was kept but names no job (a name that did not read): the sweep cannot
    // tell what holds its SID, so it takes nothing back (agent-249's (b)).
    let mut kept_unnamed = false;
    for h in held {
        let id = h.info.info.agent.clone();
        let _turn = TakeUpTurn(id.clone(), std::time::Instant::now());
        let running = matches!(h.info.info.state, Held::Running);
        let entry = ledger.get(&id);
        let theirs = entry
            .as_ref()
            .is_some_and(|e| (e.holder_pid, e.holder_started) == (session.pid, session.start));
        // t-6472 follow-up: started just before its node went, before the tick wrote its holder; another holder's entry still ends.
        // ADR-0079 Amendment C: likewise one the second copy names without a process. While the agent's process is still its scope's
        // helper (`agora_platform::is_scope_helper`) the tick writes the holder and leaves the process to its next turn.
        let recorded = entry
            .as_ref()
            .filter(|e| {
                if theirs {
                    e.from_copy && e.pid == 0
                } else {
                    e.holder_pid == 0
                }
            })
            .and_then(|e| {
                let process = e.process();
                crate::spawn_record::spawned_as(
                    spawned,
                    process.as_ref().map(|p| (p, e.process_since_ms)),
                    &id,
                    h.info.info.pid,
                    agora_platform::process_identity,
                )
            });
        // An entry that names a process is judged by it alone; the spawn record speaks only for one that names none.
        let spawned_now = recorded.is_some() && entry.as_ref().is_some_and(|e| e.pid == 0);
        let why = why_not_taken(
            entry.as_ref(),
            running,
            theirs,
            recorded.is_some(),
            h.info.info.pid,
        );
        let adoptable =
            // t-14149: one a stop was asked for is ended, not taken up.
            entry.filter(|e| {
                running
                    && (theirs || recorded.is_some())
                    && e.interrupted()
                    && !e.stop_asked
                    && (spawned_now || as_the_copy_says(e, h.info.info.pid))
            });
        let Some(entry) = adoptable else {
            say_not_taken(&id, why);
            ended.push(h);
            continue;
        };
        let since_ms = match recorded {
            Some(ms) if entry.process_since_ms == 0 => ms,
            _ => entry.process_since_ms,
        };
        let folder = PathBuf::from(&entry.folder);
        let project = project_of_held(&entry, &folder, &cfg.node_id);
        let Some(project) = project else {
            say_not_taken(&id, "no project");
            ended.push(h);
            continue;
        };
        let restore = crate::supervisor::Restore {
            account: entry.account.clone(),
            picked: entry.picked,
            id: AgentId::new(id.clone()),
            kind: entry.kind.clone(),
            project,
            folder,
            directory: entry.directory,
            branch: entry.branch.clone(),
            session: (!entry.session_id.is_empty()).then(|| entry.session_id.clone()),
            carry_on: false,
            private_config: (entry.directory && !entry.managed_worktree).then(|| {
                cfg.worktree_root
                    .join(".sessions")
                    .join(format!("resume-{id}"))
            }),
            // ADR-0118 Amendment D: a run taken up keeps what its session was forked from, for a later restart.
            fork_of: entry.fork_of().map(str::to_string),
            // t-12337: and the conversation its held one moved to, for a later resume.
            moved: entry.moved_of_held().map(str::to_string),
        };
        let held_pid = h.info.info.pid;
        // t-11636 slice 5b (agent-249's condition 1): a kept agent's SID, read from its token before the take-up, so its endpoint is
        // made again for the SID its token holds. Only for the very process its ledger recorded, and only while kept starts are on.
        let kept_sid = kept_sid_to_read(
            kept_arm_on(),
            &entry,
            || recorded_process(&entry, held_pid),
            || {
                sup.kept_agent_sid(&restore, |p| {
                    agora_platform::kept_agent_sid(held_pid, session.pid, p)
                })
            },
        );
        // A failed take-up consumes the terminal: the agent is ended by name below, like the others.
        match sup.adopt_held_with(
            restore,
            h,
            session,
            held_since(since_ms),
            Instant::now(),
            crate::supervisor::KeptRun {
                sid: kept_sid.clone(),
                host: recorded_mode(&entry, held_pid),
            },
            |terminal| {
                let holder = (session.pid, session.start);
                if recorded.is_some() {
                    ledger.set_holder(&id, Some(holder), now_ms());
                }
                #[cfg(all(test, unix))]
                super::tests::wait_for_held_exit(terminal);
                reclaim_terminal(ledger, &id, holder, || terminal.exit_status().is_some())
            },
        ) {
            Ok(true) => {}
            Ok(false) => {
                // Startup sweeps hooks and attachments for agents not taken up.
                // SharedItems is not open yet, so remove this file here.
                if crate::ledger::id_number(&id).is_some() {
                    let _ = std::fs::remove_file(crate::shared_items::agent_servers_file(
                        &cfg.data_dir.join(crate::shared_items::DIR),
                        &id,
                    ));
                }
                continue;
            }
            Err(_) => {
                say_not_taken(&id, "not attached");
                ended.push(crate::holder_link::Held {
                    snapshot: None,
                    info: crate::holder_link::TerminalInfo {
                        info: crate::holder_link::AgentInfo {
                            agent: id,
                            pid: 0,
                            state: Held::Running,
                        },
                        buffer_dropped: false,
                        buffer: Vec::new(),
                    },
                    terminal: None,
                    token: None,
                });
                continue;
            }
        }
        // ADR-0160 Amendment B decision 2: a confined terminal agent taken up after its fresh check is evidence that this keeper keeps
        // them (`holder_confined_terminals_offered`).
        kept_unnamed |=
            entry.confined_by == agora_platform::CONFINED_BY_TOKEN && entry.kept_job.is_empty();
        if take_up_confinement(
            hub,
            sup,
            ledger,
            cfg,
            &entry,
            held_pid,
            (session.pid, session.start),
            kept_sid.as_deref(),
        ) {
            session.note_confined_kept();
        }
        // t-10311: the node before may have launched this run forked, under an id it wrote before the spawn and ended before recording.
        if let Some(fork) = entry.launch_fork_of_held() {
            sup.take_launch_fork(&AgentId::new(id.clone()), fork);
        }
        sup.seed_reattached_state(&AgentId::new(id.clone()), ledger_state(&entry.last_state));
        sup.set_kept_launch(
            &AgentId::new(id.clone()),
            &entry.launch_options,
            entry.skips_permissions,
            &entry.launch_settings,
            entry.resume_permission_reason,
        );
        if !entry.parent_agent_id.is_empty() {
            sup.set_parent(
                &AgentId::new(id.clone()),
                &AgentId::new(entry.parent_agent_id.clone()),
            );
        }
        // ADR-0170 (t-5861): the grant it started under, so the stop and the grant's count still find it after the restart; the grant
        // was its asker's project's: as the ledger kept it (t-6180 F1), else the parent's, else its own (a file from before).
        let grant_project = if entry.start_grant_project.is_empty() {
            ledger
                .get(&entry.parent_agent_id)
                .map_or_else(|| entry.project_id.clone(), |p| p.project_id)
        } else {
            entry.start_grant_project.clone()
        };
        sup.set_start_grant(
            &AgentId::new(id.clone()),
            &entry.start_grant_id,
            &grant_project,
        );
        let known = (!entry.session_id.is_empty()).then(|| entry.session_id.clone());
        taken_up.push((AgentId::new(id), known));
    }
    let mut ended_pipes = Vec::new();
    for p in pipes {
        let id = p.info.agent.clone();
        let _turn = TakeUpTurn(id.clone(), std::time::Instant::now());
        let running = matches!(p.info.state, Held::Running);
        let entry = ledger.get(&id);
        let theirs = entry
            .as_ref()
            .is_some_and(|e| (e.holder_pid, e.holder_started) == (session.pid, session.start));
        // t-9709: the run of the process the holder reports now, which a kept adapter session must be bound to.
        let held_run = agora_platform::process_identity(p.info.pid)
            .ok()
            .and_then(|now| crate::supervisor::held_run_of(&now));
        // t-14149: one a stop was asked for is ended, not taken up.
        // Its holder, process and session are written in one write (`Ledger::record_held_adapter`), whatever name the process has, so
        // the copy never names one without the other, and the spawn record is not asked.
        let why = why_not_taken(entry.as_ref(), running, theirs, false, p.info.pid);
        let adoptable = entry.filter(|e| {
            running
                && theirs
                && e.interrupted()
                && !e.stop_asked
                && session_of_this_run(e, held_run)
                && as_the_copy_says(e, p.info.pid)
        });
        // A pipe agent this node does not take up is ended through the holder, like a terminal: an agent nobody reads is one nobody
        // answers.
        let gone = |id: &str| crate::holder_link::HeldPipe {
            info: crate::holder_link::AgentInfo {
                agent: id.to_string(),
                pid: 0,
                state: Held::Running,
            },
            dropped: 0,
            eof: false,
            seen: Vec::new(),
            fresh: Vec::new(),
        };
        let Some(entry) = adoptable else {
            say_not_taken(&id, why);
            ended_pipes.push(p);
            continue;
        };
        let folder = PathBuf::from(&entry.folder);
        let project = project_of_held(&entry, &folder, &cfg.node_id);
        let Some(project) = project else {
            say_not_taken(&id, "no project");
            ended_pipes.push(p);
            continue;
        };
        let restore = crate::supervisor::Restore {
            account: entry.account.clone(),
            picked: entry.picked,
            id: AgentId::new(id.clone()),
            kind: entry.kind.clone(),
            project,
            folder,
            directory: entry.directory,
            branch: entry.branch.clone(),
            session: (!entry.session_id.is_empty()).then(|| entry.session_id.clone()),
            carry_on: false,
            private_config: None,
            // ADR-0118 Amendment D: a run taken up keeps what its session was forked from, for a later restart.
            fork_of: entry.fork_of().map(str::to_string),
            // t-12337: and the conversation its held one moved to, for a later resume.
            moved: entry.moved_of_held().map(str::to_string),
        };
        let kept = ledger.kept_session(&id);
        let (options, config, commands) = kept_session_parts(&kept);
        let reattach = crate::supervisor::Reattach {
            session_id: entry.adapter_session.clone(),
            capabilities: entry.adapter_capabilities.clone(),
            state: ledger_state(&entry.last_state),
            options,
            config,
            commands,
        };
        // t-6584 step 6 (agent-246): an adapter the holder started confined is classified before its adoption judges anything by it,
        // as step 5 checks a terminal; its Git file is taken only once the adoption succeeded, the process checked once more then.
        let held_pid = p.info.pid;
        let confined = confined_take_up(&entry, held_pid, session.pid);
        // Once the exit is confirmed the process can already be gone. Remember
        // this proof now so only that launch's private Git file can be collected.
        let recorded_launch = entry.confined_by == agora_platform::CONFINED_BY
            && !entry.git_config.is_empty()
            && recorded_process(&entry, held_pid);
        match sup.adopt_held_pipe_with(
            restore,
            reattach,
            p,
            session,
            confined,
            Instant::now(),
            |adapter| {
                #[cfg(all(test, unix))]
                super::tests::wait_for_held_pipe_exit(adapter);
                reclaim_terminal(ledger, &id, (session.pid, session.start), || {
                    adapter.exit_status(Duration::ZERO).is_some()
                })
            },
        ) {
            Ok(true) => {}
            Ok(false) => {
                // The adapter has been dropped and its holder id released. Do not
                // bind the old inbox or announce this ended run as taken up.
                crate::log_line!("holder: {id}: ended during take-up");
                if crate::ledger::id_number(&id).is_some() {
                    let _ = std::fs::remove_file(crate::shared_items::agent_servers_file(
                        &cfg.data_dir.join(crate::shared_items::DIR),
                        &id,
                    ));
                }
                if recorded_launch {
                    drop(crate::gitconfig::LaunchFile::take_over(
                        &cfg.data_dir,
                        Path::new(&entry.git_config),
                    ));
                }
                continue;
            }
            Err(_) => {
                say_not_taken(&id, "not attached");
                ended_pipes.push(gone(&id));
                continue;
            }
        }
        if let Some(file) = taken_launch_file(cfg, &entry, held_pid) {
            sup.take_up_adapter_file(&AgentId::new(id.clone()), file);
        }
        if !confined {
            counted_unconfined(ledger, &entry);
        }
        sup.set_kept_launch(
            &AgentId::new(id.clone()),
            &entry.launch_options,
            entry.skips_permissions,
            &entry.launch_settings,
            entry.resume_permission_reason,
        );
        if !entry.parent_agent_id.is_empty() {
            sup.set_parent(
                &AgentId::new(id.clone()),
                &AgentId::new(entry.parent_agent_id.clone()),
            );
        }
        // ADR-0170 (t-5861): the grant it started under, so the stop and the grant's count still find it after the restart; the grant
        // was its asker's project's: as the ledger kept it (t-6180 F1), else the parent's, else its own (a file from before).
        let grant_project = if entry.start_grant_project.is_empty() {
            ledger
                .get(&entry.parent_agent_id)
                .map_or_else(|| entry.project_id.clone(), |p| p.project_id)
        } else {
            entry.start_grant_project.clone()
        };
        sup.set_start_grant(
            &AgentId::new(id.clone()),
            &entry.start_grant_id,
            &grant_project,
        );
        let known = (!entry.session_id.is_empty()).then(|| entry.session_id.clone());
        taken_up.push((AgentId::new(id), known));
    }
    #[cfg(debug_assertions)]
    test_end_after_take_ups(taken_up.len());
    // t-13860: once for all of them, before the socket answers, instead of once for each (every write waits for the disk twice).
    let _ = ledger.flush();
    // t-11636 slice 5c: the holder's ACL ledgers of agents it no longer runs, before the agents this node does not take up are ended.
    let refusal = if !ended.is_empty() || !ended_pipes.is_empty() {
        Some("unadopted")
    } else if kept_unnamed {
        Some("unnamed")
    } else {
        None
    };
    let holder = (session.pid, session.start);
    let protect: Vec<String> = if kept_arm_on() {
        ledger
            .entries()
            .into_iter()
            .filter(|e| (e.holder_pid, e.holder_started) == holder && !e.kept_job.is_empty())
            .map(|e| e.kept_job.as_str().to_string())
            .collect()
    } else {
        Vec::new()
    };
    let swept = sweep_kept_ledgers(
        kept_arm_on(),
        refusal,
        &protect,
        || agora_platform::kept_ledgers_owned_by(holder),
        agora_platform::kept_jobs_sids,
        |path| agora_platform::take_back_kept_ledger(path, holder),
    );
    if swept != Swept::default() {
        // Operational log, not UI text; never a job's name or a path.
        crate::log_line!(
            "holder: kept ledgers swept: {} taken back, refused: {:?}, failed: {:?}",
            swept.taken,
            swept.refused,
            swept.failed
        );
    }
    if !crate::holder::HolderHub::end_unadopted_all(session, ended, ended_pipes) {
        hub.retire_session(session);
    }
    taken_up
}

/// #932: a kept session as the supervisor holds it (the reverse of what the node records for an adapter's reports). A config option's
/// category the protocol names only as custom comes back as `_custom`, which is judged the same way.
pub(super) fn kept_session_parts(
    kept: &crate::ledger::KeptSession,
) -> (
    agora_adapters::host::SessionOptions,
    Vec<agora_adapters::host::ConfigOption>,
    Vec<agora_adapters::host::AdapterCommand>,
) {
    use agora_adapters::host::{AdapterCommand, ConfigOption, SessionOption, SessionOptions};
    use v1::SessionConfigCategory as C;
    let list = |l: &[v1::SessionOption]| -> Vec<SessionOption> {
        l.iter()
            .map(|o| SessionOption {
                id: o.id.clone(),
                name: o.name.clone(),
                description: o.description.clone(),
                skips_permissions: o.skips_permissions,
            })
            .collect()
    };
    let options = kept
        .options
        .as_ref()
        .map(|o| SessionOptions {
            modes: list(&o.modes),
            models: list(&o.models),
            current_mode: o.current_mode.clone(),
            current_model: o.current_model.clone(),
        })
        .unwrap_or_default();
    let config = kept
        .config
        .as_ref()
        .map(|c| {
            c.options
                .iter()
                .map(|o| ConfigOption {
                    id: o.id.clone(),
                    name: o.name.clone(),
                    description: o.description.clone(),
                    category: match C::try_from(o.category).unwrap_or(C::Unspecified) {
                        C::Mode => "mode",
                        C::Model => "model",
                        C::ModelConfig => "model_config",
                        C::ThoughtLevel => "thought_level",
                        C::Custom => "_custom",
                        C::Unspecified => "",
                    }
                    .to_string(),
                    boolean: o.r#type == v1::SessionConfigType::Boolean as i32,
                    current: o.current.clone(),
                    choices: list(&o.choices),
                    skips_permissions: o.skips_permissions,
                })
                .collect()
        })
        .unwrap_or_default();
    let commands = kept
        .commands
        .as_ref()
        .map(|c| {
            c.commands
                .iter()
                .map(|c| AdapterCommand {
                    name: c.name.clone(),
                    description: c.description.clone(),
                    input_hint: c.input_hint.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    (options, config, commands)
}

/// #925: a time before an agent taken up from the holder started, as the earlier node recorded it (`Entry::process_since_ms`, 0: unknown).
pub(super) fn held_since(ms: u64) -> Option<SystemTime> {
    (ms != 0).then(|| UNIX_EPOCH + Duration::from_millis(ms))
}

/// `t` in ms since the epoch, rounded up: never earlier than `t`, so a bound stays a bound.
pub(crate) fn ms_after(t: SystemTime) -> u64 {
    let d = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(d.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX)
}

/// A test seam, compiled into a debug build only: with `AGORA_TEST_PASS_RECORDS_NOTHING` set, the supervision passes write nothing of what
/// they see to the ledger, as when the node ends before the first one after a start (`crates/agora/tests/node_start_step.rs`).
#[cfg(debug_assertions)]
fn test_pass_records_nothing() -> bool {
    static SET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SET.get_or_init(|| std::env::var_os("AGORA_TEST_PASS_RECORDS_NOTHING").is_some())
}

/// The seam described above: never in a release build.
#[cfg(not(debug_assertions))]
fn test_pass_records_nothing() -> bool {
    false
}

/// What one pass of the supervision loop saw of a running agent, written to the ledger for the next node: which holder it is in
/// (ADR-0079 decision 9; one the node runs itself records none, also after a fallback), its account, conversation and confinement.
/// `held` is of the same pass.
///
/// t-9709, t-13632, t-13637: the supervisor's lock is let go by now, and a person may have restarted the agent since: nothing is written
/// over an entry that names another run. A new run's entry says so once its `AgentStarted` is recorded.
pub(super) fn record_running(
    ledger: &crate::ledger::Ledger,
    v: &crate::supervisor::AgentView,
    held: &crate::supervisor::HeldAgents,
    now_ms: u64,
) {
    if test_pass_records_nothing() {
        return;
    }
    let (id, run) = (v.id.as_str(), v.run_id);
    // t-9709: an adapter whose run cannot be told (its process not readable) gets none of these.
    let run_known = v.terminal || run.is_some();
    if run_known {
        let holder = held.1.get(&v.id).copied();
        // One that runs in a holder this pass could not name (its link just failed) keeps the name the entry has: without it the next
        // node would end a pipe agent as an unknown one.
        if holder.is_some() || !held.0.contains(&v.id) {
            ledger.set_holder_in(id, run, holder, now_ms);
        }
    }
    // t-574: the account this run started with, when this node launched it (one taken up keeps what was written).
    if let Some(account) = &v.account {
        ledger.set_account_in(id, run, account, now_ms);
    }
    // ADR-0154: whether it runs a picked conversation, so a later resume never replaces that with a new one.
    ledger.set_picked_in(id, run, v.picked, now_ms);
    // ADR-0118 Amendment D: the id the node forked its session into, and from which, for a later resume.
    if let Some((session, from)) = &v.fork {
        ledger.set_fork_in(id, run, session, from, now_ms);
    }
    // t-12337: the conversation its held one moved to (or none any more), for a later resume.
    let moved = v.moved.as_ref();
    let moved = moved.map(|(moved, from)| (moved.as_str(), from.as_str()));
    ledger.set_moved_in(id, run, moved, now_ms);
    if !run_known {
        return;
    }
    // t-577: the level it was launched with (when this node launched it) and the one a launch would get now.
    ledger.set_confinement_in(id, run, v.confinement, v.confinement_next, now_ms);
    // t-6584 step 5: how the holder confined it, as this node checked (none: not through the holder), so the next node checks the run it
    // takes up against it. t-11636 slice 5c: a kept agent that counts as unconfined keeps only its job's name, for the sweep.
    match (&v.held_confined, &v.unconfined_kept_job) {
        (None, Some(job)) => {
            ledger.set_kept_job_unconfined_in(id, run, job, now_ms);
        }
        (confined, _) => {
            let confined = confined.as_ref().map(|(ns, git)| (*ns, git.as_deref()));
            ledger.set_held_confinement_in(id, run, confined, v.kept_job.as_ref(), now_ms);
        }
    }
}

/// ADR-0060: writes the process of every agent whose pid is new to `recorded` into the ledger, and remembers it only once the ledger
/// has taken it. Two things make a write not happen yet, and both are tried again on the next tick: the process cannot be read (it
/// is just starting), and the ledger has no entry for the agent (the supervisor starts the process and releases its lock before the
/// node records `AgentStarted`, which makes the entry: a tick between the two used to remember the pid as written, so the ledger
/// never got it and a survivor of a crashed node was not recognised; seen on slow macOS runners).
/// #925: `starts` holds, per agent, a time before its process was spawned (ms, rounded up): written with the process in one write, so a
/// node that takes the agent up from the holder never finds a later time recorded as its start. An agent not in it is recorded with
/// none (0).
/// t-13637: `run` gives the run an agent had when `pids` was read, asked only for a new pid: a process of an earlier run than the
/// entry's is not written over the newer run's.
pub(super) fn record_new_processes(
    ledger: &crate::ledger::Ledger,
    recorded: &mut std::collections::HashMap<String, agora_platform::ProcessIdentity>,
    pids: &[(AgentId, u32)],
    starts: &std::collections::HashMap<AgentId, u64>,
    run: impl Fn(&AgentId) -> Option<[u8; 16]>,
    identity: impl Fn(u32) -> io::Result<agora_platform::ProcessIdentity>,
    now_ms: u64,
) {
    if test_pass_records_nothing() {
        return;
    }
    for (agent, pid) in pids {
        if recorded.get(agent.as_str()).map(|p| p.pid) != Some(*pid) {
            // Still the scope's helper (it becomes the agent's program in place a moment later): read again on the next tick, never
            // recorded under the helper's name, which would make the agent look gone after a node restart.
            if let Ok(identity) = identity(*pid).map_err(|_| ()).and_then(|i| {
                if agora_platform::is_scope_helper(&i.name) {
                    Err(())
                } else {
                    Ok(i)
                }
            }) {
                let since = starts.get(agent).copied().unwrap_or(0);
                if ledger.set_process_in(
                    agent.as_str(),
                    run(agent),
                    Some(identity.clone()),
                    since,
                    now_ms,
                ) {
                    recorded.insert(agent.as_str().to_string(), identity);
                }
            }
        }
    }
    recorded.retain(|a, _| pids.iter().any(|(p, _)| p.as_str() == a));
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The log's words for a run a start ends, in the order the take-up asks.
    #[test]
    fn a_run_that_is_not_taken_up_says_why() {
        let pid = std::process::id();
        let me = agora_platform::process_identity(pid).unwrap();
        let copy = crate::ledger::Entry {
            interrupted_at_ms: 1,
            from_copy: true,
            holder_pid: 7,
            ..Default::default()
        };
        let named = |started| crate::ledger::Entry {
            pid,
            process_started: started,
            process_boot: me.boot.clone(),
            ..copy.clone()
        };
        let why = |e: &crate::ledger::Entry, theirs, spawned| {
            why_not_taken(Some(e), true, theirs, spawned, pid)
        };
        assert_eq!(
            why_not_taken(None, true, false, false, pid),
            "not in the list"
        );
        assert_eq!(
            why_not_taken(Some(&copy), false, true, false, pid),
            "not running"
        );
        assert_eq!(why(&copy, true, false), "no process");
        assert_eq!(why(&copy, false, false), "another keeper");
        assert_eq!(why(&named(me.started + 1), true, false), "another process");
        let asked = crate::ledger::Entry {
            stop_asked: true,
            ..named(me.started)
        };
        assert_eq!(why(&asked, true, false), "stop asked");
        let over = crate::ledger::Entry {
            ended: true,
            ..named(me.started)
        };
        assert_eq!(why(&over, true, false), "ended before");
    }

    /// ADR-0190 Amendment D decision 1: a host run's mode is passed on for the process the ledger recorded only: with another start time,
    /// boot or pid (another process under the same id) there is none.
    #[test]
    fn a_host_runs_mode_is_passed_on_for_its_recorded_process_only() {
        let pid = std::process::id();
        let me = agora_platform::process_identity(pid).unwrap();
        let entry = crate::ledger::Entry {
            pid,
            process_group: me.group,
            process_started: me.started,
            process_boot: me.boot.clone(),
            process_name: me.name.clone(),
            host_protocol: 2,
            ..Default::default()
        };
        let with = |f: &dyn Fn(&mut crate::ledger::Entry)| {
            let mut e = entry.clone();
            f(&mut e);
            recorded_mode(&e, pid)
        };
        assert_eq!(with(&|_| ()), Some(2));
        assert_eq!(with(&|e| e.process_started += 1), None);
        assert_eq!(with(&|e| e.process_boot.push('x')), None);
        assert_eq!(with(&|e| e.pid += 1), None);
        assert_eq!(with(&|e| e.host_protocol = 0), None);
        assert_eq!(recorded_mode(&entry, pid + 1), None);
    }

    /// t-9709: a kept adapter session is taken up only for the run it was written for, when that run is the process the holder
    /// reports; one with no binding (a node from before wrote it) is taken up as then, one whose binding does not read is not.
    #[test]
    fn a_kept_adapter_session_is_taken_up_only_for_its_own_run() {
        use crate::ledger::{AdapterRun, Entry};
        let entry = |run: u8, bound: AdapterRun| Entry {
            run: Some([run; 16]),
            adapter_session: "s-1".into(),
            adapter_run: bound,
            ..Entry::default()
        };
        assert!(session_of_this_run(
            &entry(1, AdapterRun::Bound([1; 16])),
            Some([1; 16])
        ));
        // Written for an earlier run, or the holder's process is another run (its pid reused).
        assert!(!session_of_this_run(
            &entry(2, AdapterRun::Bound([1; 16])),
            Some([2; 16])
        ));
        assert!(!session_of_this_run(
            &entry(1, AdapterRun::Bound([1; 16])),
            Some([2; 16])
        ));
        assert!(!session_of_this_run(
            &entry(1, AdapterRun::Bound([1; 16])),
            None
        ));
        assert!(!session_of_this_run(
            &entry(1, AdapterRun::Malformed),
            Some([1; 16])
        ));
        assert!(session_of_this_run(
            &entry(1, AdapterRun::Absent),
            Some([9; 16])
        ));
        let none = Entry {
            adapter_session: String::new(),
            ..entry(1, AdapterRun::Bound([1; 16]))
        };
        assert!(!session_of_this_run(&none, Some([1; 16])));
    }

    /// t-9709: a session a node from before left (no binding) is not taken up for a later run that started before any tick wrote its
    /// own: that run's start dropped it.
    #[test]
    fn a_legacy_session_is_not_taken_up_for_a_run_that_started_after_it() {
        use agora_protocol::v1;
        let l = crate::ledger::Ledger::in_memory();
        let start = |run: u8, now: u64| {
            l.observe(
                &v1::event::Body::AgentStarted(v1::AgentStarted {
                    run_id: vec![run; 16],
                    agent_id: "a1".into(),
                    project_id: "p".into(),
                    node_id: "n".into(),
                    worktree_id: "w".into(),
                    kind: "fake".into(),
                    level: 1,
                    ..Default::default()
                }),
                now,
            );
        };
        start(1, 1_000);
        assert!(l.set_adapter_state("a1", [1; 16], "s-1", &[], 1_100));
        l.forget_adapter_run_for_test("a1");
        assert!(session_of_this_run(&l.get("a1").unwrap(), Some([9; 16])));
        start(2, 1_200);
        assert!(!session_of_this_run(&l.get("a1").unwrap(), Some([2; 16])));
    }

    /// A repository with one commit of `a.txt`, removed on drop.
    struct Repo(PathBuf);

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn repo(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("agora-refresh-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = Repo(dir.canonicalize().unwrap());
        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git")
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.invalid",
                    "-C"
                ])
                .arg(&dir.0)
                .args(args)
                .output()
                .unwrap()
                .status
                .success());
        };
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(dir.0.join("a.txt"), "one\n").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-q", "-m", "first"]);
        dir
    }

    #[test]
    fn git_watcher_rests_only_when_git_itself_fails() {
        use std::os::unix::fs::PermissionsExt;
        const CHILD: &str = "AGORA_TEST_GIT_WATCH";
        let Some(dir) = std::env::var_os(CHILD) else {
            // Keep the failing launcher off the other tests' PATH.
            let r = repo("launcher");
            let bin = r.0.join("bin");
            std::fs::create_dir(&bin).unwrap();
            let launcher = bin.join("git");
            std::fs::write(
                &launcher,
                r#"#!/bin/sh
echo "$1" >> "$AGORA_TEST_GIT_WATCH/calls"
if test "$1" = --version && test -f "$AGORA_TEST_GIT_WATCH/slow"; then
    exec sleep 4
fi
if test -f "$AGORA_TEST_GIT_WATCH/working"; then
    PATH=${PATH#*:}
    exec git "$@"
fi
test "$1" = --version && test -f "$AGORA_TEST_GIT_WATCH/version"
"#,
            )
            .unwrap();
            std::fs::set_permissions(launcher, std::fs::Permissions::from_mode(0o755)).unwrap();
            let paths = std::env::var_os("PATH").unwrap();
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "daemon::workers::tests::git_watcher_rests_only_when_git_itself_fails",
                    "--nocapture",
                ])
                .env(CHILD, &r.0)
                .env(
                    "PATH",
                    std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&paths)))
                        .unwrap(),
                )
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(r.0.join("calls").exists());
            return;
        };
        let dir = PathBuf::from(dir);
        let calls = || {
            std::fs::read_to_string(dir.join("calls"))
                .unwrap()
                .lines()
                .count()
        };
        let mut refresh = StatusRefresh::default();
        let bound = REFRESH_GIT_TIME;
        assert!(refresh
            .check(&dir, bound, &AtomicBool::new(false))
            .is_none());
        let failed = calls();
        assert!(failed > 0);
        for _ in 0..3 {
            assert!(refresh
                .check(&dir, bound, &AtomicBool::new(false))
                .is_none());
        }
        assert_eq!(calls(), failed, "a broken launcher was retried");
        assert!(refresh.paused.load(Ordering::Acquire));
        let delay = refresh
            .next_probe
            .unwrap()
            .saturating_duration_since(Instant::now());
        assert!(delay > Duration::from_secs(290) && delay <= Duration::from_secs(300));

        // A start interrupts the wait. A second failure renews it, without probing on intervening polls.
        refresh.retry_now();
        assert!(refresh
            .check(&dir, bound, &AtomicBool::new(false))
            .is_none());
        let again = calls();
        assert!(again > failed);
        assert!(refresh
            .check(&dir, bound, &AtomicBool::new(false))
            .is_none());
        assert_eq!(calls(), again);

        // A working launcher with a failing repository must leave the next poll free.
        std::fs::write(dir.join("version"), "").unwrap();
        refresh.next_probe = Some(Instant::now());
        assert!(refresh
            .check(&dir, bound, &AtomicBool::new(false))
            .is_none());
        assert!(!refresh.paused.load(Ordering::Acquire));
        let repo_error = calls();
        assert!(refresh
            .check(&dir, bound, &AtomicBool::new(false))
            .is_none());
        assert_eq!(
            calls(),
            repo_error + 1,
            "only the checkout needs another call"
        );

        // A slow launcher gives no evidence that Git is missing. Keep polling the checkout.
        let mut refresh = StatusRefresh::default();
        std::fs::write(dir.join("slow"), "").unwrap();
        assert!(refresh
            .check(&dir, bound, &AtomicBool::new(false))
            .is_none());
        assert!(!refresh.paused.load(Ordering::Acquire));
        let slow = calls();
        assert!(refresh
            .check(&dir, bound, &AtomicBool::new(false))
            .is_none());
        assert_eq!(calls(), slow + 1);
        std::fs::remove_file(dir.join("slow")).unwrap();
        std::fs::write(dir.join("working"), "").unwrap();
        assert!(refresh
            .check(&dir, bound, &AtomicBool::new(false))
            .is_some());
    }

    /// t-5165: a workspace whose counts run out of time keeps its last counts, rests [`SLOW_REST_ROUNDS`] rounds without git, and
    /// does not hold up the next workspace of the same round. The slow one is a tracked file grown to 2 GiB (sparse), the bound
    /// 300 ms.
    #[test]
    fn a_slow_workspace_keeps_its_counts_rests_and_holds_up_no_other() {
        let (slow, other) = (repo("slow"), repo("other"));
        let mut refresh = StatusRefresh::default();
        let bound = Duration::from_millis(300);
        std::fs::write(slow.0.join("a.txt"), "two\n").unwrap();
        let counted = refresh
            .check(&slow.0, bound, &AtomicBool::new(false))
            .expect("counted");
        assert_eq!(counted.files_changed, 1);

        std::fs::OpenOptions::new()
            .write(true)
            .open(slow.0.join("a.txt"))
            .unwrap()
            .set_len(2 << 30)
            .unwrap();
        std::fs::write(other.0.join("a.txt"), "changed\n").unwrap();
        let round = Instant::now();
        let kept = refresh.check(&slow.0, bound, &AtomicBool::new(false));
        // Its own long limit: what is asked is that the slow one leaves it its turn, not how fast a busy machine's git is.
        let fresh = refresh
            .check(&other.0, REFRESH_GIT_TIME, &AtomicBool::new(false))
            .expect("the other counted");
        let took = round.elapsed();
        assert_eq!(kept.as_ref(), Some(&counted), "{took:?}");
        assert_eq!((fresh.files_changed, fresh.insertions), (1, 1));
        assert!(took < Duration::from_secs(5), "the round took {took:?}");

        for _ in 0..SLOW_REST_ROUNDS {
            let t = Instant::now();
            assert_eq!(
                refresh
                    .check(&slow.0, bound, &AtomicBool::new(false))
                    .as_ref(),
                Some(&counted)
            );
            assert!(t.elapsed() < bound, "a resting workspace ran git");
        }
        let t = Instant::now();
        assert_eq!(
            refresh
                .check(&slow.0, bound, &AtomicBool::new(false))
                .as_ref(),
            Some(&counted)
        );
        assert!(
            t.elapsed() >= bound,
            "git was not asked again after the rest"
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod kept_take_up_tests {
    //! t-11636 slice 5b (agent-249's condition 5 of the 5b design): the kept take-up's order, with fakes for the platform's reads.
    use super::*;
    use crate::ledger::Entry;
    use std::cell::Cell;

    const SID: &str = "S-1-5-21-1-2-3-4";

    fn kept_entry() -> Entry {
        Entry {
            confined_by: agora_platform::CONFINED_BY_TOKEN.to_string(),
            confinement: Some("worktree".into()),
            kept_job: crate::kept::KeptJobName::new(
                "Local\\agora-keep-0123456789abcdef0123456789abcdef",
            )
            .unwrap(),
            ..Entry::default()
        }
    }

    fn passed(sid: &str) -> Result<agora_platform::KeptTakeUp, agora_platform::KeptTakeUpRefusal> {
        Ok(agora_platform::KeptTakeUp {
            sid: sid.into(),
            ledgers: vec![PathBuf::from("ledger.acl")],
        })
    }

    /// The token is read only for the very process the ledger recorded, of a kept start's record, while the arm is on: otherwise no
    /// SID, and the take-up makes a fresh identity as before.
    #[test]
    fn a_kept_agents_token_is_read_only_for_its_recorded_process_and_only_while_the_arm_is_on() {
        let reads = Cell::new(0);
        let read = || {
            reads.set(reads.get() + 1);
            Some(SID.to_string())
        };
        let kept = kept_entry();
        assert_eq!(
            kept_sid_to_read(true, &kept, || true, read),
            Some(SID.to_string())
        );
        assert_eq!(reads.get(), 1);
        // Not the recorded process: its token is never read.
        assert_eq!(kept_sid_to_read(true, &kept, || false, read), None);
        // The arm off (a system whose holder keeps no start), and records that are not a kept start's.
        assert_eq!(kept_sid_to_read(false, &kept, || true, read), None);
        let step = Entry {
            confined_by: agora_platform::CONFINED_BY.to_string(),
            ..kept_entry()
        };
        let off = Entry {
            confinement: Some("off".into()),
            ..kept_entry()
        };
        let no_job = Entry {
            kept_job: crate::kept::KeptJobName::default(),
            ..kept_entry()
        };
        for e in [&step, &off, &no_job] {
            assert_eq!(kept_sid_to_read(true, e, || true, read), None, "{e:?}");
        }
        assert_eq!(reads.get(), 1, "no other token was read");
        // No SID found in it (the platform's `agent_of` found none): none, so a fresh identity.
        assert_eq!(kept_sid_to_read(true, &kept, || true, || None), None);
        // The arm is on exactly where the holder keeps a start (Windows with its confinement on); off everywhere else.
        assert_eq!(kept_arm_on(), agora_platform::holder_keeps_start());
    }

    /// t-11636 slice 5c (agent-249's Q3): a run in a kept job keeps its job's name while the arm is on, whether its record still has
    /// the word (its check failed now) or only the name (an earlier node took it up as unconfined); a record with no name keeps none.
    #[test]
    fn a_run_in_a_kept_job_keeps_its_name_through_later_take_ups() {
        let kept = kept_entry();
        assert_eq!(unconfined_kept_name(true, &kept), Some(&kept.kept_job));
        let name_only = Entry {
            confined_by: String::new(),
            confinement: Some("off".into()),
            ..kept_entry()
        };
        assert_eq!(unconfined_kept_name(true, &name_only), Some(&kept.kept_job));
        assert!(
            !is_kept_record(&name_only),
            "never checked as confined again"
        );
        let none = Entry {
            kept_job: crate::kept::KeptJobName::default(),
            ..kept_entry()
        };
        assert_eq!(unconfined_kept_name(true, &none), None);
        assert_eq!(unconfined_kept_name(false, &kept), None, "dormant");
    }

    fn set(sids: &[&str]) -> std::collections::BTreeSet<String> {
        sids.iter().map(|s| s.to_string()).collect()
    }

    fn owned() -> Vec<(String, PathBuf)> {
        vec![
            ("S-1-5-21-1-1-1-1".into(), PathBuf::from("in-a-job.acl")),
            ("S-1-5-21-2-2-2-2".into(), PathBuf::from("in-no-job.acl")),
        ]
    }

    /// t-11636 slice 5c (agent-249's condition 5): only a ledger whose SID no kept job holds is taken back; a job whose processes all
    /// ended holds none (its SID is not read), one with a child left holds it (M3); nothing is taken back when refused or unreadable.
    #[test]
    fn the_sweep_takes_back_only_ledgers_whose_sid_no_kept_job_holds() {
        let in_job = set(&["S-1-5-21-1-1-1-1"]);
        assert_eq!(
            sweep_choice(owned(), false, Some(&in_job)),
            vec![PathBuf::from("in-no-job.acl")]
        );
        // Both jobs over (or their names gone): every SID read is none, so both go.
        assert_eq!(sweep_choice(owned(), false, Some(&set(&[]))).len(), 2);
        // A child left in the job of the second, its parent gone: both SIDs are read, so nothing goes (M3).
        let both = set(&["S-1-5-21-1-1-1-1", "S-1-5-21-2-2-2-2"]);
        assert!(sweep_choice(owned(), false, Some(&both)).is_empty());
        assert!(sweep_choice(owned(), false, None).is_empty(), "unreadable");
        assert!(
            sweep_choice(owned(), true, Some(&set(&[]))).is_empty(),
            "refused"
        );
    }

    /// t-11636 slice 5c (conditions 4, 6 and 8): off, nothing is read; refused (an agent the node does not take up, a kept record
    /// with no job name), the ledger folder is not read; unreadable SIDs take nothing back; a failed take-back is counted once, never
    /// retried, and the rest goes on; one already gone (`Ok(false)`) is no error.
    #[test]
    fn the_sweep_reads_nothing_off_or_refused_and_never_retries() {
        let read = Cell::new(0);
        let owned_counted = || {
            read.set(read.get() + 1);
            owned()
        };
        let protect = vec!["Local\\agora-keep-0123456789abcdef0123456789abcdef".to_string()];
        let none = |_: &[&str]| Some(set(&[]));
        let ok = |_: &Path| Ok(true);
        assert_eq!(
            sweep_kept_ledgers(false, None, &protect, owned_counted, none, ok),
            Swept::default()
        );
        for why in ["unadopted", "unnamed"] {
            let got = sweep_kept_ledgers(true, Some(why), &protect, owned_counted, none, ok);
            assert_eq!(got.refused, Some(why));
            assert_eq!(got.taken, 0);
        }
        assert_eq!(
            read.get(),
            0,
            "the ledger folder is never read off or refused"
        );
        // The protected names are what the SIDs are read for.
        let names = std::cell::RefCell::new(Vec::new());
        let got = sweep_kept_ledgers(
            true,
            None,
            &protect,
            owned,
            |n: &[&str]| {
                names.borrow_mut().extend(n.iter().map(|s| s.to_string()));
                None
            },
            |_: &Path| -> std::io::Result<bool> { panic!("nothing is taken back unreadable") },
        );
        assert_eq!((got.taken, got.refused), (0, Some("unreadable")));
        assert_eq!(*names.borrow(), protect);
        // Errors: counted once each, never retried; Ok(false) is taken (nothing left for this node).
        let calls = Cell::new(0);
        let got = sweep_kept_ledgers(true, None, &protect, owned, none, |p: &Path| {
            calls.set(calls.get() + 1);
            if p == Path::new("in-a-job.acl") {
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            } else {
                Ok(false)
            }
        });
        assert_eq!(calls.get(), 2);
        assert_eq!(
            got,
            Swept {
                taken: 1,
                refused: None,
                failed: Some((std::io::ErrorKind::PermissionDenied, 1)),
            }
        );
        // An empty ledger folder reads no SID.
        let got = sweep_kept_ledgers(
            true,
            None,
            &protect,
            Vec::new,
            |_: &[&str]| -> Option<_> { panic!("no SID read without a ledger") },
            ok,
        );
        assert_eq!(got, Swept::default());
    }

    /// A pass is a check that holds for the SID read before, with the recorded process before and after it; anything else counts as
    /// unconfined (the endpoint stays the one made for the read SID: the caller's).
    #[test]
    fn a_kept_agent_checks_out_only_for_the_sid_read_before_and_its_recorded_process() {
        let ledgers = Some(vec![PathBuf::from("ledger.acl")]);
        assert_eq!(kept_take_up(SID, || true, || passed(SID)), ledgers);
        assert_eq!(
            kept_take_up(SID, || true, || passed("S-1-5-21-9-9-9-9")),
            None
        );
        assert_eq!(
            kept_take_up(
                SID,
                || true,
                || { Err(agora_platform::KeptTakeUpRefusal::Wider) }
            ),
            None
        );
        // Not the recorded process before: the check is never made.
        let checked = Cell::new(false);
        assert_eq!(
            kept_take_up(
                SID,
                || false,
                || {
                    checked.set(true);
                    passed(SID)
                }
            ),
            None
        );
        assert!(!checked.get());
        // The recorded process before, not after (another process under its pid since): unconfined.
        let calls = Cell::new(0);
        let recorded = || {
            calls.set(calls.get() + 1);
            calls.get() == 1
        };
        assert_eq!(kept_take_up(SID, recorded, || passed(SID)), None);
        assert_eq!(calls.get(), 2);
    }
}

#[cfg(test)]
mod idle_memory_tests {
    use super::*;

    #[test]
    fn a_fall_waits_for_a_stable_count_even_with_agents_left() {
        let mut gate = IdleMemory::default();
        let start = Instant::now();
        let mut due = |s, n| gate.due(start + Duration::from_secs(s), n);
        assert!(!due(0, 40));
        assert!(!due(600, 40));
        assert!(!due(601, 35));
        assert!(!due(630, 34));
        assert!(!due(631, 34));
        assert!(!due(659, 34));
        assert!(due(660, 34));
        assert!(!due(661, 34));
        assert!(!due(1200, 34));
    }

    #[test]
    fn a_rise_cancels_the_wait_and_trims_are_five_minutes_apart() {
        let mut gate = IdleMemory::default();
        let start = Instant::now();
        let mut due = |s, n| gate.due(start + Duration::from_secs(s), n);
        assert!(!due(0, 0));
        assert!(!due(600, 0));
        assert!(!due(601, 2));
        assert!(!due(610, 1));
        assert!(!due(639, 2));
        assert!(!due(700, 2));
        assert!(!due(701, 1));
        assert!(due(731, 1));
        assert!(!due(732, 0));
        assert!(!due(1030, 0));
        assert!(due(1031, 0));
        assert!(!due(2000, 0));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod look_tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    #[test]
    fn held_work_on_a_slow_drive_gets_one_fresh_answer_for_both_agents() {
        static READS: AtomicU32 = AtomicU32::new(0);
        fn read(path: &Path) -> std::io::Result<String> {
            if path.ends_with("slow") {
                READS.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(700));
            }
            Ok("same".into())
        }
        let places = crate::folder_place::Places::asking("n", None, |_, _, _| Place::Another, read);
        let mut turns = crate::folder_place::SlowTurns::default();
        let mut agents = ["slow", "slow", "quick"]
            .into_iter()
            .enumerate()
            .map(|(i, f)| crate::held_watch::Running {
                id: AgentId::new(format!("a{i}")),
                folder: f.into(),
                project: "p".into(),
                directory: true,
            })
            .collect::<Vec<_>>();
        let slow = Path::new("slow");
        let watch = crate::held_watch::HeldWatch::new(1);
        let first = watch.held_folders(&places, &mut agents, &mut turns, &AtomicBool::new(false));
        assert!(first.contains(Path::new("quick")));
        assert!(!first.contains(slow));
        assert_eq!(agents.len(), 3);
        let end = Instant::now() + Duration::from_secs(5);
        while places.slow(slow).is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        let before = READS.load(Ordering::SeqCst);
        let next = watch.held_folders(&places, &mut agents, &mut turns, &AtomicBool::new(false));
        assert!(next.contains(slow), "the drive answered in 700 ms");
        assert_eq!(READS.load(Ordering::SeqCst), before + 1);
        assert_eq!(agents.len(), 3);
    }

    /// t-15975: a drive that goes away inside a look (the stand-in hangs in `gone`) keeps the round from no other folder: the last counts of
    /// that one stand, it rests like a slow one, no second look goes into it meanwhile, and it is counted again once it answers.
    #[test]
    fn a_drive_that_goes_away_inside_a_look_holds_up_no_other_folder() {
        static LOOKS: AtomicU32 = AtomicU32::new(0);
        static AWAY: AtomicBool = AtomicBool::new(false);
        fn drive(folder: &Path, _: &Duration) -> Counted {
            let gone = folder.ends_with("gone");
            let look = if gone {
                LOOKS.fetch_add(1, Ordering::SeqCst) + 1
            } else {
                100
            };
            while gone && AWAY.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(Some(git::GitStatus {
                files_changed: look,
                insertions: 0,
                deletions: 0,
                head_commit: String::new(),
                branch: None,
            }))
        }
        let run = AtomicBool::new(false);
        let (gone, other) = (Path::new("/gone"), Path::new("/other"));
        let mut refresh = StatusRefresh {
            looks: Looks::new("test", drive),
            ..Default::default()
        };
        let mut round = |bound: Duration| {
            let mut files = |p| refresh.check(p, bound, &run).map(|s| s.files_changed);
            (files(gone), files(other))
        };
        assert_eq!(round(REFRESH_GIT_TIME), (Some(1), Some(100)));
        AWAY.store(true, Ordering::SeqCst);
        let began = Instant::now();
        assert_eq!(round(Duration::ZERO), (Some(1), Some(100)));
        assert!(began.elapsed() >= LOOK_BEYOND_GIT);
        // Through its rest, a second try while the first look still hangs, and the rest after that.
        let began = Instant::now();
        for _ in 0..2 * SLOW_REST_ROUNDS + 1 {
            assert_eq!(round(Duration::ZERO), (Some(1), Some(100)));
        }
        assert!(began.elapsed() < LOOK_BEYOND_GIT, "waited for it again");
        assert_eq!(LOOKS.load(Ordering::SeqCst), 2, "one look hangs, no more");
        AWAY.store(false, Ordering::SeqCst);
        // The look left behind would say 2: what counts is a new one.
        let end = Instant::now() + Duration::from_secs(30);
        while round(REFRESH_GIT_TIME).0 != Some(3) {
            assert!(Instant::now() < end, "it is not counted again");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The cost of a look on another thread: `git::status_until` called straight, and through [`Looks`], 200 of each in turns. Run alone:
    /// `cargo test --release -p agora-node --lib cost_of_a_look_on_another_thread -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn cost_of_a_look_on_another_thread() {
        let dir = std::env::temp_dir().join(format!("agora-look-cost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let mut git = std::process::Command::new("git");
            git.args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "-C",
            ]);
            assert!(git.arg(&dir).args(args).status().unwrap().success());
        };
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "one"]);
        let run = AtomicBool::new(false);
        let mut looks = Looks::new("test", count);
        let (mut here, mut there) = (Vec::new(), Vec::new());
        for _ in 0..200 {
            let t = Instant::now();
            count(&dir, &REFRESH_GIT_TIME).unwrap().unwrap();
            here.push(t.elapsed());
            let t = Instant::now();
            let said = looks.look(&dir, REFRESH_GIT_TIME, REFRESH_GIT_TIME * 2, &run);
            said.unwrap().unwrap().unwrap();
            there.push(t.elapsed());
        }
        let _ = std::fs::remove_dir_all(&dir);
        for (name, mut took) in [("on the watcher", here), ("on another thread", there)] {
            took.sort();
            println!("{name}: median {:?}, worst {:?}", took[100], took[199]);
        }
    }

    /// t-17752: an agent ending with a shared-board flow prompt still queued gives it back as `Refused`.
    #[test]
    fn prompts_dropped_gives_queued_prompts_back_as_refused() {
        use agora_protocol::v1::DispatchFailureReason;
        #[derive(Default)]
        struct Capture(Mutex<Vec<DispatchFailureReason>>);
        impl crate::mesh_server::RemoteLink for Capture {
            fn post(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &[String],
                done: Box<dyn FnOnce(Result<(), String>) + Send>,
            ) {
                done(Err("unused".into()));
            }
            fn release_dispatch(
                &self,
                _: &str,
                _: &str,
                _: &str,
                reason: DispatchFailureReason,
                done: Box<
                    dyn FnOnce(
                            Result<crate::mesh_server::BoardReply, crate::mesh_server::BoardError>,
                        ) + Send,
                >,
            ) {
                self.0.lock().unwrap().push(reason);
                done(Ok(crate::mesh_server::BoardReply {
                    shared: true,
                    result_json: "{}".into(),
                }));
            }
        }
        let dir = std::env::temp_dir().join(format!(
            "agora-drop-refused-{}-{}",
            std::process::id(),
            crate::daemon::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mesh = crate::mesh_server::MeshServer::new(&dir, agora_mesh::broker::Limits::default())
            .unwrap();
        let capture = Arc::new(Capture::default());
        mesh.set_remote(capture.clone());
        let agent = AgentId::new("a1");
        mesh.dispatches().queued(
            9,
            crate::task_dispatch::Given {
                agent: agent.clone(),
                task_id: "t-2".into(),
                shared: true,
                anchor: Some(crate::task_dispatch::DispatchAnchor {
                    project: "p".into(),
                    revision: 4,
                    previous: None,
                }),
                leader: None,
            },
        );
        let chat = crate::chat::ChatBoard::new();
        let event = SupervisorEvent::PromptsDropped {
            agent,
            tags: vec![9],
        };
        chat_event(&chat, &mesh, &event, crate::daemon::now_ms());
        assert_eq!(
            *capture.0.lock().unwrap(),
            vec![DispatchFailureReason::Refused]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
