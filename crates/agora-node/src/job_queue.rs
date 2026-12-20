//! ADR-0197 section 2, the runner's slice (a) (t-11275): the queue of a machine's heavy jobs and the rule that starts them, as plain
//! data. Which job starts, when, and why another waits; nothing here runs a process, reads the machine or keeps a file (slices b–d).
//!
//! The rules, each tested below:
//! - a slot of the job's class must be free (`[jobs]` numbers, or the machine's defaults: [`Slots::defaults`]);
//! - an exclusive job (`bench`, or `exclusive: true`) starts only when nothing runs, and nothing starts while it runs; once fairness
//!   picks one next it **drains** the queue: no other job starts until it has run, so a steady stream of builds never starves it;
//! - a job of a class that reserves CPU and memory (build, test, browser) starts only while the machine's CPU is under 85 % busy and its
//!   available memory is above the class's reserve, both read from a machine reading at most [`STALE_MS`] old, each job started after
//!   that reading charged against it (its reserve against memory, [`cpu_charge`] against CPU), since a start takes tens of seconds to
//!   show; a machine that can be read but has no fresh reading waits (`cpu`), and one that cannot be read at all goes by slots alone;
//! - fairness: the next job is the oldest waiting one of the agent whose last start is oldest (an agent that never started a job first),
//!   and at most one job of each class starts in one round;
//! - an agent has at most [`MAX_WAITING`] jobs waiting (running ones do not count).
//!
//! The reason a waiting job gives (`waits_for`) is the very one the last admission found, from the same check ([`Queue::admit`]).

use std::collections::{BTreeMap, HashMap};

use agora_protocol::v1;

/// A job's 16 random bytes (`JobChanged.job_id`); given by the caller, so the model stays deterministic.
pub type JobId = [u8; 16];

/// At most this many jobs of one agent wait at once (`job.limit`).
pub const MAX_WAITING: usize = 4;
/// A reserving job starts only while the machine is less busy than this (permille of all its CPUs).
pub const CPU_BUSY_MAX: u32 = 850;
/// A machine reading older than this is no reading.
pub const STALE_MS: u64 = 120_000;
/// A started job shows in the machine's figures only after this long (a build's memory and CPU ramp over a minute, readings come 30 s
/// apart): until a reading taken at least this long after its start, the job is charged against the reading.
pub const SHOW_MS: u64 = 30_000;

const GIB: u64 = 1 << 30;

/// A job's class (the schema's `JobClass`, without its unspecified value: a job of an unknown class is refused, never taken as a build).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    Build,
    Test,
    Browser,
    Bench,
}

impl Class {
    /// The memory the machine must have available, above what a recent start was charged, before a job of this class starts.
    pub fn reserve_bytes(self) -> u64 {
        match self {
            Class::Build | Class::Test => 6 * GIB,
            Class::Browser => 2 * GIB,
            Class::Bench => 0,
        }
    }

    /// Whether the class waits for room on the machine (a bench runs alone instead).
    fn reserves(self) -> bool {
        !matches!(self, Class::Bench)
    }
}

impl TryFrom<v1::JobClass> for Class {
    type Error = ();
    fn try_from(c: v1::JobClass) -> Result<Self, ()> {
        match c {
            v1::JobClass::Build => Ok(Class::Build),
            v1::JobClass::Test => Ok(Class::Test),
            v1::JobClass::Browser => Ok(Class::Browser),
            v1::JobClass::Bench => Ok(Class::Bench),
            v1::JobClass::Unspecified => Err(()),
        }
    }
}

impl From<Class> for v1::JobClass {
    fn from(c: Class) -> Self {
        match c {
            Class::Build => v1::JobClass::Build,
            Class::Test => v1::JobClass::Test,
            Class::Browser => v1::JobClass::Browser,
            Class::Bench => v1::JobClass::Bench,
        }
    }
}

/// Why a waiting job has not started (the schema's `JobWaitsFor`). A machine with no fresh reading is `Cpu`: its load is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitsFor {
    Slot,
    Cpu,
    Memory,
    Exclusive,
}

impl From<WaitsFor> for v1::JobWaitsFor {
    fn from(w: WaitsFor) -> Self {
        match w {
            WaitsFor::Slot => v1::JobWaitsFor::Slot,
            WaitsFor::Cpu => v1::JobWaitsFor::Cpu,
            WaitsFor::Memory => v1::JobWaitsFor::Memory,
            WaitsFor::Exclusive => v1::JobWaitsFor::Exclusive,
        }
    }
}

/// How many jobs of each class may run at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slots {
    pub build: u32,
    pub test: u32,
    pub browser: u32,
    pub bench: u32,
}

impl Slots {
    /// The machine's own defaults (section 2): build and test `max(1, min(cpus / 8, available / 6 GiB))` each, one browser, one bench.
    /// Taken when the policy is read (at start and on a reload), never from each reading, so slots do not come and go with free memory.
    pub fn defaults(cpus: u32, available_bytes: u64) -> Self {
        let by_mem = u32::try_from(available_bytes / (6 * GIB)).unwrap_or(u32::MAX);
        let heavy = (cpus / 8).min(by_mem).max(1);
        Slots {
            build: heavy,
            test: heavy,
            browser: 1,
            bench: 1,
        }
    }

    fn of(&self, class: Class) -> u32 {
        match class {
            Class::Build => self.build,
            Class::Test => self.test,
            Class::Browser => self.browser,
            Class::Bench => self.bench,
        }
    }
}

/// The machine as admission sees it: a reading (ADR-0136, at `at_ms`), or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Machine {
    /// This machine cannot be read (its system has no reader): jobs go by slots alone.
    Unmeasured,
    /// It can be read, but no reading is here yet.
    NoReading,
    Reading {
        cpus: u32,
        cpu_busy_permille: u32,
        available_bytes: u64,
        at_ms: u64,
    },
}

/// What one start not yet in a reading is taken to use of the CPUs, in permille of all of them: a build or a test four CPUs (Agora's
/// own `-j4`), a browser one.
pub fn cpu_charge(class: Class, cpus: u32) -> u32 {
    let used = match class {
        Class::Build | Class::Test => 4000,
        Class::Browser => 1000,
        Class::Bench => 0,
    };
    (used / cpus.max(1)).min(1000)
}

/// Why a job is refused at submit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// `job.limit {limit}`: the agent already has this many waiting.
    Limit(usize),
    /// The owner's policy gives its class no slot: it would wait forever.
    Disabled(Class),
    /// A job of that id is already queued or running.
    Duplicate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Waiting {
    id: JobId,
    agent: String,
    class: Class,
    exclusive: bool,
    submitted_ms: u64,
    /// Submission order, for ties.
    seq: u64,
}

/// A job that runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub id: JobId,
    pub agent: String,
    pub class: Class,
    pub exclusive: bool,
    pub started_ms: u64,
}

/// What became of a job a caller asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// It was waiting: taken out of the queue.
    Waiting,
    /// It runs: the caller ends its process, then calls [`Queue::finished`].
    Running(Running),
    /// No such job here.
    Unknown,
}

/// One machine's queue.
#[derive(Debug)]
pub struct Queue {
    slots: Slots,
    waiting: Vec<Waiting>,
    running: Vec<Running>,
    /// Each agent's last start (an agent with none is the oldest).
    last_start: HashMap<String, u64>,
    /// The reason each waiting job gave at the last admission.
    reasons: BTreeMap<JobId, WaitsFor>,
    seq: u64,
}

impl Queue {
    pub fn new(slots: Slots) -> Self {
        Queue {
            slots,
            waiting: Vec::new(),
            running: Vec::new(),
            last_start: HashMap::new(),
            reasons: BTreeMap::new(),
            seq: 0,
        }
    }

    /// The owner's numbers changed (a policy reload): jobs already running go on.
    pub fn set_slots(&mut self, slots: Slots) {
        self.slots = slots;
    }

    /// Queues `agent`'s job, or refuses it when the agent already has [`MAX_WAITING`] waiting.
    pub fn submit(
        &mut self,
        id: JobId,
        agent: &str,
        class: Class,
        exclusive: bool,
        now_ms: u64,
    ) -> Result<(), Refused> {
        if self.slots.of(class) == 0 {
            return Err(Refused::Disabled(class));
        }
        if self.waiting.iter().any(|w| w.id == id) || self.running.iter().any(|r| r.id == id) {
            return Err(Refused::Duplicate);
        }
        let mine = self.waiting.iter().filter(|w| w.agent == agent).count();
        if mine >= MAX_WAITING {
            return Err(Refused::Limit(MAX_WAITING));
        }
        self.seq += 1;
        self.waiting.push(Waiting {
            id,
            agent: agent.to_owned(),
            class,
            exclusive: exclusive || class == Class::Bench,
            submitted_ms: now_ms,
            seq: self.seq,
        });
        Ok(())
    }

    /// The waiting jobs in fairness order: the agent whose last start is oldest first (one with none before all), then submission order.
    fn order(&self) -> Vec<usize> {
        let mut idx: Vec<usize> = (0..self.waiting.len()).collect();
        idx.sort_by_key(|&i| {
            let w = &self.waiting[i];
            (
                self.last_start
                    .get(&w.agent)
                    .copied()
                    .map_or(0, |t| t.saturating_add(1)),
                w.seq,
            )
        });
        idx
    }

    /// Whether `job` may start now, and if not why: the one check both [`Self::admit`] and [`Self::waits_for`] give.
    fn check(
        &self,
        job: &Waiting,
        machine: Machine,
        now_ms: u64,
        started_now: &[Class],
        draining: bool,
    ) -> Result<(), WaitsFor> {
        if self.running.iter().any(|r| r.exclusive) {
            return Err(WaitsFor::Exclusive);
        }
        if job.exclusive {
            return if self.running.is_empty() {
                Ok(())
            } else {
                Err(WaitsFor::Exclusive)
            };
        }
        if draining {
            return Err(WaitsFor::Slot);
        }
        let busy = self.running.iter().filter(|r| r.class == job.class).count();
        if u32::try_from(busy).unwrap_or(u32::MAX) >= self.slots.of(job.class)
            || started_now.contains(&job.class)
        {
            return Err(WaitsFor::Slot);
        }
        if !job.class.reserves() {
            return Ok(());
        }
        match machine {
            Machine::Unmeasured => Ok(()),
            Machine::NoReading => Err(WaitsFor::Cpu),
            Machine::Reading {
                cpus,
                cpu_busy_permille,
                available_bytes,
                at_ms,
            } => {
                if now_ms.saturating_sub(at_ms) > STALE_MS {
                    return Err(WaitsFor::Cpu);
                }
                // Starts the reading does not show yet (taken less than `SHOW_MS` after them) are charged against it.
                let recent = self
                    .running
                    .iter()
                    .filter(|r| at_ms < r.started_ms.saturating_add(SHOW_MS));
                let (cpu, memory) = recent.fold((0u32, 0u64), |(c, m), r| {
                    (
                        c.saturating_add(cpu_charge(r.class, cpus)),
                        m.saturating_add(r.class.reserve_bytes()),
                    )
                });
                if cpu_busy_permille.saturating_add(cpu) >= CPU_BUSY_MAX {
                    Err(WaitsFor::Cpu)
                } else if available_bytes.saturating_sub(memory) <= job.class.reserve_bytes() {
                    Err(WaitsFor::Memory)
                } else {
                    Ok(())
                }
            }
        }
    }

    /// One admission round: the jobs that start now, in the order they start (each moved to the running ones). Every job still
    /// waiting keeps the reason this round found, which [`Self::waits_for`] gives.
    pub fn admit(&mut self, machine: Machine, now_ms: u64) -> Vec<JobId> {
        let mut started = Vec::new();
        let mut started_classes: Vec<Class> = Vec::new();
        loop {
            let order = self.order();
            let mut draining = false;
            let mut pick = None;
            let mut reasons = BTreeMap::new();
            for &i in &order {
                let job = &self.waiting[i];
                match self.check(job, machine, now_ms, &started_classes, draining) {
                    Ok(()) if pick.is_none() => pick = Some(i),
                    // Only the first startable job starts in this pass; the rest are judged again after it.
                    Ok(()) => {}
                    Err(why) => {
                        reasons.insert(job.id, why);
                        // An exclusive job fairness reaches first, or reaches before any start, drains the queue.
                        if job.exclusive && pick.is_none() && !draining {
                            draining = true;
                        }
                    }
                }
                if pick.is_some() && draining {
                    break;
                }
            }
            let Some(i) = pick else {
                self.reasons = reasons;
                return started;
            };
            let job = self.waiting.remove(i);
            started_classes.push(job.class);
            self.last_start.insert(job.agent.clone(), now_ms);
            started.push(job.id);
            self.running.push(Running {
                id: job.id,
                agent: job.agent,
                class: job.class,
                exclusive: job.exclusive,
                started_ms: now_ms,
            });
        }
    }

    /// Why a waiting job did not start at the last admission (`None`: it is not waiting, or no admission ran since it came).
    pub fn waits_for(&self, id: &JobId) -> Option<WaitsFor> {
        self.waiting
            .iter()
            .any(|w| &w.id == id)
            .then(|| self.reasons.get(id).copied())
            .flatten()
    }

    /// A waiting job's place in the fairness order, from 1.
    pub fn position(&self, id: &JobId) -> Option<usize> {
        self.order()
            .iter()
            .position(|&i| &self.waiting[i].id == id)
            .map(|p| p + 1)
    }

    /// A running job ended (its exit, a timeout, its node's end): its slot is free.
    pub fn finished(&mut self, id: &JobId) -> Option<Running> {
        let at = self.running.iter().position(|r| &r.id == id)?;
        Some(self.running.remove(at))
    }

    /// Cancels a job: a waiting one leaves the queue; a running one is named for its caller to end (then [`Self::finished`]).
    pub fn cancel(&mut self, id: &JobId) -> Found {
        if let Some(at) = self.waiting.iter().position(|w| &w.id == id) {
            self.waiting.remove(at);
            self.reasons.remove(id);
            return Found::Waiting;
        }
        self.running
            .iter()
            .find(|r| &r.id == id)
            .cloned()
            .map_or(Found::Unknown, Found::Running)
    }

    /// An agent that is gone (forgotten): its waiting jobs are cancelled (their ids returned first), and its running ones are named
    /// (second) for its caller to end, never dropped unsaid.
    pub fn forget_agent(&mut self, agent: &str) -> (Vec<JobId>, Vec<JobId>) {
        let cancelled: Vec<JobId> = self
            .waiting
            .iter()
            .filter(|w| w.agent == agent)
            .map(|w| w.id)
            .collect();
        self.waiting.retain(|w| w.agent != agent);
        for id in &cancelled {
            self.reasons.remove(id);
        }
        self.last_start.remove(agent);
        let running = self
            .running
            .iter()
            .filter(|r| r.agent == agent)
            .map(|r| r.id)
            .collect();
        (cancelled, running)
    }

    /// The jobs that run now.
    pub fn running(&self) -> &[Running] {
        &self.running
    }

    /// When a waiting job was submitted.
    pub fn submitted_ms(&self, id: &JobId) -> Option<u64> {
        self.waiting
            .iter()
            .find(|w| &w.id == id)
            .map(|w| w.submitted_ms)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn id(n: u8) -> JobId {
        [n; 16]
    }

    /// A quiet machine of 16 CPUs and 27 GiB available, read at `at`.
    fn quiet(at: u64) -> Machine {
        Machine::Reading {
            cpus: 16,
            cpu_busy_permille: 100,
            available_bytes: 27 * GIB,
            at_ms: at,
        }
    }

    fn slots(build: u32, test: u32) -> Slots {
        Slots {
            build,
            test,
            browser: 1,
            bench: 1,
        }
    }

    #[test]
    fn the_defaults_follow_the_machine() {
        // blackview: 16 CPUs, 27 GiB: two.
        assert_eq!(Slots::defaults(16, 27 * GIB).build, 2);
        // A small machine still runs one.
        assert_eq!(Slots::defaults(4, 3 * GIB), slots(1, 1));
        // Memory bounds it: 64 CPUs but 13 GiB.
        assert_eq!(Slots::defaults(64, 13 * GIB).test, 2);
    }

    #[test]
    fn an_unknown_class_is_refused_never_taken_as_a_build() {
        assert!(Class::try_from(v1::JobClass::Unspecified).is_err());
        assert_eq!(Class::try_from(v1::JobClass::Bench), Ok(Class::Bench));
        assert_eq!(v1::JobClass::from(Class::Test), v1::JobClass::Test);
    }

    /// A free slot of the class starts the job; a full one is `slot`; another class is not held back by it.
    #[test]
    fn a_job_waits_for_a_slot_of_its_own_class_only() {
        let mut q = Queue::new(slots(1, 1));
        q.submit(id(1), "a", Class::Build, false, 0).unwrap();
        q.submit(id(2), "b", Class::Build, false, 0).unwrap();
        q.submit(id(3), "c", Class::Test, false, 0).unwrap();
        assert_eq!(q.admit(quiet(0), 0), [id(1), id(3)]);
        assert_eq!(q.waits_for(&id(2)), Some(WaitsFor::Slot));
        q.finished(&id(1)).unwrap();
        // The reading predates the starts: each is charged (4 CPUs of 16 = 250 permille, 6 GiB), still room.
        assert_eq!(q.admit(quiet(0), 1), [id(2)]);
    }

    /// At most one start of a class in one round, so a burst is not admitted on one reading.
    #[test]
    fn one_class_starts_once_a_round() {
        let mut q = Queue::new(slots(3, 1));
        for n in 1..=3 {
            q.submit(id(n), &format!("a{n}"), Class::Build, false, 0)
                .unwrap();
        }
        assert_eq!(q.admit(quiet(0), 10), [id(1)]);
        assert_eq!(q.waits_for(&id(2)), Some(WaitsFor::Slot));
        assert_eq!(q.admit(quiet(0), 20), [id(2)]);
    }

    /// An exclusive job starts only when nothing runs, nothing starts while it runs, and it is never starved by a stream of builds.
    #[test]
    fn an_exclusive_job_drains_the_queue_and_then_runs_alone() {
        let mut q = Queue::new(slots(2, 2));
        q.submit(id(1), "a", Class::Build, false, 0).unwrap();
        assert_eq!(q.admit(quiet(0), 1), [id(1)]);
        // The bench's agent never started a job: fairness picks it first, and it drains.
        q.submit(id(2), "bench", Class::Bench, false, 2).unwrap();
        q.submit(id(3), "b", Class::Build, false, 2).unwrap();
        q.submit(id(4), "c", Class::Test, false, 2).unwrap();
        for t in 3..10 {
            assert!(q.admit(quiet(t), t).is_empty(), "drained at {t}");
        }
        assert_eq!(q.waits_for(&id(2)), Some(WaitsFor::Exclusive));
        assert_eq!(q.waits_for(&id(3)), Some(WaitsFor::Slot));
        // The build ends: the bench runs, alone.
        q.finished(&id(1)).unwrap();
        assert_eq!(q.admit(quiet(10), 11), [id(2)]);
        assert_eq!(q.admit(quiet(11), 12), Vec::<JobId>::new());
        assert_eq!(q.waits_for(&id(3)), Some(WaitsFor::Exclusive));
        q.finished(&id(2)).unwrap();
        assert_eq!(q.admit(quiet(13), 13), [id(3), id(4)]);
    }

    /// Under a steady stream of builds from two agents, an exclusive job starts within a few rounds.
    #[test]
    fn an_exclusive_job_is_not_starved_by_a_stream_of_builds() {
        let mut q = Queue::new(slots(2, 2));
        let mut next = 10u8;
        let mut t = 0;
        // Two agents keep two builds running and one queued each.
        for agent in ["a", "b"] {
            q.submit(id(next), agent, Class::Build, false, t).unwrap();
            next += 1;
        }
        q.admit(quiet(t), t);
        q.submit(id(1), "x", Class::Build, true, t).unwrap();
        let mut started_at = None;
        for round in 0..20 {
            t += 10;
            // One running build ends each round, and its agent queues another.
            if let Some(r) = q.running().iter().find(|r| r.id != id(1)).cloned() {
                q.finished(&r.id).unwrap();
                q.submit(id(next), &r.agent, Class::Build, false, t)
                    .unwrap();
                next += 1;
            }
            if q.admit(quiet(t), t).contains(&id(1)) {
                started_at = Some(round);
                break;
            }
        }
        assert!(started_at.is_some_and(|r| r <= 3), "{started_at:?}");
    }

    /// Fairness: the agent whose last start is oldest goes first (one that never started before all), ties by submission.
    #[test]
    fn a_flooding_agent_does_not_hold_back_new_ones() {
        let mut q = Queue::new(slots(1, 1));
        q.submit(id(1), "flood", Class::Build, false, 0).unwrap();
        assert_eq!(q.admit(quiet(0), 0), [id(1)]);
        for n in 2..=4 {
            q.submit(id(n), "flood", Class::Build, false, 1).unwrap();
        }
        q.submit(id(5), "new1", Class::Build, false, 2).unwrap();
        q.submit(id(6), "new2", Class::Build, false, 3).unwrap();
        assert_eq!(q.position(&id(5)), Some(1));
        assert_eq!(q.position(&id(6)), Some(2));
        q.finished(&id(1)).unwrap();
        assert_eq!(q.admit(quiet(10), 10), [id(5)]);
        q.finished(&id(5)).unwrap();
        assert_eq!(q.admit(quiet(20), 20), [id(6)]);
        q.finished(&id(6)).unwrap();
        assert_eq!(q.admit(quiet(30), 30), [id(2)]);
    }

    /// Four waiting jobs an agent may have; a running one does not count; a fifth is `job.limit`.
    #[test]
    fn an_agent_has_at_most_four_waiting() {
        let mut q = Queue::new(slots(1, 1));
        q.submit(id(1), "a", Class::Build, false, 0).unwrap();
        q.admit(quiet(0), 0);
        for n in 2..=5 {
            q.submit(id(n), "a", Class::Build, false, 1).unwrap();
        }
        assert_eq!(
            q.submit(id(6), "a", Class::Test, false, 1),
            Err(Refused::Limit(MAX_WAITING))
        );
        assert!(q.submit(id(7), "b", Class::Build, false, 1).is_ok());
    }

    /// CPU at 85 % or more is `cpu`; memory at or under the class's reserve is `memory`; both at their exact edges.
    #[test]
    fn the_machines_room_is_judged_at_its_edges() {
        let reading = |cpu: u32, avail: u64| Machine::Reading {
            cpus: 16,
            cpu_busy_permille: cpu,
            available_bytes: avail,
            at_ms: 0,
        };
        let one = |m: Machine, class: Class| {
            let mut q = Queue::new(slots(2, 2));
            q.submit(id(1), "a", class, false, 0).unwrap();
            let started = q.admit(m, 0);
            (started.len(), q.waits_for(&id(1)))
        };
        assert_eq!(one(reading(849, 27 * GIB), Class::Build), (1, None));
        assert_eq!(
            one(reading(850, 27 * GIB), Class::Build),
            (0, Some(WaitsFor::Cpu))
        );
        assert_eq!(one(reading(100, 6 * GIB + 1), Class::Build), (1, None));
        assert_eq!(
            one(reading(100, 6 * GIB), Class::Build),
            (0, Some(WaitsFor::Memory))
        );
        assert_eq!(one(reading(100, 2 * GIB + 1), Class::Browser), (1, None));
        assert_eq!(
            one(reading(100, 2 * GIB), Class::Browser),
            (0, Some(WaitsFor::Memory))
        );
        // A bench needs no room: it runs alone.
        assert_eq!(one(reading(999, 0), Class::Bench), (1, None));
    }

    /// Starts the reading does not show yet are charged: two builds 10 s apart on one quiet reading do not both get a 6 GiB machine.
    #[test]
    fn a_start_the_reading_does_not_show_is_charged() {
        let mut q = Queue::new(slots(4, 4));
        let m = Machine::Reading {
            cpus: 16,
            cpu_busy_permille: 100,
            available_bytes: 13 * GIB,
            at_ms: 0,
        };
        q.submit(id(1), "a", Class::Build, false, 0).unwrap();
        q.submit(id(2), "b", Class::Test, false, 0).unwrap();
        // The build starts; the test, another class, is charged its 6 GiB and still fits (13 - 6 > 6)... just: 7 GiB left.
        assert_eq!(q.admit(m, 5), [id(1), id(2)]);
        q.submit(id(3), "c", Class::Build, false, 6).unwrap();
        // 13 - 12 = 1 GiB is not above 6 GiB: it waits for memory until a reading shows the truth.
        assert_eq!(q.admit(m, 10), Vec::<JobId>::new());
        assert_eq!(q.waits_for(&id(3)), Some(WaitsFor::Memory));
        // A reading taken long enough after both starts shows them: no charge, and 9 GiB is room.
        let fresh = Machine::Reading {
            cpus: 16,
            cpu_busy_permille: 300,
            available_bytes: 9 * GIB,
            at_ms: 5 + SHOW_MS,
        };
        assert_eq!(q.admit(fresh, 6 + SHOW_MS), [id(3)]);
        // And CPU: on 4 CPUs each build is charged all of them.
        let mut q = Queue::new(slots(2, 2));
        let small = Machine::Reading {
            cpus: 4,
            cpu_busy_permille: 0,
            available_bytes: 64 * GIB,
            at_ms: 0,
        };
        q.submit(id(1), "a", Class::Build, false, 0).unwrap();
        q.submit(id(2), "b", Class::Test, false, 0).unwrap();
        assert_eq!(q.admit(small, 1), [id(1)]);
        assert_eq!(q.waits_for(&id(2)), Some(WaitsFor::Cpu));
    }

    /// A start is charged until a reading taken at least `SHOW_MS` after it: one a second later still shows nothing of it.
    #[test]
    fn a_start_is_charged_until_a_reading_taken_long_enough_after_it() {
        let at = |t: u64, avail: u64| Machine::Reading {
            cpus: 16,
            cpu_busy_permille: 100,
            available_bytes: avail,
            at_ms: t,
        };
        let mut q = Queue::new(slots(2, 2));
        q.submit(id(1), "a", Class::Build, false, 0).unwrap();
        assert_eq!(q.admit(at(0, 13 * GIB), 1_000), [id(1)]);
        q.submit(id(2), "b", Class::Build, false, 1_000).unwrap();
        // A reading a second after the start: still charged (13 - 6 = 7 GiB, above 6: fits); with 12 GiB it does not.
        assert!(q.admit(at(2_000, 12 * GIB), 2_000).is_empty());
        assert_eq!(q.waits_for(&id(2)), Some(WaitsFor::Memory));
        assert!(q
            .admit(at(1_000 + SHOW_MS - 1, 12 * GIB), 31_000)
            .is_empty());
        // One taken SHOW_MS after it stands for it: no charge.
        assert_eq!(q.admit(at(1_000 + SHOW_MS, 12 * GIB), 31_001), [id(2)]);
    }

    /// A class the owner gives no slot, and an id already here, are refused at submit.
    #[test]
    fn a_disabled_class_and_a_duplicate_id_are_refused() {
        let mut q = Queue::new(Slots {
            build: 1,
            test: 1,
            browser: 0,
            bench: 1,
        });
        assert_eq!(
            q.submit(id(1), "a", Class::Browser, false, 0),
            Err(Refused::Disabled(Class::Browser))
        );
        q.submit(id(2), "a", Class::Build, false, 0).unwrap();
        assert_eq!(
            q.submit(id(2), "b", Class::Test, false, 0),
            Err(Refused::Duplicate)
        );
        q.admit(quiet(0), 0);
        assert_eq!(
            q.submit(id(2), "b", Class::Test, false, 1),
            Err(Refused::Duplicate),
            "running"
        );
    }

    /// The harder case: the exclusive job's agent has just started a build, and two other agents keep starting theirs. Fairness reaches
    /// it once both have started after it (two rounds), it drains, and it starts when the running builds have ended.
    #[test]
    fn an_exclusive_job_of_an_agent_that_just_started_still_runs() {
        let mut q = Queue::new(slots(2, 2));
        let mut t = 0;
        q.submit(id(1), "x", Class::Build, false, t).unwrap();
        assert_eq!(q.admit(quiet(t), t), [id(1)]);
        q.submit(id(2), "x", Class::Build, true, t).unwrap();
        let mut next = 10u8;
        for agent in ["a", "b"] {
            q.submit(id(next), agent, Class::Build, false, t).unwrap();
            next += 1;
        }
        let mut started_at = None;
        for round in 1..=12 {
            t += SHOW_MS;
            // The oldest running build ends each round, and its agent (other than x) queues another.
            if let Some(r) = q.running().iter().min_by_key(|r| r.started_ms).cloned() {
                q.finished(&r.id).unwrap();
                if r.agent != "x" {
                    q.submit(id(next), &r.agent, Class::Build, false, t)
                        .unwrap();
                    next += 1;
                }
            }
            if q.admit(quiet(t), t).contains(&id(2)) {
                started_at = Some(round);
                break;
            }
        }
        assert!(started_at.is_some_and(|r| r <= 6), "{started_at:?}");
    }

    /// No reading, or one older than two minutes, holds reserving jobs (`cpu`) on a machine that can be read; one that cannot be read
    /// goes by slots; a bench needs none.
    #[test]
    fn without_a_fresh_reading_a_measured_machine_waits_and_an_unmeasured_one_goes_by_slots() {
        let mut q = Queue::new(slots(1, 1));
        q.submit(id(1), "a", Class::Build, false, 0).unwrap();
        assert!(q.admit(Machine::NoReading, 0).is_empty());
        assert_eq!(q.waits_for(&id(1)), Some(WaitsFor::Cpu));
        assert!(q.admit(quiet(0), STALE_MS + 1).is_empty(), "stale");
        assert_eq!(q.admit(quiet(0), STALE_MS), [id(1)]);
        let mut q = Queue::new(slots(1, 1));
        q.submit(id(1), "a", Class::Build, false, 0).unwrap();
        q.submit(id(2), "b", Class::Build, false, 0).unwrap();
        assert_eq!(q.admit(Machine::Unmeasured, 0), [id(1)]);
        assert_eq!(q.waits_for(&id(2)), Some(WaitsFor::Slot));
        let mut q = Queue::new(slots(1, 1));
        q.submit(id(1), "a", Class::Bench, false, 0).unwrap();
        assert_eq!(q.admit(Machine::NoReading, 0), [id(1)]);
    }

    /// A cancel takes a waiting job out, or names a running one for its caller to end; a forgotten agent's jobs are said, not dropped.
    #[test]
    fn cancels_and_forgotten_agents_say_what_they_end() {
        let mut q = Queue::new(slots(1, 1));
        q.submit(id(1), "a", Class::Build, false, 0).unwrap();
        q.submit(id(2), "a", Class::Build, false, 0).unwrap();
        q.submit(id(3), "a", Class::Test, false, 0).unwrap();
        q.admit(quiet(0), 0);
        assert_eq!(q.cancel(&id(2)), Found::Waiting);
        assert!(matches!(q.cancel(&id(1)), Found::Running(r) if r.id == id(1)));
        assert_eq!(q.cancel(&id(9)), Found::Unknown);
        q.submit(id(4), "a", Class::Browser, false, 1).unwrap();
        let (cancelled, running) = q.forget_agent("a");
        assert_eq!(cancelled, [id(4)]);
        assert_eq!(running, [id(1), id(3)]);
        assert_eq!(q.waits_for(&id(4)), None);
        // A finished job frees its slot.
        q.finished(&id(1)).unwrap();
        q.finished(&id(3)).unwrap();
        assert!(q.running().is_empty());
    }
}
